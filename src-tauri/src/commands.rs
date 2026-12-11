//! Commands the web UI can call. Each change is saved, then announced with an event so
//! every open window stays in step.

use crate::{
    pipeline::Pipeline,
    schedule, shortcuts,
    store::{local_now, now, AppState, HistoryItem, Learning, Settings, Term, Todo},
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
    let (keys_changed, mode_changed) = {
        let mut data = state.data.lock().unwrap();
        let changed = (
            data.settings.shortcuts != settings.shortcuts,
            data.settings.mode != settings.mode,
        );
        data.settings = settings.clone();
        changed
    };
    state.save_settings(&settings)?;
    if mode_changed {
        // The speech model takes a lot of memory: hold it only while local mode is on.
        if settings.mode == "local" {
            crate::local::warm(&app);
        } else {
            crate::local::unload(&app);
        }
    }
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

/// A todo with a date but no time, set after that day's reminder time, is not reminded:
/// the person has just dealt with it themselves. Returns what to store in `reminded_for`.
fn already_reminded(due: &Option<String>, reminder_time: &str, now: chrono::NaiveDateTime) -> Option<String> {
    let parsed = schedule::Due::parse(due.as_deref()?)?;
    schedule::reminder_passed(&parsed, schedule::parse_time(reminder_time), now).then(|| due.clone())?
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
    let at = local_now();
    let (due, repeat) = schedule::normalise(due, repeat, at.date());
    let todo = {
        let mut data = state.data.lock().unwrap();
        let todo = Todo {
            id: Uuid::new_v4().to_string(),
            text,
            // Schedule is the default when nothing says otherwise.
            quadrant: quadrant.filter(|q| (1..=4).contains(q)).unwrap_or(2),
            done: false,
            reminded_for: already_reminded(&due, &data.settings.reminder_time, at),
            due,
            repeat,
            next_id: None,
            created_at: now(),
            done_at: None,
        };
        data.todos.push(todo.clone());
        state.save_todos(&data)?;
        todo
    };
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

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoPatch {
    pub text: Option<String>,
    pub quadrant: Option<u8>,
    pub done: Option<bool>,
    /// `Some(None)` clears the value, `None` leaves it alone.
    #[serde(default, deserialize_with = "double_option")]
    pub due: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub repeat: Option<Option<String>>,
}

fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Changes one todo in the list. Returns whether it was ticked off just now.
/// Kept apart from the command so the rules can be tested without the app running.
pub fn apply_patch(
    todos: &mut Vec<Todo>,
    id: &str,
    patch: TodoPatch,
    reminder_time: &str,
    at: chrono::NaiveDateTime,
) -> Res<bool> {
    let today = at.date();
    let todo = todos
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
    if patch.due.is_some() || patch.repeat.is_some() {
        let due = patch.due.unwrap_or_else(|| todo.due.clone());
        let repeat = patch.repeat.unwrap_or_else(|| todo.repeat.clone());
        let before = todo.due.clone();
        (todo.due, todo.repeat) = schedule::normalise(due.as_deref(), repeat.as_deref(), today);
        if todo.due != before {
            todo.reminded_for = already_reminded(&todo.due, reminder_time, at);
        }
    }
    let Some(done) = patch.done else {
        return Ok(false);
    };
    let ticked = done && !todo.done;
    let unticked = !done && todo.done;
    todo.done = done;
    todo.done_at = done.then(now);
    if ticked {
        // Ticking a repeating todo finishes this round and opens the next one. The rule
        // moves to the new round, and this one remembers which round it opened.
        let Some(rule) = todo.repeat.take() else {
            return Ok(true);
        };
        let Some(due) = schedule::next_due(todo.due.as_deref(), &rule, today) else {
            return Ok(true);
        };
        let next = Todo {
            id: Uuid::new_v4().to_string(),
            text: todo.text.clone(),
            quadrant: todo.quadrant,
            done: false,
            due: Some(due),
            repeat: Some(rule),
            reminded_for: None,
            next_id: None,
            created_at: now(),
            done_at: None,
        };
        todo.next_id = Some(next.id.clone());
        todos.push(next);
    } else if unticked {
        // Un-ticking takes back the round that ticking opened, if it is still untouched,
        // so the list does not end up with this round and the next both open.
        if let Some(next_id) = todo.next_id.take() {
            if let Some(i) = todos.iter().position(|t| t.id == next_id && !t.done) {
                let next = todos.remove(i);
                if let Some(todo) = todos.iter_mut().find(|t| t.id == id) {
                    todo.repeat = next.repeat;
                }
            }
        }
    }
    Ok(ticked)
}

/// Changes a todo, saves, and tells every window. Used by the UI and by the buttons on
/// a reminder notification.
pub fn patch_todo(app: &AppHandle, id: &str, patch: TodoPatch) -> Res<()> {
    let state = app.state::<AppState>();
    let ticked = {
        let mut data = state.data.lock().unwrap();
        let reminder_time = data.settings.reminder_time.clone();
        let ticked = apply_patch(&mut data.todos, id, patch, &reminder_time, local_now())?;
        state.save_todos(&data)?;
        ticked
    };
    if ticked {
        crate::sound::play(app, crate::sound::Sound::Ticked);
    }
    let _ = app.emit("todos-changed", ());
    Ok(())
}

#[tauri::command]
pub fn update_todo(app: AppHandle, id: String, patch: TodoPatch) -> Res<()> {
    patch_todo(&app, &id, patch)
}

#[tauri::command]
pub fn delete_todo(app: AppHandle, state: State<AppState>, id: String) -> Res<()> {
    {
        let mut data = state.data.lock().unwrap();
        data.todos.retain(|t| t.id != id);
        state.save_todos(&data)?;
    }
    let _ = app.emit("todos-changed", ());
    Ok(())
}

/// Skips this round of a repeating todo: it moves to its next date and stays open.
#[tauri::command]
pub fn skip_todo(app: AppHandle, state: State<AppState>, id: String) -> Res<()> {
    {
        let mut data = state.data.lock().unwrap();
        let todo = data
            .todos
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("That todo no longer exists.")?;
        let rule = todo.repeat.clone().ok_or("That todo does not repeat.")?;
        if let Some(next) = schedule::next_due(todo.due.as_deref(), &rule, local_now().date()) {
            todo.due = Some(next);
        }
        state.save_todos(&data)?;
    }
    let _ = app.emit("todos-changed", ());
    Ok(())
}

/// Saves todos and learnings to the Downloads folder as Markdown ("md") or CSV ("csv").
/// Returns the file's name.
#[tauri::command]
pub fn export_data(app: AppHandle, state: State<AppState>, format: String) -> Res<String> {
    use chrono::TimeZone;
    let local_date = |at: u64| {
        chrono::Local
            .timestamp_opt(at as i64, 0)
            .single()
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default()
    };
    let at = local_now();
    let (text, extension) = {
        let data = state.data.lock().unwrap();
        match format.as_str() {
            "csv" => (crate::export::csv(&data.todos, &data.learnings, &data.terms, &local_date), "csv"),
            _ => (
                crate::export::markdown(
                    &data.todos,
                    &data.learnings,
                    &data.terms,
                    &at.format("%Y-%m-%d").to_string(),
                    &local_date,
                ),
                "md",
            ),
        }
    };
    let folder = app
        .path()
        .download_dir()
        .map_err(|_| "Could not find your Downloads folder.".to_string())?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    // Never write over a file that is already there: a second export in the same second
    // gets "-2", "-3" and so on.
    let stamp = at.format("%Y-%m-%d-%H%M%S");
    for n in 1..100 {
        let name = match n {
            1 => format!("hashtype-export-{stamp}.{extension}"),
            n => format!("hashtype-export-{stamp}-{n}.{extension}"),
        };
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(&name));
        match file {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(text.as_bytes())
                    .map_err(|e| format!("Could not save the export: {e}"))?;
                return Ok(name);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not save the export: {e}")),
        }
    }
    Err("Could not save the export: too many files with the same name.".into())
}

/// Opens the settings window, for the link in the todo panel.
#[tauri::command]
pub fn open_settings(app: AppHandle) {
    crate::windows::show_settings(&app);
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

// ---- dictionary ----

#[tauri::command]
pub fn list_terms(state: State<AppState>) -> Vec<Term> {
    state.data.lock().unwrap().terms.clone()
}

/// `heard_as` is what was typed in the "sounds like" box: spellings separated by commas.
#[tauri::command]
pub fn add_term(app: AppHandle, state: State<AppState>, word: String, heard_as: Option<String>) -> Res<Term> {
    let term = {
        let mut data = state.data.lock().unwrap();
        let (word, heard_as) = crate::dictionary::new_term(&data.terms, &word, heard_as.as_deref().unwrap_or(""))?;
        let term = Term { id: Uuid::new_v4().to_string(), word, heard_as, created_at: now() };
        data.terms.push(term.clone());
        state.save_terms(&data)?;
        term
    };
    let _ = app.emit("terms-changed", ());
    Ok(term)
}

#[tauri::command]
pub fn delete_term(app: AppHandle, state: State<AppState>, id: String) -> Res<()> {
    {
        let mut data = state.data.lock().unwrap();
        data.terms.retain(|t| t.id != id);
        state.save_terms(&data)?;
    }
    let _ = app.emit("terms-changed", ());
    Ok(())
}

// ---- local mode ----

#[tauri::command]
pub fn local_model_status(app: AppHandle) -> crate::local::Status {
    crate::local::status(&app)
}

#[tauri::command]
pub fn download_local_model(app: AppHandle) {
    crate::local::start_download(&app);
}

#[tauri::command]
pub fn cancel_local_model_download(app: AppHandle) {
    crate::local::cancel_download(&app);
}

#[tauri::command]
pub fn delete_local_model(app: AppHandle) -> Res<()> {
    crate::local::delete(&app)
}

/// The models the local cleanup server offers, which also shows whether it is running.
#[tauri::command]
pub async fn local_cleanup_models(pipeline: State<'_, Pipeline>, address: String) -> Res<Vec<String>> {
    crate::groq::local_models(&pipeline.client, &address).await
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

// ---- updates ----

#[tauri::command]
pub fn update_status(updates: State<crate::updates::Updates>) -> crate::updates::Status {
    updates.status()
}

/// Asks GitHub for a newer version now.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> crate::updates::Status {
    crate::updates::check_now(&app).await
}

/// Installs the newer version and restarts. Comes back if nothing is newer, or if that failed.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Res<()> {
    crate::updates::install_now(&app).await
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

#[cfg(test)]
mod tests {
    use super::*;

    fn todo(id: &str, due: &str, repeat: Option<&str>) -> Todo {
        Todo {
            id: id.into(),
            text: "Send the weekly report".into(),
            quadrant: 2,
            done: false,
            due: Some(due.into()),
            repeat: repeat.map(Into::into),
            reminded_for: None,
            next_id: None,
            created_at: 0,
            done_at: None,
        }
    }
    /// Tuesday 1 December 2026, mid-afternoon.
    fn at() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(15, 0, 0).unwrap()
    }
    fn tick(todos: &mut Vec<Todo>, id: &str, done: bool) -> bool {
        let patch = TodoPatch { done: Some(done), ..Default::default() };
        apply_patch(todos, id, patch, "09:00", at()).unwrap()
    }

    #[test]
    fn ticking_a_repeating_todo_opens_the_next_round() {
        let mut todos = vec![todo("a", "2026-12-07", Some("weekly:mon"))];
        assert!(tick(&mut todos, "a", true));
        assert_eq!(todos.len(), 2);
        assert!(todos[0].done && todos[0].repeat.is_none());
        assert_eq!(todos[1].due.as_deref(), Some("2026-12-14"));
        assert_eq!(todos[1].repeat.as_deref(), Some("weekly:mon"));
        assert!(!todos[1].done);
    }

    #[test]
    fn unticking_takes_the_next_round_back() {
        let mut todos = vec![todo("a", "2026-12-07", Some("weekly:mon")), todo("b", "2026-12-02", None)];
        tick(&mut todos, "a", true);
        assert!(!tick(&mut todos, "a", false));
        assert_eq!(todos.len(), 2);
        let a = todos.iter().find(|t| t.id == "a").unwrap();
        assert!(!a.done);
        assert_eq!(a.repeat.as_deref(), Some("weekly:mon"));
        assert_eq!(a.due.as_deref(), Some("2026-12-07"));
        // Ticking again must open exactly one next round, not two.
        tick(&mut todos, "a", true);
        assert_eq!(todos.iter().filter(|t| !t.done && t.repeat.is_some()).count(), 1);
    }

    #[test]
    fn unticking_leaves_a_next_round_that_was_already_done() {
        let mut todos = vec![todo("a", "2026-12-07", Some("weekly:mon"))];
        tick(&mut todos, "a", true);
        let next = todos[1].id.clone();
        tick(&mut todos, &next, true);
        tick(&mut todos, "a", false);
        assert!(todos.iter().any(|t| t.id == next && t.done));
    }

    #[test]
    fn a_plain_todo_ticks_and_unticks_in_place() {
        let mut todos = vec![todo("b", "2026-12-02", None)];
        assert!(tick(&mut todos, "b", true));
        assert!(!tick(&mut todos, "b", true));
        tick(&mut todos, "b", false);
        assert_eq!(todos.len(), 1);
        assert!(!todos[0].done);
    }

    #[test]
    fn changing_the_date_checks_it_and_resets_the_reminder() {
        let mut todos = vec![todo("b", "2026-12-02", None)];
        todos[0].reminded_for = Some("2026-12-02".into());
        let patch = TodoPatch { due: Some(Some("2026-12-09".into())), repeat: Some(Some("weekly".into())), ..Default::default() };
        apply_patch(&mut todos, "b", patch, "09:00", at()).unwrap();
        assert_eq!(todos[0].repeat.as_deref(), Some("weekly:wed"));
        assert_eq!(todos[0].reminded_for, None);
        // A date that is not a date is dropped. A repeating todo always has one, so it
        // falls back to the rule's next day; with no rule there is none.
        let patch = TodoPatch { due: Some(Some("whenever".into())), ..Default::default() };
        apply_patch(&mut todos, "b", patch, "09:00", at()).unwrap();
        assert_eq!(todos[0].due.as_deref(), Some("2026-12-02"));
        let patch = TodoPatch { due: Some(Some("whenever".into())), repeat: Some(None), ..Default::default() };
        apply_patch(&mut todos, "b", patch, "09:00", at()).unwrap();
        assert_eq!((todos[0].due.clone(), todos[0].repeat.clone()), (None, None));
    }

    #[test]
    fn a_date_set_for_today_after_the_reminder_time_does_not_notify() {
        let mut todos = vec![todo("b", "2026-12-05", None)];
        let set = |todos: &mut Vec<Todo>, due: &str| {
            let patch = TodoPatch { due: Some(Some(due.into())), ..Default::default() };
            apply_patch(todos, "b", patch, "09:00", at()).unwrap();
        };
        // Three in the afternoon, reminders go out at nine: today's has had its moment.
        set(&mut todos, "2026-12-01");
        assert_eq!(todos[0].reminded_for.as_deref(), Some("2026-12-01"));
        // A time later today, or another day, still reminds.
        set(&mut todos, "2026-12-01T18:00");
        assert_eq!(todos[0].reminded_for, None);
        set(&mut todos, "2026-12-02");
        assert_eq!(todos[0].reminded_for, None);
    }
}
