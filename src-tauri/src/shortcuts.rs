//! The four global shortcuts: hold to dictate, hold to add a todo, hold to teach a
//! learning, and press once to open the todo panel.

use crate::{
    hotkey::{self, Config},
    pipeline,
    store::AppState,
    windows,
};
use serde::Serialize;
use std::{collections::HashMap, sync::Mutex};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Dictate,
    Todo,
    Learning,
    OpenTodos,
}

#[derive(Default)]
pub struct Registered {
    by_id: Mutex<HashMap<u32, Action>>,
    pub problems: Mutex<Vec<String>>,
    /// The single-key shortcuts, read by the keyboard watcher. `None` when not in use.
    pub single_key: std::sync::Arc<Mutex<Option<Config>>>,
}

/// Works out the single-key setup from the four shortcuts, if dictate is a key such as
/// "RightOption". Shortcuts that do not fit it are returned as problems.
fn single_key_config(keys: &crate::store::Shortcuts, hides_keys: bool) -> (Option<Config>, Vec<String>) {
    let Some(dictate) = hotkey::parse(&keys.dictate) else {
        return (None, Vec::new());
    };
    let mut problems = Vec::new();
    if cfg!(target_os = "windows") && dictate.trigger == hotkey::Trigger::RightCommand {
        // Windows keeps combinations such as Win+L (lock) for itself and does not let
        // an app hide them, so the Windows key cannot carry T, L and Q.
        problems.push(format!(
            "{}: the Windows key cannot be the talk key. Use RightControl, RightShift or RightAlt",
            keys.dictate
        ));
        return (None, problems);
    }
    if dictate.letter.is_some() {
        problems.push(format!(
            "{}: dictate must be the key alone, for example RightOption",
            keys.dictate
        ));
        return (None, problems);
    }
    let mut letter_for = |text: &String| match hotkey::parse(text) {
        Some(_) if !hides_keys => {
            // The letter would also be typed into the app that has the cursor.
            problems.push(format!("{text}: on Linux only dictate can be one key. Use a combination such as Alt+Shift+T"));
            None
        }
        Some(b) if b.trigger == dictate.trigger && b.letter.is_some() => b.letter,
        Some(_) => {
            problems.push(format!("{text}: must be {} plus one letter", keys.dictate));
            None
        }
        None => None, // an ordinary combination, registered separately
    };
    let mut config = Config {
        trigger: dictate.trigger,
        todo: letter_for(&keys.todo),
        learning: letter_for(&keys.learning),
        open_todos: letter_for(&keys.open_todos),
    };
    // Two actions cannot share a letter. The first keeps it and the other is reported.
    if config.learning.is_some() && config.learning == config.todo {
        problems.push(format!("{}: already used for adding a todo", keys.learning));
        config.learning = None;
    }
    if config.open_todos.is_some() && (config.open_todos == config.todo || config.open_todos == config.learning) {
        problems.push(format!("{}: already used by another shortcut", keys.open_todos));
        config.open_todos = None;
    }
    (Some(config), problems)
}

/// Registers the shortcuts from settings, replacing any registered before.
pub fn register_all(app: &AppHandle) {
    let keys = app.state::<AppState>().data.lock().unwrap().settings.shortcuts.clone();
    let reg = app.state::<Registered>();
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let mut by_id = HashMap::new();
    // Single-key shortcuts need the keyboard watcher.
    let (single_key, mut problems) = if hotkey::supported() {
        single_key_config(&keys, hotkey::HIDES_KEYS)
    } else {
        (None, Vec::new())
    };
    *reg.single_key.lock().unwrap() = single_key;
    for (action, combo) in [
        (Action::Dictate, &keys.dictate),
        (Action::Todo, &keys.todo),
        (Action::Learning, &keys.learning),
        (Action::OpenTodos, &keys.open_todos),
    ] {
        if hotkey::parse(combo).is_some() {
            if !hotkey::supported() {
                problems.push(format!("{combo}: single-key shortcuts need an X11 session on Linux. Use a combination such as Alt+Shift+D"));
            } else if single_key.is_none() && !problems.iter().any(|p| p.starts_with(combo.as_str())) {
                // For example dictate was changed to a combination, which leaves
                // "RightOption+T" with no talk key to hang off.
                problems.push(format!(
                    "{combo}: needs dictate to be the same key alone, for example RightOption"
                ));
            }
            continue;
        }
        match combo.parse::<Shortcut>() {
            Ok(shortcut) => match gs.register(shortcut) {
                Ok(()) => {
                    by_id.insert(shortcut.id(), action);
                }
                Err(e) => problems.push(format!("{combo}: {e}")),
            },
            Err(e) => problems.push(format!("{combo}: {e}")),
        }
    }
    for p in &problems {
        eprintln!("hashtype: could not register shortcut {p}");
    }
    *reg.by_id.lock().unwrap() = by_id;
    *reg.problems.lock().unwrap() = problems;
}

pub fn handle(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    let Some(action) = app
        .state::<Registered>()
        .by_id
        .lock()
        .unwrap()
        .get(&shortcut.id())
        .copied()
    else {
        return;
    };

    match (action, event.state()) {
        (Action::OpenTodos, ShortcutState::Pressed) => windows::toggle_todos(app),
        (Action::OpenTodos, ShortcutState::Released) => {}
        (mode, ShortcutState::Pressed) => pipeline::press(app, mode),
        (mode, ShortcutState::Released) => pipeline::release(app, mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{hotkey::Trigger, store::Shortcuts};

    #[test]
    fn right_option_defaults_make_a_full_single_key_setup() {
        let (config, problems) = single_key_config(&Shortcuts::right_option(), true);
        assert!(problems.is_empty());
        assert_eq!(
            config,
            Some(Config {
                trigger: Trigger::RightOption,
                todo: Some('T'),
                learning: Some('L'),
                open_todos: Some('Q'),
            })
        );
    }

    #[test]
    fn combinations_do_not_use_the_single_key_watcher() {
        assert_eq!(single_key_config(&Shortcuts::combos(), true), (None, vec![]));
    }

    #[test]
    fn where_keys_cannot_be_hidden_only_dictate_is_a_single_key() {
        let (config, problems) = single_key_config(&Shortcuts::right_control(), false);
        let config = config.unwrap();
        assert_eq!((config.todo, config.learning, config.open_todos), (None, None, None));
        assert_eq!(problems.len(), 3);

        let keys = Shortcuts { dictate: "RightControl".into(), ..Shortcuts::combos() };
        let (config, problems) = single_key_config(&keys, false);
        assert_eq!(config.unwrap().trigger, hotkey::Trigger::RightControl);
        assert!(problems.is_empty());
    }

    #[test]
    fn two_actions_cannot_share_a_letter() {
        let mut keys = Shortcuts::right_option();
        keys.learning = "RightOption+T".into();
        keys.open_todos = "RightOption+T".into();
        let (config, problems) = single_key_config(&keys, true);
        let config = config.unwrap();
        assert_eq!(config.todo, Some('T'));
        assert_eq!(config.learning, None);
        assert_eq!(config.open_todos, None);
        assert_eq!(problems.len(), 2);
    }

    #[test]
    fn mixed_and_mismatched_shortcuts_are_reported() {
        let mut keys = Shortcuts::right_option();
        keys.open_todos = "Alt+Shift+Q".into(); // fine: an ordinary combination
        keys.learning = "RightControl+L".into(); // wrong talk key
        let (config, problems) = single_key_config(&keys, true);
        let config = config.unwrap();
        assert_eq!(config.open_todos, None);
        assert_eq!(config.learning, None);
        assert_eq!(problems.len(), 1);
    }
}
