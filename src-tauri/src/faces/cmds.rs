//! Faces in the app: what the window asks for, and the one thread that does the
//! long work.
//!
//! Everything about a drive's faces is in its own `_FoxCull/faces.sqlite`, and
//! that file only exists once Faces was turned on for the drive. The networks are
//! shared by all drives and live with the app's own data.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::engine::{Device, Engine, MODEL_ID};
use super::job::{self, End, Host, Progress};
use super::presence::{Beside, Watch, Why};
use super::store::{now, Counts, Face, PersonRow, Seen, Store};
use super::{learn, models, naming, source};
use crate::commands::{emit_job, job_finished, job_token, rel_of, Activity};

struct Home {
    app: AppHandle,
    models: PathBuf,
    ffmpeg: Option<PathBuf>,
}
static HOME: OnceLock<Home> = OnceLock::new();

#[derive(Clone)]
struct Drive {
    root: PathBuf,
    lib: PathBuf,
    /// `None` until Faces was turned on here.
    store: Option<Arc<Store>>,
    /// Unplugged while Faces was on. Not the same as `None`: after "Delete all"
    /// nobody should open (and so make) the file again.
    lost: bool,
}

impl Drive {
    fn file(&self) -> PathBuf {
        self.lib.join(FILE)
    }
}
const FILE: &str = "faces.sqlite";

#[derive(Default)]
struct Shared {
    drive: Mutex<Option<Drive>>,
    /// Bumped whenever the thread should look up from what it is doing.
    turn: AtomicU64,
    bell: Condvar,
    bell_lock: Mutex<()>,
    running: AtomicBool,
    /// A Takeout folder waiting to be learned from.
    takeout: Mutex<Option<PathBuf>>,
    /// The folder open in FoxCull, from the root.
    first: Mutex<String>,
    rescan: AtomicBool,
    state: Mutex<State>,
    /// When the owner last said something: names are worked out again soon after.
    said: Mutex<Option<Instant>>,
}
static FACES: LazyLock<Shared> = LazyLock::new(Shared::default);
/// Lives as long as the app, so that a game noticed in one round is still a game
/// in the next.
static WATCH: LazyLock<Mutex<Watch>> = LazyLock::new(|| Mutex::new(Watch::new()));

#[derive(Clone, Debug, Default, Serialize)]
struct State {
    /// "idle" | "download" | "scan" | "learn" | "look" | "wait" | "gone" | "error"
    phase: &'static str,
    /// Why it waits: "battery", "full-screen", "graphics", "busy", "export".
    why: Option<Why>,
    done: u64,
    total: u64,
    left_s: Option<f64>,
    error: Option<String>,
    /// "gpu" | "cpu", once the networks were opened.
    device: Option<&'static str>,
    /// Why the graphics card is not used.
    fallback: Option<String>,
}

#[derive(Serialize)]
pub struct Status {
    /// Turned on for this drive.
    on: bool,
    paused: bool,
    /// The whole drive, or only folders that were opened.
    whole: bool,
    /// Only while nobody is at the computer.
    away: bool,
    drive: Option<String>,
    system_drive: bool,
    ready: bool,
    download_bytes: u64,
    counts: Counts,
    learned: Option<learn::Learned>,
    #[serde(flatten)]
    state: State,
}

fn text(e: rusqlite::Error) -> String {
    format!("faces database: {e}")
}

fn drive() -> Result<Drive, String> {
    FACES.drive.lock().clone().ok_or_else(|| "Open a folder first".to_string())
}

fn store() -> Result<Arc<Store>, String> {
    drive()?.store.ok_or_else(|| "Faces is off for this drive".to_string())
}

fn flag(s: &Store, key: &str) -> bool {
    s.meta(key).as_deref() == Some("1")
}

/// On unless it was switched off.
fn away(s: &Store) -> bool {
    s.meta("away").as_deref() != Some("0")
}

fn beside(s: &Store) {
    WATCH.lock().beside = if away(s) { Beside::Nobody } else { Beside::Work };
}

fn ring() {
    FACES.turn.fetch_add(1, Ordering::SeqCst);
    let _g = FACES.bell_lock.lock();
    FACES.bell.notify_all();
}

/// The screen asks for the status again when it hears this.
fn tell(event: &str) {
    if let Some(h) = HOME.get() {
        let _ = h.app.emit(event, ());
    }
}

