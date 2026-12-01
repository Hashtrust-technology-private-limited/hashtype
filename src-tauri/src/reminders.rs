//! Sends todo reminders and the morning summary as system notifications. A background
//! thread looks at the list a few times a minute; `schedule.rs` decides what is due.

use crate::{
    schedule::{self, Due, Remind},
    sound,
    store::{local_now, AppState},
};
use std::{thread, time::Duration};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

const EVERY: Duration = Duration::from_secs(20);
const QUADRANTS: [&str; 4] = ["1 · Do", "2 · Schedule", "3 · Delegate", "4 · Limit"];

pub fn start(app: AppHandle) {
    thread::spawn(move || {
        // Asks once; the system remembers the answer.
        let _ = app.notification().request_permission();
        loop {
            check(&app);
            thread::sleep(EVERY);
        }
    });
}

fn check(app: &AppHandle) {
    let state = app.state::<AppState>();
    let now = local_now();
    let today = now.date().format("%Y-%m-%d").to_string();
    // Title and body of each notification to send.
    let mut notes: Vec<(String, String)> = Vec::new();
    let mut changed_todos = None;
    let mut summary_sent = false;
    {
        let mut data = state.data.lock().unwrap();
        let day_time = schedule::parse_time(&data.settings.reminder_time);
        let summary_on = data.settings.morning_summary;

        if summary_on && now.time() >= day_time && data.last_summary != today {
            let dues = data.todos.iter().filter(|t| !t.done).filter_map(|t| t.due.as_deref());
            let (due_today, overdue) = schedule::summary_counts(dues, now.date());
            if let Some(text) = schedule::summary_text(due_today, overdue) {
                notes.push(("Hashtype todos".into(), text));
            }
            data.last_summary = today.clone();
            summary_sent = true;
        }

        let mut changed = false;
        for todo in data.todos.iter_mut().filter(|t| !t.done) {
            let Some(raw) = todo.due.clone() else { continue };
            if todo.reminded_for.as_deref() == Some(raw.as_str()) {
                continue;
            }
            let Some(due) = Due::parse(&raw) else { continue };
            match schedule::remind(&due, day_time, summary_on, now) {
                Remind::NotYet => continue,
                Remind::Notify => {
                    let quadrant = QUADRANTS[(todo.quadrant.clamp(1, 4) - 1) as usize];
                    notes.push((todo.text.clone(), format!("{} · {quadrant}", schedule::due_phrase(&due))));
                }
                Remind::Skip => {}
            }
            todo.reminded_for = Some(raw);
            changed = true;
        }
        if changed {
            changed_todos = Some(data.todos.clone());
        }
    }
    if let Some(todos) = changed_todos {
        let _ = state.save_todos(&todos);
    }
    if summary_sent {
        let _ = state.save_last_summary(&today);
    }
    if notes.is_empty() {
        return;
    }
    for (title, body) in notes {
        let _ = app.notification().builder().title(title).body(body).show();
    }
    sound::play_reminder(app);
}
