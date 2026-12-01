//! Windows keyboard watcher for the single-key talk shortcut. It uses a low-level
//! keyboard hook, which needs no permission. Windows does not show the hook keys typed
//! into apps running as administrator, so the talk key does nothing while one of those
//! has the focus.

use crate::hotkey::{spawn_commands, Command, Config, Input, Machine, SharedConfig, Trigger};
use std::{
    collections::HashSet,
    sync::{mpsc::Sender, Mutex},
    thread,
    time::Instant,
};
use tauri::AppHandle;
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_ESCAPE, VK_RCONTROL,
            VK_RMENU, VK_RSHIFT, VK_RWIN,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
            WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
        },
    },
};

/// A key code Windows gives no meaning to. See `mask_menu`.
const MASK_KEY: u16 = 0xE8;

fn trigger_key(t: Trigger) -> u32 {
    (match t {
        Trigger::RightOption => VK_RMENU,
        Trigger::RightControl => VK_RCONTROL,
        Trigger::RightCommand => VK_RWIN,
        Trigger::RightShift => VK_RSHIFT,
    }) as u32
}

/// Alt pressed and let go alone moves the focus to the window's menu, and the Windows
/// key alone opens the Start menu.
fn opens_a_menu(t: Trigger) -> bool {
    matches!(t, Trigger::RightOption | Trigger::RightCommand)
}

/// The letter on a key. Unlike on macOS, Windows hands the hook the letter itself, so
/// this follows the keyboard layout.
fn letter(key: u32) -> Option<char> {
    char::from_u32(key).filter(|c| c.is_ascii_uppercase())
}

struct Watcher {
    config: SharedConfig,
    /// The setup the current press started under, to notice when settings change.
    seen: Option<Config>,
    machine: Machine,
    /// Keys that are down, to tell a held key's repeats from a new press.
    down: HashSet<u32>,
    /// Keys whose press was hidden from other apps, so their release is hidden too.
    hidden: HashSet<u32>,
    commands: Sender<Command>,
}

impl Watcher {
    /// Returns true when the key should be hidden from other apps.
    fn handle(&mut self, key: u32, pressed: bool) -> bool {
        let current = *self.config.lock().unwrap();
        if current != self.seen {
            // Shortcuts were changed in settings. Drop any press in progress, so a
            // release that no longer matches cannot leave Hashtype listening for ever.
            self.seen = current;
            self.machine = Machine::new();
            self.down.clear();
            self.hidden.clear();
            let _ = self.commands.send(Command::Cancel);
        }
        let Some(config) = current else {
            return false;
        };
        if !pressed {
            self.down.remove(&key);
            if self.hidden.remove(&key) {
                return true;
            }
            if key != trigger_key(config.trigger) {
                return false;
            }
        } else if !self.down.insert(key) {
            // A repeat of a key that is being held. Stay hidden if its press was.
            return self.hidden.contains(&key);
        }
        let input = if key == trigger_key(config.trigger) {
            if pressed {
                if opens_a_menu(config.trigger) {
                    mask_menu();
                }
                Input::TriggerDown
            } else {
                Input::TriggerUp
            }
        } else if key == VK_ESCAPE as u32 {
            Input::Escape
        } else {
            letter(key).map_or(Input::OtherKey, Input::Letter)
        };
        let (commands, hide) = self.machine.on(input, &config, Instant::now());
        for c in commands {
            let _ = self.commands.send(c);
        }
        if hide {
            self.hidden.insert(key);
        }
        hide
    }
}

/// Presses a key that means nothing while the talk key is held. Windows then sees the
/// talk key as part of a combination, and letting it go does not open a menu.
fn mask_menu() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: MASK_KEY,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [key(0), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

/// The hook is a plain function, so what it works with lives here.
static WATCHER: Mutex<Option<Watcher>> = Mutex::new(None);

unsafe extern "system" fn on_key(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = &*(info as *const KBDLLHOOKSTRUCT);
        // Keys pressed by programs, Hashtype's own paste included, are not the person's.
        if event.flags & LLKHF_INJECTED == 0 {
            let pressed = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let hide = WATCHER
                .lock()
                .ok()
                .and_then(|mut w| w.as_mut().map(|w| w.handle(event.vkCode, pressed)))
                .unwrap_or(false);
            if hide {
                return 1;
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, message, info)
}

/// Starts the watcher. It runs for good.
pub fn start(app: AppHandle, config: SharedConfig) {
    let commands = spawn_commands(app);
    thread::spawn(move || {
        let seen = *config.lock().unwrap();
        *WATCHER.lock().unwrap() = Some(Watcher {
            seen,
            config,
            machine: Machine::new(),
            down: HashSet::new(),
            hidden: HashSet::new(),
            commands,
        });
        unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(std::ptr::null()), 0);
            if hook.is_null() {
                eprintln!("hashtype: could not watch the keyboard for the talk key");
                return;
            }
            // Windows calls the hook on this thread, and only while it reads messages.
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Action;
    use std::sync::{mpsc::channel, Arc};

    const CTRL: u32 = VK_RCONTROL as u32;
    const T: u32 = b'T' as u32;

    fn watcher() -> (Watcher, std::sync::mpsc::Receiver<Command>) {
        let config = Config {
            trigger: Trigger::RightControl,
            todo: Some('T'),
            learning: Some('L'),
            open_todos: Some('Q'),
        };
        let (tx, rx) = channel();
        let watcher = Watcher {
            seen: Some(config),
            config: Arc::new(Mutex::new(Some(config))),
            machine: Machine::new(),
            down: HashSet::new(),
            hidden: HashSet::new(),
            commands: tx,
        };
        (watcher, rx)
    }

    #[test]
    fn holding_the_key_and_tapping_t_saves_a_todo() {
        let (mut w, rx) = watcher();
        assert!(!w.handle(CTRL, true), "the talk key itself still reaches other apps");
        // Windows repeats a held key. That must not look like a second press.
        assert!(!w.handle(CTRL, true));
        assert!(!w.handle(CTRL, true));
        assert!(w.handle(T, true), "T is hidden, so Ctrl+T does not open a browser tab");
        assert!(w.handle(T, true), "and so are its repeats");
        assert!(w.handle(T, false), "and its release");
        assert!(!w.handle(CTRL, false));
        let sent: Vec<Command> = rx.try_iter().collect();
        assert_eq!(sent, [Command::Start, Command::Switch(Action::Todo), Command::Finish]);
    }

    #[test]
    fn other_keys_pass_through_when_the_talk_key_is_up() {
        let (mut w, rx) = watcher();
        assert!(!w.handle(T, true));
        assert!(!w.handle(T, false));
        assert!(!w.handle(VK_ESCAPE as u32, true));
        assert!(rx.try_iter().next().is_none());
    }

    #[test]
    fn letters_come_from_the_key_code() {
        assert_eq!(letter(b'Q' as u32), Some('Q'));
        assert_eq!(letter(b'1' as u32), None);
        assert_eq!(letter(VK_RCONTROL as u32), None);
    }
}
