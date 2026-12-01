//! macOS keyboard watcher for the single-key talk shortcut. It uses an event tap, which
//! macOS allows only for apps switched on under Privacy & Security > Accessibility.

use crate::{
    hotkey::{decide_start, Command, Config, Input, Machine, StartDecision, Trigger, START_GRACE},
    paste::mac::may_press_keys,
    pipeline,
    shortcuts::Action,
    windows,
};
use core_foundation::{
    base::TCFType,
    runloop::{kCFRunLoopCommonModes, CFRunLoop},
};
use core_graphics::event::{
    CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CallbackResult, EventField,
};
use std::{
    collections::HashSet,
    ffi::c_void,
    sync::{
        atomic::{AtomicPtr, Ordering},
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::AppHandle;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
}

const ESCAPE: i64 = 53;

fn trigger_keycode(t: Trigger) -> i64 {
    match t {
        Trigger::RightOption => 61,
        Trigger::RightControl => 62,
        Trigger::RightCommand => 54,
        Trigger::RightShift => 60,
    }
}

fn trigger_flag(t: Trigger) -> CGEventFlags {
    match t {
        Trigger::RightOption => CGEventFlags::CGEventFlagAlternate,
        Trigger::RightControl => CGEventFlags::CGEventFlagControl,
        Trigger::RightCommand => CGEventFlags::CGEventFlagCommand,
        Trigger::RightShift => CGEventFlags::CGEventFlagShift,
    }
}

/// The letter on a key, by its position on a US keyboard. Shortcut letters are matched
/// by position on purpose: it needs no keyboard-layout lookup inside the event tap, and
/// it is the same convention most global shortcuts use. On other layouts the key in the
/// US position of that letter is the one to press.
fn letter(keycode: i64) -> Option<char> {
    Some(match keycode {
        0 => 'A', 1 => 'S', 2 => 'D', 3 => 'F', 4 => 'H', 5 => 'G', 6 => 'Z', 7 => 'X',
        8 => 'C', 9 => 'V', 11 => 'B', 12 => 'Q', 13 => 'W', 14 => 'E', 15 => 'R',
        16 => 'Y', 17 => 'T', 31 => 'O', 32 => 'U', 34 => 'I', 35 => 'P', 37 => 'L',
        38 => 'J', 40 => 'K', 45 => 'N', 46 => 'M',
        _ => return None,
    })
}

/// The shortcuts the watcher should react to. `None` switches it off.
pub type SharedConfig = Arc<Mutex<Option<Config>>>;

struct Watcher {
    config: SharedConfig,
    /// The setup the current press started under, to notice when settings change.
    seen: Option<Config>,
    machine: Machine,
    trigger_down: bool,
    /// Keys whose press was hidden from other apps, so their release is hidden too.
    hidden: HashSet<i64>,
    commands: Sender<Command>,
}

impl Watcher {
    fn handle(&mut self, kind: CGEventType, keycode: i64, flags: CGEventFlags, repeat: bool) -> bool {
        let current = *self.config.lock().unwrap();
        if current != self.seen {
            // Shortcuts were changed in settings. Drop any press in progress, so a
            // release that no longer matches cannot leave Hashtype listening for ever.
            self.seen = current;
            self.machine = Machine::new();
            self.trigger_down = false;
            self.hidden.clear();
            let _ = self.commands.send(Command::Cancel);
        }
        let Some(config) = current else {
            return false;
        };
        let input = match kind {
            CGEventType::FlagsChanged if keycode == trigger_keycode(config.trigger) => {
                // The flag is shared with the left-hand key, so it only proves "up".
                self.trigger_down = flags.contains(trigger_flag(config.trigger)) && !self.trigger_down;
                if self.trigger_down {
                    Input::TriggerDown
                } else {
                    Input::TriggerUp
                }
            }
            CGEventType::KeyDown if self.hidden.contains(&keycode) => return true,
            CGEventType::KeyDown if repeat => return false,
            CGEventType::KeyDown if keycode == ESCAPE => Input::Escape,
            CGEventType::KeyDown => letter(keycode).map_or(Input::OtherKey, Input::Letter),
            CGEventType::KeyUp => return self.hidden.remove(&keycode),
            _ => return false,
        };
        let (commands, hide) = self.machine.on(input, &config, Instant::now());
        for c in commands {
            let _ = self.commands.send(c);
        }
        if hide {
            self.hidden.insert(keycode);
        }
        hide
    }
}

/// Starts the watcher. It waits until Accessibility is allowed, then runs for good.
pub fn start(app: AppHandle, config: SharedConfig) {
    // Commands run on their own thread so the tap callback returns at once. macOS
    // switches off a tap whose callback is slow.
    let (tx, rx) = channel::<Command>();
    thread::spawn(move || {
        let run = |command: Command| match command {
            Command::Start => pipeline::press(&app, Action::Dictate),
            Command::Switch(mode) => pipeline::switch_mode(&app, mode),
            Command::Finish => pipeline::finish(&app),
            Command::Cancel => pipeline::cancel(&app),
            Command::OpenTodos => windows::toggle_todos(&app),
        };
        while let Ok(command) = rx.recv() {
            if command != Command::Start {
                run(command);
                continue;
            }
            // Wait a moment to see whether this press is Q for the todo panel, T or L,
            // or just a tap, before opening the microphone.
            let next = rx.recv_timeout(START_GRACE).ok();
            match decide_start(next) {
                StartDecision::Skip => {}
                StartDecision::Listen(mode) => {
                    pipeline::press(&app, mode);
                    if let Some(next) = next {
                        if !matches!(next, Command::Switch(_)) {
                            run(next);
                        }
                    }
                }
            }
        }
    });

    thread::spawn(move || {
        while !may_press_keys() {
            thread::sleep(Duration::from_secs(2));
        }
        let seen = *config.lock().unwrap();
        let watcher = Mutex::new(Watcher {
            seen,
            config,
            machine: Machine::new(),
            trigger_down: false,
            hidden: HashSet::new(),
            commands: tx,
        });
        // Filled in once the tap exists, so the callback can switch it back on.
        let port = Arc::new(AtomicPtr::<c_void>::new(std::ptr::null_mut()));
        let port_for_callback = port.clone();

        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            vec![CGEventType::KeyDown, CGEventType::KeyUp, CGEventType::FlagsChanged],
            move |_proxy, kind, event| {
                if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
                    let p = port_for_callback.load(Ordering::Relaxed);
                    if !p.is_null() {
                        unsafe { CGEventTapEnable(p, true) };
                    }
                    return CallbackResult::Keep;
                }
                let keycode = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
                let repeat = event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
                if watcher.lock().unwrap().handle(kind, keycode, event.get_flags(), repeat) {
                    CallbackResult::Drop
                } else {
                    CallbackResult::Keep
                }
            },
        );
        let Ok(tap) = tap else {
            eprintln!("hashtype: could not watch the keyboard for the talk key");
            return;
        };
        let Ok(source) = tap.mach_port().create_runloop_source(0) else {
            eprintln!("hashtype: could not attach the keyboard watcher");
            return;
        };
        port.store(tap.mach_port().as_concrete_TypeRef() as *mut c_void, Ordering::Relaxed);
        CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
        tap.enable();
        CFRunLoop::run_current();
    });
}