fn set_state(f: impl FnOnce(&mut State)) {
    f(&mut FACES.state.lock());
    tell("faces-state");
}

// ── what the rest of the app tells us ───────────────────────────────────────

pub fn init(app: &AppHandle, data_root: &Path, ffmpeg: Option<PathBuf>) {
    let _ = HOME.set(Home { app: app.clone(), models: data_root.join("faces"), ffmpeg });
}

/// Another drive (or the same again) is the active one.
pub fn drive_opened(root: &Path, lib: &Path) {
    let mut d = FACES.drive.lock();
    let file = lib.join(FILE);
    if d.as_ref().is_some_and(|d| d.root == root && d.lib == lib && (d.store.is_some() || !file.exists())) {
        return;
    }
    // Only what is there is opened: a drive Faces was never turned on for stays
    // as it is.
    let store = file.exists().then(|| Store::open(&file).ok()).flatten().map(Arc::new);
    if let Some(s) = &store {
        beside(s);
    }
    *d = Some(Drive { root: root.to_path_buf(), lib: lib.to_path_buf(), store, lost: false });
    drop(d);
    *FACES.state.lock() = State { phase: "idle", ..Default::default() };
    FACES.rescan.store(false, Ordering::SeqCst);
    start();
    ring();
}

/// Folders were opened and listed: they go first, and new files in them are
/// noted. `whole`: everything below `prefix` was listed, so what is missing in
/// `files` is gone.
pub fn listed(prefix: &str, whole: bool, files: &[crate::commands::MediaItem]) {
    *FACES.first.lock() = prefix.to_string();
    let Ok(s) = store() else { return };
    if !flag(&s, "on") {
        return;
    }
    let seen: Vec<Seen> = files
        .iter()
        .map(|f| Seen { rel: f.rel.clone(), size: f.size as i64, mtime: f.mtime, video: f.kind == "video" })
        .collect();
    let under = prefix.to_string();
    std::thread::spawn(move || match s.sync(&under, &seen, whole, MODEL_ID) {
        Ok(r) if r.added + r.changed > 0 => ring(),
        Ok(_) => {}
        Err(e) => crate::log::line(&format!("FACES listing: {e}")),
    });
}

/// Files FoxCull moved or renamed on this drive.
/// Is this the drive whose faces are open? A job that goes on after another
/// drive was opened must not tell that one about its files.
pub fn on(root: &Path) -> bool {
    FACES.drive.lock().as_ref().is_some_and(|d| d.root == root)
}
/// Another card is at the open drive's path: nothing of the old one counts.
pub fn drive_gone() {
    *FACES.drive.lock() = None;
}
pub fn moved(pairs: &[(String, String)]) {
    if let Ok(s) = store() {
        let _ = s.moved(pairs);
    }
}

/// Files FoxCull deleted, or that the owner gave up as missing.
pub fn forgotten(rels: &[String]) {
    if let Ok(s) = store() {
        let _ = s.forgotten(rels);
    }
}

/// Files copied or moved to another drive: their faces go along if Faces is on
/// there.
pub fn carried(to_lib: &Path, to_root: &Path, pairs: &[(String, String)]) {
    let file = to_lib.join(FILE);
    let (Ok(from), true) = (store(), file.exists()) else { return };
    let Ok(to) = Store::open(&file) else { return };
    for (a, b) in pairs {
        let Ok(Some((_, model, faces))) = from.file_faces(a) else { continue };
        let p = to_root.join(b);
        let Ok(m) = std::fs::metadata(super::takeout::long_path(&p)) else { continue };
        let since = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let video = matches!(crate::media::classify(&p), crate::media::Kind::Video);
        let seen = Seen { rel: b.clone(), size: m.len() as i64, mtime: since.map_or(0, |d| d.as_secs() as i64), video };
        let _ = to.take(&seen, &model, &faces);
    }
}

/// The app is closing.
pub fn quit() {
    let s = store().ok();
    FACES.drive.lock().take();
    ring();
    let t = Instant::now();
    while FACES.running.load(Ordering::SeqCst) && t.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(s) = s {
        s.checkpoint();
    }
}

// ── the thread ──────────────────────────────────────────────────────────────

fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("faces".into()).spawn(|| loop {
            let turn = FACES.turn.load(Ordering::SeqCst);
            FACES.running.store(true, Ordering::SeqCst);
            let again = round(turn);
            FACES.running.store(false, Ordering::SeqCst);
            let mut g = FACES.bell_lock.lock();
            if FACES.turn.load(Ordering::SeqCst) == turn {
                match again {
                    Some(d) => {
                        let _ = FACES.bell.wait_for(&mut g, d);
                    }
                    None => FACES.bell.wait(&mut g),
                }
            }
        });
    });
}

const JOB: &str = "faces";
/// Held for this long, the networks are let go of: a game wants the graphics
/// card's memory too.
const PARK_AFTER: Duration = Duration::from_secs(45);
const LOOK_AGAIN: Duration = Duration::from_secs(3);

struct App {
    turn: u64,
    stop: Arc<AtomicBool>,
    held_since: Mutex<Option<Instant>>,
    parked: AtomicBool,
    last: Mutex<(Instant, Option<Why>)>,
}

impl Host for App {
    fn stop(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
            || self.parked.load(Ordering::SeqCst)
            || crate::procs::quitting()
            // Something changed: does it concern this run?
            || (FACES.turn.load(Ordering::SeqCst) != self.turn && !still_wanted())
    }
    fn hold(&self) -> Option<Why> {
        let why = WATCH.lock().hold(crate::procs::busy());
        let mut since = self.held_since.lock();
        match why {
            None => *since = None,
            Some(_) => {
                if since.get_or_insert_with(Instant::now).elapsed() >= PARK_AFTER {
                    self.parked.store(true, Ordering::SeqCst);
                }
            }
        }
        why
    }
    fn first(&self) -> String {
        FACES.first.lock().clone()
    }
    fn report(&self, p: &Progress) {
        let mut last = self.last.lock();
        if last.0.elapsed().as_millis() < 900 && last.1 == p.held {
            return;
        }
        *last = (Instant::now(), p.held);
        let c = &p.counts;
        let (done, total) = ((c.done + c.failed) as u64, c.files as u64);
        set_state(|s| {
            s.phase = if p.held.is_some() { "wait" } else { "look" };
            (s.why, s.done, s.total, s.left_s) = (p.held, done, total, p.left_s);
        });
        match p.held {
            // Waiting is no work: the job list stays empty, the People page says it.
            Some(_) => activity(done, total, "done", None),
            None => activity(done, total, "running", p.left_s.map(left)),
        }
    }
}

/// Whether the run in progress should go on after a change: the same drive, on,
/// not paused, no Takeout waiting.
fn still_wanted() -> bool {
    FACES.takeout.lock().is_none() && store().is_ok_and(|s| flag(&s, "on") && !flag(&s, "paused"))
}

fn left(s: f64) -> String {
    match s {
        s if s < 90.0 => "about a minute left".into(),
        s if s < 5400.0 => format!("about {:.0} minutes left", s / 60.0),
        s if s < 172_800.0 => format!("about {:.0} hours left", s / 3600.0),
        s => format!("about {:.0} days left", s / 86400.0),
    }
}

fn activity(done: u64, total: u64, state: &str, detail: Option<String>) {
    let Some(h) = HOME.get() else { return };
    let phase = FACES.state.lock().phase;
    emit_job(
        &h.app,
        Activity {
            id: JOB.into(),
            label: match phase {
                "learn" => "Learning faces",
                "download" => "Downloading Faces",
                _ => "Finding faces",
            }
            .into(),
            done,
            total,
            state: state.into(),
            detail,
            unit: (phase == "download").then_some("bytes"),
            cancellable: true,
            ..Default::default()
        },
    );
}

