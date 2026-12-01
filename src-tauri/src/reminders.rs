//! Sends todo reminders and the morning summary as system notifications. A background
//! thread looks at the list a few times a minute; `schedule.rs` decides what is due.
//! A reminder has Done, Later today and Tomorrow buttons, handled here too.

use crate::{
    commands::{self, TodoPatch},
    schedule::{self, Due, Remind},
    sound,
    store::{local_now, AppState},
    windows,
};
use std::{thread, time::Duration};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::{Action, ActionPerformed, ActionType, NotificationExt};

const EVERY: Duration = Duration::from_secs(20);
const QUADRANTS: [&str; 4] = ["1 · Do", "2 · Schedule", "3 · Delegate", "4 · Limit"];
/// The buttons on a todo reminder.
const ACTIONS: &str = "todo-reminder";
/// Where the notification carries the todo's id.
const TODO_ID: &str = "todoId";
/// And the due value the reminder was sent for.
const SENT_FOR: &str = "sentFor";

pub fn start(app: AppHandle) {
    let notifications = app.notification();
    let _ = notifications.register_action_types(vec![ActionType::builder(ACTIONS)
        .actions(vec![
            Action::builder("done", "Done").build(),
            Action::builder("later", "Later today").build(),
            Action::builder("tomorrow", "Tomorrow").build(),
        ])
        .build()]);
    let handle = app.clone();
    let _ = notifications.on_action(move |performed| on_action(&handle, performed));

    thread::spawn(move || loop {
        check(&app);
        thread::sleep(EVERY);
    });
}

/// A button on a reminder was pressed, or the notification itself was clicked.
fn on_action(app: &AppHandle, performed: &ActionPerformed) {
    let extra = |key: &str| {
        performed
            .notification()
            .and_then(|n| n.extra().get(key))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let id = extra(TODO_ID);
    let sent_for = extra(SENT_FOR);
    let now = local_now();
    let due_now = |id: &str| {
        let state = app.state::<AppState>();
        let data = state.data.lock().unwrap();
        data.todos.iter().find(|t| t.id == id).and_then(|t| t.due.clone())
    };
    // A snooze button on an old notification must not undo a date set since then.
    if matches!(performed.action_id(), "later" | "tomorrow") {
        if let Some(id) = &id {
            if due_now(id) != sent_for {
                return;
            }
        }
    }
    let patch = match (performed.action_id(), &id) {
        ("done", Some(_)) => TodoPatch { done: Some(true), ..Default::default() },
        ("later", Some(_)) => TodoPatch { due: Some(Some(schedule::later_today(now))), ..Default::default() },
        ("tomorrow", Some(id)) => TodoPatch {
            due: Some(Some(schedule::days_from(now.date(), 1, due_now(id).as_deref()))),
            ..Default::default()
        },
        // A click on the notification itself opens the list.
        _ => {
            let app = app.clone();
            let _ = app.clone().run_on_main_thread(move || windows::show_todos(&app));
            return;
        }
    };
    if let Some(id) = id {
        let _ = commands::patch_todo(app, &id, patch);
    }
}

/// One notification to send, and what to record once it has gone out.
enum Note {
    /// A reminder for the todo with this id, sent for this due value.
    Todo { id: String, due: String, title: String, body: String },
    /// The morning summary, which stands in for the reminders of the todos it counted
    /// as due today with no time (id and due value of each).
    Summary { text: String, covers: Vec<(String, String)> },
}

fn check(app: &AppHandle) {
    let state = app.state::<AppState>();
    let now = local_now();
    let today = now.date().format("%Y-%m-%d").to_string();
    let mut notes = Vec::new();
    {
        let mut data = state.data.lock().unwrap();
        let day_time = schedule::parse_time(&data.settings.reminder_time);
        let summary_pending = data.settings.morning_summary && data.last_summary != today;

        if summary_pending && now.time() >= day_time {
            let open = || data.todos.iter().filter(|t| !t.done);
            let (due_today, overdue) = schedule::summary_counts(open().filter_map(|t| t.due.as_deref()), now.date());
            let covers = open()
                .filter(|t| t.due.as_deref() == Some(today.as_str()))
                .map(|t| (t.id.clone(), today.clone()))
                .collect();
            match schedule::summary_text(due_today, overdue) {
                Some(text) => notes.push(Note::Summary { text, covers }),
                // Nothing to say today. Remember that, so it is not worked out again.
                None => {
                    data.last_summary = today.clone();
                    let _ = state.save_last_summary(&today);
                }
            }
        }

        let mut skipped = false;
        for todo in data.todos.iter_mut().filter(|t| !t.done) {
            let Some(raw) = todo.due.clone() else { continue };
            if todo.reminded_for.as_deref() == Some(raw.as_str()) {
                continue;
            }
            let Some(due) = Due::parse(&raw) else { continue };
            match schedule::remind(&due, day_time, summary_pending, now) {
                Remind::NotYet => {}
                Remind::Notify => {
                    let quadrant = QUADRANTS[(todo.quadrant.clamp(1, 4) - 1) as usize];
                    notes.push(Note::Todo {
                        id: todo.id.clone(),
                        title: todo.text.clone(),
                        body: format!("{} · {quadrant}", schedule::due_phrase(&due)),
                        due: raw,
                    });
                }
                Remind::Skip => {
                    todo.reminded_for = Some(raw);
                    skipped = true;
                }
            }
        }
        if skipped {
            let _ = state.save_todos(&data);
        }
    }
    if notes.is_empty() {
        return;
    }

    // Send outside the lock, then record only what went out. Anything that could not be
    // handed to the system is tried again on the next pass.
    let chime = sound::reminder_chime(app);
    let sent: Vec<Note> = notes
        .into_iter()
        .filter(|note| {
            let builder = app.notification().builder();
            let builder = match note {
                Note::Todo { id, title, body, due } => builder
                    .title(title)
                    .body(body)
                    .action_type_id(ACTIONS)
                    .extra(TODO_ID, id)
                    .extra(SENT_FOR, due),
                Note::Summary { text, .. } => builder.title("Hashtype todos").body(text),
            };
            let builder = match chime {
                sound::Chime::Systems => builder.sound(crate::quiet::SYSTEM_CHIME),
                _ => builder,
            };
            builder.show().is_ok()
        })
        .collect();
    if sent.is_empty() {
        return;
    }
    {
        let mut data = state.data.lock().unwrap();
        // A todo is marked only if its date is still the one the reminder was for.
        let mut mark = |id: &str, due: &str| {
            if let Some(todo) = data.todos.iter_mut().find(|t| t.id == id && t.due.as_deref() == Some(due)) {
                todo.reminded_for = Some(due.to_string());
            }
        };
        let mut summary_sent = false;
        for note in &sent {
            match note {
                Note::Todo { id, due, .. } => mark(id, due),
                Note::Summary { covers, .. } => {
                    covers.iter().for_each(|(id, due)| mark(id, due));
                    summary_sent = true;
                }
            }
        }
        if summary_sent {
            data.last_summary = today.clone();
            let _ = state.save_last_summary(&today);
        }
        let _ = state.save_todos(&data);
    }
    if chime == sound::Chime::Ours {
        sound::play(app, sound::Sound::Reminder);
    }
}
