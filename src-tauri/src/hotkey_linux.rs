//! Linux keyboard watcher for the single-key talk shortcut. It asks the X server for
//! raw key events, which needs no permission and takes no key away from other apps.
//!
//! Two things follow from only watching. A key cannot be hidden from the app that has
//! the focus, so on Linux only dictate can be a single key; the other shortcuts stay
//! combinations. And it needs an X11 session: under Wayland an app is not shown the
//! keys typed into other apps.

use crate::hotkey::{spawn_commands, Command, Config, Input, Machine, SharedConfig, Trigger};
use std::{collections::HashSet, sync::mpsc::Sender, thread, time::Instant};
use tauri::AppHandle;
use x11rb::{
    connection::Connection,
    protocol::{
        xinput::{self, ConnectionExt as _, XIEventMask},
        xproto::ConnectionExt as _,
        Event,
    },
    rust_connection::RustConnection,
};

const ESCAPE: u32 = 0xff1b;
const SHIFT_R: u32 = 0xffe2;
const CONTROL_R: u32 = 0xffe4;
const ALT_R: u32 = 0xffea;
const SUPER_R: u32 = 0xffec;
/// What the right Alt key is on layouts that use it as AltGr.
const LEVEL3_SHIFT: u32 = 0xfe03;

/// Whether this is a session the watcher works in.
pub fn x11_session() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let wayland = set("WAYLAND_DISPLAY") || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v == "wayland");
    set("DISPLAY") && !wayland
}

/// What a key is, going by the first symbol the keyboard layout gives it.
fn input(symbol: u32, pressed: bool, trigger: Trigger) -> Option<Input> {
    let is_trigger = match trigger {
        Trigger::RightOption => symbol == ALT_R || symbol == LEVEL3_SHIFT,
        Trigger::RightControl => symbol == CONTROL_R,
        Trigger::RightCommand => symbol == SUPER_R,
        Trigger::RightShift => symbol == SHIFT_R,
    };
    match (is_trigger, pressed) {
        (true, true) => Some(Input::TriggerDown),
        (true, false) => Some(Input::TriggerUp),
        (false, false) => None,
        (false, true) if symbol == ESCAPE => Some(Input::Escape),
        (false, true) => Some(
            char::from_u32(symbol)
                .filter(char::is_ascii_lowercase)
                .map_or(Input::OtherKey, |c| Input::Letter(c.to_ascii_uppercase())),
        ),
    }
}

/// The first symbol of every key, by key code.
struct Layout {
    first_code: u8,
    symbols: Vec<u32>,
}

impl Layout {
    fn read(conn: &RustConnection) -> Result<Self, Box<dyn std::error::Error>> {
        let setup = conn.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let map = conn.get_keyboard_mapping(first, last - first + 1)?.reply()?;
        let per_key = map.keysyms_per_keycode.max(1) as usize;
        Ok(Self {
            first_code: first,
            symbols: map.keysyms.chunks(per_key).map(|key| key[0]).collect(),
        })
    }

    fn symbol(&self, code: u32) -> u32 {
        code.checked_sub(self.first_code as u32)
            .and_then(|i| self.symbols.get(i as usize).copied())
            .unwrap_or(0)
    }
}

struct Watcher {
    config: SharedConfig,
    /// The setup the current press started under, to notice when settings change.
    seen: Option<Config>,
    machine: Machine,
    /// Keys that are down, to tell a held key's repeats from a new press.
    down: HashSet<u32>,
    commands: Sender<Command>,
}

impl Watcher {
    fn handle(&mut self, code: u32, symbol: u32, pressed: bool) {
        let current = *self.config.lock().unwrap();
        if current != self.seen {
            // Shortcuts were changed in settings. Drop any press in progress, so a
            // release that no longer matches cannot leave Hashtype listening for ever.
            self.seen = current;
            self.machine = Machine::new();
            self.down.clear();
            let _ = self.commands.send(Command::Cancel);
        }
        let Some(config) = current else {
            return;
        };
        if !pressed {
            self.down.remove(&code);
        } else if !self.down.insert(code) {
            return;
        }
        let Some(input) = input(symbol, pressed, config.trigger) else {
            return;
        };
        let (commands, _) = self.machine.on(input, &config, Instant::now());
        for c in commands {
            let _ = self.commands.send(c);
        }
    }
}

