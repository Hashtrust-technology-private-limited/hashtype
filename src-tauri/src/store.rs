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

impl Default for Shortcuts {
    fn default() -> Self {
        // Placeholder combinations for the skeleton. The planned defaults (Right Option on
        // macOS, Right Ctrl elsewhere, plus T, L and Q) need a low-level key listener,
        // which arrives with the recording milestone.
        Self {
            dictate: "Alt+Shift+D".into(),
            todo: "Alt+Shift+T".into(),
            learning: "Alt+Shift+L".into(),
            open_todos: "Alt+Shift+Q".into(),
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
    /// "cloud" or "local"
    pub mode: String,
    pub speech_model: String,
    pub cleanup_model: String,
    /// 24-hour "HH:MM", used when a todo has a date but no time.
    pub reminder_time: String,
    pub morning_summary: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcuts: Shortcuts::default(),
            clean_up_text: true,
            find_todos: true,
            sounds: true,
            mode: "cloud".into(),
            speech_model: "whisper-large-v3-turbo".into(),
            cleanup_model: "openai/gpt-oss-20b".into(),
            reminder_time: "09:00".into(),
            morning_summary: true,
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
    /// ISO date or date-time, if the todo has one.
    #[serde(default)]
    pub due: Option<String>,
    /// For example "daily", "weekly:mon", "monthly:1".
    #[serde(default)]
    pub repeat: Option<String>,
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

#[derive(Default)]
pub struct Data {
    pub settings: Settings,
    pub todos: Vec<Todo>,
    pub learnings: Vec<Learning>,
}

pub struct AppState {
    dir: PathBuf,
    pub data: Mutex<Data>,
    pub first_run: bool,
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
        let data = Data {
            settings: read(&dir.join("settings.json")),
            todos: read(&dir.join("todos.json")),
            learnings: read(&dir.join("learnings.json")),
        };
        let state = Self {
            dir,
            data: Mutex::new(data),
            first_run,
        };
        if first_run {
            let _ = state.save_settings(&Settings::default());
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
    pub fn save_todos(&self, v: &[Todo]) -> Result<(), String> {
        self.write("todos.json", &v)
    }
    pub fn save_learnings(&self, v: &[Learning]) -> Result<(), String> {
        self.write("learnings.json", &v)
    }
}
