//! Hashtype core. The web UI in `src/` talks to this through the commands in `commands.rs`.
//!
//! Skeleton stage: settings, todos and learnings are stored and the windows, tray and
//! shortcuts work. Recording, speech-to-text, cleanup and typing are the next milestone.

mod commands;
mod shortcuts;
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
        .setup(|app| {
            let handle = app.handle();
            let state = store::AppState::load(handle);
            let first_run = state.first_run;
            app.manage(state);
            app.manage(shortcuts::Registered::default());
            tray::build(handle)?;
            shortcuts::register_all(handle);
            if first_run {
                windows::show_settings(handle);
            }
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
            commands::list_learnings,
            commands::add_learning,
            commands::update_learning,
            commands::delete_learning,
            commands::shortcut_problems,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hashtype");
}
