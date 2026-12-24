//! Where the library window was, remembered between runs.
//!
//! FoxCull always opened at 1280x820 on the primary screen, so using it on the
//! big monitor meant dragging and maximising it there on every launch. The
//! last normal position and size, and whether it was maximised, now live in
//! `window-state.json` beside `config.json` (per machine, not per drive).
//!
//! Everything here is in PHYSICAL pixels: with a 100 % laptop panel beside a
//! 150 % monitor there is no single logical coordinate space to store.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Saved {
    pub main: Option<Placement>,
    /// The screen the second-screen viewer was last on (`second_screen::key`).
    pub viewer_screen: Option<String>,
    /// Edit and the library while Edit is open, for each set of screens.
    #[serde(default)]
    pub edit: BTreeMap<String, crate::edit_screens::Places>,
}

static STATE: Mutex<Saved> = Mutex::new(Saved { main: None, viewer_screen: None, edit: BTreeMap::new() });

fn file(data_root: &Path) -> PathBuf {
    data_root.join("window-state.json")
}

fn data_root(app: &AppHandle) -> Option<PathBuf> {
    app.try_state::<crate::commands::AppState>().map(|s| s.data_root.clone())
}

pub fn save(app: &AppHandle) {
    if let (Some(root), Ok(json)) = (data_root(app), serde_json::to_string_pretty(&*STATE.lock())) {
        let _ = std::fs::write(file(&root), json);
    }
}

pub fn viewer_screen() -> Option<String> {
    STATE.lock().viewer_screen.clone()
}
pub fn set_viewer_screen(app: &AppHandle, key: String) {
    STATE.lock().viewer_screen = Some(key);
    save(app);
}

pub fn edit_places(screens: &str) -> Option<crate::edit_screens::Places> {
    STATE.lock().edit.get(screens).copied()
}
pub fn set_edit_places(app: &AppHandle, screens: String, p: crate::edit_screens::Places) {
    if STATE.lock().edit.insert(screens, p) != Some(p) {
        save(app);
    }
}

/// How much of `p` lies on a screen, 0..=1. A saved place whose screen has
/// been unplugged scores 0 and is ignored.
pub(crate) fn share_on(p: &Placement, x: i32, y: i32, w: u32, h: u32) -> f64 {
    let ix = (p.x + p.w as i32).min(x + w as i32) - p.x.max(x);
    let iy = (p.y + p.h as i32).min(y + h as i32) - p.y.max(y);
    if ix <= 0 || iy <= 0 || p.w == 0 || p.h == 0 {
        return 0.0;
    }
    (ix as f64 * iy as f64) / (p.w as f64 * p.h as f64)
}

/// The window's place right now, or `None` while it is minimised or full
/// screen (neither is a place to come back to).
pub fn current(win: &WebviewWindow) -> Option<Placement> {
    if win.is_minimized().unwrap_or(false) || win.is_fullscreen().unwrap_or(false) {
        return None;
    }
    let pos = win.outer_position().ok()?;
    let size = win.inner_size().ok()?;
    if size.width < 200 || size.height < 200 {
        return None;
    }
    Some(Placement { x: pos.x, y: pos.y, w: size.width, h: size.height, maximized: win.is_maximized().unwrap_or(false) })
}

/// Put a window at `p`. Moving first matters: crossing to a screen of another
/// scale makes Windows resize the window, so the size has to come second.
pub fn apply(win: &WebviewWindow, p: &Placement) {
    let _ = win.set_fullscreen(false);
    let _ = win.unminimize();
    let _ = win.unmaximize();
    let _ = win.set_position(PhysicalPosition::new(p.x, p.y));
    let _ = win.set_size(PhysicalSize::new(p.w, p.h));
    if p.maximized {
        let _ = win.maximize();
    }
}

/// A window centred on `m`, taking `share` of its work area but never less
/// than `min` (logical) where that fits.
pub fn centred(m: &Monitor, share: f64, min: (f64, f64)) -> Placement {
    let a = m.work_area();
    let s = m.scale_factor();
    let fit = |len: u32, min: f64| ((len as f64 * share).max(min * s)).min(len as f64 * 0.98) as u32;
    let (w, h) = (fit(a.size.width, min.0), fit(a.size.height, min.1));
    Placement {
        x: a.position.x + (a.size.width.saturating_sub(w) / 2) as i32,
        y: a.position.y + (a.size.height.saturating_sub(h) / 2) as i32,
        w,
        h,
        maximized: false,
    }
}

/// The library moved or changed size: remember it. A maximised window keeps
/// its last normal size (that is what un-maximising should give back) but
/// follows to the screen it is maximised on.
pub fn note(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let Some(now) = current(&win) else { return };
    let mut st = STATE.lock();
    st.main = Some(keeping_normal(st.main, now));
}
pub fn keeping_normal(last: Option<Placement>, now: Placement) -> Placement {
    if !now.maximized {
        return now;
    }
    let normal = last.filter(|p| share_on(p, now.x, now.y, now.w, now.h) > 0.5);
    Placement { maximized: true, ..normal.unwrap_or(now) }
}

/// At launch: back to where it was, or a size that suits the screen it opens
/// on when there is nothing (or nowhere) to go back to.
pub fn restore(app: &AppHandle) {
    if let Some(saved) = data_root(app)
        .and_then(|r| std::fs::read_to_string(file(&r)).ok())
        .and_then(|s| serde_json::from_str::<Saved>(&s).ok())
    {
        *STATE.lock() = saved;
    }
    let Some(win) = app.get_webview_window("main") else { return };
    let screens = win.available_monitors().unwrap_or_default();
    let place = STATE.lock().main.filter(|p| {
        screens.iter().any(|m| {
            let (o, s) = (m.position(), m.size());
            share_on(p, o.x, o.y, s.width, s.height) > 0.3
        })
    });
    match place {
        Some(p) => apply(&win, &p),
        None => {
            let here = win.current_monitor().ok().flatten().or(win.primary_monitor().ok().flatten());
            if let Some(m) = here {
                apply(&win, &centred(&m, 0.86, (1280.0, 820.0)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: (i32, i32, u32, u32) = (0, 0, 1920, 1080);
    const DELL: (i32, i32, u32, u32) = (1920, -681, 3840, 2160);
    fn on(p: &Placement, s: (i32, i32, u32, u32)) -> f64 {
        share_on(p, s.0, s.1, s.2, s.3)
    }

    #[test]
    fn a_place_belongs_to_the_screen_it_covers() {
        let p = Placement { x: 2300, y: -500, w: 2800, h: 1700, maximized: false };
        assert_eq!(on(&p, LAPTOP), 0.0);
        assert!(on(&p, DELL) > 0.99);
    }

    #[test]
    fn an_unplugged_screen_leaves_nowhere_to_restore_to() {
        // Saved on the Dell; only the laptop is connected at the next launch.
        let p = Placement { x: 2300, y: -500, w: 2800, h: 1700, maximized: true };
        assert!(on(&p, LAPTOP) <= 0.3);
    }

    #[test]
    fn old_files_without_new_fields_still_load() {
        let s: Saved = serde_json::from_str(r#"{"main":{"x":1,"y":2,"w":3,"h":4}}"#).unwrap();
        assert!(!s.main.unwrap().maximized);
        assert!(s.viewer_screen.is_none());
    }
}
