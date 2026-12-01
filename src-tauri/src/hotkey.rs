//! The single-key talk shortcut: hold Right Option to dictate, add T or L while holding
//! to make it a todo or a learning, add Q to open the todo panel, double-tap to keep
//! listening hands-free, Esc to cancel.
//!
//! This file is the decision logic only, so it can be tested on any system. The part
//! that actually watches the keyboard is per system (`hotkey_mac.rs`, `hotkey_win.rs`,
//! `hotkey_linux.rs`).

use crate::{pipeline, shortcuts::Action, windows};
use std::{
    sync::{
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::AppHandle;

/// The shortcuts the watcher should react to. `None` switches it off.
pub type SharedConfig = Arc<Mutex<Option<Config>>>;

/// Whether single-key shortcuts work here. macOS and Windows always have a keyboard
/// watcher. Linux has one in an X11 session.
pub fn supported() -> bool {
    #[cfg(target_os = "linux")]
    return crate::hotkey_linux::x11_session();
    #[cfg(not(target_os = "linux"))]
    return true;
}

/// Whether the watcher can hide a key from the app that has the focus. Where it cannot,
/// a letter pressed with the talk key would also be typed, so only dictate can be a
/// single key.
pub const HIDES_KEYS: bool = cfg!(not(target_os = "linux"));

/// Starts the thread that carries out what the watcher decides, and returns the way to
/// send it commands. They run on their own thread so the watcher's callback returns at
/// once: both macOS and Windows drop a keyboard watcher whose callback is slow.
pub fn spawn_commands(app: AppHandle) -> Sender<Command> {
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
            // Record from this instant, so words spoken while pressing are kept. Then
            // wait a moment to see whether this press is Q for the todo panel, T or L,
            // or just a tap, before showing or playing anything.
            pipeline::listen_early(&app);
            let next = rx.recv_timeout(START_GRACE).ok();
            match decide_start(next) {
                StartDecision::Skip => pipeline::drop_early(&app),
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
    tx
}

/// A press shorter than this is a tap, not a hold.
const TAP: Duration = Duration::from_millis(300);
/// Two taps this close together lock listening on.
const DOUBLE_TAP_GAP: Duration = Duration::from_millis(450);
/// Another key this soon after the talk key means the person is typing a character
/// with it (for example Option+E), not dictating.
const TYPING_WINDOW: Duration = Duration::from_millis(600);

/// How long to wait after the talk key goes down before opening the microphone. In that
/// time Q (open todos), T or L can arrive, or the key can be let go again, so a quick
/// press for the todo panel never starts listening or plays the start sound.
pub const START_GRACE: Duration = Duration::from_millis(120);

/// What to do with a `Start`, given the command that followed it within `START_GRACE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartDecision {
    /// Open the microphone in this mode, then carry on with the follow-up command if any.
    Listen(Action),
    /// Never start. The follow-up was a cancel.
    Skip,
}

pub fn decide_start(next: Option<Command>) -> StartDecision {
    match next {
        Some(Command::Cancel) => StartDecision::Skip,
        Some(Command::Switch(mode)) => StartDecision::Listen(mode),
        _ => StartDecision::Listen(Action::Dictate),
    }
}

/// A modifier key that can be used alone as the talk key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    RightOption,
    RightControl,
    RightCommand,
    RightShift,
}

/// One shortcut written as text, for example "RightOption" or "RightOption+T".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub trigger: Trigger,
    pub letter: Option<char>,
}

/// Reads a shortcut such as "RightOption+T". Returns `None` for ordinary combinations
/// such as "Alt+Shift+D", which the global shortcut plugin handles instead.
pub fn parse(text: &str) -> Option<Binding> {
    let mut parts = text.split('+').map(|p| p.trim().to_ascii_lowercase());
    let trigger = match parts.next()?.as_str() {
        "rightoption" | "rightalt" => Trigger::RightOption,
        "rightcontrol" | "rightctrl" => Trigger::RightControl,
        "rightcommand" | "rightcmd" => Trigger::RightCommand,
        "rightshift" => Trigger::RightShift,
        _ => return None,
    };
    let letter = match parts.next() {
        None => None,
        Some(p) => {
            let mut chars = p.chars();
            let c = chars.next()?;
            if chars.next().is_some() || !c.is_ascii_alphabetic() {
                return None;
            }
            Some(c.to_ascii_uppercase())
        }
    };
    if parts.next().is_some() {
        return None;
    }
    Some(Binding { trigger, letter })
}