/// Do what there is to do. Returns when to look again by itself.
fn round(turn: u64) -> Option<Duration> {
    let h = HOME.get()?;
    let d = FACES.drive.lock().clone()?;
    if d.lost {
        return gone();
    }
    let s = d.store.clone()?;
    if !flag(&s, "on") || flag(&s, "paused") {
        set_state(|s| (s.phase, s.why, s.error) = ("idle", None, None));
        return None;
    }
    if !d.root.is_dir() {
        return gone();
    }
    // The download is wanted now, whoever is at the computer; the work waits.
    if models::all_present(&h.models) {
        if let Some(w) = WATCH.lock().hold(crate::procs::busy()) {
            let c = s.counts().unwrap_or_default();
            let nothing = c.photos_left + c.videos_left == 0 && FACES.takeout.lock().is_none() && !FACES.rescan.load(Ordering::SeqCst);
            if nothing {
                // The daily walk for new files can wait without a word.
                set_state(|s| (s.phase, s.why, s.error) = ("idle", None, None));
            } else {
                set_state(|s| (s.phase, s.why, s.done, s.total) = ("wait", Some(w), (c.done + c.failed) as u64, c.files as u64));
            }
            // The last run was cut short by somebody coming back: a good moment to
            // sort what it found, before they open People.
            if w == Why::Busy && flag(&s, "rethink") {
                super::presence::step_back();
                if let Err(e) = naming::beside(&s) {
                    crate::log::line(&format!("FACES {e}"));
                    let _ = s.set_meta("rethink", "0");
                }
                tell("faces-changed");
            }
            if nothing && !overdue(&s) {
                return Some(Duration::from_secs(600));
            }
            return Some(LOOK_AGAIN);
        }
    }
    let stop = job_token(JOB);
    let host = App {
        turn,
        stop: stop.clone(),
        held_since: Mutex::new(None),
        parked: AtomicBool::new(false),
        last: Mutex::new((Instant::now(), None)),
    };
    let r = work(h, &d, &s, &host);
    job_finished(JOB, &stop);
    let over = |state: &str| {
        let c = FACES.state.lock().clone();
        activity(c.done, c.total, state, None);
    };
    // Stopped in the job list: that is the owner saying pause.
    if stop.load(Ordering::SeqCst) {
        let _ = s.set_meta("paused", "1");
        over("cancelled");
        set_state(|s| (s.phase, s.why) = ("idle", None));
        return None;
    }
    if r.is_ok() && host.parked.load(Ordering::SeqCst) {
        over("done");
        return Some(LOOK_AGAIN);
    }
    match r {
        Ok(Some(End::DriveGone)) => {
            over("done");
            gone()
        }
        Err(_) if !d.root.is_dir() => {
            over("done");
            gone()
        }
        Ok(end) => {
            over("done");
            set_state(|s| (s.phase, s.why, s.error) = ("idle", None, None));
            tell("faces-changed");
            // Files that failed get their other tries a while later.
            let more = s.counts().is_ok_and(|c| c.photos_left + c.videos_left > 0);
            Some(Duration::from_secs(if end == Some(End::Done) && more { 600 } else { 6 * 3600 }))
        }
        Err(e) => {
            crate::log::line(&format!("FACES {e}"));
            over("error");
            set_state(|s| (s.phase, s.error) = ("error", Some(e)));
            Some(Duration::from_secs(1800))
        }
    }
}

/// The drive is not there. Its database is let go of, so that it comes back
/// clean, and looked for again every few seconds.
fn gone() -> Option<Duration> {
    let mut d = FACES.drive.lock();
    let d = d.as_mut()?;
    (d.store, d.lost) = (None, true);
    if d.root.is_dir() && d.file().exists() {
        d.store = Store::open(&d.file()).ok().map(Arc::new);
        d.lost = d.store.is_none();
    }
    let back = !d.lost;
    set_state(|s| (s.phase, s.why) = (if back { "idle" } else { "gone" }, None));
    Some(if back { Duration::from_millis(200) } else { Duration::from_secs(5) })
}

/// The whole drive wasn't walked for most of a day.
fn overdue(s: &Store) -> bool {
    flag(s, "whole") && s.meta("scanned_at").and_then(|v| v.parse::<i64>().ok()).is_none_or(|t| now() - t > 72_000)
}

