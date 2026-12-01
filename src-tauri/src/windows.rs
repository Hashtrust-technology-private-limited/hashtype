//! Showing, hiding and placing the three windows.

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewWindow};

const MARGIN: f64 = 12.0;

fn place(window: &WebviewWindow, pos: impl Fn(f64, f64, f64, f64) -> (f64, f64)) {
    let Ok(Some(monitor)) = window.primary_monitor() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let area = monitor.size();
    let origin = monitor.position();
    let (x, y) = pos(
        area.width as f64,
        area.height as f64,
        size.width as f64,
        size.height as f64,
    );
    let _ = window.set_position(PhysicalPosition::new(
        origin.x as f64 + x,
        origin.y as f64 + y,
    ));
}

pub fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The todo panel sits at the top right of the screen, under the menu bar or tray.
pub fn toggle_todos(app: &AppHandle) {
    let Some(w) = app.get_webview_window("todos") else {
        return;
    };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    show_todos(app);
}

/// Opens the todo panel, or brings it forward if it is already open.
pub fn show_todos(app: &AppHandle) {
    let Some(w) = app.get_webview_window("todos") else {
        return;
    };
    let scale = w.scale_factor().unwrap_or(1.0);
    place(&w, |sw, _sh, ww, _wh| (sw - ww - MARGIN * scale, (MARGIN + 28.0) * scale));
    let _ = w.show();
    let _ = w.set_focus();
}

/// The pill sits at the bottom centre and never takes keyboard focus, so typing carries on
/// in whichever app the person was using.
pub fn show_pill(app: &AppHandle) {
    let Some(w) = app.get_webview_window("pill") else {
        return;
    };
    let scale = w.scale_factor().unwrap_or(1.0);
    place(&w, |sw, sh, ww, wh| ((sw - ww) / 2.0, sh - wh - 72.0 * scale));
    let _ = w.show();
}