fn watch(config: SharedConfig, commands: Sender<Command>) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    // From version 2.1 raw events keep coming while another app has grabbed the keyboard
    // (an open menu, a screen locker). Without that a release could be missed and
    // Hashtype left listening, so an older server gets no watcher at all.
    let version = conn.xinput_xi_query_version(2, 1)?.reply()?;
    if (version.major_version, version.minor_version) < (2, 1) {
        return Err("the X server's input extension is older than 2.1".into());
    }
    let root = conn.setup().roots[screen].root;
    conn.xinput_xi_select_events(
        root,
        &[xinput::EventMask {
            deviceid: u16::from(xinput::Device::ALL_MASTER),
            mask: vec![XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE],
        }],
    )?
    .check()?;
    let mut layout = Layout::read(&conn)?;
    let seen = *config.lock().unwrap();
    let mut watcher = Watcher {
        seen,
        config,
        machine: Machine::new(),
        down: HashSet::new(),
        commands,
    };
    loop {
        match conn.wait_for_event()? {
            Event::XinputRawKeyPress(key) => watcher.handle(key.detail, layout.symbol(key.detail), true),
            Event::XinputRawKeyRelease(key) => watcher.handle(key.detail, layout.symbol(key.detail), false),
            // The keyboard layout was changed.
            Event::MappingNotify(_) => layout = Layout::read(&conn)?,
            _ => {}
        }
    }
}

/// Starts the watcher. It runs for good.
pub fn start(app: AppHandle, config: SharedConfig) {
    if !x11_session() {
        return;
    }
    let commands = spawn_commands(app);
    thread::spawn(move || {
        if let Err(e) = watch(config, commands) {
            eprintln!("hashtype: the keyboard watcher stopped: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_told_apart_by_their_symbol() {
        let ctrl = Trigger::RightControl;
        assert_eq!(input(CONTROL_R, true, ctrl), Some(Input::TriggerDown));
        assert_eq!(input(CONTROL_R, false, ctrl), Some(Input::TriggerUp));
        // The left Control key is some other key.
        assert_eq!(input(0xffe3, true, ctrl), Some(Input::OtherKey));
        assert_eq!(input(ESCAPE, true, ctrl), Some(Input::Escape));
        assert_eq!(input('t' as u32, true, ctrl), Some(Input::Letter('T')));
        assert_eq!(input('1' as u32, true, ctrl), Some(Input::OtherKey));
        // Letting go of any other key means nothing.
        assert_eq!(input('t' as u32, false, ctrl), None);
        // Right Alt is AltGr on many layouts.
        assert_eq!(input(LEVEL3_SHIFT, true, Trigger::RightOption), Some(Input::TriggerDown));
        assert_eq!(input(ALT_R, true, Trigger::RightOption), Some(Input::TriggerDown));
    }

    /// Presses real keys on a real X server and checks what the watcher makes of them.
    /// Needs a display, so it is run by hand: `xvfb-run cargo test -- --ignored x_server`.
    #[test]
    #[ignore]
    fn watches_keys_on_an_x_server() {
        use std::{sync::{mpsc::channel, Arc, Mutex}, time::Duration};
        use x11rb::protocol::xtest::ConnectionExt as _;

        let config: SharedConfig = Arc::new(Mutex::new(Some(Config {
            trigger: Trigger::RightControl,
            todo: None,
            learning: None,
            open_todos: None,
        })));
        let (tx, rx) = channel();
        thread::spawn(move || watch(config, tx).unwrap());
        thread::sleep(Duration::from_millis(300));

        let (conn, screen) = x11rb::connect(None).unwrap();
        let root = conn.setup().roots[screen].root;
        let layout = Layout::read(&conn).unwrap();
        let code = |symbol: u32| {
            let at = layout.symbols.iter().position(|s| *s == symbol).expect("key on the layout");
            layout.first_code + at as u8
        };
        let key = |symbol: u32, pressed: bool| {
            // 2 is a key press and 3 a key release.
            conn.xtest_fake_input(if pressed { 2 } else { 3 }, code(symbol), 0, root, 0, 0, 0).unwrap();
            conn.flush().unwrap();
            thread::sleep(Duration::from_millis(50));
        };
        let next = || rx.recv_timeout(Duration::from_secs(2)).ok();

        // Hold and let go: dictate.
        key(CONTROL_R, true);
        assert_eq!(next(), Some(Command::Start));
        thread::sleep(Duration::from_millis(400));
        key(CONTROL_R, false);
        assert_eq!(next(), Some(Command::Finish));

        // Esc while holding cancels.
        key(CONTROL_R, true);
        assert_eq!(next(), Some(Command::Start));
        thread::sleep(Duration::from_millis(700));
        key(ESCAPE, true);
        key(ESCAPE, false);
        assert_eq!(next(), Some(Command::Cancel));
        key(CONTROL_R, false);

        // The left Control key and letters on their own do nothing.
        key(0xffe3, true);
        key('t' as u32, true);
        key('t' as u32, false);
        key(0xffe3, false);
        assert_eq!(rx.recv_timeout(Duration::from_millis(300)).ok(), None);
    }
}