/// The four shortcuts, when they all hang off one talk key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub trigger: Trigger,
    pub todo: Option<char>,
    pub learning: Option<char>,
    pub open_todos: Option<char>,
}

/// What the keyboard watcher saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    TriggerDown,
    TriggerUp,
    /// A letter key went down (not a repeat).
    Letter(char),
    Escape,
    /// Any other key went down.
    OtherKey,
}

/// What Hashtype should do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Start listening as dictation.
    Start,
    /// Keep listening, but treat it as a todo or a learning.
    Switch(Action),
    /// Stop listening and use what was said.
    Finish,
    /// Stop listening and throw it away.
    Cancel,
    OpenTodos,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    Held {
        since: Instant,
        /// T or L was pressed, so even a short hold is deliberate.
        switched: bool,
        /// This press is the second of a double-tap.
        second_tap: bool,
    },
    /// Listening continues with no key held, until the talk key or Esc is pressed.
    Locked,
}

pub struct Machine {
    state: State,
    last_tap: Option<Instant>,
}

/// The commands to run, and whether to hide this key press from other apps.
pub type Outcome = (Vec<Command>, bool);

impl Machine {
    pub fn new() -> Self {
        Self {
            state: State::Idle,
            last_tap: None,
        }
    }

    pub fn on(&mut self, input: Input, config: &Config, now: Instant) -> Outcome {
        match (self.state, input) {
            (State::Idle, Input::TriggerDown) => {
                let second_tap = self
                    .last_tap
                    .is_some_and(|t| now.duration_since(t) <= DOUBLE_TAP_GAP);
                self.last_tap = None;
                self.state = State::Held {
                    since: now,
                    switched: false,
                    second_tap,
                };
                (vec![Command::Start], false)
            }
            (State::Locked, Input::TriggerDown) => {
                self.state = State::Idle;
                (vec![Command::Finish], false)
            }
            (State::Held { since, switched, second_tap }, Input::TriggerUp) => {
                let short = now.duration_since(since) < TAP;
                if short && second_tap {
                    self.state = State::Locked;
                    (vec![], false)
                } else if short && !switched {
                    self.state = State::Idle;
                    self.last_tap = Some(now);
                    (vec![Command::Cancel], false)
                } else {
                    self.state = State::Idle;
                    (vec![Command::Finish], false)
                }
            }
            (State::Held { since, second_tap, .. }, Input::Letter(c)) => {
                let switch_to = if config.todo == Some(c) {
                    Some(Action::Todo)
                } else if config.learning == Some(c) {
                    Some(Action::Learning)
                } else {
                    None
                };
                if let Some(mode) = switch_to {
                    self.state = State::Held {
                        since,
                        switched: true,
                        second_tap,
                    };
                    (vec![Command::Switch(mode)], true)
                } else if config.open_todos == Some(c) {
                    self.state = State::Idle;
                    (vec![Command::Cancel, Command::OpenTodos], true)
                } else {
                    self.other_key_while_held(since, now)
                }
            }
            (State::Held { since, .. }, Input::OtherKey) => self.other_key_while_held(since, now),
            (State::Held { .. } | State::Locked, Input::Escape) => {
                self.state = State::Idle;
                (vec![Command::Cancel], true)
            }
            _ => (vec![], false),
        }
    }

