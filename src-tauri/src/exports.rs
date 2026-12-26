//! Edit's exports: one at a time, in the order they were asked for.
//!
//! A new export used to cancel the one that was running. Now it waits its turn,
//! each has its own Stop, and the state lives here instead of in the Edit
//! window: close it, open it again, and the bar is still there.
//!
//! An export is written beside its final name (`.Goa.part.mp4`, which the
//! library doesn't list) and renamed when it is whole, so nothing that looks
//! like a film is ever half of one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// An export that is running or waiting.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ExportNow {
    pub id: u64,
    pub name: String,
    pub waiting: bool,
    pub pct: u64,
}

/// How one ended.
#[derive(Serialize, Clone, Default)]
pub struct ExportEnded {
    pub id: u64,
    pub name: String,
    /// The finished film.
    pub path: Option<String>,
    pub reencoded: bool,
    /// It was to stay HDR and this computer couldn't: the colours are normal ones.
    pub hdr_lost: bool,
    pub seconds: f64,
    pub stopped: bool,
    /// Why not, in a sentence.
    pub error: Option<String>,
}

struct Job {
    now: ExportNow,
    stop: Arc<AtomicBool>,
}
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static TURN: Condvar = Condvar::new();
static SEQ: AtomicU64 = AtomicU64::new(1);

fn list() -> Vec<ExportNow> {
    JOBS.lock().iter().map(|j| j.now.clone()).collect()
}
fn tell(app: &AppHandle) {
    let _ = app.emit("exports", list());
}

/// A place in the queue. Leaving it (dropping this) lets the next one go.
pub struct Place {
    pub id: u64,
    pub stop: Arc<AtomicBool>,
    app: Option<AppHandle>,
}

pub fn join(app: Option<AppHandle>, name: &str) -> Place {
    let id = SEQ.fetch_add(1, Ordering::SeqCst);
    let stop = Arc::new(AtomicBool::new(false));
    JOBS.lock().push(Job { now: ExportNow { id, name: name.into(), waiting: true, pct: 0 }, stop: stop.clone() });
    if let Some(app) = &app {
        tell(app);
    }
    Place { id, stop, app }
}

impl Place {
    /// Wait for the exports before this one. False = stopped meanwhile.
    pub fn wait(&self) -> bool {
        let mut jobs = JOBS.lock();
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return false;
            }
            if let Some(first) = jobs.first_mut().filter(|j| j.now.id == self.id) {
                first.now.waiting = false;
                break;
            }
            TURN.wait(&mut jobs);
        }
        drop(jobs);
        if let Some(app) = &self.app {
            tell(app);
        }
        true
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        JOBS.lock().retain(|j| j.now.id != self.id);
        TURN.notify_all();
        if let Some(app) = &self.app {
            tell(app);
        }
    }
}

/// How far the running one is.
pub fn progress(app: &AppHandle, pct: u64) {
    let changed = JOBS.lock().iter_mut().find(|j| !j.now.waiting).is_some_and(|j| std::mem::replace(&mut j.now.pct, pct) != pct);
    if changed {
        tell(app);
    }
}

/// Stop one, or the running one when `id` is left out.
pub fn stop(id: Option<u64>) -> bool {
    let jobs = JOBS.lock();
    let hit = jobs.iter().find(|j| id.map_or(!j.now.waiting, |id| j.now.id == id));
    if let Some(j) = hit {
        j.stop.store(true, Ordering::SeqCst);
    }
    TURN.notify_all();
    hit.is_some()
}

#[tauri::command]
pub fn exports_now() -> Vec<ExportNow> {
    list()
}
#[tauri::command]
pub fn export_stop(id: Option<u64>) -> bool {
    stop(id)
}

// ── the file being written ─────────────────────────────────────────────────

/// Where a film is written until it is whole.
pub fn part_path(dest: &Path) -> PathBuf {
    let stem = dest.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = dest.extension().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "mp4".into());
    dest.with_file_name(format!(".{stem}.part.{ext}"))
}
fn is_part(p: &Path) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    n.starts_with('.') && Path::new(&n).file_stem().is_some_and(|s| s.to_string_lossy().ends_with(".part"))
}

/// Give a finished film its name. A virus scanner can hold a new file for a
/// moment, so this tries for a couple of seconds.
pub fn finish(part: &Path, dest: &Path) -> std::io::Result<()> {
    let mut last = Ok(());
    for i in 0..12 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        last = std::fs::rename(part, dest);
        if last.is_ok() {
            break;
        }
    }
    last
}

/// Unfinished films a crash or a power cut left in this folder. One that is
/// being written right now can't be deleted, and isn't an hour old.
pub fn sweep(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(3600));
        if is_part(&e.path()) && old() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

// ── when it goes wrong ─────────────────────────────────────────────────────

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().trim_start_matches(r"\\?\").to_string())
}
/// "D:" or the folder, for a sentence about a drive.
fn drive(p: &Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\").unwrap_or(&s).as_bytes() {
        [c, b':', ..] if c.is_ascii_alphabetic() => format!("Drive {}:", (*c as char).to_ascii_uppercase()),
        _ => "The drive you export to".into(),
    }
}

