//! Commands the web UI can call. Each change is saved, then announced with an event so
//! every open window stays in step.

use crate::{
    pipeline::Pipeline,
    schedule, shortcuts,
    store::{local_now, now, AppState, HistoryItem, Learning, Settings, Todo},
};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.data.lock().unwrap().settings.clone()
}

#[tauri::command]
pub fn set_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Res<()> {
    let keys_changed = {
        let mut data = state.data.lock().unwrap();
        let changed = data.settings.shortcuts != settings.shortcuts;
        data.settings = settings.clone();
        changed
    };
    state.save_settings(&settings)?;
    if keys_changed {
        shortcuts::register_all(&app);
    }
    let _ = app.emit("settings-changed", ());
    Ok(())
}

/// Shortcuts that could not be registered, usually because another app already uses them.
#[tauri::command]
pub fn shortcut_problems(reg: State<shortcuts::Registered>) -> Vec<String> {
    reg.problems.lock().unwrap().clone()
}

// ---- todos ----

#[tauri::command]
pub fn list_todos(state: State<AppState>) -> Vec<Todo> {
    state.data.lock().unwrap().todos.clone()
}

/// Adds a todo and tells every window. Used by the UI and by voice.
/// `due` and `repeat` are checked here; anything not understood is left off.
pub fn create_todo(
    app: &AppHandle,
    text: &str,
    quadrant: Option<u8>,
    due: Option<&str>,
    repeat: Option<&str>,
) -> Res<Todo> {
    let state = app.state::<AppState>();
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("A todo needs some text.".into());
    }
    let (due, repeat) = schedule::normalise(due, repeat, local_now().date());
    let todo = Todo {
        id: Uuid::new_v4().to_string(),
        text,
        // Schedule is the default when nothing says otherwise.
        quadrant: quadrant.filter(|q| (1..=4).contains(q)).unwrap_or(2),
        done: false,
        due,
        repeat,
        reminded_for: None,
        created_at: now(),
        done_at: None,
    };
    let todos = {
        let mut data = state.data.lock().unwrap();
        data.todos.push(todo.clone());
        data.todos.clone()
    };
    state.save_todos(&todos)?;
    let _ = app.emit("todos-changed", ());
    Ok(todo)
}