    fn other_key_while_held(&mut self, since: Instant, now: Instant) -> Outcome {
        if now.duration_since(since) < TYPING_WINDOW {
            self.state = State::Idle;
            (vec![Command::Cancel], false)
        } else {
            (vec![], false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: Config = Config {
        trigger: Trigger::RightOption,
        todo: Some('T'),
        learning: Some('L'),
        open_todos: Some('Q'),
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn parses_single_key_shortcuts_only() {
        assert_eq!(parse("RightOption"), Some(Binding { trigger: Trigger::RightOption, letter: None }));
        assert_eq!(parse("rightalt + t"), Some(Binding { trigger: Trigger::RightOption, letter: Some('T') }));
        assert_eq!(parse("RightCtrl+Q").unwrap().trigger, Trigger::RightControl);
        assert_eq!(parse("Alt+Shift+D"), None);
        assert_eq!(parse("RightOption+F1"), None);
        assert_eq!(parse("RightOption+T+L"), None);
    }

    #[test]
    fn a_start_waits_to_see_what_follows() {
        assert_eq!(decide_start(None), StartDecision::Listen(Action::Dictate));
        assert_eq!(decide_start(Some(Command::Cancel)), StartDecision::Skip);
        assert_eq!(
            decide_start(Some(Command::Switch(Action::Todo))),
            StartDecision::Listen(Action::Todo)
        );
        assert_eq!(decide_start(Some(Command::Finish)), StartDecision::Listen(Action::Dictate));
    }

    #[test]
    fn hold_and_release_dictates() {
        let (mut m, t) = (Machine::new(), Instant::now());
        assert_eq!(m.on(Input::TriggerDown, &CONFIG, t), (vec![Command::Start], false));
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(2000)), (vec![Command::Finish], false));
    }

    #[test]
    fn a_quick_tap_is_thrown_away() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(120)), (vec![Command::Cancel], false));
    }

    #[test]
    fn t_and_l_switch_mode_and_are_hidden_from_other_apps() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        assert_eq!(m.on(Input::Letter('T'), &CONFIG, t + ms(100)), (vec![Command::Switch(Action::Todo)], true));
        // Even a short hold counts once T was pressed.
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(250)), (vec![Command::Finish], false));

        m.on(Input::TriggerDown, &CONFIG, t + ms(5000));
        assert_eq!(
            m.on(Input::Letter('L'), &CONFIG, t + ms(5100)),
            (vec![Command::Switch(Action::Learning)], true)
        );
    }

    #[test]
    fn q_opens_todos_without_recording() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        assert_eq!(
            m.on(Input::Letter('Q'), &CONFIG, t + ms(100)),
            (vec![Command::Cancel, Command::OpenTodos], true)
        );
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(300)), (vec![], false));
    }

    #[test]
    fn typing_a_character_with_the_key_cancels_quietly() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        assert_eq!(m.on(Input::Letter('E'), &CONFIG, t + ms(150)), (vec![Command::Cancel], false));
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(400)), (vec![], false));
    }

    #[test]
    fn a_stray_key_late_in_a_dictation_is_ignored() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        assert_eq!(m.on(Input::OtherKey, &CONFIG, t + ms(3000)), (vec![], false));
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(4000)), (vec![Command::Finish], false));
    }

    #[test]
    fn double_tap_locks_until_the_key_is_pressed_again() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        m.on(Input::TriggerUp, &CONFIG, t + ms(100));
        assert_eq!(m.on(Input::TriggerDown, &CONFIG, t + ms(250)), (vec![Command::Start], false));
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(350)), (vec![], false));
        // Hands are free now. Pressing the key again finishes.
        assert_eq!(m.on(Input::TriggerDown, &CONFIG, t + ms(9000)), (vec![Command::Finish], false));
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(9100)), (vec![], false));
    }

    #[test]
    fn two_slow_taps_do_not_lock() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        m.on(Input::TriggerUp, &CONFIG, t + ms(100));
        m.on(Input::TriggerDown, &CONFIG, t + ms(1500));
        assert_eq!(m.on(Input::TriggerUp, &CONFIG, t + ms(1600)), (vec![Command::Cancel], false));
    }

    #[test]
    fn escape_cancels_held_or_locked_listening() {
        let (mut m, t) = (Machine::new(), Instant::now());
        m.on(Input::TriggerDown, &CONFIG, t);
        assert_eq!(m.on(Input::Escape, &CONFIG, t + ms(1000)), (vec![Command::Cancel], true));
        assert_eq!(m.on(Input::Escape, &CONFIG, t + ms(1100)), (vec![], false));
    }
}
