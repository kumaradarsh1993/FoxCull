//! Where the Edit window goes, and what happens to the library when it comes.
//!
//! Two screens: Edit fills the bigger one, and the library moves to the other
//! if it was in the way. One screen: Edit fills it, over the library (Ctrl+Tab
//! goes back and forth). Where they end up is remembered for each set of
//! connected screens, so the desk and the laptop on its own don't overwrite one
//! another. Nothing here runs while both windows are up: they are placed once,
//! when Edit opens, and are the owner's from then on.

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Monitor, WebviewWindow};

use crate::window_state::{self, share_on, Placement};

pub const LABEL: &str = "edit";

/// Both windows, as they were when Edit was last open on these screens.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Places {
    pub edit: Placement,
    pub library: Option<Placement>,
}

/// The library was moved to make room.
struct Moved {
    before: Placement,
    put: Option<Placement>,
    at: Instant,
}
static MOVED: Mutex<Option<Moved>> = Mutex::new(None);

#[derive(Clone, Debug)]
struct Screen {
    key: String,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    /// Without the taskbar.
    work: (i32, i32, u32, u32),
}
impl Screen {
    fn of(m: &Monitor) -> Self {
        let (p, s, a) = (m.position(), m.size(), m.work_area());
        Self {
            key: format!("{}x{}@{},{}", s.width, s.height, p.x, p.y),
            x: p.x,
            y: p.y,
            w: s.width,
            h: s.height,
            work: (a.position.x, a.position.y, a.size.width, a.size.height),
        }
    }
    fn area(&self) -> u64 {
        self.w as u64 * self.h as u64
    }
    fn share(&self, p: &Placement) -> f64 {
        share_on(p, self.x, self.y, self.w, self.h)
    }
    /// Filling this screen, with a normal size to come back to.
    fn filled(&self) -> Placement {
        let (x, y, w, h) = self.work;
        let (nw, nh) = ((w as f64 * 0.8) as u32, (h as f64 * 0.86) as u32);
        Placement { x: x + ((w - nw) / 2) as i32, y: y + ((h - nh) / 2) as i32, w: nw, h: nh, maximized: true }
    }
}

fn screens(win: &WebviewWindow) -> Vec<Screen> {
    win.available_monitors().unwrap_or_default().iter().map(Screen::of).collect()
}
/// These screens, however Windows lists them today.
fn set_key(s: &[Screen]) -> String {
    let mut k: Vec<&str> = s.iter().map(|s| s.key.as_str()).collect();
    k.sort_unstable();
    k.join(" + ")
}
/// The screen a window is on, if it is mostly on any.
fn home(s: &[Screen], p: &Placement) -> Option<usize> {
    (0..s.len()).max_by(|&a, &b| s[a].share(p).total_cmp(&s[b].share(p))).filter(|&i| s[i].share(p) > 0.3)
}
fn biggest(s: &[Screen], but: Option<usize>) -> Option<usize> {
    (0..s.len()).filter(|&i| Some(i) != but).max_by_key(|&i| (s[i].area(), std::cmp::Reverse(i)))
}

struct Plan {
    edit: Placement,
    /// Where the library has to go. `None` = it stays.
    library: Option<Placement>,
}
fn arrange(s: &[Screen], library: Option<&Placement>, saved: Option<&Places>) -> Option<Plan> {
    let last = saved.filter(|p| home(s, &p.edit).is_some());
    let edit = match last {
        Some(p) => p.edit,
        None => s[biggest(s, None)?].filled(),
    };
    let on = home(s, &edit);
    let old = last.and_then(|p| p.library);
    // They shared a screen last time (side by side, say): that was a choice.
    let shared = old.is_some_and(|l| home(s, &l) == on);
    let in_the_way = library.is_some_and(|l| home(s, l) == on);
    let library = match biggest(s, on) {
        Some(other) if in_the_way && !shared => Some(old.filter(|l| home(s, l).is_some()).unwrap_or_else(|| s[other].filled())),
        _ => None,
    };
    Some(Plan { edit, library })
}

