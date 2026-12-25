//! The two windows: `main`, and `pill`, the small bar at the bottom of the screen.

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewWindow};

pub const MAIN: &str = "main";
pub const PILL: &str = "pill";

/// Between the bar and the bottom of the screen, in points.
const MARGIN: f64 = 28.0;

pub fn open_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window(MAIN) {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

/// Shows the bar if it is hidden. It never takes the keyboard from the app you write in.
pub fn show_pill(app: &AppHandle) {
    let Some(pill) = app.get_webview_window(PILL) else {
        return;
    };
    if !pill.is_visible().unwrap_or(false) {
        let _ = pill.show();
        place(&pill);
    }
}

fn place(pill: &WebviewWindow) {
    // A hidden window is on no screen: take the main one.
    let current = pill.current_monitor().ok().flatten();
    let Some(screen) = current.or_else(|| pill.primary_monitor().ok().flatten()) else {
        return;
    };
    let Ok(size) = pill.outer_size() else { return };
    let (at, room) = (screen.position(), screen.size());
    let margin = (MARGIN * screen.scale_factor()) as i32;
    let x = at.x + (room.width as i32 - size.width as i32) / 2;
    let y = at.y + room.height as i32 - size.height as i32 - margin;
    let _ = pill.set_position(PhysicalPosition::new(x, y));
}
