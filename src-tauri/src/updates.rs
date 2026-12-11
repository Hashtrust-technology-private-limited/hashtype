//! Keeps Hashtype up to date. New versions come from the project's GitHub releases and
//! are checked against a public key built into the app, so only a release signed with
//! the project's update key is ever installed.
//!
//! With "Update automatically" on, a background task looks for a new version a few times
//! a day and installs it while no Hashtype window is open, then restarts. With it off,
//! nothing is asked of GitHub until "Check for updates" is pressed in Settings.

use crate::store::AppState;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};

/// How long after launch the first look happens, so starting up stays quick.
const FIRST_LOOK: Duration = Duration::from_secs(60);
/// How often the background task wakes to see whether there is anything to do.
const TICK: Duration = Duration::from_secs(10 * 60);
/// How often GitHub is asked for a new version.
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Left behind before an update is installed, and read by the new version when it starts.
const MARKER: &str = "updating.json";

/// What Settings shows under Updates.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// "off" (this build cannot update itself), "idle", "checking", "current",
    /// "available", "installing" or "error".
    pub state: &'static str,
    /// The version running now.
    pub current: String,
    /// The new version, when there is one.
    pub version: Option<String>,
    pub error: Option<String>,
    /// Installing asks for the computer's password: a .deb or .rpm install on Linux.
    pub asks_password: bool,
}

pub struct Updates {
    status: Mutex<Status>,
    /// A check or an install is under way. Only one runs at a time.
    running: AtomicBool,
}

impl Updates {
    pub fn new(app: &AppHandle) -> Self {
        let state = if set_up(app) { "idle" } else { "off" };
        Self {
            status: Mutex::new(Status {
                state,
                current: app.package_info().version.to_string(),
                version: None,
                error: None,
                asks_password: !installs_quietly(),
            }),
            running: AtomicBool::new(false),
        }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}

/// Whether this build can update itself: a release build with the project's update key
/// in it. A build made while developing, or from a copy of the code with no key, cannot.
fn set_up(app: &AppHandle) -> bool {
    !cfg!(debug_assertions) && has_key(&app.config().plugins.0)
}

fn has_key(plugins: &std::collections::HashMap<String, serde_json::Value>) -> bool {
    plugins
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

/// Whether an update can be installed without asking the person anything. Not for a
/// .deb or .rpm install on Linux, which needs the computer's password.
fn installs_quietly() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some()
}

fn set(app: &AppHandle, state: &'static str, version: Option<String>, error: Option<String>) {
    let updates = app.state::<Updates>();
    let status = {
        let mut status = updates.status.lock().unwrap();
        status.state = state;
        status.version = version;
        status.error = error;
        status.clone()
    };
    let _ = app.emit("update-status", status);
}

/// Holds the "running" flag and gives it back when dropped, however the work ends.
struct Turn<'a>(&'a AtomicBool);

impl<'a> Turn<'a> {
    fn take(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Asks GitHub whether there is a newer version, and records the answer.
async fn look(app: &AppHandle) -> Result<Option<Update>, String> {
    set(app, "checking", None, None);
    let found = match app.updater() {
        Ok(updater) => updater.check().await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    match &found {
        Ok(Some(update)) => set(app, "available", Some(update.version.clone()), None),
        Ok(None) => set(app, "current", None, None),
        Err(e) => set(app, "error", None, Some(plain(e, "look for updates"))),
    }
    found
}

/// A sentence a person can act on, in place of the library's wording. `doing` is what
/// was being tried: "look for updates" or "install the update".
fn plain(error: &str, doing: &str) -> String {
    let lower = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["signature", "minisign"]) {
        "The update could not be verified, so it was not installed.".into()
    } else if has(&["permission", "read-only", "mount point"]) {
        if cfg!(target_os = "macos") {
            "Hashtype could not replace itself where it is installed. Move it to your Applications folder, or download the new version from GitHub.".into()
        } else {
            "Hashtype could not replace itself where it is installed. Download the new version from GitHub.".into()
        }
    } else if has(&["sending request", "connect", "dns", "timed out", "timeout", "network"]) {
        format!("Could not reach GitHub to {doing}. Check your connection and try again.")
    } else {
        format!("Could not {doing}. Try again, or download the new version from GitHub.")
    }
}

#[derive(Serialize, Deserialize)]
struct Marker {
    /// The version that started the update.
    from: String,
    /// The update installed itself in the background, so no window should open after it.
    quiet: bool,
}

fn marker_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|dir| dir.join(MARKER))
}

