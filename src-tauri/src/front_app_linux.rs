//! Linux: the app the person writes in. X11 says it, with `xdotool`, and so do Sway and Hyprland,
//! with their own programs. GNOME and KDE hide it on Wayland: the text then goes where the cursor
//! is.

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;

use crate::tools_linux::{is_wayland, run};

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// The window and the program, like "73400323:thunderbird".
    pub id: String,
    pub name: String,
}

#[derive(Clone, Default)]
pub struct FrontApps {
    last_other: Arc<Mutex<Option<App>>>,
}

impl FrontApps {
    pub fn watch(&self) {
        self.now();
    }

    /// The app in front. `None` for this one, and on GNOME and KDE with Wayland.
    pub fn now(&self) -> Option<App> {
        let app = front()?;
        *self.last_other.lock() = Some(app.clone());
        Some(app)
    }

    /// The app in front, or the last one seen before this one.
    pub fn last_other(&self) -> Option<App> {
        self.now().or_else(|| self.last_other.lock().clone())
    }
}

/// Who can say which window is in front, and bring one back.
#[derive(Clone, Copy, PartialEq)]
enum Desktop {
    X11,
    Sway,
    Hyprland,
    /// GNOME and KDE on Wayland: no app can know.
    Hidden,
}

fn desktop() -> Desktop {
    let has = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    match () {
        () if !is_wayland() => Desktop::X11,
        () if has("HYPRLAND_INSTANCE_SIGNATURE") => Desktop::Hyprland,
        () if has("SWAYSOCK") => Desktop::Sway,
        () => Desktop::Hidden,
    }
}

#[derive(Debug, PartialEq)]
struct Window {
    /// Without ":", which ends it in `App::id`.
    id: String,
    process: u32,
    name: String,
}

fn front_window() -> Option<Window> {
    let ask = |program: &str, args: &[&str]| {
        let output = run(program, args, None).ok()?;
        output.ok.then_some(output.stdout)
    };
    match desktop() {
        Desktop::X11 => {
            let id = active_window()?;
            let process = ask("xdotool", &["getwindowpid", &id])?;
            let process: u32 = String::from_utf8(process).ok()?.trim().parse().ok()?;
            let name = std::fs::read_to_string(format!("/proc/{process}/comm")).ok()?;
            let name = name.trim().to_owned();
            Some(Window { id, process, name })
        }
        Desktop::Sway => focused_in_sway(&json(&ask("swaymsg", &["-r", "-t", "get_tree"])?)?),
        Desktop::Hyprland => focused_in_hyprland(&json(&ask("hyprctl", &["-j", "activewindow"])?)?),
        Desktop::Hidden => None,
    }
}

fn active_window() -> Option<String> {
    if desktop() != Desktop::X11 {
        return Some(front_window()?.id);
    }
    let output = run("xdotool", &["getactivewindow"], None).ok()?;
    let window = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.ok && !window.is_empty()).then_some(window)
}

fn json(text: &[u8]) -> Option<Value> {
    serde_json::from_slice(text).ok()
}

/// A tree of screens, workspaces and windows. Only a window has a process.
fn focused_in_sway(node: &Value) -> Option<Window> {
    if let (Some(true), Some(process)) = (node["focused"].as_bool(), node["pid"].as_u64()) {
        // An old X11 app has a class and no `app_id`.
        let name = node["app_id"].as_str();
        let name = name.or_else(|| node["window_properties"]["class"].as_str());
        return Some(Window {
            id: node["id"].as_u64()?.to_string(),
            process: u32::try_from(process).ok()?,
            name: name.unwrap_or_default().to_owned(),
        });
    }
    ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|list| node[*list].as_array())
        .flatten()
        .find_map(focused_in_sway)
}

fn focused_in_hyprland(window: &Value) -> Option<Window> {
    Some(Window {
        id: window["address"].as_str()?.to_owned(),
        process: u32::try_from(window["pid"].as_u64()?).ok()?,
        name: window["class"].as_str()?.to_owned(),
    })
}

/// The app in front now. `None` for this one, or when the desktop does not say it.
pub fn front() -> Option<App> {
    let Window { id, process, name } = front_window()?;
    (process != std::process::id()).then(|| App {
        id: format!("{id}:{name}"),
        name,
    })
}

/// Linux does not say it: the cursor can be anywhere.
pub fn touched_since(_at: Instant) -> bool {
    true
}

/// Puts the app back in front if it is not there any more, and says if it is there. Without an
/// app, the text goes where the cursor is.
pub fn bring_back(app: Option<&App>) -> bool {
    let Some((window, _)) = app.and_then(|app| app.id.split_once(':')) else {
        std::thread::sleep(Duration::from_millis(200));
        return true;
    };
    let is_there = || active_window().is_some_and(|now| now == window);
    if is_there() {
        return true;
    }
    let _ = match desktop() {
        Desktop::X11 => run("xdotool", &["windowactivate", window], None),
        Desktop::Sway => run("swaymsg", &[&format!("[con_id={window}]"), "focus"], None),
        Desktop::Hyprland => {
            let window = format!("address:{window}");
            run("hyprctl", &["dispatch", "focuswindow", &window], None)
        }
        Desktop::Hidden => return true,
    };
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(50));
        if is_there() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_window_in_front_is_found_in_what_sway_says() {
        let window = |id: u32, focused: bool| json!({"id": id, "pid": 70 + id, "app_id": "foot", "focused": focused, "nodes": []});
        let old = json!({"id": 9, "pid": 79, "app_id": null, "focused": true,
            "window_properties": {"class": "XTerm"}});
        let tree = |windows: Value, floating: Value| {
            json!({"id": 1, "focused": false, "nodes": [
                {"id": 2, "type": "workspace", "focused": false, "nodes": windows, "floating_nodes": floating}]})
        };
        let found = focused_in_sway(&tree(json!([window(3, false), window(4, true)]), json!([])));
        let found = found.unwrap();
        assert_eq!((found.id.as_str(), found.process), ("4", 74));
        assert_eq!(found.name, "foot");
        let found = focused_in_sway(&tree(json!([window(3, false)]), json!([old])));
        assert_eq!(found.unwrap().name, "XTerm");
        // An empty workspace has the focus itself.
        let empty = json!({"id": 1, "focused": true, "nodes": []});
        assert_eq!(focused_in_sway(&empty), None);
    }

    #[test]
    fn the_window_in_front_is_found_in_what_hyprland_says() {
        let window = json!({"address": "0x5a", "pid": 12, "class": "kitty", "title": "x"});
        let found = focused_in_hyprland(&window).unwrap();
        assert_eq!((found.id.as_str(), found.name.as_str()), ("0x5a", "kitty"));
        assert_eq!(focused_in_hyprland(&json!({})), None);
    }
}