/// `None`: there was nothing to look at.
fn work(h: &Home, d: &Drive, s: &Store, host: &App) -> Result<Option<End>, String> {
    if !models::all_present(&h.models) {
        let total = models::missing_bytes(&h.models);
        set_state(|s| (s.phase, s.why, s.done, s.total, s.error) = ("download", None, 0, total, None));
        let last = Mutex::new(Instant::now());
        let said = |done: u64| {
            let mut l = last.lock();
            if l.elapsed().as_millis() >= 250 {
                *l = Instant::now();
                set_state(|s| s.done = done);
                activity(done, total, "running", None);
            }
            !host.stop()
        };
        match tauri::async_runtime::block_on(models::fetch(&h.models, &said)) {
            Err(e) if e == models::STOPPED => return Ok(None),
            r => r?,
        }
        activity(total, total, "done", None);
        // The rest in a round of its own, which asks first whether it may.
        ring();
        return Ok(None);
    }

    if FACES.rescan.swap(false, Ordering::SeqCst) || overdue(s) {
        set_state(|s| (s.phase, s.why, s.done, s.total) = ("scan", None, 0, 0));
        if flag(s, "whole") {
            let Some(seen) = super::scan(&d.root, &d.root, &|| host.stop()) else { return Ok(None) };
            s.sync("", &seen, true, MODEL_ID).map_err(text)?;
            s.set_meta("scanned_at", &now().to_string()).map_err(text)?;
        }
    }
    let takeout = FACES.takeout.lock().take();
    let c = s.counts().map_err(text)?;
    if takeout.is_none() && c.photos_left + c.videos_left == 0 {
        return Ok(None);
    }

    let mut e = Engine::open(&h.models, Device::Gpu, 2)?;
    set_state(|s| (s.device, s.fallback) = (Some(e.device.as_str()), e.fallback.clone()));
    if let Some(dir) = takeout {
        set_state(|s| (s.phase, s.why, s.done, s.total) = ("learn", None, 0, 0));
        let mut last = Instant::now();
        let l = learn::takeout(s, &mut e, h.ffmpeg.as_deref(), &dir, host, &mut |what, n, of| {
            if last.elapsed().as_millis() >= 400 {
                last = Instant::now();
                set_state(|s| (s.done, s.total) = (n, of));
                activity(n, of, "running", Some(if of == 0 { format!("{what}: {n}") } else { what.into() }));
            }
        })?;
        tell("faces-changed");
        if l.stopped {
            // Go on with it when it may run again, unless the owner stopped it.
            if !host.stop.load(Ordering::SeqCst) && !crate::procs::quitting() {
                FACES.takeout.lock().get_or_insert(dir);
            }
            return Ok(None);
        }
        let _ = s.set_meta("learned", &serde_json::to_string(&l).unwrap_or_default());
    }
    job::run(s, &mut e, &d.root, h.ffmpeg.as_deref(), host).map(Some)
}

/// The owner said something. Two quiet seconds later all names are worked out
/// again with it: one answer often settles dozens of others. Sorting the strangers
/// takes longer and can wait until the answers stop.
fn think_again() {
    if let Ok(s) = store() {
        let _ = s.taught_something();
        let _ = s.set_meta("rethink", "1");
    }
    tell("faces-changed");
    if FACES.said.lock().replace(Instant::now()).is_some() {
        return;
    }
    std::thread::spawn(|| {
        let mut named: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let Some(last) = *FACES.said.lock() else { break };
            let quiet = last.elapsed();
            let Ok(s) = store() else { break };
            let over = quiet >= Duration::from_secs(20);
            let r = if over {
                // From here on another answer starts a thread of its own.
                *FACES.said.lock() = None;
                naming::beside(&s)
            } else if named.is_none_or(|n| n < last) && quiet >= Duration::from_secs(2) {
                named = Some(Instant::now());
                naming::names(&s)
            } else {
                continue;
            };
            if let Err(e) = r {
                crate::log::line(&format!("FACES {e}"));
            }
            tell("faces-changed");
            if over {
                return;
            }
        }
        *FACES.said.lock() = None;
    });
}

// ── commands: the settings page ─────────────────────────────────────────────

async fn off_the_window<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

async fn with_store<T: Send + 'static>(f: impl FnOnce(&Store) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let s = store()?;
    off_the_window(move || f(&s)).await
}