/// A new version, and its download once that has been fetched and verified.
struct Found {
    update: Update,
    bytes: Option<Vec<u8>>,
}

fn failed(app: &AppHandle, update: &Update, error: &str) -> String {
    let error = plain(error, "install the update");
    set(app, "error", Some(update.version.clone()), Some(error.clone()));
    error
}

/// Whether a downloaded update has to wait. Only an install nobody asked for waits, and
/// only while Hashtype is in use: "Install and restart" in Settings always goes ahead.
fn must_wait(quiet: bool, in_use: bool) -> bool {
    quiet && in_use
}

/// Downloads the update, installs it and restarts into it. On Windows the installer
/// closes Hashtype and opens it again; elsewhere Hashtype restarts itself.
///
/// A quiet install never restarts Hashtype while it is in use. If it came into use
/// during the download, the update is handed back, download included, for a later try.
async fn install(app: &AppHandle, mut found: Found, quiet: bool) -> Result<Option<Found>, String> {
    let version = found.update.version.clone();
    set(app, "installing", Some(version.clone()), None);
    let bytes = match found.bytes.take() {
        Some(bytes) => bytes,
        None => match found.update.download(|_, _| {}, || {}).await {
            Ok(bytes) => bytes,
            Err(e) => return Err(failed(app, &found.update, &e.to_string())),
        },
    };
    if must_wait(quiet, in_use(app)) {
        set(app, "available", Some(version), None);
        found.bytes = Some(bytes);
        return Ok(Some(found));
    }
    let marker = marker_path(app);
    if let Some(path) = &marker {
        let note = Marker { from: found.update.current_version.clone(), quiet };
        let _ = std::fs::write(path, serde_json::to_string(&note).unwrap_or_default());
    }
    if let Err(e) = found.update.install(&bytes) {
        if let Some(path) = &marker {
            let _ = std::fs::remove_file(path);
        }
        return Err(failed(app, &found.update, &e.to_string()));
    }
    app.restart();
}

/// What the marker says about how this launch came about.
fn after_update(marker: Option<Marker>, now: &str) -> Launch {
    match marker {
        Some(m) if m.from != now => Launch::Updated { quiet: m.quiet },
        // The same version started again: the update did not go through.
        _ => Launch::Usual,
    }
}

#[derive(Debug, PartialEq)]
pub enum Launch {
    Usual,
    Updated { quiet: bool },
}

/// Called once at startup. Says whether this launch follows an update, and tells the
/// person so with a notification when it does.
pub fn launched(app: &AppHandle) -> Launch {
    let Some(path) = marker_path(app) else {
        return Launch::Usual;
    };
    let marker = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Marker>(&text).ok());
    let _ = std::fs::remove_file(&path);
    let version = app.package_info().version.to_string();
    let launch = after_update(marker, &version);
    if launch != Launch::Usual {
        notify(app, &format!("Hashtype was updated to version {version}."));
    }
    launch
}

fn notify(app: &AppHandle, body: &str) {
    let _ = app.notification().builder().title("Hashtype").body(body).show();
}

/// True while Hashtype is in use: a window is open, or the pill is showing because it is
/// listening or working. An update never restarts the app then.
fn in_use(app: &AppHandle) -> bool {
    app.webview_windows()
        .values()
        .any(|w| w.is_visible().unwrap_or(true))
}

fn automatic(app: &AppHandle) -> bool {
    app.state::<AppState>().data.lock().unwrap().settings.auto_update
}

