//! Hashtype core. The web UI in `src/` talks to this through the commands in `commands.rs`.
//!
//! Hold a shortcut to record; on release the audio is turned into text and cleaned up,
//! and the result is typed at the cursor or saved as a todo or learning. In cloud mode
//! that is Groq. In local mode speech-to-text runs on this computer (see `local.rs`) and
//! the optional cleanup goes to the address in settings, Ollama on this computer by default.

mod audio;
mod commands;
mod dictionary;
mod export;
#[cfg(test)]
mod eval;
mod groq;
mod hotkey;
#[cfg(target_os = "linux")]
mod hotkey_linux;
#[cfg(target_os = "macos")]
mod hotkey_mac;
#[cfg(target_os = "windows")]
mod hotkey_win;
mod local;
mod paste;
mod pipeline;
mod quiet;
mod reminders;
mod schedule;
mod secrets;
mod shortcuts;
mod sound;
mod store;
mod tray;
mod updates;
mod windows;

use tauri::Manager;

/// Where the reason for a crash is written. A release build has no terminal to print to,
/// on Windows least of all, so without this a crash leaves nothing to go on.
pub fn crash_log() -> std::path::PathBuf {
    std::env::temp_dir().join("hashtype-crash.log")
}

/// Writes the crash log as a new file. The temporary folder can be shared with other
/// users, so a file or link already at that path is removed first and never written
/// through: `create_new` refuses to open anything that is already there.
fn write_crash_log(text: &str) {
    use std::io::Write;
    let path = crash_log();
    let _ = std::fs::remove_file(&path);
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path);
    if let Ok(mut file) = file {
        let _ = file.write_all(text.as_bytes());
    }
}

pub fn run() {
    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let trace = std::backtrace::Backtrace::force_capture();
        write_crash_log(&format!("{info}\n\n{trace}\n"));
        earlier(info);
    }));
    let builder = tauri::Builder::default();
    // Opening Hashtype while it is running brings its settings forward instead of
    // starting a second copy that would also listen for the talk key. This plugin has
    // to be the first one registered.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _dir| {
        windows::show_settings(app);
    }));
    builder
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(shortcuts::handle)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle();
            let state = store::AppState::load(handle);
            app.manage(state);
            app.manage(shortcuts::Registered::default());
            app.manage(pipeline::Pipeline::new());
            app.manage(local::Local::default());
            app.manage(updates::Updates::new(handle));
            // The windows are made here, after everything they ask for exists. Made any
            // earlier, a page on Windows can call a command before setup has run.
            for window in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(handle, window)?.build()?;
            }
            tray::build(handle)?;
            shortcuts::register_all(handle);
            #[cfg(target_os = "macos")]
            hotkey_mac::start(
                handle.clone(),
                handle.state::<shortcuts::Registered>().single_key.clone(),
            );
            #[cfg(target_os = "linux")]
            hotkey_linux::start(
                handle.clone(),
                handle.state::<shortcuts::Registered>().single_key.clone(),
            );
            #[cfg(target_os = "windows")]
            hotkey_win::start(
                handle.clone(),
                handle.state::<shortcuts::Registered>().single_key.clone(),
            );
            reminders::start(handle.clone());
            if handle.state::<store::AppState>().data.lock().unwrap().settings.mode == "local" {
                local::warm(handle);
            }
            // Show a window on launch so it is clear the app has started. It carries on
            // in the menu bar or tray after the window is closed. Not after an update
            // that installed itself in the background, which should go unnoticed.
            if updates::launched(handle) != (updates::Launch::Updated { quiet: true }) {
                windows::show_settings(handle);
            }
            updates::start(handle.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing a window hides it. Hashtype keeps running in the tray until Quit.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::set_settings,
            commands::list_todos,
            commands::add_todo,
            commands::update_todo,
            commands::delete_todo,
            commands::skip_todo,
            commands::export_data,
            commands::open_settings,
            commands::list_learnings,
            commands::add_learning,
            commands::update_learning,
            commands::delete_learning,
            commands::list_terms,
            commands::add_term,
            commands::delete_term,
            commands::shortcut_problems,
            commands::has_api_key,
            commands::set_api_key,
            commands::delete_api_key,
            commands::local_model_status,
            commands::download_local_model,
            commands::cancel_local_model_download,
            commands::delete_local_model,
            commands::local_cleanup_models,
            commands::take_notice,
            commands::play_sound,
            commands::accessibility_allowed,
            commands::open_accessibility_settings,
            commands::list_history,
            commands::clear_history,
            commands::update_status,
            commands::check_for_update,
            commands::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Hashtype")
        .run(|_app, _event| {
            // macOS: opening the app again while it is running (from Finder, Spotlight or
            // the Dock) brings the settings window forward.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                windows::show_settings(_app);
            }
        });
}