#[tauri::command]
pub async fn faces_status() -> Result<Status, String> {
    let h = HOME.get().ok_or("Faces is not ready yet")?;
    off_the_window(move || {
        let d = drive().ok();
        let s = d.as_ref().and_then(|d| d.store.clone());
        let lost = d.as_ref().is_some_and(|d| d.lost);
        let is = |k: &str| s.as_ref().is_some_and(|s| flag(s, k));
        let root = d.map(|d| d.root.to_string_lossy().to_string());
        Ok(Status {
            on: is("on") || lost,
            paused: is("paused"),
            whole: is("whole"),
            away: s.as_ref().is_none_or(|s| away(s)),
            system_drive: root.clone().is_some_and(crate::commands::is_system_root),
            drive: root,
            ready: models::all_present(&h.models),
            download_bytes: models::missing_bytes(&h.models),
            counts: s.as_ref().and_then(|s| s.counts().ok()).unwrap_or_default(),
            learned: s.as_ref().and_then(|s| s.meta("learned")).and_then(|l| serde_json::from_str(&l).ok()),
            state: FACES.state.lock().clone(),
        })
    })
    .await
}

/// Turn Faces on for the open drive: all of it (`whole`), or the folders that get
/// opened. Fetches the networks if they aren't here yet.
#[tauri::command]
pub async fn faces_turn_on(whole: bool) -> Result<(), String> {
    off_the_window(move || {
        let mut d = FACES.drive.lock();
        let d = d.as_mut().ok_or("Open a folder first")?;
        if d.store.is_none() {
            d.store = Some(Arc::new(Store::open(&d.file()).map_err(text)?));
            d.lost = false;
        }
        let s = d.store.as_ref().ok_or("Open a folder first")?;
        for (k, v) in [("on", "1"), ("paused", "0"), ("whole", if whole { "1" } else { "0" })] {
            s.set_meta(k, v).map_err(text)?;
        }
        beside(s);
        Ok(())
    })
    .await?;
    FACES.rescan.store(true, Ordering::SeqCst);
    start();
    ring();
    tell("faces-changed");
    Ok(())
}

/// One of the switches: "on", "paused", "whole", "away".
#[tauri::command]
pub async fn faces_set(key: String, value: bool) -> Result<(), String> {
    if !["on", "paused", "whole", "away"].contains(&key.as_str()) {
        return Err(format!("no such switch: {key}"));
    }
    let (rescan, key_on) = (key == "whole" && value, key == "on");
    with_store(move |s| {
        s.set_meta(&key, if value { "1" } else { "0" }).map_err(text)?;
        beside(s);
        Ok(())
    })
    .await?;
    if rescan {
        FACES.rescan.store(true, Ordering::SeqCst);
    }
    ring();
    tell(if key_on { "faces-changed" } else { "faces-state" });
    Ok(())
}

/// Learn names from an unpacked Google Takeout.
#[tauri::command]
pub async fn faces_learn(dir: String) -> Result<(), String> {
    let p = PathBuf::from(&dir);
    if !p.is_dir() {
        return Err("That folder is not there".into());
    }
    with_store(|s| s.set_meta("paused", "0").map_err(text)).await?;
    *FACES.takeout.lock() = Some(p);
    ring();
    Ok(())
}

/// Take over a finished (or half finished) index made elsewhere for this drive:
/// it is copied into place and gone on with from there.
#[tauri::command]
pub async fn faces_import(file: String) -> Result<i64, String> {
    let n = off_the_window(move || {
        let from = PathBuf::from(&file);
        let n = Store::check(&from).map_err(|_| "That file is not a Faces index".to_string())?;
        let mut d = FACES.drive.lock();
        let d = d.as_mut().ok_or("Open a folder first")?;
        if d.store.is_some() {
            return Err("This drive has face data already. Delete it first".into());
        }
        std::fs::create_dir_all(&d.lib).map_err(|e| e.to_string())?;
        let part = d.lib.join("faces.sqlite.part");
        let _ = std::fs::remove_file(&part);
        Store::open(&from).and_then(|s| s.copy_to(&part)).map_err(text)?;
        std::fs::rename(&part, d.file()).map_err(|e| e.to_string())?;
        let s = Store::open(&d.file()).map_err(text)?;
        for (k, v) in [("on", "1"), ("paused", "0")] {
            s.set_meta(k, v).map_err(text)?;
        }
        beside(&s);
        d.store = Some(Arc::new(s));
        Ok(n)
    })
    .await?;
    start();
    ring();
    tell("faces-changed");
    Ok(n)
}

