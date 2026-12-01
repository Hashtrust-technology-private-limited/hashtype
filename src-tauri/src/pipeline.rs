//! What happens when a talk shortcut is held and released:
//! record, transcribe, clean up, then type the text or save a todo or learning.

use crate::{
    audio::{Recorder, Recording},
    commands, groq, paste,
    secrets::KeyCache,
    shortcuts::Action,
    store::{AppState, Settings},
    windows,
};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

pub struct Pipeline {
    recorder: Recorder,
    pub keys: KeyCache,
    client: reqwest::Client,
    /// The shortcut being held, if any. Only one recording runs at a time.
    active: Mutex<Option<Action>>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            recorder: Recorder::new(),
            keys: KeyCache::default(),
            client: groq::client(),
            active: Mutex::new(None),
        }
    }
}

#[derive(Clone, Serialize)]
struct PillEvent<'a> {
    mode: Action,
    /// "listening", "working", "done" or "error"
    state: &'a str,
    /// Short text for "done" and "error". Empty means just disappear.
    message: &'a str,
}

fn pill(app: &AppHandle, mode: Action, state: &str, message: &str) {
    windows::show_pill(app);
    let _ = app.emit_to("pill", "pill", PillEvent { mode, state, message });
}

pub fn press(app: &AppHandle, mode: Action) {
    let pipeline = app.state::<Pipeline>();
    let mut active = pipeline.active.lock().unwrap();
    if active.is_some() {
        return; // key repeat, or another shortcut is already recording
    }
    let settings = app.state::<AppState>().data.lock().unwrap().settings.clone();
    if settings.mode != "cloud" {
        return pill(app, mode, "error", "Local mode is not built yet. Choose Cloud in Settings.");
    }
    if pipeline.keys.get().is_none() {
        windows::show_settings(app);
        return pill(app, mode, "error", "Add your Groq API key in Settings.");
    }
    match pipeline.recorder.start() {
        Ok(()) => {
            *active = Some(mode);
            pill(app, mode, "listening", "");
        }
        Err(e) => pill(app, mode, "error", &e),
    }
}

pub fn release(app: &AppHandle, mode: Action) {
    let pipeline = app.state::<Pipeline>();
    {
        let mut active = pipeline.active.lock().unwrap();
        if *active != Some(mode) {
            return;
        }
        *active = None;
    }
    let Some(recording) = pipeline.recorder.stop() else {
        return;
    };
    if recording.seconds() < 0.3 || recording.is_silent() {
        return pill(app, mode, "error", "Nothing heard.");
    }
    pill(app, mode, "working", "");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match run(&app, mode, recording).await {
            Ok(message) => pill(&app, mode, "done", &message),
            Err(e) => pill(&app, mode, "error", &e),
        }
    });
}

fn enabled_learnings(app: &AppHandle) -> Vec<String> {
    app.state::<AppState>()
        .data
        .lock()
        .unwrap()
        .learnings
        .iter()
        .filter(|l| l.enabled)
        .map(|l| l.text.clone())
        .collect()
}

/// Returns the short message the pill shows when it is done.
async fn run(app: &AppHandle, mode: Action, recording: Recording) -> Result<String, String> {
    let pipeline = app.state::<Pipeline>();
    let state = app.state::<AppState>();
    let settings: Settings = state.data.lock().unwrap().settings.clone();
    let key = pipeline.keys.get().ok_or("Add your Groq API key in Settings.")?;
    let client = &pipeline.client;

    let wav = recording.to_wav()?;
    let raw = groq::transcribe(client, &key, &settings.speech_model, wav).await?;
    if raw.is_empty() {
        return Err("Nothing heard.".into());
    }
    let model = &settings.cleanup_model;

    let message = match mode {
        Action::Dictate => {
            // If cleanup fails or is slow, type the exact words rather than nothing.
            let cleaned = if settings.clean_up_text {
                let rules = enabled_learnings(app);
                groq::clean(client, &key, model, &raw, &rules, settings.find_todos)
                    .await
                    .ok()
            } else {
                None
            };
            let (text, todos) = match cleaned {
                Some(c) => (c.text, c.todos),
                None => (raw.clone(), Vec::new()),
            };
            state.add_history("dictate", &raw, &text);
            let outcome = paste::paste(app, text).await?;
            let mut added = 0;
            for t in &todos {
                if commands::create_todo(app, &t.text, Some(t.quadrant())).is_ok() {
                    added += 1;
                }
            }
            match (outcome, added) {
                (paste::Outcome::CopiedOnly, _) => {
                    "Copied. Allow Hashtype under Accessibility to type for you.".to_string()
                }
                (paste::Outcome::Typed, 0) => String::new(),
                (paste::Outcome::Typed, 1) => "Todo added".to_string(),
                (paste::Outcome::Typed, n) => format!("{n} todos added"),
            }
        }
        Action::Todo => {
            // If sorting fails, save the words as said, in Schedule.
            let found = groq::todos_from_speech(client, &key, model, &raw)
                .await
                .unwrap_or_default();
            let mut texts = Vec::new();
            if found.is_empty() {
                texts.push(commands::create_todo(app, &raw, None)?.text);
            } else {
                for t in &found {
                    texts.push(commands::create_todo(app, &t.text, Some(t.quadrant()))?.text);
                }
            }
            state.add_history("todo", &raw, &texts.join("\n"));
            if texts.len() == 1 {
                "Todo added".to_string()
            } else {
                format!("{} todos added", texts.len())
            }
        }
        Action::Learning => {
            let rule = groq::learning_from_speech(client, &key, model, &raw)
                .await
                .unwrap_or_else(|_| raw.clone());
            commands::create_learning(app, &rule)?;
            state.add_history("learning", &raw, &rule);
            "Learning saved".to_string()
        }
        Action::OpenTodos => String::new(),
    };
    let _ = app.emit("history-changed", ());
    Ok(message)
}
