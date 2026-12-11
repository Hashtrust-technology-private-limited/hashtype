//! Settings, todos and learnings, kept as JSON files in the app's config folder.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Shortcuts {
    pub dictate: String,
    pub todo: String,
    pub learning: String,
    pub open_todos: String,
}

impl Shortcuts {
    /// Ordinary key combinations, handled by the system's global shortcut service.
    /// Used on Linux, where only dictate can be a single key, and only under X11.
    pub fn combos() -> Self {
        Self {
            dictate: "Alt+Shift+D".into(),
            todo: "Alt+Shift+T".into(),
            learning: "Alt+Shift+L".into(),
            open_todos: "Alt+Shift+Q".into(),
        }
    }

    /// Hold Right Option alone to dictate; add T, L or Q while holding for the others.
    pub fn right_option() -> Self {
        Self {
            dictate: "RightOption".into(),
            todo: "RightOption+T".into(),
            learning: "RightOption+L".into(),
            open_todos: "RightOption+Q".into(),
        }
    }

    /// The same on Windows with Right Ctrl. Right Alt is left alone there: on many
    /// keyboard layouts it is AltGr, which people need for typing.
    pub fn right_control() -> Self {
        Self {
            dictate: "RightControl".into(),
            todo: "RightControl+T".into(),
            learning: "RightControl+L".into(),
            open_todos: "RightControl+Q".into(),
        }
    }
}

impl Default for Shortcuts {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::right_option()
        } else if cfg!(target_os = "windows") {
            Self::right_control()
        } else if crate::hotkey::supported() {
            // Linux in an X11 session: the watcher there cannot hide a letter from the
            // app that has the cursor, so only dictate is a single key.
            Self {
                dictate: "RightControl".into(),
                ..Self::combos()
            }
        } else {
            Self::combos()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub shortcuts: Shortcuts,
    pub clean_up_text: bool,
    pub find_todos: bool,
    pub sounds: bool,
    /// "soft", "wood" or "glass"
    pub sound_set: String,
    /// 0 to 1, on top of the system volume.
    pub sound_volume: f32,
    /// "cloud" or "local"
    pub mode: String,
    pub speech_model: String,
    /// Cloud cleanup: "accurate" or "fast". `groq::cleanup_model` turns it into a model.
    pub cleanup: String,
    /// Local mode: where the cleanup model answers, in the OpenAI chat format. Ollama's
    /// address by default.
    pub local_cleanup_url: String,
    /// Local mode: the cleanup model's name there. Empty means type the words as said.
    pub local_cleanup_model: String,
    /// 24-hour "HH:MM", used when a todo has a date but no time.
    pub reminder_time: String,
    pub morning_summary: bool,
    /// The reminder chime can be switched off on its own.
    pub reminder_sound: bool,
    /// No chime while the system is in Do Not Disturb or a Focus.
    pub quiet_in_focus: bool,
    /// Look for new versions in the background and install them. See `updates.rs`.
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts: Shortcuts::default(),
            clean_up_text: true,
            find_todos: true,
            sounds: true,
            sound_set: "soft".into(),
            sound_volume: 0.6,
            mode: "cloud".into(),
            speech_model: "whisper-large-v3-turbo".into(),
            cleanup: "accurate".into(),
            local_cleanup_url: "http://localhost:11434/v1".into(),
            local_cleanup_model: String::new(),
            reminder_time: "09:00".into(),
            morning_summary: true,
            reminder_sound: true,
            quiet_in_focus: true,
            auto_update: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    pub id: String,
    pub text: String,
    /// 1 Do, 2 Schedule, 3 Delegate, 4 Limit
    pub quadrant: u8,
    pub done: bool,
    /// Local "YYYY-MM-DD" or "YYYY-MM-DDTHH:MM", if the todo has one. See `schedule.rs`.
    #[serde(default)]
    pub due: Option<String>,
    /// "daily", "weekdays", "weekly:mon", "monthly:15" or "every:3".
    #[serde(default)]
    pub repeat: Option<String>,
    /// The due value a reminder was last sent for, so each one is sent once. Changing
    /// the due date, as snooze does, makes the todo remind again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminded_for: Option<String>,
    /// On a ticked-off round of a repeating todo: the id of the round it opened, so
    /// un-ticking can take that round back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_id: Option<String>,
    pub created_at: u64,
    #[serde(default)]
    pub done_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Learning {
    pub id: String,
    pub text: String,
    pub enabled: bool,
    pub created_at: u64,
}

/// A name or term the person wants spelled their way. See `dictionary.rs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Term {
    pub id: String,
    pub word: String,
    /// Other spellings speech-to-text may produce for it, such as "hash trust".
    #[serde(default)]
    pub heard_as: Vec<String>,
    pub created_at: u64,
}