/// Forget every face and name of this drive. The photos are not touched.
#[tauri::command]
pub async fn faces_delete_all() -> Result<(), String> {
    off_the_window(|| {
        let d = {
            let mut d = FACES.drive.lock();
            let d = d.as_mut().ok_or("Open a folder first")?;
            d.store = None;
            d.clone()
        };
        ring();
        let t = Instant::now();
        while FACES.running.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        for f in ["faces.sqlite-wal", "faces.sqlite-shm", FILE] {
            let p = d.lib.join(f);
            // Another command may still hold it for a moment.
            let mut left = None;
            for _ in 0..20 {
                left = std::fs::remove_file(&p).err().filter(|e| e.kind() != std::io::ErrorKind::NotFound);
                if left.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if let Some(e) = left {
                return Err(format!("{} could not be deleted: {e}", p.display()));
            }
        }
        let _ = std::fs::remove_dir_all(pictures(&d.lib));
        *FACES.state.lock() = State { phase: "idle", ..Default::default() };
        tell("faces-state");
        tell("faces-changed");
        Ok(())
    })
    .await
}

// ── commands: people ────────────────────────────────────────────────────────

/// Everyone on the drive: people with a name, then groups of strangers seen in
/// three files or more.
#[tauri::command]
pub async fn faces_people() -> Result<Vec<PersonRow>, String> {
    with_store(|s| s.people("", 3).map_err(text)).await
}

/// Who is in each file of the open folders: `rel -> [people, how many faces
/// without a name]`. Files not looked at yet are not in it.
#[tauri::command]
pub async fn faces_view(dirs: Vec<String>) -> Result<HashMap<String, (Vec<i64>, i64)>, String> {
    let root = Some(drive()?.root);
    let rels: Vec<String> = dirs.iter().map(|d| rel_of(&root, d)).collect();
    with_store(move |s| s.view(&crate::folders::common(&rels)).map_err(text)).await
}

#[tauri::command]
pub async fn faces_in_file(rel: String) -> Result<Vec<Face>, String> {
    with_store(move |s| s.in_file(&rel).map_err(text)).await
}

/// One thing to answer: a face, or a group of them that is one person.
#[derive(Serialize)]
pub struct Asked {
    /// The best one first; an answer is for all of them.
    faces: Vec<i64>,
    sim: f64,
}

#[derive(Serialize)]
pub struct AskRow {
    person: i64,
    name: String,
    total: usize,
    asked: Vec<Asked>,
}

/// What to ask: one row per person, most open questions first, at most `each`
/// faces a row.
#[tauri::command]
pub async fn faces_questions(each: usize) -> Result<Vec<AskRow>, String> {
    with_store(move |s| {
        let mut rows: Vec<AskRow> = Vec::new();
        let mut at: HashMap<i64, usize> = HashMap::new();
        for q in s.questions(usize::MAX).map_err(text)? {
            let i = *at.entry(q.person).or_insert_with(|| {
                rows.push(AskRow { person: q.person, name: q.name.clone(), total: 0, asked: Vec::new() });
                rows.len() - 1
            });
            rows[i].total += 1;
            rows[i].asked.push(Asked { faces: q.faces, sim: q.sim });
        }
        for r in &mut rows {
            r.asked.sort_by(|a, b| b.sim.total_cmp(&a.sim));
            r.asked.truncate(each);
        }
        rows.sort_by(|a, b| b.total.cmp(&a.total));
        Ok(rows)
    })
    .await
}

/// These faces are this person: one that exists, or a (new) name.
#[tauri::command]
pub async fn faces_say(faces: Vec<i64>, person: Option<i64>, name: Option<String>) -> Result<(), String> {
    with_store(move |s| {
        let id = match (person, name.as_deref().map(str::trim).filter(|n| !n.is_empty())) {
            (Some(p), _) => p,
            (None, Some(n)) => s.person_named(n).map_err(text)?,
            _ => return Err("No name given".into()),
        };
        s.say(&faces, id).map_err(text)
    })
    .await?;
    think_again();
    Ok(())
}

/// These faces are not this person.
#[tauri::command]
pub async fn faces_deny(faces: Vec<i64>, person: i64) -> Result<(), String> {
    with_store(move |s| s.deny(&faces, person).map_err(text)).await?;
    think_again();
    Ok(())
}

/// Take back the last answer about these faces.
#[tauri::command]
pub async fn faces_unsay(faces: Vec<i64>, person: i64) -> Result<(), String> {
    with_store(move |s| s.unsay(&faces, person).map_err(text)).await?;
    think_again();
    Ok(())
}

/// Posters, statues, patterns: these faces, or everything in a group.
#[tauri::command]
pub async fn faces_not_person(faces: Vec<i64>, person: Option<i64>) -> Result<(), String> {
    with_store(move |s| {
        let all = match person {
            Some(p) => s.faces_of(p, i64::MAX).map_err(text)?.into_iter().map(|f| f.0).collect(),
            None => faces,
        };
        s.not_a_person(&all).map_err(text)
    })
    .await?;
    think_again();
    Ok(())
}

/// Name a group or rename a person. A name already in use joins the two; the
/// answer is who it is now.
#[tauri::command]
pub async fn faces_name(person: i64, name: String) -> Result<i64, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("No name given".into());
    }
    let id = with_store(move |s| s.name(person, &name).map_err(text)).await?;
    think_again();
    Ok(id)
}