#[tauri::command]
pub fn add_todo(
    app: AppHandle,
    text: String,
    quadrant: Option<u8>,
    due: Option<String>,
    repeat: Option<String>,
) -> Res<Todo> {
    create_todo(&app, &text, quadrant, due.as_deref(), repeat.as_deref())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoPatch {
    text: Option<String>,
    quadrant: Option<u8>,
    done: Option<bool>,
    /// `Some(None)` clears the value, `None` leaves it alone.
    #[serde(default, deserialize_with = "double_option")]
    due: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    repeat: Option<Option<String>>,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[tauri::command]
pub fn update_todo(app: AppHandle, state: State<AppState>, id: String, patch: TodoPatch) -> Res<()> {
    let mut ticked = false;
    let todos = {
        let mut data = state.data.lock().unwrap();
        let todo = data
            .todos
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("That todo no longer exists.")?;
        if let Some(text) = patch.text {
            let text = text.trim().to_string();
            if !text.is_empty() {
                todo.text = text;
            }
        }
        if let Some(q) = patch.quadrant {
            if (1..=4).contains(&q) {
                todo.quadrant = q;
            }
        }
        let today = local_now().date();
        if patch.due.is_some() || patch.repeat.is_some() {
            let due = patch.due.unwrap_or_else(|| todo.due.clone());
            let repeat = patch.repeat.unwrap_or_else(|| todo.repeat.clone());
            (todo.due, todo.repeat) = schedule::normalise(due.as_deref(), repeat.as_deref(), today);
        }
        let mut next = None;
        if let Some(done) = patch.done {
            ticked = done && !todo.done;
            todo.done = done;
            todo.done_at = done.then(now);
            // Ticking a repeating todo finishes this round and opens the next one. The
            // finished round stops repeating, so un-ticking it cannot make a second copy.
            if ticked {
                if let Some(rule) = todo.repeat.take() {
                    next = schedule::next_due(todo.due.as_deref(), &rule, today).map(|due| Todo {
                        id: Uuid::new_v4().to_string(),
                        text: todo.text.clone(),
                        quadrant: todo.quadrant,
                        done: false,
                        due: Some(due),
                        repeat: Some(rule),
                        reminded_for: None,
                        created_at: now(),
                        done_at: None,
                    });
                }
            }
        }
        data.todos.extend(next);
        data.todos.clone()
    };
    state.save_todos(&todos)?;
    if ticked {
        crate::sound::play(&app, crate::sound::Sound::Ticked);
    }
    let _ = app.emit("todos-changed", ());
    Ok(())
}

#[tauri::command]
pub fn delete_todo(app: AppHandle, state: State<AppState>, id: String) -> Res<()> {
    let todos = {
        let mut data = state.data.lock().unwrap();
        data.todos.retain(|t| t.id != id);
        data.todos.clone()
    };
    state.save_todos(&todos)?;
    let _ = app.emit("todos-changed", ());
    Ok(())
}

/// Skips this round of a repeating todo: it moves to its next date and stays open.
#[tauri::command]
pub fn skip_todo(app: AppHandle, state: State<AppState>, id: String) -> Res<()> {
    let todos = {
        let mut data = state.data.lock().unwrap();
        let todo = data
            .todos
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("That todo no longer exists.")?;
        let rule = todo.repeat.clone().ok_or("That todo does not repeat.")?;
        let next = schedule::next_due(todo.due.as_deref(), &rule, local_now().date());
        todo.due = next.or(todo.due.take());
        data.todos.clone()
    };
    state.save_todos(&todos)?;
    let _ = app.emit("todos-changed", ());
    Ok(())
}

// ---- learnings ----

#[tauri::command]
pub fn list_learnings(state: State<AppState>) -> Vec<Learning> {
    state.data.lock().unwrap().learnings.clone()
}

/// Adds a learning and tells every window. Used by the UI and by voice.
pub fn create_learning(app: &AppHandle, text: &str) -> Res<Learning> {
    let state = app.state::<AppState>();
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("A learning needs some text.".into());
    }
    let learning = Learning {
        id: Uuid::new_v4().to_string(),
        text,
        enabled: true,
        created_at: now(),
    };
    let all = {
        let mut data = state.data.lock().unwrap();
        data.learnings.push(learning.clone());
        data.learnings.clone()
    };
    state.save_learnings(&all)?;
    let _ = app.emit("learnings-changed", ());
    Ok(learning)
}

#[tauri::command]
pub fn add_learning(app: AppHandle, text: String) -> Res<Learning> {
    create_learning(&app, &text)
}

#[tauri::command]
pub fn update_learning(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    text: Option<String>,
    enabled: Option<bool>,
) -> Res<()> {
    let all = {
        let mut data = state.data.lock().unwrap();
        let item = data
            .learnings
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or("That learning no longer exists.")?;
        if let Some(text) = text {
            let text = text.trim().to_string();
            if !text.is_empty() {
                item.text = text;
            }
        }
        if let Some(enabled) = enabled {
            item.enabled = enabled;
        }
        data.learnings.clone()
    };
    state.save_learnings(&all)?;
    let _ = app.emit("learnings-changed", ());
    Ok(())
}

#[tauri::command]
pub fn delete_learning(app: AppHandle, state: State<AppState>, id: String) -> Res<()> {
    let all = {
        let mut data = state.data.lock().unwrap();
        data.learnings.retain(|l| l.id != id);
        data.learnings.clone()
    };
    state.save_learnings(&all)?;
    let _ = app.emit("learnings-changed", ());
    Ok(())
}

// ---- Groq API key ----

#[tauri::command]
pub fn has_api_key(pipeline: State<Pipeline>) -> bool {
    pipeline.keys.get().is_some()
}

#[tauri::command]
pub fn set_api_key(pipeline: State<Pipeline>, key: String) -> Res<()> {
    pipeline.keys.set(&key)
}

#[tauri::command]
pub fn delete_api_key(pipeline: State<Pipeline>) -> Res<()> {
    pipeline.keys.delete()
}

/// Why the settings window was opened by a shortcut, if it was. Read once.
#[tauri::command]
pub fn take_notice(pipeline: State<Pipeline>) -> Option<String> {
    pipeline.take_notice()
}

// ---- history ----

/// Newest first.
#[tauri::command]
pub fn list_history(state: State<AppState>) -> Vec<HistoryItem> {
    let mut items = state.data.lock().unwrap().history.clone();
    items.reverse();
    items
}

#[tauri::command]
pub fn clear_history(app: AppHandle, state: State<AppState>) -> Res<()> {
    state.clear_history()?;
    let _ = app.emit("history-changed", ());
    Ok(())
}

// ---- permissions ----

/// Whether Hashtype may watch for the talk key and press paste. Always true except on
/// macOS, where the person has to allow it under Accessibility.
#[tauri::command]
pub fn accessibility_allowed() -> bool {
    #[cfg(target_os = "macos")]
    return crate::paste::mac::may_press_keys();
    #[cfg(not(target_os = "macos"))]
    true
}

#[tauri::command]
pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    crate::paste::mac::open_accessibility_settings();
}

// ---- sounds ----

/// Plays one sound so it can be heard in settings, whether or not sounds are on.
#[tauri::command]
pub fn play_sound(state: State<AppState>, name: String, set: Option<String>) {
    let Some(sound) = crate::sound::Sound::from_name(&name) else {
        return;
    };
    let (current, volume) = {
        let data = state.data.lock().unwrap();
        (data.settings.sound_set.clone(), data.settings.sound_volume)
    };
    crate::sound::play_now(&set.unwrap_or(current), sound, volume);
}
