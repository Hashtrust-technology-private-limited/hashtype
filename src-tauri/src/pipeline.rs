//! What happens when a talk shortcut is held and released:
//! record, transcribe, clean up, then type the text or save a todo or learning.

use crate::{
    audio::{Recorder, Recording},
    commands, dictionary, groq, local, paste,
    secrets::KeyCache,
    shortcuts::Action,
    sound::{self, Sound},
    store::{AppState, Settings, Term},
    windows,
};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, Manager};

pub struct Pipeline {
    recorder: Recorder,
    pub keys: KeyCache,
    pub client: reqwest::Client,
    /// The shortcut being held, if any. Only one recording runs at a time.
    active: Mutex<Option<Action>>,
    /// Whether the recording in progress began in local mode. Decided when the key goes
    /// down, so switching to Cloud mid-recording cannot send that audio to Groq.
    began_local: AtomicBool,
    /// The microphone was opened the moment the talk key went down, before it was clear
    /// what the press is for. See `listen_early`.
    early: AtomicBool,
    /// Something the settings window should explain when it next opens, for example
    /// "missing-key". Held here because the window may not be listening yet.
    notice: Mutex<Option<String>>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            recorder: Recorder::new(),
            keys: KeyCache::default(),
            client: groq::client(),
            active: Mutex::new(None),
            began_local: AtomicBool::new(false),
            early: AtomicBool::new(false),
            notice: Mutex::new(None),
        }
    }

    pub fn take_notice(&self) -> Option<String> {
        self.notice.lock().unwrap().take()
    }
}

/// Opens settings with an explanation of why it opened.
fn explain_in_settings(app: &AppHandle, notice: &str) {
    *app.state::<Pipeline>().notice.lock().unwrap() = Some(notice.to_string());
    windows::show_settings(app);
    let _ = app.emit_to("settings", "notice", ());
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
    if state == "error" {
        sound::play(app, Sound::Error);
    }
    windows::show_pill(app);
    let _ = app.emit_to("pill", "pill", PillEvent { mode, state, message });
}

/// Opens the microphone as soon as the talk key goes down. People start speaking as
/// they press, and whether the press is a dictation, a tap or the start of "open
/// todos" is only known a moment later. Without this their first words are lost. The
/// recording is kept by `press` or thrown away by `drop_early`.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub fn listen_early(app: &AppHandle) {
    let pipeline = app.state::<Pipeline>();
    let active = pipeline.active.lock().unwrap();
    if active.is_some() || pipeline.early.load(Ordering::SeqCst) {
        return;
    }
    if pipeline.recorder.start().is_ok() {
        pipeline.early.store(true, Ordering::SeqCst);
    }
}

/// Throws away what `listen_early` recorded: the press was not a dictation after all.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub fn drop_early(app: &AppHandle) {
    let pipeline = app.state::<Pipeline>();
    let active = pipeline.active.lock().unwrap();
    if pipeline.early.swap(false, Ordering::SeqCst) && active.is_none() {
        let _ = pipeline.recorder.stop();
    }
}

pub fn press(app: &AppHandle, mode: Action) {
    let pipeline = app.state::<Pipeline>();
    let mut active = pipeline.active.lock().unwrap();
    if active.is_some() {
        return; // key repeat, or another shortcut is already recording
    }
    let early = pipeline.early.swap(false, Ordering::SeqCst);
    let give_up = |message: &str| {
        if early {
            let _ = pipeline.recorder.stop();
        }
        pill(app, mode, "error", message);
    };
    let settings = app.state::<AppState>().data.lock().unwrap().settings.clone();
    let local = settings.mode == "local";
    if local {
        if !local::ready(app) {
            explain_in_settings(app, "missing-model");
            return give_up("Download the local speech model to start.");
        }
        // Start loading the model now, so it is ready by the time the key is released.
        local::warm(app);
    } else if pipeline.keys.get().is_none() {
        explain_in_settings(app, "missing-key");
        return give_up("Add your Groq API key to start.");
    }
    // The microphone opens first and the start sound plays over it, so no speech is
    // lost waiting for the sound. The sound is a 70 ms tick, which `is_silent` allows for.
    let started = if early { Ok(()) } else { pipeline.recorder.start() };
    match started {
        Ok(()) => {
            sound::play(app, Sound::Start);
            *active = Some(mode);
            pipeline.began_local.store(local, Ordering::SeqCst);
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
    if recording.seconds() < 0.3 {
        return hide_pill(app, mode); // an accidental tap, not worth a message
    }
    if recording.is_silent() {
        return pill(app, mode, "error", "Nothing heard.");
    }
    sound::play(app, Sound::Stop);
    pill(app, mode, "working", "");
    let local = pipeline.began_local.load(Ordering::SeqCst);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match run(&app, mode, local, recording).await {
            Ok(message) => pill(&app, mode, "done", &message),
            Err(e) => pill(&app, mode, "error", &e),
        }
    });
}

fn hide_pill(app: &AppHandle, mode: Action) {
    let _ = app.emit_to("pill", "pill", PillEvent { mode, state: "done", message: "" });
}

/// Keeps listening, but as a todo or a learning. Used when T or L is pressed while the
/// talk key is held.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn switch_mode(app: &AppHandle, mode: Action) {
    let pipeline = app.state::<Pipeline>();
    let mut active = pipeline.active.lock().unwrap();
    if active.is_some() {
        *active = Some(mode);
        pill(app, mode, "listening", "");
    }
}

