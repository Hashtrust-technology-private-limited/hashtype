//! Types text into whichever app has the cursor: put it on the clipboard, press the
//! paste shortcut, then put the old clipboard contents back.

use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::{thread, time::Duration};
use tauri::AppHandle;

pub enum Outcome {
    /// The paste shortcut was sent.
    Typed,
    /// The text is on the clipboard, but this app is not yet allowed to press keys.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CopiedOnly,
}

#[cfg(target_os = "macos")]
pub(crate) mod mac {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    /// Whether Hashtype is allowed under Privacy & Security > Accessibility.
    pub fn may_press_keys() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    /// Opens the Accessibility pane, but only once each time Hashtype runs. After that
    /// the pill's message is enough, and the pane does not keep jumping to the front.
    pub fn open_accessibility_settings_once() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static OPENED: AtomicBool = AtomicBool::new(false);
        if !OPENED.swap(true, Ordering::Relaxed) {
            open_accessibility_settings();
        }
    }

    pub fn open_accessibility_settings() {
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }
}

fn press_paste() -> Result<(), String> {
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    let (modifier, v) = (Key::Meta, Key::Other(9)); // 9 is the V key, whatever the layout
    #[cfg(not(target_os = "macos"))]
    let (modifier, v) = (Key::Control, Key::Unicode('v'));
    enigo.key(modifier, Direction::Press).map_err(|e| e.to_string())?;
    let typed = enigo.key(v, Direction::Click);
    let _ = enigo.key(modifier, Direction::Release);
    typed.map_err(|e| e.to_string())
}

/// Must run on the main thread: macOS requires it for keyboard events.
fn paste_on_main(app: &AppHandle, text: String) -> Result<Outcome, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("Clipboard is not available: {e}"))?;
    let before = clipboard.get_text().ok();
    clipboard
        .set_text(text.clone())
        .map_err(|e| format!("Could not copy the text: {e}"))?;

    #[cfg(target_os = "macos")]
    if !mac::may_press_keys() {
        mac::open_accessibility_settings_once();
        return Ok(Outcome::CopiedOnly);
    }

    // Give the clipboard a moment to settle before the paste shortcut.
    thread::sleep(Duration::from_millis(40));
    press_paste()?;

    // Put the old clipboard back once the other app has had time to read ours, unless
    // something else has been copied in the meantime.
    if let Some(before) = before {
        let app = app.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(700));
            let _ = app.run_on_main_thread(move || {
                if let Ok(mut c) = arboard::Clipboard::new() {
                    if c.get_text().ok().as_deref() == Some(text.as_str()) {
                        let _ = c.set_text(before);
                    }
                }
            });
        });
    }
    Ok(Outcome::Typed)
}

pub async fn paste(app: &AppHandle, text: String) -> Result<Outcome, String> {
    let (tx, rx) = tauri::async_runtime::channel(1);
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.blocking_send(paste_on_main(&handle, text));
    })
    .map_err(|e| e.to_string())?;
    let mut rx = rx;
    rx.recv().await.unwrap_or_else(|| Err("Typing was interrupted.".into()))
}