/// A window nobody can reach (its screen was unplugged) or that no longer fits:
/// where to put it instead.
fn rescue_to(s: &[Screen], p: &Placement) -> Option<Placement> {
    let seen: f64 = s.iter().map(|m| m.share(p)).sum();
    // The bar at the top is what a window is dragged and closed by.
    let grip = Placement { h: 40, ..*p };
    let held: f64 = s.iter().map(|m| m.share(&grip)).sum();
    if seen > 0.5 && held > 0.3 {
        return None;
    }
    let to = home(s, p).or_else(|| biggest(s, None))?;
    Some(Placement { maximized: p.maximized, ..s[to].filled() })
}

/// Edit was just built and isn't on show yet.
pub fn place(app: &AppHandle, win: &WebviewWindow) {
    let Some(main) = app.get_webview_window("main") else { return };
    close_viewer(app);
    let s = screens(&main);
    let library = window_state::current(&main);
    let saved = window_state::edit_places(&set_key(&s));
    let Some(plan) = arrange(&s, library.as_ref(), saved.as_ref()) else { return };
    crate::log::line(&format!("EDIT opens at {:?}, library {:?} -> {:?}, screens {}", plan.edit, library, plan.library, set_key(&s)));
    if let (Some(to), Some(before)) = (plan.library, library) {
        *MOVED.lock() = Some(Moved { before, put: None, at: Instant::now() });
        window_state::apply(&main, &to);
    }
    window_state::apply(win, &plan.edit);
}