/// Stops listening and uses what was said, whichever mode is active.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn finish(app: &AppHandle) {
    let mode = *app.state::<Pipeline>().active.lock().unwrap();
    if let Some(mode) = mode {
        release(app, mode);
    }
}

/// Stops listening and throws the recording away.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn cancel(app: &AppHandle) {
    let pipeline = app.state::<Pipeline>();
    let Some(mode) = pipeline.active.lock().unwrap().take() else {
        return;
    };
    let _ = pipeline.recorder.stop();
    hide_pill(app, mode);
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

fn add_found(app: &AppHandle, t: &groq::FoundTodo, terms: &[Term]) -> Result<crate::store::Todo, String> {
    let text = dictionary::apply(&t.text, terms);
    commands::create_todo(app, &text, Some(t.quadrant()), t.due.as_deref(), t.repeat.as_deref())
}

/// Returns the short message the pill shows when it is done.
async fn run(app: &AppHandle, mode: Action, local: bool, recording: Recording) -> Result<String, String> {
    let pipeline = app.state::<Pipeline>();
    let state = app.state::<AppState>();
    let settings: Settings = state.data.lock().unwrap().settings.clone();
    let client = &pipeline.client;
    let terms: Vec<Term> = state.data.lock().unwrap().terms.clone();
    let term_rules = dictionary::cleanup_block(&terms);

    // In local mode the audio never leaves this computer, and cleanup is optional: with
    // no local model chosen, the words are used as the speech model wrote them.
    // `local` is the mode the recording began in, not the one in settings now.
    let (raw, llm) = if local {
        let raw = local::transcribe(app, recording.samples).await?;
        (raw, groq::Backend::local(&settings.local_cleanup_url, &settings.local_cleanup_model))
    } else {
        let key = pipeline.keys.get().ok_or("Add your Groq API key in Settings.")?;
        let raw = groq::transcribe(client, &key, &settings.speech_model, recording.to_wav()?, &dictionary::speech_hint(&terms)).await?;
        (raw, Some(groq::Backend::groq(&key, groq::cleanup_model(&settings.cleanup))))
    };
    if raw.is_empty() {
        return Err("Nothing heard.".into());
    }
    // Fix the spelling of the person's own terms straight away, so it holds with or
    // without a cleanup model. `heard` keeps the words exactly as recognised, for History.
    let heard = raw;
    let raw = dictionary::apply(&heard, &terms);
    let today = groq::today_line(crate::store::local_now());

    let message = match mode {
        Action::Dictate => {
            // If cleanup fails or is slow, type the exact words rather than nothing.
            let cleaned = match &llm {
                Some(llm) if settings.clean_up_text => {
                    let rules = enabled_learnings(app);
                    groq::clean(client, llm, &raw, &rules, settings.find_todos, &today, &term_rules).await.ok()
                }
                _ => None,
            };
            let (text, todos) = match cleaned {
                // Once more after cleanup, in case the model changed a spelling back.
                Some(c) => (dictionary::apply(&c.text, &terms), c.todos),
                None => (raw.clone(), Vec::new()),
            };
            state.add_history("dictate", &heard, &text);
            let outcome = paste::paste(app, text).await?;
            let mut added = 0;
            for t in &todos {
                if add_found(app, t, &terms).is_ok() {
                    added += 1;
                }
            }
            if added > 0 {
                sound::play(app, Sound::Todo);
            } else if matches!(outcome, paste::Outcome::Typed) {
                sound::play(app, Sound::Typed);
            }
            match (outcome, added) {
                (paste::Outcome::CopiedOnly, _) => {
                    "Copied, press Cmd+V to paste. To type for you, Hashtype needs Accessibility: remove it from that list, add it again, then restart Hashtype.".to_string()
                }
                (paste::Outcome::Typed, 0) => String::new(),
                (paste::Outcome::Typed, 1) => "Todo added".to_string(),
                (paste::Outcome::Typed, n) => format!("{n} todos added"),
            }
        }
        Action::Todo => {
            // If sorting fails, save the words as said, in Schedule.
            let found = match &llm {
                Some(llm) => groq::todos_from_speech(client, llm, &raw, &today, &term_rules).await.unwrap_or_default(),
                None => Vec::new(),
            };
            let mut texts = Vec::new();
            if found.is_empty() {
                texts.push(commands::create_todo(app, &raw, None, None, None)?.text);
            } else {
                for t in &found {
                    texts.push(add_found(app, t, &terms)?.text);
                }
            }
            state.add_history("todo", &heard, &texts.join("\n"));
            sound::play(app, Sound::Todo);
            if texts.len() == 1 {
                "Todo added".to_string()
            } else {
                format!("{} todos added", texts.len())
            }
        }
        Action::Learning => {
            let rule = match &llm {
                Some(llm) => groq::learning_from_speech(client, llm, &raw).await.unwrap_or_else(|_| raw.clone()),
                None => raw.clone(),
            };
            commands::create_learning(app, &rule)?;
            state.add_history("learning", &heard, &rule);
            sound::play(app, Sound::Learning);
            "Learning saved".to_string()
        }
        Action::OpenTodos => String::new(),
    };
    let _ = app.emit("history-changed", ());
    Ok(message)
}
