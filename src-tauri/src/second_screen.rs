//! Second screen: the photo or video fills one monitor while the library stays
//! on the other.
//!
//! The viewer is one more window of the same app (label `viewer`). What it
//! shows is decided by the library, which sends it the active item; this file
//! only owns WHERE the two windows are: opening across two screens, swapping
//! them, and putting everything back.
//!
//! With one screen connected it opens as an ordinary window to place by hand.

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Monitor, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::window_state::{self, Placement};

pub const LABEL: &str = "viewer";

struct Session {
    /// Where the library was, if opening the viewer moved it to another screen.
    main_before: Option<Placement>,
    /// The two windows are on two screens (so losing one ends the mode).
    across: bool,
}
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ViewerInfo {
    pub open: bool,
    /// How many screens are connected.
    pub screens: usize,
    pub fullscreen: bool,
    /// The viewer's screen, in real pixels.
    pub width: u32,
    pub height: u32,
}

/// A screen's identity: its size and place in the desktop. (Windows' own names,
/// `\\.\DISPLAY5`, change when a cable is replugged.)
fn key(m: &Monitor) -> String {
    format!("{}x{}@{},{}", m.size().width, m.size().height, m.position().x, m.position().y)
}
fn area(m: &Monitor) -> u64 {
    m.size().width as u64 * m.size().height as u64
}

/// Which screen the picture goes on: the one it was on last time if that is
/// still connected, else the biggest.
fn pick(keys: &[(String, u64)], last: Option<&str>) -> Option<usize> {
    if let Some(i) = keys.iter().position(|(k, _)| Some(k.as_str()) == last) {
        return Some(i);
    }
    (0..keys.len()).max_by_key(|&i| (keys[i].1, std::cmp::Reverse(i)))
}

fn info(app: &AppHandle) -> ViewerInfo {
    let screens = app.available_monitors().map(|m| m.len()).unwrap_or(1);
    let Some(win) = app.get_webview_window(LABEL) else {
        return ViewerInfo { screens, ..Default::default() };
    };
    let size = win.current_monitor().ok().flatten().map(|m| *m.size()).unwrap_or_default();
    ViewerInfo {
        open: true,
        screens,
        fullscreen: win.is_fullscreen().unwrap_or(false),
        width: size.width,
        height: size.height,
    }
}

/// Fill `m` with the viewer. The window gets a sensible normal size there
/// first, so leaving full screen gives a window and not a sliver.
fn fill(win: &WebviewWindow, m: &Monitor) {
    window_state::apply(win, &window_state::centred(m, 0.7, (640.0, 420.0)));
    let _ = win.set_fullscreen(true);
}

/// Open the viewer. `async` is not optional: building a window inside a
/// synchronous command deadlocks WebView2 on Windows.
#[tauri::command]
pub async fn viewer_open(app: AppHandle) -> Result<ViewerInfo, String> {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.unminimize();
        let _ = win.show();
        return Ok(info(&app));
    }
    let main = app.get_webview_window("main").ok_or("the library window is closed")?;
    let screens = main.available_monitors().map_err(|e| e.to_string())?;
    let here = main.current_monitor().ok().flatten();

    let win = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
        .title("FoxCull: second screen")
        .inner_size(1100.0, 720.0)
        .min_inner_size(420.0, 300.0)
        .visible(false)
        .focused(false)
        .disable_drag_drop_handler()
        .background_color(tauri::window::Color(5, 6, 7, 255))
        .build()
        .map_err(|e| format!("couldn't open the second screen: {e}"))?;

    let mut session = Session { main_before: None, across: false };
    let keys: Vec<(String, u64)> = screens.iter().map(|m| (key(m), area(m))).collect();
    let last = window_state::viewer_screen();
    match pick(&keys, last.as_deref()) {
        Some(t) if screens.len() > 1 => {
            session.across = true;
            // The library is on the screen the picture wants: it moves to the
            // biggest of the others, and comes back when the mode ends.
            if here.as_ref().map(key).as_deref() == Some(keys[t].0.as_str()) {
                let other = (0..screens.len()).filter(|&i| i != t).max_by_key(|&i| keys[i].1).unwrap();
                session.main_before = window_state::current(&main);
                *SESSION.lock() = Some(session);
                move_library(&main, &screens[other]);
            } else {
                *SESSION.lock() = Some(session);
            }
            fill(&win, &screens[t]);
        }
        _ => {
            *SESSION.lock() = Some(session);
            if let Some(m) = here.as_ref().or(screens.first()) {
                window_state::apply(&win, &window_state::centred(m, 0.6, (640.0, 420.0)));
            }
        }
    }
    let _ = win.show();
    let _ = main.set_focus(); // the keyboard stays with the library
    Ok(info(&app))
}