/// A cause no other encoder would get around, in a sentence: a file that went
/// away, a full drive, a folder that can't be written. `None` = something else.
pub fn why(err: &str, sources: &[&str], dest: &Path, free: Option<u64>) -> Option<String> {
    // A gap in a film has no file: an empty path is nobody that went away.
    let mut gone: Vec<&Path> = sources.iter().filter(|s| !s.is_empty()).map(Path::new).filter(|p| std::fs::File::open(p).is_err()).collect();
    gone.sort();
    gone.dedup();
    match gone.as_slice() {
        [] => {}
        [one] => return Some(format!("{} can't be read any more. If its drive came loose, plug it in and export again.", name(one))),
        [one, rest @ ..] => return Some(format!("{} and {} more can't be read any more. If their drive came loose, plug it in and export again.", name(one), rest.len())),
    }
    let dir = dest.parent().unwrap_or(dest);
    if !dir.is_dir() {
        return Some(format!("The folder {} isn't there any more. If its drive came loose, plug it in and export again.", name(dir)));
    }
    if err.contains("No space left") || free.is_some_and(|f| f < 24 << 20) {
        return Some(format!("{} is full. Make some room, or export to a folder on another drive.", drive(dest)));
    }
    if err.contains("Permission denied") {
        return Some(format!("FoxCull isn't allowed to write in {}. Export to another folder.", name(dir)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gap_is_no_file_that_went_away() {
        let dest = std::env::temp_dir().join("film.mp4");
        assert_eq!(why("nvenc failed", &["", ""], &dest, None), None);
        let said = why("x", &["", r"\\?\Z:\gone\clip 1.mp4"], &dest, None).unwrap();
        assert!(said.starts_with("clip 1.mp4 can't be read"), "{said}");
    }

    #[test]
    fn exports_take_turns_and_stop_one_by_one() {
        let (a, b, c) = (join(None, "a"), join(None, "b"), join(None, "c"));
        assert!(a.wait());
        assert_eq!(list().iter().map(|j| j.waiting).collect::<Vec<_>>(), [false, true, true]);
        let order = Arc::new(Mutex::new(Vec::new()));
        let run = |p: Place, tag: &'static str| {
            let order = order.clone();
            std::thread::spawn(move || {
                let went = p.wait();
                order.lock().push((tag, went));
            })
        };
        let c_id = c.id;
        let (tb, tc) = (run(b, "b"), run(c, "c"));
        // One that waits can be stopped, and the running one doesn't notice.
        assert!(stop(Some(c_id)));
        tc.join().unwrap();
        assert!(!a.stop.load(Ordering::SeqCst));
        assert_eq!(*order.lock(), [("c", false)]);
        // No id: the one that runs.
        assert!(stop(None));
        assert!(a.stop.load(Ordering::SeqCst));
        drop(a);
        tb.join().unwrap();
        assert_eq!(*order.lock(), [("c", false), ("b", true)]);
        assert!(list().is_empty() && !stop(None));
    }

    #[test]
    fn a_film_has_another_name_until_it_is_whole() {
        let d = std::env::temp_dir().join(format!("foxcull-exports-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let dest = d.join("Goa 2.1.mp4");
        let part = part_path(&dest);
        assert_eq!(part, d.join(".Goa 2.1.part.mp4"));
        assert!(is_part(&part) && !is_part(&dest) && !is_part(&d.join("a.part.mp4")));
        std::fs::write(&part, b"x").unwrap();
        sweep(&d);
        assert!(part.exists(), "a new one may be in use");
        filetime::set_file_mtime(&part, filetime::FileTime::from_unix_time(1, 0)).unwrap();
        sweep(&d);
        assert!(!part.exists());
        std::fs::write(&part, b"x").unwrap();
        finish(&part, &dest).unwrap();
        assert!(dest.exists() && !part.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failure_says_what_happened() {
        let d = std::env::temp_dir().join(format!("foxcull-why-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let here = d.join("here.mp4");
        std::fs::write(&here, b"x").unwrap();
        let (h, dest) = (here.to_str().unwrap(), d.join("out.mp4"));
        let gone = d.join("gone.mp4");
        let g = gone.to_str().unwrap();
        assert!(why("whatever", &[h, g, g], &dest, None).unwrap().starts_with("gone.mp4 can't be read"));
        let full = "av_interleaved_write_frame(): No space left on device";
        assert!(why(full, &[h], &dest, None).unwrap().contains("is full"));
        assert!(why("odd", &[h], &dest, Some(1000)).unwrap().contains("is full"));
        assert_eq!(drive(Path::new(r"\\?\e:\Clips\a.mp4")), "Drive E:");
        assert!(why("odd", &[h], &d.join("no/out.mp4"), None).unwrap().contains("isn't there"));
        assert_eq!(why("Driver does not support", &[h], &dest, Some(1 << 40)), None);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
