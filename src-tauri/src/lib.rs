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
#[cfg(target_os = "macos")]
mod hotkey_mac;
mod local;
mod paste;
mod pipeline;
mod reminders;
mod schedule;
mod secrets;
mod shortcuts;
mod sound;
mod store;
mod tray;
mod windows;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(shortcuts::handle)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let handle = app.handle();
            let state = store::AppState::load(handle);
            app.manage(state);
            app.manage(shortcuts::Registered::default());
            app.manage(pipeline::Pipeline::new());
            app.manage(local::Local::default());
            tray::build(handle)?;
            shortcuts::register_all(handle);
            #[cfg(target_os = "macos")]
            hotkey_mac::start(
                handle.clone(),
                handle.state::<shortcuts::Registered>().single_key.clone(),
            );
            reminders::start(handle.clone());
            if handle.state::<store::AppState>().data.lock().unwrap().settings.mode == "local" {
                local::warm(handle);
            }
            // Show a window on launch so it is clear the app has started. It carries on
            // in the menu bar or tray after the window is closed.
            windows::show_settings(handle);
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
