//! Is this a good moment? Faces works for days in the background, so it stands
//! aside whenever somebody wants the computer: a game or anything else working
//! the graphics card, a program filling the screen, a laptop on its battery, the
//! owner busy in FoxCull itself.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    Battery,
    FullScreen,
    /// Another program is using the graphics card.
    Graphics,
    /// Somebody is at the computer (or, when Faces may run beside other work,
    /// clicking around in FoxCull itself).
    Busy,
    /// Something heavy of FoxCull's own runs (an export, a merge).
    Export,
}

/// What the system says at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    pub battery: bool,
    pub full_screen: bool,
    /// Share of the graphics card other programs use, 0 to 100.
    pub graphics: f32,
    pub in_use: bool,
    pub export: bool,
}

/// Turns moments into waiting. A game has to work the card for ten seconds before
/// Faces stops for it (one that fills the screen stops it at once), and be gone for
/// half a minute before it goes on: menus and loading screens would have it jump in
/// and out.
#[derive(Default)]
pub struct Judge {
    busy_since: Option<f64>,
    quiet_since: Option<f64>,
    held: Option<Why>,
}

/// Share of the graphics card in other hands: busy from, quiet below. Two screens, a
/// browser and a film take 13 to 29 % of it (a card at rest runs slowly, so little
/// work looks like much); a game takes nearly all.
const BUSY: f32 = 50.0;
const QUIET: f32 = 35.0;
const BUSY_FOR: f64 = 10.0;
const QUIET_FOR: f64 = 30.0;

impl Judge {
    pub fn look(&mut self, n: Now, at: f64) -> Option<Why> {
        let graphics_held = self.held == Some(Why::Graphics);
        if n.graphics >= BUSY {
            self.busy_since.get_or_insert(at);
            self.quiet_since = None;
        } else if n.graphics < QUIET {
            self.busy_since = None;
            self.quiet_since.get_or_insert(at);
        }
        let graphics = if graphics_held {
            !self.quiet_since.is_some_and(|t| at - t >= QUIET_FOR)
        } else {
            n.graphics >= BUSY && self.busy_since.is_some_and(|t| at - t >= BUSY_FOR)
        };
        self.held = if n.battery {
            Some(Why::Battery)
        } else if n.full_screen {
            Some(Why::FullScreen)
        } else if graphics {
            Some(Why::Graphics)
        } else if n.export {
            Some(Why::Export)
        } else if n.in_use {
            Some(Why::Busy)
        } else {
            None
        };
        self.held
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[repr(C)]
    struct Power {
        ac: u8,
        rest: [u8; 11],
    }
    #[repr(C)]
    struct LastInput {
        size: u32,
        time: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(p: *mut Power) -> i32;
        fn GetTickCount() -> u32;
        fn GetCurrentThread() -> *mut c_void;
        fn SetThreadPriority(t: *mut c_void, p: i32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetLastInputInfo(p: *mut LastInput) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(w: *mut c_void, pid: *mut u32) -> u32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryUserNotificationState(state: *mut i32) -> i32;
    }
    #[link(name = "pdh")]
    extern "system" {
        fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut *mut c_void) -> u32;
        fn PdhAddEnglishCounterW(q: *mut c_void, path: *const u16, user: usize, c: *mut *mut c_void) -> u32;
        fn PdhCollectQueryData(q: *mut c_void) -> u32;
        fn PdhGetFormattedCounterArrayW(c: *mut c_void, fmt: u32, size: *mut u32, n: *mut u32, items: *mut Item) -> u32;
        fn PdhCloseQuery(q: *mut c_void) -> u32;
    }
    #[repr(C)]
    struct Item {
        name: *const u16,
        status: u32,
        _pad: u32,
        value: f64,
    }

    pub fn on_battery() -> bool {
        let mut p = Power { ac: 255, rest: [0; 11] };
        unsafe { GetSystemPowerStatus(&mut p) != 0 && p.ac == 0 }
    }

    fn front_is_ours() -> bool {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        pid == std::process::id()
    }

    pub fn full_screen() -> bool {
        const BUSY: i32 = 2;
        const D3D: i32 = 3;
        const PRESENTING: i32 = 4;
        let mut s = 0;
        let ok = unsafe { SHQueryUserNotificationState(&mut s) } == 0;
        ok && matches!(s, BUSY | D3D | PRESENTING) && !front_is_ours()
    }

    /// Seconds since the last key or mouse movement, and whether FoxCull is the
    /// program in front.
    pub fn idle() -> (f32, bool) {
        let mut l = LastInput { size: 8, time: 0 };
        let ms = unsafe {
            if GetLastInputInfo(&mut l) == 0 {
                return (f32::MAX, false);
            }
            GetTickCount().wrapping_sub(l.time)
        };
        (ms as f32 / 1000.0, front_is_ours())
    }

    /// The calling thread gives way to everything else, with its disk reads too.
    pub fn step_back() {
        const THREAD_MODE_BACKGROUND_BEGIN: i32 = 0x10000;
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    }

    /// Windows' own per-process counters of the graphics card.
    pub struct Graphics {
        query: *mut c_void,
        counter: *mut c_void,
    }
    unsafe impl Send for Graphics {}

    impl Graphics {
        pub fn new() -> Option<Graphics> {
            let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage\0".encode_utf16().collect();
            let (mut query, mut counter) = (std::ptr::null_mut(), std::ptr::null_mut());
            unsafe {
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }
                if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                    PdhCloseQuery(query);
                    return None;
                }
                PdhCollectQueryData(query);
            }
            Some(Graphics { query, counter })
        }

