//! The four global shortcuts: hold to dictate, hold to add a todo, hold to teach a
//! learning, and press once to open the todo panel.

use crate::{pipeline, store::AppState, windows};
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
}

/// Registers the shortcuts from settings, replacing any registered before.
pub fn register_all(app: &AppHandle) {
    let keys = app.state::<AppState>().data.lock().unwrap().settings.shortcuts.clone();
    let reg = app.state::<Registered>();
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let mut by_id = HashMap::new();
    let mut problems = Vec::new();
    for (action, combo) in [
        (Action::Dictate, &keys.dictate),
        (Action::Todo, &keys.todo),
        (Action::Learning, &keys.learning),
        (Action::OpenTodos, &keys.open_todos),
    ] {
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