/// One thing that was said, with the raw transcript and what Hashtype made of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub at: u64,
    /// "dictate", "todo" or "learning"
    pub mode: String,
    pub raw: String,
    pub text: String,
}

/// How many history items are kept, and for how long.
const HISTORY_MAX: usize = 500;
const HISTORY_SECONDS: u64 = 30 * 24 * 60 * 60;

#[derive(Default)]
pub struct Data {
    pub settings: Settings,
    pub todos: Vec<Todo>,
    pub learnings: Vec<Learning>,
    pub terms: Vec<Term>,
    pub history: Vec<HistoryItem>,
    /// The local date ("YYYY-MM-DD") the morning summary was last sent.
    pub last_summary: String,
}

pub struct AppState {
    dir: PathBuf,
    pub data: Mutex<Data>,
}

/// The time on the wall clock here, which is what due dates are written in.
pub fn local_now() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read<T: DeserializeOwned + Default>(path: &PathBuf) -> T {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

impl AppState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_config_dir()
            .unwrap_or_else(|_| PathBuf::from("."));
        let _ = fs::create_dir_all(&dir);
        let first_run = !dir.join("settings.json").exists();
        let mut settings: Settings = read(&dir.join("settings.json"));
        // Builds from before a system had its single talk key used key combinations as
        // a stand-in. Move anyone still on those untouched defaults to the talk key.
        // Shortcuts the person changed are theirs and stay.
        // Not on Linux, where a combination is still the only choice under Wayland.
        let moved = !cfg!(target_os = "linux")
            && Shortcuts::default() != Shortcuts::combos()
            && settings.shortcuts == Shortcuts::combos();
        if moved {
            settings.shortcuts = Shortcuts::default();
        }
        let data = Data {
            settings,
            todos: read(&dir.join("todos.json")),
            learnings: read(&dir.join("learnings.json")),
            terms: read(&dir.join("dictionary.json")),
            history: read(&dir.join("history.json")),
            last_summary: read(&dir.join("summary.json")),
        };
        let state = Self {
            dir,
            data: Mutex::new(data),
        };
        if first_run || moved {
            let settings = state.data.lock().unwrap().settings.clone();
            let _ = state.save_settings(&settings);
        }
        state
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<(), String> {
        let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
        // Write to a temporary file first so a crash cannot leave a half-written file.
        let tmp = self.dir.join(format!("{name}.tmp"));
        fs::write(&tmp, json).map_err(|e| e.to_string())?;
        fs::rename(&tmp, self.dir.join(name)).map_err(|e| e.to_string())
    }

    pub fn save_settings(&self, v: &Settings) -> Result<(), String> {
        self.write("settings.json", v)
    }
    /// Takes the locked data, so the file is always written by whoever holds the lock
    /// and an older copy of the list can never be saved over a newer one.
    pub fn save_todos(&self, data: &Data) -> Result<(), String> {
        self.write("todos.json", &data.todos)
    }
    pub fn save_last_summary(&self, date: &str) -> Result<(), String> {
        self.write("summary.json", &date)
    }
    /// Takes the locked data, like `save_todos`.
    pub fn save_terms(&self, data: &Data) -> Result<(), String> {
        self.write("dictionary.json", &data.terms)
    }
    pub fn save_learnings(&self, v: &[Learning]) -> Result<(), String> {
        self.write("learnings.json", &v)
    }

    /// Adds a history item, drops anything older than 30 days, and saves.
    pub fn add_history(&self, mode: &str, raw: &str, text: &str) {
        let history = {
            let mut data = self.data.lock().unwrap();
            let at = now();
            data.history.push(HistoryItem {
                id: uuid::Uuid::new_v4().to_string(),
                at,
                mode: mode.to_string(),
                raw: raw.to_string(),
                text: text.to_string(),
            });
            data.history.retain(|h| at.saturating_sub(h.at) < HISTORY_SECONDS);
            let extra = data.history.len().saturating_sub(HISTORY_MAX);
            data.history.drain(..extra);
            data.history.clone()
        };
        let _ = self.write("history.json", &history);
    }

    pub fn clear_history(&self) -> Result<(), String> {
        self.data.lock().unwrap().history.clear();
        self.write("history.json", &Vec::<HistoryItem>::new())
    }
}
