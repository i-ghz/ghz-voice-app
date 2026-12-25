//! The icon in the menu bar.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, Result};

use crate::dictation::By;
use crate::{dictation, windows};

/// Only macOS turns the black drawing to white on a dark bar.
const ICON: &[u8] = if cfg!(target_os = "linux") {
    include_bytes!("../icons/32x32.png")
} else {
    include_bytes!("../icons/tray.png")
};

pub fn build(app: &App) -> Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open GHZ Voice")?,
            &item("dictate", "Start or Stop a Dictation")?,
            &item("copy", "Copy the Last Dictation")?,
            &item("bar", "Show the Bar")?,
            &item("quit", "Quit GHZ Voice")?,
        ],
    )?;
    TrayIconBuilder::new()
        .icon(Image::from_bytes(ICON)?)
        .icon_as_template(true) // black or white, like the rest of the menu bar
        .tooltip("GHZ Voice")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => windows::open_main(app),
            "dictate" => dictation::toggle(app, By::Click),
            "copy" => dictation::copy_last(app),
            "bar" => windows::show_pill(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}