/// The second-screen viewer has the screen Edit wants, and shows what the
/// library is on: it makes way. The library goes back to its place first.
fn close_viewer(app: &AppHandle) {
    let Some(v) = app.get_webview_window(crate::second_screen::LABEL) else { return };
    let _ = v.close();
    for _ in 0..40 {
        if app.get_webview_window(crate::second_screen::LABEL).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    std::thread::sleep(Duration::from_millis(120));
}

fn near(a: &Placement, b: &Placement) -> bool {
    a.maximized == b.maximized && (a.x - b.x).abs() < 12 && (a.y - b.y).abs() < 12 && a.w.abs_diff(b.w) < 24 && a.h.abs_diff(b.h) < 24
}

/// The library moved or changed size. True = that was us making room, which
/// isn't a place to remember. The first move of the owner's own ends it.
pub fn made_room(app: &AppHandle) -> bool {
    let mut m = MOVED.lock();
    let Some(s) = m.as_mut() else { return false };
    let Some(now) = app.get_webview_window("main").and_then(|w| window_state::current(&w)) else { return true };
    // Crossing to a screen of another scale arrives in several steps.
    if s.put.is_none() || s.at.elapsed() < Duration::from_millis(1500) {
        s.put = Some(now);
        return true;
    }
    if s.put.is_some_and(|p| near(&p, &now)) {
        return true;
    }
    *m = None;
    false
}

/// Remember both places for these screens. Called when Edit loses focus, closes
/// or the app ends: often enough, and never in the middle of a drag.
pub fn note(app: &AppHandle) {
    let (Some(win), Some(main)) = (app.get_webview_window(LABEL), app.get_webview_window("main")) else { return };
    // A window being built already says it lost focus, before it is placed.
    if !win.is_visible().unwrap_or(false) {
        return;
    }
    let Some(now) = window_state::current(&win) else { return };
    let set = set_key(&screens(&main));
    let old = window_state::edit_places(&set);
    window_state::set_edit_places(
        app,
        set,
        Places {
            edit: window_state::keeping_normal(old.map(|o| o.edit), now),
            library: window_state::current(&main).map(|l| window_state::keeping_normal(old.and_then(|o| o.library), l)).or(old.and_then(|o| o.library)),
        },
    );
}

/// Edit is gone: the library goes back to where it was, unless it has been moved
/// since or that place is gone.
pub fn ended(app: &AppHandle) {
    let Some(m) = MOVED.lock().take() else { return };
    let Some(main) = app.get_webview_window("main") else { return };
    let still = window_state::current(&main).zip(m.put).is_some_and(|(now, put)| near(&now, &put));
    if still && home(&screens(&main), &m.before).is_some() {
        window_state::apply(&main, &m.before);
    }
}

/// A window came to the front: make sure it can be seen.
pub fn rescue(win: &WebviewWindow) {
    if let Some(to) = window_state::current(win).and_then(|p| rescue_to(&screens(win), &p)) {
        crate::log::line(&format!("WINDOW {} was off the screen, moved", win.label()));
        window_state::apply(win, &to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, w: u32, h: u32) -> Screen {
        Screen { key: format!("{w}x{h}@{x},{y}"), x, y, w, h, work: (x, y, w, h - 48) }
    }
    fn laptop() -> Screen {
        screen(0, 0, 1920, 1080)
    }
    fn dell() -> Screen {
        screen(1920, -681, 3840, 2160)
    }
    fn at(x: i32, y: i32, w: u32, h: u32) -> Placement {
        Placement { x, y, w, h, maximized: false }
    }
    fn on(s: &[Screen], p: &Placement) -> Option<usize> {
        home(s, p)
    }

    #[test]
    fn edit_takes_the_big_screen_and_the_library_the_other() {
        let s = [laptop(), dell()];
        let p = arrange(&s, Some(&at(2300, -500, 2800, 1700)), None).unwrap();
        assert_eq!((on(&s, &p.edit), p.edit.maximized), (Some(1), true));
        assert_eq!(on(&s, &p.library.unwrap()), Some(0));
        // Already out of the way: it stays exactly where it is.
        assert!(arrange(&s, Some(&at(100, 100, 1280, 820)), None).unwrap().library.is_none());
        // Minimised: nothing to move.
        assert!(arrange(&s, None, None).unwrap().library.is_none());
    }

    #[test]
    fn one_screen_has_edit_over_the_library() {
        let p = arrange(&[laptop()], Some(&at(100, 100, 1280, 820)), None).unwrap();
        assert!(p.edit.maximized && p.library.is_none());
        assert!(p.edit.w < 1920 && p.edit.h < 1080);
        assert!(arrange(&[], None, None).is_none());
    }

    #[test]
    fn where_the_owner_put_them_wins() {
        let s = [laptop(), dell()];
        let mine = Places { edit: Placement { maximized: true, ..at(100, 50, 1500, 900) }, library: Some(at(2000, -600, 3000, 1800)) };
        let p = arrange(&s, Some(&at(100, 100, 1280, 820)), Some(&mine)).unwrap();
        assert_eq!(p.edit, mine.edit);
        assert_eq!(p.library, mine.library);
        // Side by side on the big one: both stay there.
        let side = Places { edit: at(3840, -681, 1920, 2112), library: Some(at(1920, -681, 1920, 2112)) };
        let p = arrange(&s, Some(&at(2300, -500, 2800, 1700)), Some(&side)).unwrap();
        assert_eq!(p.edit, side.edit);
        assert!(p.library.is_none());
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_not_used() {
        let mine = Places { edit: at(2300, -500, 2800, 1700), library: None };
        let p = arrange(&[laptop()], None, Some(&mine)).unwrap();
        assert_eq!(on(&[laptop()], &p.edit), Some(0));
    }

    #[test]
    fn a_window_left_behind_by_a_screen_is_brought_back() {
        let s = [laptop()];
        assert!(rescue_to(&s, &at(100, 100, 1280, 820)).is_none());
        assert!(rescue_to(&s, &Placement { maximized: true, ..at(-8, -8, 1936, 1048) }).is_none());
        // Half over the edge on purpose, bar still in reach: leave it.
        assert!(rescue_to(&s, &at(900, 100, 1280, 820)).is_none());
        let to = rescue_to(&s, &at(2300, -500, 2800, 1700)).unwrap();
        assert_eq!(on(&s, &to), Some(0));
        // Dropped onto the laptop at its old size, its bar above the top edge.
        let to = rescue_to(&s, &at(0, -300, 1900, 1200)).unwrap();
        assert!(to.y >= 0 && to.h <= 1080);
    }

    #[test]
    fn the_same_screens_are_one_set_in_any_order() {
        assert_eq!(set_key(&[laptop(), dell()]), set_key(&[dell(), laptop()]));
        assert_ne!(set_key(&[laptop()]), set_key(&[laptop(), dell()]));
    }
}