        /// What the other programs use of it since the last look, in percent.
        pub fn others(&mut self) -> f32 {
            const DOUBLE: u32 = 0x200;
            let ours = format!("pid_{}_", std::process::id());
            let mut sum = 0.0;
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return 0.0;
                }
                let (mut size, mut n) = (0u32, 0u32);
                PdhGetFormattedCounterArrayW(self.counter, DOUBLE, &mut size, &mut n, std::ptr::null_mut());
                if size == 0 {
                    return 0.0;
                }
                // u64s, so that the records are aligned; the names lie behind them.
                let mut buf = vec![0u64; size as usize / 8 + 1];
                let items = buf.as_mut_ptr() as *mut Item;
                if PdhGetFormattedCounterArrayW(self.counter, DOUBLE, &mut size, &mut n, items) != 0 {
                    return 0.0;
                }
                for i in 0..n as usize {
                    let it = &*items.add(i);
                    // 0 and 1: a valid number.
                    if it.status > 1 || it.name.is_null() || !it.value.is_finite() {
                        continue;
                    }
                    let len = (0..260).take_while(|k| *it.name.add(*k) != 0).count();
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.name, len));
                    let drawing = name.ends_with("engtype_3D") || name.contains("engtype_Compute") || name.contains("engtype_Cuda");
                    if drawing && !name.starts_with(&ours) {
                        sum += it.value;
                    }
                }
            }
            sum as f32
        }
    }

    impl Drop for Graphics {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

#[cfg(not(windows))]
mod sys {
    /// `pmset` names the power source in its first line.
    pub fn on_battery() -> bool {
        #[cfg(target_os = "macos")]
        {
            let out = std::process::Command::new("pmset").args(["-g", "batt"]).output();
            out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Battery Power"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") else { return false };
            rd.flatten().any(|e| std::fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "Discharging"))
        }
    }
    pub fn full_screen() -> bool {
        false
    }
    #[cfg(target_os = "macos")]
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(source: i32, kind: u32) -> f64;
    }
    pub fn idle() -> (f32, bool) {
        #[cfg(target_os = "macos")]
        {
            const THIS_LOGIN: i32 = 0;
            const ANY_INPUT: u32 = u32::MAX;
            (unsafe { CGEventSourceSecondsSinceLastEventType(THIS_LOGIN, ANY_INPUT) } as f32, false)
        }
        #[cfg(not(target_os = "macos"))]
        (f32::MAX, false)
    }
    pub fn step_back() {
        #[cfg(target_os = "macos")]
        unsafe {
            // The system's own "background" class: slow cores, last in the queue.
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0);
        }
    }
    pub struct Graphics;
    impl Graphics {
        pub fn new() -> Option<Graphics> {
            None
        }
        pub fn others(&mut self) -> f32 {
            0.0
        }
    }
}

pub use sys::step_back;