/// Starts the background task. Does nothing in a build that cannot update itself.
pub fn start(app: AppHandle) {
    if !set_up(&app) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        let mut looked: Option<Instant> = None;
        // A new version that is waiting for Hashtype to be out of use.
        let mut waiting: Option<Found> = None;
        // The version the person has already been told about.
        let mut told: Option<String> = None;
        loop {
            if automatic(&app) {
                let updates = app.state::<Updates>();
                if let Some(_turn) = Turn::take(&updates.running) {
                    // Also while a version is waiting, in case a newer one has come out.
                    if looked.is_none_or(|at| at.elapsed() >= LOOK_EVERY) {
                        looked = Some(Instant::now());
                        match look(&app).await {
                            Ok(Some(update)) => {
                                let same = waiting.as_ref().is_some_and(|w| w.update.version == update.version);
                                if !same {
                                    waiting = Some(Found { update, bytes: None });
                                }
                            }
                            Ok(None) => waiting = None,
                            // Could not ask this time: what is waiting still stands.
                            Err(_) => {}
                        }
                    }
                    // The switch may have been turned off while GitHub was being asked.
                    if !automatic(&app) {
                        waiting = None;
                    }
                    if let Some(found) = waiting.take() {
                        let version = found.update.version.clone();
                        if !installs_quietly() {
                            if told.as_deref() != Some(version.as_str()) {
                                notify(&app, &format!("Version {version} is available. Open Settings to install it."));
                                told = Some(version);
                            }
                        } else if in_use(&app) {
                            waiting = Some(found);
                        } else {
                            // On success this does not come back: the app restarts.
                            waiting = install(&app, found, true).await.ok().flatten();
                        }
                    }
                };
            } else {
                waiting = None;
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

/// "Check for updates" in Settings.
pub async fn check_now(app: &AppHandle) -> Status {
    let updates = app.state::<Updates>();
    if set_up(app) {
        if let Some(_turn) = Turn::take(&updates.running) {
            let _ = look(app).await;
        }
    }
    updates.status()
}

/// "Install and restart" in Settings. Comes back if nothing is newer, or if the update failed.
pub async fn install_now(app: &AppHandle) -> Result<(), String> {
    let updates = app.state::<Updates>();
    if !set_up(app) {
        return Err("This build does not update itself.".into());
    }
    let Some(_turn) = Turn::take(&updates.running) else {
        return Err("An update is already under way.".into());
    };
    match look(app).await.map_err(|e| plain(&e, "look for updates"))? {
        Some(update) => install(app, Found { update, bytes: None }, false).await.map(|_| ()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plugins(updater: serde_json::Value) -> std::collections::HashMap<String, serde_json::Value> {
        [("updater".to_string(), updater)].into_iter().collect()
    }

    #[test]
    fn a_build_without_the_update_key_does_not_update_itself() {
        assert!(!has_key(&Default::default()));
        assert!(!has_key(&plugins(json!({ "endpoints": [] }))));
        assert!(!has_key(&plugins(json!({ "pubkey": "  " }))));
        assert!(has_key(&plugins(json!({ "pubkey": "dW50cnVzdGVk" }))));
    }

    #[test]
    fn a_new_version_after_the_marker_means_updated() {
        let marker = |from: &str, quiet| Some(Marker { from: from.into(), quiet });
        assert_eq!(after_update(None, "0.2.0"), Launch::Usual);
        assert_eq!(after_update(marker("0.1.0", true), "0.2.0"), Launch::Updated { quiet: true });
        assert_eq!(after_update(marker("0.1.0", false), "0.2.0"), Launch::Updated { quiet: false });
        // The update failed and the old version started again.
        assert_eq!(after_update(marker("0.1.0", true), "0.1.0"), Launch::Usual);
    }

    #[test]
    fn a_background_install_waits_while_hashtype_is_in_use() {
        assert!(must_wait(true, true));
        assert!(!must_wait(true, false));
        // Asked for in Settings, whose window is open: it goes ahead.
        assert!(!must_wait(false, true));
        assert!(!must_wait(false, false));
    }

    #[test]
    fn only_one_check_or_install_runs_at_a_time() {
        let flag = AtomicBool::new(false);
        let first = Turn::take(&flag);
        assert!(first.is_some());
        assert!(Turn::take(&flag).is_none());
        drop(first);
        assert!(Turn::take(&flag).is_some());
    }

    #[test]
    fn errors_are_put_in_plain_words() {
        let doing = "install the update";
        assert!(plain("The signature verification failed", doing).contains("could not be verified"));
        assert!(plain("Permission denied (os error 13)", doing).contains("where it is installed"));
        assert!(plain("error sending request", "look for updates").contains("Could not reach GitHub to look for updates"));
        // Anything else is not blamed on the connection.
        let other = plain("pkexec exited with status 126", doing);
        assert!(other.starts_with("Could not install the update.") && !other.contains("connection"));
    }
}
