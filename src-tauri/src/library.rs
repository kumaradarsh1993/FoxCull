//! Library commands about where files came from (their camera, and whether they
//! are copies from Google Photos) and about the list of deleted ones.
//! (`cameras.rs` and `removed.rs` read the files, `library_db.rs` remembers.)

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::cameras::{self, Shot, Sidecar};
use crate::catalog::Catalog;
use crate::commands::{emit_job, is_trash_dirname, job_finished, job_token, now, rel_of, rel_under, skip_built_in, Activity, AppState};
use crate::drives;
use crate::library_db::CameraRow;
use crate::media;
use crate::removed::{self, Here};

/// A file the frontend has listed, with the date and size it was listed with, so
/// that asking about 20,000 of them needs no disk access.
#[derive(Deserialize)]
pub struct Listed {
    path: String,
    mtime: i64,
    size: i64,
}

#[derive(Serialize)]
pub struct CameraOf {
    path: String,
    make: String,
    model: String,
    /// Capture time recorded in the file itself; null when it has none.
    taken: Option<i64>,
    taken_ms: Option<i64>,
}

fn answer(path: String, s: Shot) -> CameraOf {
    CameraOf { path, make: s.make, model: s.model, taken: s.taken, taken_ms: s.taken_ms }
}

/// Which camera took each of `files`, from the drive's catalog or the files'
/// headers. With `cached_only` nothing is read from the files. Folder opening
/// never waits for this: the frontend asks for what's remembered, then for the
/// rest a few hundred at a time. Its two threads are its own, so a folder being
/// warmed doesn't hold up the camera filter.
#[tauri::command]
pub async fn media_cameras(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    dir: String,
    files: Vec<Listed>,
    cached_only: bool,
) -> Result<Vec<CameraOf>, String> {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    let root = state.root.lock().clone();
    let mut known = catalog.cameras_under(&rel_of(&root, &dir));
    let mut out = Vec::with_capacity(files.len());
    let mut pending: Vec<(Listed, String)> = Vec::new();
    for f in files {
        let rel = rel_of(&root, &f.path);
        match known.remove(&rel) {
            Some(c) if c.mtime == f.mtime && c.size == f.size => out.push(answer(f.path, c.shot)),
            _ => pending.push((f, rel)),
        }
    }
    if cached_only || pending.is_empty() {
        return Ok(out);
    }
    let read: Vec<(String, String, CameraRow)> = tauri::async_runtime::spawn_blocking(move || {
        let pool = POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(2).build().expect("camera pool"));
        pool.install(|| {
            pending
                .into_par_iter()
                .filter_map(|(f, rel)| {
                    let p = Path::new(&f.path);
                    // Gone or unplugged is not "says nothing": don't remember it.
                    std::fs::metadata(p).ok()?;
                    let shot = cameras::shot_of(p, media::classify(p));
                    Some((f.path, rel, CameraRow { shot, mtime: f.mtime, size: f.size }))
                })
                .collect()
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    let rows: Vec<(String, CameraRow)> = read.iter().map(|(_, rel, c)| (rel.clone(), c.clone())).collect();
    let _ = catalog.set_camera_many(&rows);
    out.extend(read.into_iter().map(|(path, _, c)| answer(path, c.shot)));
    Ok(out)
}

/// Which of `paths` have the note Google's Takeout writes beside each picture.
/// One directory listing per folder; a note is opened only when its name alone
/// could be another tool's.
#[tauri::command]
pub async fn google_sidecars(paths: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut folders: HashMap<&Path, Vec<&String>> = HashMap::new();
        for p in &paths {
            if let Some(dir) = Path::new(p).parent() {
                folders.entry(dir).or_default().push(p);
            }
        }
        let mut out = Vec::new();
        for (dir, media) in folders {
            let mut notes: Vec<String> = std::fs::read_dir(dir)
                .map(|rd| {
                    rd.flatten()
                        .filter_map(|e| e.file_name().into_string().ok())
                        .filter(|n| n.len() > 5 && n.as_bytes()[n.len() - 5..].eq_ignore_ascii_case(b".json"))
                        .collect()
                })
                .unwrap_or_default();
            if notes.is_empty() {
                continue;
            }
            notes.sort_by_key(|n| n.to_lowercase());
            let lower: Vec<String> = notes.iter().map(|n| n.to_lowercase()).collect();
            for path in media {
                let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if has_note(dir, &name, &notes, &lower) {
                    out.push(path.clone());
                }
            }
        }
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// `notes` and `lower` hold the folder's JSON names in the same sorted order.
fn has_note(dir: &Path, name: &str, notes: &[String], lower: &[String]) -> bool {
    let name_l = name.to_lowercase();
    let stem = name_l.rsplit_once('.').map_or(name_l.as_str(), |x| x.0);
    // Every note about this file starts with its stem, or with the first 40
    // characters of a name so long that Takeout cut it.
    let key: String = stem.chars().take(40).collect();
    let from = lower.partition_point(|n| n.as_str() < key.as_str());
    for i in (from..lower.len()).take_while(|&i| lower[i].starts_with(&key)) {
        match cameras::takeout_note(name, &notes[i]) {
            Some(Sidecar::Certain) => return true,
            Some(Sidecar::Look) if reads_like_takeout(&dir.join(&notes[i])) => return true,
            _ => {}
        }
    }
    false
}

fn reads_like_takeout(p: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::File::open(p)
        .and_then(|f| f.take(64 * 1024).read_to_end(&mut head))
        .is_ok_and(|_| cameras::is_takeout_json(&String::from_utf8_lossy(&head)))
}

/// Take files out of their stack for good, or let them stack again.
#[tauri::command]
pub async fn set_apart(app: AppHandle, paths: Vec<String>, apart: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::commands::marking(&app.state::<AppState>(), &paths, |rels| app.state::<Catalog>().set_apart(rels, apart))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ── the list of deleted files, for Google Photos (`removed.rs`) ─────────────

/// A drive as a job works with it: everything it needs, taken when it begins, and
/// a catalog connection of its own. Another folder, or another drive, can be
/// opened meanwhile; the job goes on where it began.
pub(crate) struct Drive {
    pub db: Catalog,
    /// The catalog's file.
    pub file: PathBuf,
    /// As it is written ("E:\"), and as the system knows it.
    pub root: PathBuf,
    pub real: PathBuf,
    pub recycle: PathBuf,
    /// FoxCull's folder for it, and the previews there.
    pub lib: PathBuf,
    pub cache: PathBuf,
    /// The volume's own number, when it has one (`drives.rs`).
    pub number: Option<String>,
}

impl Drive {
    /// Is it still there, and still the same one? A card can be changed for
    /// another between two batches, at the same letter.
    pub fn same_as_before(&self) -> Result<(), String> {
        let name = crate::away::drive_name(&self.root);
        if !self.root.is_dir() {
            return Err(format!("{name} isn't connected any more"));
        }
        if drives::differ(self.number.as_deref(), drives::number(&self.root).as_deref()) {
            return Err(format!("{name} is another card now"));
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn for_tests(db: Catalog, root: &Path, real: &Path) -> Self {
        let lib = root.join("_FoxCull");
        Self { db, file: root.join("catalog.sqlite"), root: root.into(), real: real.into(), recycle: real.join("FoxCull Trash"), cache: lib.join("thumbs"), lib, number: None }
    }
}

/// The drive in use.
pub(crate) fn drive(app: &AppHandle) -> Result<Drive, String> {
    let state = app.state::<AppState>();
    let (root, recycle, file, lib, cache) = {
        let _whole = drives::SWITCH.read();
        let root = state.root.lock().clone().ok_or("open a folder first")?;
        let own = (state.recycle_dir.lock().clone(), state.catalog_path.lock().clone(), state.lib_dir.lock().clone(), state.cache_dir.lock().clone());
        (root, own.0, own.1, own.2, own.3)
    };
    let real = std::fs::canonicalize(&root).map_err(|_| format!("{} isn't connected", crate::away::drive_name(&root)))?;
    let db = Catalog::open(&file).map_err(|e| format!("couldn't open the catalog: {e}"))?;
    let number = drives::number(&root);
    Ok(Drive { db, file, root, real, recycle, lib, cache, number })
}

/// The drive these files are on. It needn't be the open one: they are pasted into a
/// folder on another drive, or brought back from there.
pub(crate) fn drive_of_files(app: &AppHandle, paths: &[String]) -> Result<Drive, String> {
    let open = drive(app)?;
    match paths.first().and_then(|p| drives::root_of(p)) {
        Some(root) if root != open.root => drive_at(&app.state::<AppState>().data_root, &root),
        _ => Ok(open),
    }
}

/// Another drive than the one in use, to put files on. Its catalog is made when
/// it has none; an error when it takes no marks.
pub(crate) fn drive_at(data_root: &Path, root: &Path) -> Result<Drive, String> {
    let lib = crate::commands::resolve_library(data_root, root);
    if lib.look.is_some() {
        return Err(format!("the catalog of {} can't be written to", crate::away::drive_name(root).replacen("Drive ", "drive ", 1)));
    }
    drive_of(root, &lib, drives::number(root))
}

fn drive_of(root: &Path, lib: &crate::commands::Library, number: Option<String>) -> Result<Drive, String> {
    let said = |e: String| crate::away::said(root, &e);
    let real = std::fs::canonicalize(root).map_err(|_| format!("{} isn't connected", crate::away::drive_name(root)))?;
    std::fs::create_dir_all(&lib.dir).map_err(|e| said(e.to_string()))?;
    let db = Catalog::open(&lib.catalog).map_err(|e| said(e.to_string()))?;
    if !lib.on_drive {
        drives::claim(&db, &lib.catalog, root, number.as_deref());
    }
    Ok(Drive { db, file: lib.catalog.clone(), root: root.into(), real, recycle: lib.recycle.clone(), lib: lib.dir.clone(), cache: lib.cache.clone(), number })
}

/// A drive was opened: complete what was under way there when FoxCull ended
/// (`moves::finish`).
pub(crate) fn finish_moves(app: &AppHandle, data_root: &Path, root: &Path, lib: &crate::commands::Library, number: Option<String>) {
    let d = match drive_of(root, lib, number) {
        Ok(d) => d,
        Err(e) => return crate::log::line(&format!("MOVE what was under way can't be looked at: {e}")),
    };
    if d.db.under_way().is_ok_and(|w| w.is_empty()) {
        return;
    }
    // The other drive of a pair: where it was, or by its number wherever it is
    // now. One without a number only counts when the file is there.
    let reach = |p: &crate::moves::Open| -> Option<Drive> {
        let noted = PathBuf::from(p.other.as_ref()?);
        let at = match &p.volume {
            Some(v) => {
                let all = std::iter::once(noted).chain(crate::commands::list_drives().into_iter().map(|t| PathBuf::from(t.path)));
                all.into_iter().find(|r| r.is_dir() && drives::number(r).as_ref() == Some(v))?
            }
            None => Some(noted).filter(|r| crate::relink::same_file(p.stamp, crate::commands::file_stamp(&r.join(&p.dst))))?,
        };
        drive_at(data_root, &at).ok()
    };
    let end = crate::moves::finish(&d, &reach);
    app.state::<Catalog>().lead();
    let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
    if let Some(first) = end.twice.first() {
        let name = first.rsplit('/').next().unwrap_or(first);
        let detail = format!("FoxCull ended while {} being moved, so {} still at the old place too ({name}).", if end.twice.len() == 1 { "it was" } else { "they were" }, if end.twice.len() == 1 { "it is" } else { "they are" });
        emit_job(app, Activity { id: "moves-twice".into(), label: format!("{} at both places", files(end.twice.len())), detail: Some(detail), done: 1, total: 1, state: "done".into(), ..Activity::default() });
    }
}

/// Shows a job in the job centre once it has lasted a moment, and no more often
/// than the eye can follow.
pub(crate) struct Progress<'a> {
    app: &'a AppHandle,
    job: Activity,
    quiet_for: Duration,
    began: Instant,
    last: Cell<Option<Instant>>,
    stop: Option<Arc<AtomicBool>>,
}

impl<'a> Progress<'a> {
    pub fn new(app: &'a AppHandle, id: &str, label: String, unit: Option<&'static str>, quiet_ms: u64) -> Self {
        let job = Activity { id: id.into(), label, unit, state: "running".into(), ..Activity::default() };
        Self { app, job, quiet_for: Duration::from_millis(quiet_ms), began: Instant::now(), last: Cell::new(None), stop: None }
    }
    /// One with a Stop and a Pause. Ask `stopped` between two files.
    pub fn stoppable(mut self) -> Self {
        self.stop = Some(job_token(&self.job.id));
        self.job.cancellable = true;
        self
    }
    /// What it is doing now, for a job of several parts.
    pub fn step(&mut self, what: &str) {
        self.job.detail = Some(what.into());
    }
    /// Waits here while the job is paused.
    pub fn stopped(&self) -> bool {
        let Some(stop) = &self.stop else { return false };
        crate::procs::hold(&self.job.id, stop);
        stop.load(Ordering::SeqCst) || crate::procs::quitting()
    }
    pub fn at(&self, done: u64, total: u64) {
        let due = match self.last.get() {
            None => self.began.elapsed() >= self.quiet_for,
            Some(t) => t.elapsed() >= Duration::from_millis(300),
        };
        if due {
            self.last.set(Some(Instant::now()));
            emit_job(self.app, Activity { done, total, ..self.job.clone() });
        }
    }
    /// It is over. Shown only if the job itself was.
    pub fn end(&self) {
        self.end_with("done", None, None);
    }
    /// The same, with what it came to ("Deleted 40 files").
    pub fn end_with(&self, state: &str, said: Option<String>, detail: Option<String>) {
        if let Some(stop) = &self.stop {
            job_finished(&self.job.id, stop);
            crate::procs::set_paused(&self.job.id, false);
        }
        if self.last.take().is_some() {
            let label = said.unwrap_or_else(|| self.job.label.clone());
            emit_job(self.app, Activity { label, detail, done: 1, total: 1, state: state.into(), cancellable: false, unit: None, ..self.job.clone() });
        }
    }
}

/// Read the files in the Trash that were noted but not read yet, in the
/// background, after `wait` seconds. Called after a delete and when a drive is
/// opened; one at a time, and a call during a run makes it look again.
pub(crate) fn read_removed_soon(app: &AppHandle, wait: u64) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    static AGAIN: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("deleted-files".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(wait));
        loop {
            AGAIN.store(false, Ordering::SeqCst);
            if let Ok(d) = drive(&app) {
                let p = Progress::new(&app, "scan-removed", "Noting deleted files for the Google Photos list".into(), Some("bytes"), 2500);
                removed::finish(&d.db, &d.recycle, None, &|done, total| {
                    p.at(done, total);
                    AGAIN.load(Ordering::SeqCst)
                });
                p.end();
            }
            if !AGAIN.load(Ordering::SeqCst) {
                break;
            }
        }
        BUSY.store(false, Ordering::SeqCst);
        // A call that came between the check and the line above.
        if AGAIN.swap(false, Ordering::SeqCst) {
            read_removed_soon(&app, 0);
        }
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// How many files of this drive are on the list.
#[tauri::command]
pub async fn removed_count(app: AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(drive(&app)?.db.list_removed().len())).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct SavedList {
    path: String,
    /// Files on the list.
    items: usize,
    /// Left out: their photo is still on the drive.
    kept: usize,
    /// Left out: gone before their bytes could be read.
    unread: usize,
}

/// Write the list of deleted files to `path`, as JSON. Files whose photo is still
/// somewhere on the drive are left out, so the whole drive is looked through,
/// the folders excluded from scans too: a photo in one of those is kept all the
/// same.
#[tauri::command]
pub async fn save_removed_list(app: AppHandle, path: String) -> Result<SavedList, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let d = drive(&app)?;
        let mut p = Progress::new(&app, "removed-list", "Making the list for Google Photos".into(), Some("bytes"), 300).stoppable();
        let stopped = |p: &Progress| {
            p.end_with("cancelled", None, Some("No list was saved".into()));
            Err(STOPPED.to_string())
        };
        p.step("Reading the files in the Trash");
        removed::finish(&d.db, &d.recycle, None, &|done, total| {
            p.at(done, total);
            p.stopped()
        });
        p.step("Looking through the drive for photos you still have");
        let mut here = everything(&d.root, &|| {
            p.at(0, 0);
            p.stopped()
        });
        if p.stopped() {
            return stopped(&p);
        }
        if here.is_empty() || !d.root.is_dir() {
            let why = format!("{} can't be read. Is it still connected?", crate::away::drive_name(&d.root));
            p.end_with("error", None, Some(why.clone()));
            return Err(why);
        }
        p.step("Comparing them");
        let known = d.db.cameras_under("");
        for h in &mut here {
            h.shot = known.get(&h.rel).filter(|c| c.mtime == h.mtime && c.size == h.size).map(|c| c.shot.clone());
        }
        let rows = d.db.list_removed();
        let (shots, bytes) = removed::to_check(&rows, &here);
        let mut read = Vec::with_capacity(shots.len());
        for i in shots {
            p.at(0, 0);
            if p.stopped() {
                return stopped(&p);
            }
            let h = &mut here[i];
            let shot = cameras::shot_of(&h.path, media::classify(&h.path));
            h.shot = Some(shot.clone());
            read.push((h.rel.clone(), CameraRow { shot, mtime: h.mtime, size: h.size }));
        }
        let _ = d.db.set_camera_many(&read);
        let total: u64 = bytes.iter().map(|&i| here[i].size as u64).sum();
        let mut done = 0;
        for i in bytes {
            if p.stopped() {
                return stopped(&p);
            }
            let sha1 = removed::sha1_of(&here[i].path, &mut |n| {
                done += n;
                p.at(done, total);
            });
            here[i].sha1 = sha1.ok().map(|x| x.0);
        }
        let kept = removed::kept(&rows, &here);
        let made = removed::list(&rows, &kept, &d.root.to_string_lossy().replace('\\', "/"), now(), &local_offset);
        let out = Path::new(&path).with_extension("json");
        let part = out.with_extension("json.part");
        let written = std::fs::write(&part, &made.json).and_then(|_| std::fs::rename(&part, &out));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&part);
            let why = crate::jobs::drive_fault(&e.to_string(), &out, &out).unwrap_or_else(|| format!("The list couldn't be saved: {e}"));
            p.end_with("error", None, Some(why.clone()));
            return Err(why);
        }
        p.end_with("done", Some("The list for Google Photos is ready".into()), None);
        Ok(SavedList { path: out.to_string_lossy().to_string(), items: made.items, kept: made.kept, unread: made.unread })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Seconds this computer's clock was ahead of UTC at that moment.
fn local_offset(utc: i64) -> i64 {
    use chrono::{Local, Offset, TimeZone};
    Local.timestamp_opt(utc, 0).single().map_or(0, |t| i64::from(t.offset().fix().local_minus_utc()))
}

/// What a stopped job answers; the window keeps quiet about it.
pub const STOPPED: &str = "stopped";

/// Every photo and clip of the drive, outside its Trash.
fn everything(root: &Path, stop: &dyn Fn() -> bool) -> Vec<Here> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        if stop() {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let path = e.path();
            if kind.is_dir() {
                let name = e.file_name().to_string_lossy().to_string();
                if !is_trash_dirname(&name) && !skip_built_in(&dir, &name) && !is_link(&e) {
                    todo.push(path);
                }
            } else if kind.is_file() && media::is_media(&path) {
                let Ok(m) = e.metadata() else { continue };
                let mtime = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                out.push(Here { rel: rel_under(root, &path), path, mtime, size: m.len() as i64, ..Here::default() });
            }
        }
    }
    out
}

/// A Windows junction leads somewhere else, perhaps in a circle.
fn is_link(e: &std::fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        e.metadata().is_ok_and(|m| m.file_attributes() & 0x400 != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = e;
        false
    }
}

/// After a job that wrote through its own connection: what the open catalog keeps
/// in memory (Develop settings) is read again.
pub(crate) fn reread_catalog(app: &AppHandle) {
    app.state::<Catalog>().lead();
}