fn move_library(main: &WebviewWindow, to: &Monitor) {
    window_state::apply(main, &Placement { maximized: true, ..window_state::centred(to, 0.86, (900.0, 600.0)) });
}

/// The picture and the library change places.
#[tauri::command]
pub async fn viewer_swap(app: AppHandle) -> Result<ViewerInfo, String> {
    let main = app.get_webview_window("main").ok_or("the library window is closed")?;
    let win = app.get_webview_window(LABEL).ok_or("the second screen is closed")?;
    let (Some(a), Some(b)) = (main.current_monitor().ok().flatten(), win.current_monitor().ok().flatten()) else {
        return Err("couldn't tell which screens they're on".into());
    };
    if key(&a) == key(&b) {
        return Err("Both windows are on the same screen.".into());
    }
    if let Some(s) = SESSION.lock().as_mut() {
        if s.main_before.is_none() {
            s.main_before = window_state::current(&main);
        }
        s.across = true;
    }
    let _ = win.set_fullscreen(false);
    move_library(&main, &b);
    fill(&win, &a);
    let _ = main.set_focus();
    window_state::set_viewer_screen(&app, key(&a));
    Ok(info(&app))
}

/// Full screen on or off (`None` flips it).
#[tauri::command]
pub async fn viewer_fullscreen(app: AppHandle, on: Option<bool>) -> Result<ViewerInfo, String> {
    let win = app.get_webview_window(LABEL).ok_or("the second screen is closed")?;
    let now = win.is_fullscreen().unwrap_or(false);
    win.set_fullscreen(on.unwrap_or(!now)).map_err(|e| e.to_string())?;
    Ok(info(&app))
}

#[tauri::command]
pub async fn viewer_close(app: AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.close();
    }
}

/// Asked every couple of seconds while the viewer is open. If its screen was
/// unplugged, Windows drops the full-screen picture on top of the library, so
/// the mode ends instead.
#[tauri::command]
pub async fn viewer_check(app: AppHandle) -> ViewerInfo {
    let now = info(&app);
    let across = SESSION.lock().as_ref().is_some_and(|s| s.across);
    if now.open && across && now.screens < 2 {
        if let Some(win) = app.get_webview_window(LABEL) {
            let _ = win.close();
        }
        return ViewerInfo { open: false, ..now };
    }
    now
}

/// The library's place shouldn't be remembered while this mode has moved it.
pub fn moved_the_library() -> bool {
    SESSION.lock().as_ref().is_some_and(|s| s.main_before.is_some())
}

/// The viewer is gone, however it was closed: put the library back and tell it.
pub fn ended(app: &AppHandle) {
    let before = SESSION.lock().take().and_then(|s| s.main_before);
    let Some(main) = app.get_webview_window("main") else { return };
    if let Some(p) = before {
        // Its old screen may be the one that was just unplugged.
        let still_there = main.available_monitors().unwrap_or_default().iter().any(|m| {
            let (o, s) = (m.position(), m.size());
            p.x + p.w as i32 / 2 >= o.x
                && p.x + (p.w as i32) / 2 < o.x + s.width as i32
                && p.y + p.h as i32 / 2 >= o.y
                && p.y + (p.h as i32) / 2 < o.y + s.height as i32
        });
        if still_there {
            window_state::apply(&main, &p);
        }
    }
    let _ = app.emit_to("main", "viewer-closed", ());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Vec<(String, u64)> {
        vec![("1920x1080@0,0".into(), 1920 * 1080), ("3840x2160@1920,-681".into(), 3840 * 2160)]
    }

    #[test]
    fn the_picture_goes_to_the_biggest_screen() {
        assert_eq!(pick(&two(), None), Some(1));
    }

    #[test]
    fn a_swap_is_remembered() {
        assert_eq!(pick(&two(), Some("1920x1080@0,0")), Some(0));
    }

    #[test]
    fn a_screen_that_is_gone_is_forgotten() {
        assert_eq!(pick(&two(), Some("2560x1440@-2560,0")), Some(1));
    }

    #[test]
    fn equal_screens_pick_the_first() {
        let same = vec![("a".to_string(), 10), ("b".to_string(), 10)];
        assert_eq!(pick(&same, None), Some(0));
    }
}