/// Looks at the system every few seconds and remembers the answer.
pub struct Watch {
    judge: Judge,
    graphics: Option<sys::Graphics>,
    start: std::time::Instant,
    last: Option<std::time::Instant>,
    battery_at: Option<std::time::Instant>,
    now: Now,
    held: Option<Why>,
    pub beside: Beside,
}

/// What Faces may run beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// Nobody at the computer for two minutes.
    Nobody,
    /// Somebody working, as long as it isn't in FoxCull this moment.
    Work,
    /// Anything but games (a run started by hand from the command line).
    Everything,
}
const AWAY: f32 = 120.0;

impl Watch {
    pub fn new() -> Watch {
        Watch {
            judge: Judge::default(),
            graphics: sys::Graphics::new(),
            start: std::time::Instant::now(),
            last: None,
            battery_at: None,
            now: Now::default(),
            held: None,
            beside: Beside::Nobody,
        }
    }

    /// The reason to wait, if there is one. Cheap: asks the system at most
    /// every two seconds (typing, once a second).
    pub fn hold(&mut self, export: bool) -> Option<Why> {
        let due = |at: Option<std::time::Instant>, s: f32| at.is_none_or(|t| t.elapsed().as_secs_f32() >= s);
        if !due(self.last, if self.held == Some(Why::Busy) { 0.5 } else { 2.0 }) {
            return self.held;
        }
        self.last = Some(std::time::Instant::now());
        if due(self.battery_at, 30.0) {
            self.battery_at = self.last;
            self.now.battery = sys::on_battery();
        }
        self.now.full_screen = sys::full_screen();
        let (idle, ours) = sys::idle();
        self.now.in_use = match self.beside {
            Beside::Nobody => idle < AWAY,
            Beside::Work => ours && idle < 3.0,
            Beside::Everything => false,
        };
        self.now.export = export;
        self.now.graphics = self.graphics.as_mut().map_or(0.0, |g| g.others());
        self.held = self.judge.look(self.now, self.start.elapsed().as_secs_f64());
        self.held
    }

    pub fn graphics_now(&self) -> f32 {
        self.now.graphics
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_stops_it_and_a_loading_screen_does_not_start_it() {
        let g = |graphics| Now { graphics, ..Default::default() };
        let mut j = Judge::default();
        assert_eq!(j.look(g(90.0), 0.0), None, "a window opening");
        assert_eq!(j.look(g(90.0), 8.0), None);
        assert_eq!(j.look(g(90.0), 10.0), Some(Why::Graphics));
        assert_eq!(j.look(g(3.0), 12.0), Some(Why::Graphics), "a loading screen");
        assert_eq!(j.look(g(80.0), 20.0), Some(Why::Graphics));
        assert_eq!(j.look(g(3.0), 30.0), Some(Why::Graphics));
        assert_eq!(j.look(g(3.0), 61.0), None, "over");
    }

    #[test]
    fn ordinary_screens_do_not_stop_it() {
        let g = |graphics| Now { graphics, ..Default::default() };
        let mut j = Judge::default();
        for i in 0..60 {
            let part = [13.0, 29.0, 22.0, 70.0, 28.0][i % 5];
            assert_eq!(j.look(g(part), i as f64 * 2.0), None, "a browser, a film, two screens");
        }
        j.look(g(70.0), 150.0);
        assert_eq!(j.look(g(40.0), 165.0), None, "one peak, then less than half");
        j.look(g(10.0), 170.0);
        for i in 0..6 {
            j.look(g(80.0), 200.0 + i as f64 * 2.0);
        }
        assert_eq!(j.look(g(25.0), 220.0), Some(Why::Graphics));
        assert_eq!(j.look(g(25.0), 251.0), None, "and the game over, it goes on beside them");
    }

    #[test]
    fn the_rest_counts_at_once() {
        let mut j = Judge::default();
        assert_eq!(j.look(Now { in_use: true, ..Default::default() }, 0.0), Some(Why::Busy));
        assert_eq!(j.look(Now { battery: true, in_use: true, ..Default::default() }, 1.0), Some(Why::Battery));
        assert_eq!(j.look(Now { full_screen: true, ..Default::default() }, 2.0), Some(Why::FullScreen));
        assert_eq!(j.look(Now::default(), 3.0), None);
    }
}