#[tauri::command]
pub async fn faces_join(from: i64, into: i64) -> Result<(), String> {
    with_store(move |s| s.join(from, into).map_err(text)).await?;
    think_again();
    Ok(())
}

#[tauri::command]
pub async fn faces_cover(person: i64, face: i64) -> Result<(), String> {
    with_store(move |s| s.set_cover(person, face).map_err(text)).await?;
    tell("faces-changed");
    Ok(())
}

/// The faces of some people or groups, best first, at most `each` a person.
#[tauri::command]
pub async fn faces_of(people: Vec<i64>, each: i64) -> Result<Vec<Vec<i64>>, String> {
    with_store(move |s| {
        people.iter().map(|p| Ok(s.faces_of(*p, each).map_err(text)?.into_iter().map(|f| f.0).collect())).collect()
    })
    .await
}

/// The photo or video a face is in.
#[tauri::command]
pub async fn faces_where(face: i64) -> Result<Option<String>, String> {
    let root = drive()?.root;
    with_store(move |s| Ok(s.place(face).map_err(text)?.map(|p| root.join(p.0).to_string_lossy().to_string()))).await
}

fn pictures(lib: &Path) -> PathBuf {
    lib.join("thumbs").join("faces")
}

/// Pixels of a cut-out face; the review shows them large.
const SIDE: u32 = 256;

type Place = Option<(String, [f64; 4], Option<(f64, bool)>)>;

fn picture(d: &Drive, ffmpeg: Option<&Path>, dir: &Path, id: i64, place: &Place) -> Option<String> {
    use std::hash::{Hash, Hasher};
    let (rel, at, t) = place.as_ref()?;
    // The number alone would come up again after "Delete all".
    let mut h = std::hash::DefaultHasher::new();
    (rel.rsplit('/').next(), at.map(f64::to_bits), SIDE).hash(&mut h);
    let out = dir.join(format!("{id}-{:08x}.jpg", h.finish() as u32));
    if !out.exists() {
        let img = source::portrait(ffmpeg, &d.root.join(rel), *at, *t, SIDE).ok()?;
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 84).encode_image(&img).ok()?;
        static N: AtomicU64 = AtomicU64::new(0);
        let part = dir.join(format!("{id}-{}.part", N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&part, jpg).ok()?;
        std::fs::rename(&part, &out).ok()?;
    }
    Some(out.to_string_lossy().to_string())
}

/// Cut-out pictures of faces, made on first use. `None` where the file is gone.
#[tauri::command]
pub async fn faces_pictures(faces: Vec<i64>) -> Result<Vec<Option<String>>, String> {
    use rayon::prelude::*;
    static FEW: LazyLock<Option<rayon::ThreadPool>> =
        LazyLock::new(|| rayon::ThreadPoolBuilder::new().num_threads(3).build().ok());
    let d = drive()?;
    let ffmpeg = HOME.get().and_then(|h| h.ffmpeg.clone());
    with_store(move |s| {
        let dir = pictures(&d.lib);
        let _ = std::fs::create_dir_all(&dir);
        let places: Vec<(i64, Place)> = faces.iter().map(|f| (*f, s.place(*f).ok().flatten())).collect();
        let all = || places.par_iter().map(|(id, p)| picture(&d, ffmpeg.as_deref(), &dir, *id, p)).collect::<Vec<_>>();
        Ok(match &*FEW {
            Some(p) => p.install(all),
            None => all(),
        })
    })
    .await
}
