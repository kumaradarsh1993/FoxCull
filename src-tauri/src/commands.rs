use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::catalog::{Catalog, VideoSegment};
use crate::drives;
use crate::library::Drive;
use crate::media::{self, Kind};
use crate::moves::{Item, Load, There};
use crate::{thumbs, video};

/// Long edge (px) of the Focus preview for a window that needs `want` pixels.
/// Two sizes only, so a picture is built at most twice. 1920 is sharp on a
/// laptop panel and lets the JPEG decoder pick a 1/2 DCT scale on 12MP phone
/// shots (4000px → 2000px ≥ 1920), ~4x cheaper than full-res; on a 4K monitor
/// it was stretched to twice its size, so a window that big gets 3840.
fn loupe_edge(want: Option<u32>) -> u32 {
    match want {
        Some(w) if w > thumbs::LOUPE_HD => thumbs::LOUPE_4K,
        _ => thumbs::LOUPE_HD,
    }
}

/// Threads the background thumbnail warmer may use. Deliberately small and
/// machine-aware: v0.3.0 warmed across ALL cores, and a dozen simultaneous
/// multi-MB reads thrashed the external SSD so badly that individual reads
/// stalled 50+ seconds and starved the photo the user was looking at. We cap at
/// a quarter of the cores, clamped to 1..=2 — leaving the foreground (loupe +
/// visible cells) plenty of CPU, and keeping the USB-SSD read queue shallow. On
/// the thin XPS 13 (4 cores) this is 1; on the Alienware (12) it's 2.
fn warm_threads() -> usize {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    // Clamped very low: this is I/O-bound, not CPU-bound, and the worst case is a
    // single spinning SATA disk (the user's internal drives), where every extra
    // concurrent original read makes the mechanical head seek-thrash and stalls
    // the foreground thumbnails the user is actually looking at. 1–2 keeps the
    // read queue shallow on an HDD while still using both heads of an SSD.
    (cores / 4).clamp(1, 2)
}

/// Dedicated, size-bounded rayon pool for warming (NOT the global pool, which
/// would grab every core).
pub(crate) fn warm_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(warm_threads())
            .build()
            .expect("warm pool")
    })
}

/// Process-wide state: the currently selected library root and the on-disk
/// thumbnail cache directory (in app-data, never on the user's SSD).
pub struct AppState {
    pub root: Mutex<Option<PathBuf>>,
    /// Thumbnail + poster cache directory. Follows the catalog: when the catalog
    /// is relocated onto the SSD, the cache moves next to it (`<catalogDir>/thumbs`)
    /// so posters/thumbs are generated ONCE and reused on every machine that reads
    /// the SSD — never a separate per-computer cache.
    pub cache_dir: Mutex<PathBuf>,
    /// Where app data (config, default catalog, cache) lives — app-data normally,
    /// or a `foxcull-data` folder next to the exe in portable mode.
    pub data_root: PathBuf,
    /// Current catalog file path (lives inside the active drive's library dir).
    pub catalog_path: Mutex<PathBuf>,
    /// The active library folder (`<drive>/_FoxCull`, or an app-data fallback for
    /// a read-only mount). Holds the catalog, the `thumbs` cache and `recycle`.
    pub lib_dir: Mutex<PathBuf>,
    /// Active per-drive recycle folder (`<libDir>/recycle`) — where folder-mode
    /// deletes land so the in-app Trash can list / restore / purge them.
    pub recycle_dir: Mutex<PathBuf>,
    /// Path to the bundled ffmpeg (next to our exe), or None on a dev build
    /// without it — then video posters fall back to the film placeholder.
    pub ffmpeg: Option<PathBuf>,
    /// Bumped on every folder switch so an in-flight background warming pass for
    /// the previous folder abandons itself instead of fighting for cores.
    pub warm_gen: Arc<AtomicU64>,
    /// Bumped by every folder open and by nothing else, so a newer open makes
    /// the older scan give up. It used to be `warm_gen`, which warming, entering
    /// Focus and "Build previews" bump too: any of those landing during a scan
    /// cancelled it, and a full folder came up as "No photos or videos".
    pub scan_gen: Arc<AtomicU64>,
}

/// `<catalogDir>/thumbs` — the cache lives beside whatever catalog file is in use.
pub fn cache_dir_for(catalog_path: &Path) -> PathBuf {
    catalog_path
        .parent()
        .map(|d| d.join("thumbs"))
        .unwrap_or_else(|| PathBuf::from("thumbs"))
}

/// Bundled per-drive library folder name: `<drive>/_FoxCull` holds that drive's
/// catalog, thumbnail cache and recycle bin, so everything for a drive travels
/// with it.
const LIB_DIRNAME: &str = "_FoxCull";

/// The in-app Trash, at the DRIVE ROOT and deliberately visible: `<drive>\FoxCull
/// Trash`. It used to hide inside `_FoxCull\recycle`, which meant a deleted clip
/// could not be browsed, previewed or played before you committed — the owner
/// could not answer "why did I throw this away?" without leaving the app.
///
/// Flat on purpose (no mirrored folder tree). Provenance lives in the catalog and
/// is mirrored into `_trash-index.json` beside the files, so a lost catalog can
/// no longer strand ~19 GB of media with no record of where it belongs.
pub const TRASH_DIRNAME: &str = "FoxCull Trash";

pub(crate) fn is_trash_dirname(name: &str) -> bool {
    name.eq_ignore_ascii_case(TRASH_DIRNAME)
}

pub(crate) struct Library {
    pub dir: PathBuf,
    pub catalog: PathBuf,
    pub cache: PathBuf,
    pub recycle: PathBuf,
    pub on_drive: bool,
    /// The drive's own catalog, when the drive can't be written to: a copy of it
    /// is opened to look at.
    pub look: Option<PathBuf>,
}

/// Can we create files directly in `dir`? Decides on-drive vs app-data fallback.
fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(".foxcull_write_test.tmp");
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        // Full is another trouble: the catalog there opens, and says so itself.
        Err(e) => e.kind() == std::io::ErrorKind::StorageFull,
    }
}

/// Filesystem-safe id for a drive root, for the app-data fallback dir name.
pub(crate) fn drive_id(root: &Path) -> String {
    let id: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let id = id.trim_matches('_').to_string();
    if id.is_empty() {
        "root".into()
    } else {
        id
    }
}

/// Where this computer keeps the marks of a card it can't write to.
pub(crate) fn kept_here(data_root: &Path, root: &Path) -> PathBuf {
    drives::kept_here(data_root, root, &drive_id(root), drives::number(root).as_deref())
}

/// Resolve the library for a drive: on the drive itself (`<drive>/_FoxCull`) when
/// writable, else a per-drive folder under app-data (read-only mounts — e.g. NTFS
/// on a Mac without Paragon — so rating/culling still works there). A read-only
/// drive that has a catalog shows that one, and takes no marks (`away.rs`).
pub(crate) fn resolve_library(data_root: &Path, root: &Path) -> Library {
    // The catalog decides, not only the top of the drive: on a drive where that
    // takes an administrator, the folders below can be written to all the same.
    let own = root.join(LIB_DIRNAME).join("catalog.sqlite");
    let own_works = || is_writable(&root.join(LIB_DIRNAME)) && std::fs::OpenOptions::new().append(true).open(&own).is_ok();
    let (dir, on_drive) = if is_writable(root) || own_works() {
        (root.join(LIB_DIRNAME), true)
    } else {
        (kept_here(data_root, root), false)
    };
    let look = (!on_drive && own.is_file()).then_some(own);
    // The Trash sits beside the user's folders, not inside our hidden library —
    // that is the whole point of the move. A read-only mount can't host it, so
    // that case keeps the old app-data location.
    let recycle = if on_drive || look.is_some() {
        root.join(TRASH_DIRNAME)
    } else {
        dir.join("recycle")
    };
    Library {
        catalog: dir.join(if look.is_some() { crate::away::LOOKING } else { "catalog.sqlite" }),
        look,
        cache: dir.join("thumbs"),
        recycle,
        dir,
        on_drive,
    }
}

/// Where the catalog of the drive `root` knows files of these names: the index
/// in `names`, and the path from the drive's root. Only looks: a drive FoxCull
/// has no catalog for stays untouched.
pub(crate) fn catalog_names(data_root: &Path, root: &Path, names: &[String]) -> Vec<(usize, String)> {
    let on_drive = root.join(LIB_DIRNAME).join("catalog.sqlite");
    let here = kept_here(data_root, root).join("catalog.sqlite");
    [on_drive, here].iter().filter(|p| p.is_file()).flat_map(|p| crate::catalog::names_in(p, names)).collect()
}

// ── background-activity reporting (the job centre, bottom of the sidebar) ────
//
// Every long-running backend job emits `activity` events the frontend folds
// into one progress card + expandable list, so "why is the disk busy / what is
// still loading / when will it finish" is always answerable at a glance.
// `total == 0` means indeterminate (a spinner, no percentage).

#[derive(Clone, Serialize, Default)]
pub struct Activity {
    pub id: String,
    pub label: String,
    pub done: u64,
    pub total: u64,
    /// "running" | "done" | "error" | "cancelled"
    pub state: String,
    /// Second line under the label ("file 3 of 24 · IMG_2041.CR2").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What `done`/`total` count: "bytes" makes the job centre show sizes and
    /// a transfer speed. Absent = items (or a percentage when total is 100).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<&'static str>,
    /// The job can be stopped with `cancel_job(id)`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cancellable: bool,
    /// Paused by the owner (a merge): no progress until resumed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// The file a finished job made ("Show in folder").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// How far exactly, 0 to 1, for a job whose `done` counts in whole percents:
    /// one of an hour moves by one percent in half a minute, too seldom to tell
    /// the time left or that it still moves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact: Option<f64>,
}

fn emit_activity(app: &AppHandle, id: &str, label: &str, done: u64, total: u64, state: &str) {
    emit_job(
        app,
        Activity {
            id: id.to_string(),
            label: label.to_string(),
            done,
            total,
            state: state.to_string(),
            // Housekeeping nobody misses when it is stopped (see `cancel_job`).
            cancellable: state == "running" && ["warm:", "strip:", "scrub:"].iter().any(|p| id.starts_with(p)),
            ..Default::default()
        },
    );
}

pub(crate) fn emit_job(app: &AppHandle, a: Activity) {
    let _ = app.emit("activity", a);
}

// Stop buttons. A job that can be stopped registers a flag under its activity
// id; `cancel_job` sets it and the job's loop notices at its next chunk. Edit's
// exports queue up and have a Stop each: exports.rs.
static JOB_CANCELS: std::sync::LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// Register a cancellable job and return its flag. Re-registering an id that
/// is still running hands back a fresh flag (the old run is finished by then).
pub(crate) fn job_token(id: &str) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    JOB_CANCELS.lock().insert(id.to_string(), flag.clone());
    flag
}

pub(crate) fn job_finished(id: &str, flag: &Arc<AtomicBool>) {
    let mut map = JOB_CANCELS.lock();
    if map.get(id).is_some_and(|f| Arc::ptr_eq(f, flag)) {
        map.remove(id);
    }
}

/// Stop a running job (a move, a merge). Returns false when nothing by that id
/// is running any more.
#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, id: String) -> bool {
    if id == "edit-export" {
        crate::procs::set_paused(&id, false);
        return crate::exports::stop(None);
    }
    // Housekeeping that a newer folder ends the same way.
    if id.starts_with("warm:") {
        state.warm_gen.fetch_add(1, Ordering::SeqCst);
        return true;
    }
    if id.starts_with("strip:") || id.starts_with("scrub:") {
        cancel_all_sprites();
        return true;
    }
    let found = match JOB_CANCELS.lock().get(&id) {
        Some(flag) => {
            flag.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    };
    // A paused ffmpeg writes nothing, so its watcher would never get to see the
    // stop flag: let it run again to be stopped.
    crate::procs::set_paused(&id, false);
    found || crate::procs::kill_job(&id)
}

/// Seconds since the Unix epoch.
pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// If `path` is taken, append " (2)", " (3)", … before the extension. For a file
/// that is made there right away; one that is moved there goes through `place::put`,
/// which can't replace what came in between.
pub(crate) fn uniquify(path: PathBuf) -> PathBuf {
    crate::place::free_name(path, &|p| p.exists())
}

#[derive(Serialize)]
pub struct TreeDir {
    pub name: String,
    pub path: String,
    pub has_children: bool,
}

#[derive(Serialize, Default)]
pub struct MediaItem {
    pub name: String,
    pub path: String,
    pub rel: String,
    pub kind: String,
    pub ext: String,
    pub mtime: i64, // file modified time (epoch secs) — for date sorting
    pub size: u64,  // file size in bytes — for the Details view + size sorting
    pub rating: i64,
    pub label: Option<String>,
    pub flag: Option<String>,
    pub tags: Vec<String>,
    /// Events this file belongs to, in join order — `[0]` is its primary event
    /// (the one the grid groups it under when several apply).
    pub events: Vec<String>,
    /// True for a catalog entry whose file was not on disk at the last scan.
    /// The row still carries every mark; the grid draws it as a "?" placeholder
    /// so the metadata can be relinked instead of silently lost.
    pub missing: bool,
    /// A video's marked in/out ranges (subclips, else its trim). Empty = the
    /// whole clip. Carried to the Edit window when the clip is dragged there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ranges: Vec<VideoSegment>,
    /// Taken out of its stack for good (`library::set_apart`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// A clip exported from a video in the same list: that video (`clips.rs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_of: Option<String>,
}

#[derive(Serialize)]
pub struct MediaProbe {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: Option<String>,
    pub camera: Option<String>,
    pub captured: Option<i64>,
    /// True when the clip carries an HDR transfer (PQ/smpte2084 or HLG/arib-std-b67)
    /// — the signal the Instagram export uses to tone-map down to SDR.
    pub hdr: bool,
    /// Of the two kinds of HDR it is PQ, not HLG. One file can only be one of them.
    pub pq: bool,
    /// Has a sound track (drones record none).
    pub audio: bool,
}

#[derive(Serialize)]
pub struct TrashOutcome {
    pub deleted: usize,
    pub failed: Vec<String>,
    pub errors: Vec<String>,
    /// Trash keys (`stored`) of the files that landed in the in-app Trash, in
    /// dispose order — the frontend keeps these so an Undo can restore exactly
    /// this batch. Empty in OS-recycle-bin mode, where we hold no handle on
    /// what the shell took.
    pub trashed: Vec<String>,
    /// Stopped half way (Ctrl+Z): the files not named here weren't touched.
    pub cancelled: bool,
}

/// Path relative to the active library root, using `/` separators so the same
/// catalog key is produced on Windows and macOS.
pub(crate) fn rel_of(root: &Option<PathBuf>, abs: &str) -> String {
    if let Some(r) = root {
        if let Ok(rel) = Path::new(abs).strip_prefix(r) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    abs.replace('\\', "/")
}

fn has_unsafe_components(path: &Path) -> bool {
    path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn canonical_existing(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("path must be absolute".into());
    }
    std::fs::canonicalize(path).map_err(|e| format!("invalid path: {e}"))
}

fn canonical_dir(path: &Path) -> Result<PathBuf, String> {
    let p = canonical_existing(path)?;
    if !p.is_dir() {
        return Err("not a directory".into());
    }
    Ok(p)
}

pub(crate) fn canonical_file(path: &Path) -> Result<PathBuf, String> {
    let p = canonical_existing(path)?;
    if !p.is_file() {
        return Err("not a file".into());
    }
    Ok(p)
}

fn within(path: &Path, root: &Path) -> bool {
    path == root || path.starts_with(root)
}

pub(crate) fn canonical_active_root(root: &Option<PathBuf>) -> Result<PathBuf, String> {
    let root = root.as_ref().ok_or("open a folder first")?;
    canonical_dir(root)
}

pub(crate) fn canonical_lib_dir(lib_dir: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(lib_dir).ok()
}

pub(crate) fn validate_active_media_file(
    active_root: &Path,
    lib_dir: Option<&PathBuf>,
    path: &str,
) -> Result<PathBuf, String> {
    let src = canonical_file(Path::new(path))?;
    if !within(&src, active_root) {
        return Err("that file isn't on the drive that is open".into());
    }
    if let Some(lib) = lib_dir {
        if within(&src, lib) {
            return Err("refusing to operate inside the app library folder".into());
        }
    }
    if !media::is_media(&src) {
        return Err("not a supported media file".into());
    }
    Ok(src)
}

fn validate_active_dir(
    active_root: &Path,
    lib_dir: Option<&PathBuf>,
    path: &str,
) -> Result<PathBuf, String> {
    let dir = canonical_dir(Path::new(path))?;
    if !within(&dir, active_root) {
        return Err("that folder isn't on the drive that is open".into());
    }
    if let Some(lib) = lib_dir {
        if within(&dir, lib) {
            return Err("refusing to use the app library folder as a destination".into());
        }
    }
    Ok(dir)
}

/// A media file wherever it lives, for the Edit and Merge windows. Their clips
/// can come from a drive other than the one the library has open right now:
/// the owner switches drives while the merge window is up, or puts SSD and
/// phone clips on one timeline. Never a file inside FoxCull's own data.
fn validate_media_anywhere(state: &AppState, path: &str) -> Result<PathBuf, String> {
    let p = canonical_file(Path::new(path))?;
    if !media::is_media(&p) {
        return Err("not a supported media file".into());
    }
    let in_library = p
        .components()
        .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(LIB_DIRNAME));
    if in_library || within(&p, &state.data_root) {
        return Err("refusing to use a file inside FoxCull's library folder".into());
    }
    Ok(p)
}

pub(crate) fn is_audio_file(path: &Path) -> bool {
    matches!(
        media::ext_lower(path).as_str(),
        "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "opus" | "aif" | "aiff"
    )
}

pub(crate) fn rel_under(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().replace('\\', "/"))
}

pub(crate) fn safe_recycle_child(recycle: &Path, stored: &str) -> Result<PathBuf, String> {
    let rel = Path::new(stored);
    if rel.is_absolute() || has_unsafe_components(rel) {
        return Err("invalid trash entry".into());
    }
    let root = canonical_dir(recycle)?;
    let path = root.join(rel);
    if path.exists() {
        let canon = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
        if !within(&canon, &root) {
            return Err("trash entry escapes the recycle folder".into());
        }
        Ok(canon)
    } else {
        Ok(path)
    }
}

fn restore_target(drive: &Path, orig: &str) -> Result<PathBuf, String> {
    let rel = Path::new(orig);
    if rel.is_absolute() || has_unsafe_components(rel) {
        return Err("invalid restore target".into());
    }
    let root = canonical_dir(drive)?;
    let target = root.join(rel);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let canon_parent = canonical_dir(parent)?;
        if !within(&canon_parent, &root) {
            return Err("restore target escapes the active drive".into());
        }
    }
    Ok(target)
}

#[derive(Serialize)]
pub struct LibraryInfo {
    /// The drive/volume root — the library root that catalog keys are relative to.
    pub root: String,
    /// The active library folder (`<drive>/_FoxCull` or app-data fallback).
    pub dir: String,
    pub catalog: String,
    pub recycle: String,
    /// True when the library lives on the drive itself; false = app-data fallback
    /// (the drive root wasn't writable, e.g. a read-only mount or `C:\`).
    pub on_drive: bool,
    /// Whether the opened drive root is writable (proxy for "can delete here").
    pub writable: bool,
    /// Where marks go: "drive"; "here" = the drive can't be written to and has no
    /// catalog, so they are kept on this computer; "none" = it can't be written
    /// to, and its own catalog is only looked at.
    pub marks: &'static str,
    /// Files whose marks were kept on this computer while the drive couldn't be
    /// written to, and that nobody can say for sure are the same files.
    pub left_here: usize,
}

fn marks_go(on_drive: bool, catalog: &Path) -> &'static str {
    match on_drive {
        true => "drive",
        false if catalog.ends_with(crate::away::LOOKING) => "none",
        false => "here",
    }
}

/// Activate the library for the drive that `root` lives on, switching the catalog,
/// thumbnail cache and recycle folder to that drive's bundled `_FoxCull` folder
/// (auto per-drive). Idempotent — re-activating the same drive is a no-op. Adds
/// the drive + cache + recycle to the asset-protocol scope so originals and
/// cached previews can be served to the webview.
///
/// A drive that has only a legacy `<drive>/fox-cull.catalog` starts from what is
/// in that one; the file itself is kept. NOTHING seeds a drive's catalog from
/// ANOTHER drive's: keys are paths relative to the drive's root, so every row
/// would describe a file that isn't here (E: once claimed a film of F: missing).
#[tauri::command(async)]
pub fn set_library_root(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    root: String,
) -> Result<LibraryInfo, String> {
    let p = PathBuf::from(&root);
    if !p.is_dir() {
        return Err("it isn't connected".into());
    }
    let drive = drives::root_of(&root).ok_or("FoxCull can't tell which drive it is on")?;
    // From here on until the drive is open, no job begins.
    let _switch = drives::SWITCH.write();
    let lib = resolve_library(&state.data_root, &drive);
    let number = drives::number(&drive);

    let current = state.catalog_path.lock().clone();
    // The same path can be another card by now.
    let swapped = current == lib.catalog && drives::swapped(number.as_deref());
    if current != lib.catalog || swapped {
        if swapped {
            crate::log::line(&format!("CATALOG another card is at {} now", drive.display()));
            crate::faces::cmds::drive_gone();
            catalog.let_go();
        }
        std::fs::create_dir_all(&lib.dir).map_err(|e| e.to_string())?;
        if let Some(own) = &lib.look {
            crate::away::copy_to_look(own, &lib.catalog).map_err(|e| format!("its catalog can't be read: {e}"))?;
            crate::log::line(&format!("CATALOG {} can't be written to: looking at a copy of its catalog", drive.display()));
        } else {
            std::fs::create_dir_all(&lib.recycle).ok();
        }
        if !lib.catalog.exists() {
            let legacy = drive.join("fox-cull.catalog");
            if lib.on_drive && legacy.is_file() {
                if let Err(e) = crate::trash_can::adopt_catalog(&legacy, &lib.catalog) {
                    crate::log::line(&format!("CATALOG {} can't be taken over: {e}", legacy.display()));
                    // Not one of ours, or broken: it stays where it is and a new
                    // one begins. Anything else (in use, no room) may pass.
                    if !(e.contains("not a database") || e.contains("malformed")) {
                        return Err(format!("its catalog from an earlier version can't be read: {e}"));
                    }
                }
                // Adopt the legacy `<drive>/thumbs` cache too, if present.
                let legacy_thumbs = drive.join("thumbs");
                if legacy_thumbs.is_dir() && lib.catalog.is_file() && !lib.cache.exists() {
                    let _ = std::fs::rename(&legacy_thumbs, &lib.cache);
                }
                let mut cfg = crate::config::load(&state.data_root);
                if cfg.catalog_path.take().is_some() {
                    crate::config::save(&state.data_root, &cfg);
                }
            }
        }
        std::fs::create_dir_all(&lib.cache).ok();

        catalog
            .reopen_as(&lib.catalog, lib.look.is_some())
            .map_err(|e| format!("its catalog can't be opened: {e}"))?;
        *state.catalog_path.lock() = lib.catalog.clone();
        *state.cache_dir.lock() = lib.cache.clone();
        *state.lib_dir.lock() = lib.dir.clone();
        *state.recycle_dir.lock() = lib.recycle.clone();
        *state.root.lock() = Some(drive.clone());
        drives::opened(number.clone());
        if lib.look.is_none() {
            if !lib.on_drive {
                drives::claim(&catalog, &lib.catalog, &drive, number.as_deref());
            }
            // What was under way when FoxCull ended last time. Before the folder
            // is listed, so that its marks are where the files are.
            crate::library::finish_moves(&app, &state.data_root, &drive, &lib, number);
            // Relocate a pre-existing hidden recycle folder into the visible Trash.
            // Same volume, so even an 18 GB clip is an instant rename.
            crate::trash_can::take_over(&lib.dir.join("recycle"), &lib.recycle, &catalog);
        }
        // Marks that this computer kept while the drive couldn't be written to.
        let kept = kept_here(&state.data_root, &drive).join("catalog.sqlite");
        crate::away::drive_takes_marks(&app, lib.on_drive.then_some(kept.as_path()), &drive, &catalog);
        let _ = app.asset_protocol_scope().allow_directory(&lib.cache, true);
        let _ = app.asset_protocol_scope().allow_directory(&lib.recycle, true);
    }

    *state.root.lock() = Some(drive.clone());
    crate::developed::set_root(&drive);
    let _ = app.asset_protocol_scope().allow_directory(&drive, true);
    crate::faces::cmds::drive_opened(&drive, &lib.dir);
    // Files deleted earlier whose bytes weren't read before the app closed. Not
    // now: the folder being opened comes first.
    crate::library::read_removed_soon(&app, 20);

    Ok(LibraryInfo {
        root: drive.to_string_lossy().to_string(),
        dir: lib.dir.to_string_lossy().to_string(),
        catalog: lib.catalog.to_string_lossy().to_string(),
        recycle: lib.recycle.to_string_lossy().to_string(),
        on_drive: lib.on_drive,
        writable: is_writable(&drive),
        marks: marks_go(lib.on_drive, &lib.catalog),
        left_here: crate::away::left_here(),
    })
}

/// Immediate subdirectories of `dir` (for the lazy folder tree). Dotfolders and
/// internal FoxCull library/cache folders are hidden.
///
/// `has_children` is reported **optimistically** (always true): probing it
/// eagerly meant an extra `read_dir` PER child, an N+1 stat storm that made
/// expanding a folder on the USB SSD take seconds. We instead show the expand
/// chevron for every folder and let the UI hide it the moment an expand turns up
/// no subfolders — one cheap `read_dir` per expand instead of one per sibling.
#[tauri::command]
pub fn list_tree(dir: String) -> Result<Vec<TreeDir>, String> {
    let p = Path::new(&dir);
    let read = std::fs::read_dir(p).map_err(|e| format!("read_dir failed: {e}"))?;
    let mut out: Vec<TreeDir> = read
        .filter_map(|e| e.ok())
        // file_type() is free on Windows (cached from the enumeration) — no stat.
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            // Same rule the media walk uses (see `skip_dir`). The Trash folder
            // is listed separately: it has its own pinned entry at the foot of
            // the sidebar, so it isn't mixed in among the drive's folders.
            if skip_dir(p, &name) || is_trash_dirname(&name) {
                return None;
            }
            Some(TreeDir {
                name,
                path: e.path().to_string_lossy().to_string(),
                has_children: true,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

/// The user's scan exclusions (Settings → Excluded folders), pushed from the
/// frontend whenever they change and persisted there. The built-in groups
/// default ON so a walk that starts before the frontend has pushed anything is
/// still safe — the unsafe direction is the one that costs minutes.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScanExcludes {
    pub windows_system: bool,
    pub macos_system: bool,
    pub app_data: bool,
    pub developer: bool,
    pub games: bool,
    /// Specific folders (absolute paths). The folder and everything inside it.
    pub paths: Vec<String>,
    /// Folder names skipped wherever they appear; `*` matches any run of
    /// characters. Case-insensitive.
    pub names: Vec<String>,
}

impl Default for ScanExcludes {
    fn default() -> Self {
        Self {
            windows_system: true,
            macos_system: true,
            app_data: true,
            developer: true,
            games: true,
            paths: Vec::new(),
            names: Vec::new(),
        }
    }
}

impl ScanExcludes {
    /// Paths/names pre-normalised once here, not per directory in the walk.
    fn normalised(mut self) -> Self {
        self.paths = self.paths.iter().map(|p| norm_path(p)).filter(|p| !p.is_empty()).collect();
        self.names = self
            .names
            .iter()
            .map(|n| n.trim().to_ascii_lowercase())
            .filter(|n| !n.is_empty())
            .collect();
        self
    }
}

fn scan_excludes() -> &'static parking_lot::RwLock<ScanExcludes> {
    static EX: std::sync::OnceLock<parking_lot::RwLock<ScanExcludes>> = std::sync::OnceLock::new();
    EX.get_or_init(|| parking_lot::RwLock::new(ScanExcludes::default()))
}

#[tauri::command]
pub fn set_scan_excludes(excludes: ScanExcludes) {
    *scan_excludes().write() = excludes.normalised();
}

/// Case-folded, separator-trimmed form used to compare exclude paths. Both
/// Windows and macOS filesystems are case-insensitive by default.
fn norm_path(p: &str) -> String {
    let mut s = p.trim().to_lowercase();
    if cfg!(windows) {
        s = s.replace('/', "\\");
    }
    while s.len() > 1 && (s.ends_with('/') || s.ends_with('\\')) && !s.ends_with(":\\") {
        s.pop();
    }
    s
}

/// `*` wildcard match, nothing else special — the whole syntax an exclude
/// rule needs, and small enough to explain in one line of the UI.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut rest = text;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            match rest.strip_prefix(part) {
                Some(r) => rest = r,
                None => return false,
            }
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else if let Some(at) = rest.find(part) {
            rest = &rest[at + part.len()..];
        } else {
            return false;
        }
    }
    true
}

/// The one rule every folder walk uses — the tree, the media scan, the folder
/// badges and the relink pass. One function so they cannot drift: a folder the
/// tree offers but the scanner skips reads as a broken scan, and badges that
/// count what the scan skips promise photos that never appear.
fn skip_dir(parent: &Path, name: &str) -> bool {
    skip_dir_with(parent, name, &scan_excludes().read())
}

/// `skip_dir` without the owner's own excluded folders and names: for work that
/// must see every photo there is.
pub(crate) fn skip_built_in(parent: &Path, name: &str) -> bool {
    skip_dir_with(parent, name, &ScanExcludes { developer: false, games: false, ..ScanExcludes::default() })
}

/// Why this is not one flat name list: the names that matter are only
/// unambiguous in a particular PLACE. `C:\Windows` and `/System` are the OS;
/// `D:\Shoots\Architecture\Windows` and `/Volumes/SSD/Library` are someone's
/// photos. So the built-in rules come in three shapes:
///
///   * machine-owned names, skipped wherever they appear (`node_modules`,
///     `AppData`, game libraries, bundles like `Foo.app`);
///   * OS folders, skipped only directly under a drive root (Windows) or the
///     boot volume root (macOS);
///   * the per-user app folders, skipped only directly inside a home folder
///     (`~/Library`).
///
/// Opening the boot drive on a Mac used to walk 241,138 files in 71 s, almost
/// all of them icons and UI assets inside `/System`, `/Library` and `.app`
/// bundles, and left a 234 MB cache behind for nothing.
fn skip_dir_with(parent: &Path, name: &str, ex: &ScanExcludes) -> bool {
    let lower = name.to_ascii_lowercase();
    // Always, whatever the settings say: hidden folders, FoxCull's own library,
    // OS bookkeeping nobody can open anyway, and the boot volume's mount points.
    // `/Volumes` holds every other drive (each already has its own tree entry)
    // and `/System/Volumes/Data` is the user's data a SECOND time, so walking
    // either turns one drive into all of them.
    if name.starts_with('.')
        || lower.starts_with("_foxcull")
        || matches!(lower.as_str(), "$recycle.bin" | "system volume information")
        || (lower == "volumes" && (is_boot_root(parent) || parent == Path::new("/System")))
    {
        return true;
    }
    (ex.windows_system && (is_windows_setup_dir(&lower) || (is_drive_root(parent) && is_windows_root_dir(&lower))))
        || (ex.macos_system && is_boot_root(parent) && is_macos_root_dir(&lower))
        || (ex.app_data
            && (is_app_data_dir(&lower) || is_macos_bundle_dir(&lower) || (is_home_dir(parent) && is_home_app_dir(&lower))))
        || (ex.developer && is_developer_dir(&lower))
        || (ex.games && is_game_dir(&lower))
        || ex.names.iter().any(|pat| wildcard_match(pat, &lower))
        || (!ex.paths.is_empty() && {
            let full = norm_path(&parent.join(name).to_string_lossy());
            ex.paths.iter().any(|p| *p == full)
        })
}

/// Leftovers of Windows setup, upgrades and resets. Always at a drive root in
/// practice, but the names are unambiguous anywhere.
fn is_windows_setup_dir(lower: &str) -> bool {
    matches!(
        lower,
        "windows.old" | "$windows.~bt" | "$windows.~ws" | "$sysreset" | "$winreagent" | "$getcurrent" | "config.msi" | "msocache"
    )
}

/// Per-user application data on Windows. (macOS's `~/Library` is anchored to
/// the home folder instead — see `is_home_app_dir`.)
fn is_app_data_dir(lower: &str) -> bool {
    matches!(lower, "appdata" | "windowsapps")
}

/// Developer tooling: hundreds of thousands of files, never a photo.
fn is_developer_dir(lower: &str) -> bool {
    matches!(lower, "node_modules" | "bower_components" | "__pycache__" | "site-packages" | "venv" | "deriveddata")
}

/// Game libraries: tens of thousands of textures that match the image filter
/// exactly.
fn is_game_dir(lower: &str) -> bool {
    matches!(lower, "steamapps" | "steamlibrary" | "xboxgames" | "epic games" | "riot games" | "gog games")
}

/// Windows OS folders, skipped only directly under a drive root (`C:\`, `D:\`).
fn is_windows_root_dir(lower: &str) -> bool {
    matches!(
        lower,
        "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "recovery"
            | "perflogs"
            | "intel"
            | "amd"
            | "nvidia"
            | "drivers"
            | "onedrivetemp"
            | "inetpub"
    )
}

/// macOS OS folders, skipped only directly under the boot volume (`/`). An
/// external disk's `Library` or `Applications` folder is left alone — there is
/// no OS on it, so the folder is far more likely to be the user's.
fn is_macos_root_dir(lower: &str) -> bool {
    matches!(
        lower,
        "system"
            | "library"
            | "applications"
            | "private"
            | "usr"
            | "bin"
            | "sbin"
            | "opt"
            | "cores"
            | "dev"
            | "etc"
            | "var"
            | "tmp"
            | "network"
            | "developer"
    )
}

/// App folders inside a home folder: `~/Library` (caches, app support,
/// containers) and `~/Applications`. Windows' equivalent, `AppData`, matches
/// anywhere because the name is unambiguous.
fn is_home_app_dir(lower: &str) -> bool {
    matches!(lower, "library" | "applications")
}

/// `C:\` or `/` — a path with no parent.
fn is_drive_root(p: &Path) -> bool {
    p.parent().is_none()
}

/// The root of the volume the OS boots from. On macOS that is `/`, and also
/// `/Volumes/Macintosh HD`, which is a symlink straight back to `/` (the tree
/// used to list it as a second drive, and opening it walked the whole system).
fn is_boot_root(p: &Path) -> bool {
    if p == Path::new("/") {
        return true;
    }
    cfg!(target_os = "macos")
        && p.parent() == Some(Path::new("/Volumes"))
        && std::fs::read_link(p).map(|t| t == Path::new("/")).unwrap_or(false)
}

/// `C:\Users\<you>` or `/Users/<you>`.
fn is_home_dir(p: &Path) -> bool {
    p.parent()
        .and_then(|g| g.file_name())
        .map(|n| n.eq_ignore_ascii_case("users"))
        .unwrap_or(false)
}

/// macOS bundles are ordinary DIRECTORIES with a known suffix, so a plain
/// recursive walk descends into them and scrapes out every icon, toolbar image
/// and asset the developer shipped. That is the bulk of the junk seen when
/// opening a Mac disk: `Something.app/Contents/Resources` is full of `.png`
/// and `.tiff` files that match the media filter perfectly.
///
/// Matching on the suffix rather than a name list is what makes this work —
/// there is no finite set of app names to enumerate.
///
/// `.photoslibrary` is deliberately NOT here: that one genuinely holds the
/// user's own photos, and silently hiding it would lose real work.
fn is_macos_bundle_dir(lower: &str) -> bool {
    const BUNDLE_SUFFIXES: [&str; 9] = [
        ".app",
        ".framework",
        ".bundle",
        ".plugin",
        ".kext",
        ".xpc",
        ".appex",
        ".lproj",
        ".xcassets",
    ];
    BUNDLE_SUFFIXES.iter().any(|suf| lower.ends_with(suf))
}

/// Is `dir` the root of the drive the OS runs from — `C:\` (really
/// `%SystemDrive%`), `/`, or macOS's `/Volumes/Macintosh HD` alias? The app will
/// not silently reopen one of these at launch: it is the one folder whose scan
/// costs minutes, and landing in it by accident is how the 241k-file walk
/// happened. Other drive roots (an SSD, a camera card) reopen as normal.
#[tauri::command]
pub fn is_system_root(dir: String) -> bool {
    #[cfg(windows)]
    {
        let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let trim = |s: &str| s.trim_end_matches(['\\', '/']).to_string();
        trim(&dir).eq_ignore_ascii_case(&trim(&sys))
    }
    #[cfg(not(windows))]
    {
        is_boot_root(Path::new(&dir))
    }
}

#[derive(Serialize)]
pub struct SuggestedFolder {
    pub label: String,
    pub path: String,
    /// "pictures" | "videos" | "desktop" | "downloads" | "card" — picks the icon.
    pub kind: &'static str,
}

/// Starting points for the welcome screen: the OS's own media folders (resolved
/// through the platform's known-folder APIs, so a relocated or localised
/// Pictures folder is still found), plus any drive with a camera `DCIM` folder
/// at its root. Only folders that exist are returned.
#[tauri::command]
pub fn suggested_folders(app: AppHandle) -> Vec<SuggestedFolder> {
    let mut out: Vec<SuggestedFolder> = Vec::new();
    let paths = app.path();
    let videos = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
    for (label, kind, p) in [
        ("Pictures", "pictures", paths.picture_dir().ok()),
        (videos, "videos", paths.video_dir().ok()),
        ("Desktop", "desktop", paths.desktop_dir().ok()),
        ("Downloads", "downloads", paths.download_dir().ok()),
    ] {
        if let Some(p) = p.filter(|p| p.is_dir()) {
            out.push(SuggestedFolder {
                label: label.into(),
                path: p.to_string_lossy().to_string(),
                kind,
            });
        }
    }
    for d in list_drives() {
        if d.name == "Home" || is_system_root(d.path.clone()) {
            continue;
        }
        let dcim = Path::new(&d.path).join("DCIM");
        if dcim.is_dir() {
            out.push(SuggestedFolder {
                label: d.name.trim_end_matches(['\\', '/']).to_string(),
                path: dcim.to_string_lossy().to_string(),
                kind: "card",
            });
        }
    }
    out
}

#[cfg(test)]
mod scan_filter_tests {
    use super::{skip_dir_with, wildcard_match, ScanExcludes};
    use std::path::Path;

    fn skipped(parent: &str, name: &str) -> bool {
        skip_dir_with(Path::new(parent), name, &ScanExcludes::default())
    }

    fn none() -> ScanExcludes {
        ScanExcludes {
            windows_system: false,
            macos_system: false,
            app_data: false,
            developer: false,
            games: false,
            paths: vec![],
            names: vec![],
        }
    }

    #[test]
    fn skips_macos_system_dirs_at_boot_root() {
        for d in ["System", "Library", "Applications", "private", "usr", "opt", "Volumes"] {
            assert!(skipped("/", d), "/{d} should be skipped");
        }
    }

    #[test]
    fn skips_library_in_home_only() {
        assert!(skipped("/Users/alex", "Library"));
        assert!(skipped("/Users/alex", "Applications"));
        // A photo folder that happens to be called Library, on an external disk.
        assert!(!skipped("/Volumes/SSD", "Library"));
        assert!(!skipped("/Users/alex/Pictures", "Library"));
    }

    #[test]
    fn os_names_deeper_in_a_tree_are_kept() {
        // Photos OF windows, a shoot called "System", a PhotoRec-style "Recovery".
        for (parent, d) in [
            ("/Volumes/SSD/Architecture", "Windows"),
            ("/Users/alex/Pictures", "System"),
            ("/Volumes/SSD", "Recovery"),
            ("/Users/alex/Pictures", "Private"),
        ] {
            assert!(!skipped(parent, d), "{parent}/{d} must NOT be skipped");
        }
    }

    #[test]
    fn skips_machine_dirs_anywhere() {
        for d in ["node_modules", "AppData", "steamapps", "SteamLibrary", "XboxGames", "Windows.old"] {
            assert!(skipped("/Volumes/SSD/deep/folder", d), "{d} should be skipped");
        }
    }

    #[test]
    fn skips_app_bundles_by_suffix() {
        // The whole point: there is no finite list of app names.
        for d in ["Photos.app", "some random thing.app", "WebKit.framework", "x.bundle"] {
            assert!(skipped("/Users/alex/Downloads", d), "{d} should be skipped");
        }
    }

    #[test]
    fn keeps_real_photo_folders() {
        for d in [
            "Pictures",
            "DCIM",
            "My Library of shots", // contains "library" but is not it
            "holiday.app.photos",  // ends in .photos, not .app
            "2026-goa.photoslibrary", // the user's real photo library
        ] {
            assert!(!skipped("/", d), "{d} must NOT be skipped");
            assert!(!skipped("/Users/alex", d), "{d} must NOT be skipped");
        }
    }

    #[test]
    fn groups_switch_off_independently() {
        let mut ex = none();
        ex.games = true;
        assert!(skip_dir_with(Path::new("/x"), "steamapps", &ex));
        assert!(!skip_dir_with(Path::new("/"), "Library", &ex));
        assert!(!skip_dir_with(Path::new("/x"), "node_modules", &ex));
        assert!(!skip_dir_with(Path::new("/x"), "Photos.app", &ex));
    }

    #[test]
    fn internals_are_skipped_even_with_every_group_off() {
        let ex = none();
        let root = Path::new("/");
        assert!(skip_dir_with(root, ".Spotlight-V100", &ex));
        assert!(skip_dir_with(root, "_FoxCull", &ex));
        assert!(skip_dir_with(root, "Volumes", &ex));
        assert!(skip_dir_with(root, "$RECYCLE.BIN", &ex));
    }

    #[test]
    fn custom_names_and_paths() {
        let ex = ScanExcludes {
            names: vec!["proxy".into(), "*_cache".into()],
            paths: vec!["/Volumes/SSD/Old Exports/".into()],
            ..none()
        }
        .normalised();
        assert!(skip_dir_with(Path::new("/Volumes/SSD/shoot"), "Proxy", &ex));
        assert!(skip_dir_with(Path::new("/Volumes/SSD/shoot"), "render_cache", &ex));
        assert!(!skip_dir_with(Path::new("/Volumes/SSD/shoot"), "proxy shots", &ex));
        assert!(skip_dir_with(Path::new("/Volumes/SSD"), "old exports", &ex));
        assert!(!skip_dir_with(Path::new("/Volumes/SSD"), "Old Exports 2", &ex));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*", "anything"));
        assert!(wildcard_match("raw*", "raw_backup"));
        assert!(wildcard_match("*backup", "raw_backup"));
        assert!(wildcard_match("a*c*e", "abcde"));
        assert!(!wildcard_match("a*c*e", "abcd"));
        assert!(!wildcard_match("raw", "raw_backup"));
    }

    #[cfg(windows)]
    #[test]
    fn skips_windows_system_dirs_at_drive_root_only() {
        for d in ["Windows", "Program Files", "Program Files (x86)", "ProgramData", "PerfLogs"] {
            assert!(skipped("C:\\", d), "C:\\{d} should be skipped");
            assert!(!skipped("D:\\Shoots", d), "D:\\Shoots\\{d} must NOT be skipped");
        }
    }
}

/// Recursively gather media file paths under `dir`. Uses `file_type()` (free on
/// Windows, no extra stat) and does NOT follow symlinks, so symlink loops can't
/// hang the walk. Hidden folders (dotfolders) are skipped.
///
/// `tick` is called at every directory with the running file count and returns
/// `true` to abandon the walk. It carries both jobs deliberately: a folder
/// switch must abandon an in-flight walk instead of racing it, and a drive-root
/// walk that runs for minutes must report progress or it looks like a hang.
pub(crate) fn collect_cancellable(
    dir: &Path,
    recursive: bool,
    out: &mut Vec<(PathBuf, i64, u64)>,
    tick: &dyn Fn(usize) -> bool,
) {
    if tick(out.len()) {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        let ft = match entry.file_type() {
            Ok(f) => f,
            Err(_) => continue,
        };
        if ft.is_dir() {
            let dname = entry.file_name().to_string_lossy().to_string();
            // Skip our own folders (the SSD cache + Trash), so cached
            // posters/thumbnails and discarded files never appear as photos to
            // cull, plus everything `skip_dir` rules out.
            if !recursive || is_trash_dirname(&dname) || skip_dir(dir, &dname) {
                continue;
            }
            // Skip Windows junctions / reparse points so browsing a whole drive
            // (e.g. C:\) can't loop forever or re-scan the same data.
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const REPARSE: u32 = 0x400;
                if let Ok(md) = entry.metadata() {
                    if md.file_attributes() & REPARSE != 0 {
                        continue;
                    }
                }
            }
            collect_cancellable(&entry.path(), true, out, tick);
        } else if ft.is_file() {
            // Skip dotfiles (macOS "._*" AppleDouble sidecars on shared
            // exFAT/NTFS drives look like media by extension but aren't).
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            if media::is_media(&path) {
                // metadata() is cached from the dir enumeration on Windows (free).
                let md = entry.metadata().ok();
                let mtime = md
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let size = md.as_ref().map(|m| m.len()).unwrap_or(0);
                out.push((path, mtime, size));
            }
        }
    }
}

/// Uncancellable convenience wrapper for callers with a bounded walk.
pub(crate) fn collect(dir: &Path, recursive: bool, out: &mut Vec<(PathBuf, i64, u64)>) {
    collect_cancellable(dir, recursive, out, &|_| false);
}

/// Recursively count media files under `dir` (extension classification only — no
/// metadata reads), skipping the same folders as `collect` and Windows reparse
/// points. Powers the left-pane folder badges. It used to skip only dotfolders
/// and `_FoxCull`, so a drive's badge counted every icon in every app bundle.
fn count_media(dir: &Path) -> usize {
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    let mut n = 0usize;
    for entry in rd.flatten() {
        let ft = match entry.file_type() {
            Ok(f) => f,
            Err(_) => continue,
        };
        if ft.is_dir() {
            let dname = entry.file_name().to_string_lossy().to_string();
            if is_trash_dirname(&dname) || skip_dir(dir, &dname) {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const REPARSE: u32 = 0x400;
                if let Ok(md) = entry.metadata() {
                    if md.file_attributes() & REPARSE != 0 {
                        continue;
                    }
                }
            }
            n += count_media(&entry.path());
        } else if ft.is_file()
            && !entry.file_name().to_string_lossy().starts_with('.')
            && media::is_media(&entry.path())
        {
            n += 1;
        }
    }
    n
}

#[derive(Serialize)]
pub struct FolderCount {
    pub path: String,
    pub count: i64,
}

/// Recursive media counts for a set of folders (the left-pane badges). Returns
/// cached counts instantly; missing ones are computed in parallel on the bounded
/// warm pool and cached, so the FIRST expand of a folder fills its children's
/// badges a moment later and every later run is instant. `recompute` ignores the
/// cache (the manual "↻ recount" path). Keyed by absolute path — a regenerable
/// local cache, never auto-invalidated, so stale counts only change on refresh.
#[tauri::command]
pub async fn folder_counts(
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
    recompute: bool,
) -> Result<Vec<FolderCount>, String> {
    let cached = if recompute {
        HashMap::new()
    } else {
        catalog.get_counts()
    };
    let mut out: Vec<FolderCount> = Vec::with_capacity(paths.len());
    let mut need: Vec<String> = Vec::new();
    for p in paths {
        match cached.get(&p) {
            Some(c) => out.push(FolderCount { path: p, count: *c }),
            None => need.push(p),
        }
    }
    if !need.is_empty() {
        let computed: Vec<(String, i64)> = tauri::async_runtime::spawn_blocking(move || {
            warm_pool().install(|| {
                need.par_iter()
                    .map(|abs| (abs.clone(), count_media(Path::new(abs)) as i64))
                    .collect()
            })
        })
        .await
        .map_err(|e| e.to_string())?;
        let _ = catalog.set_counts(&computed);
        for (path, count) in computed {
            out.push(FolderCount { path, count });
        }
    }
    Ok(out)
}

/// Drop every cached folder count so the badges recompute (the tree's ↻ button).
#[tauri::command]
pub fn clear_folder_counts(catalog: State<'_, Catalog>) {
    catalog.clear_counts();
}

/// Top-level browse roots: drive letters on Windows, mounted volumes + home on
/// macOS/Linux. Lets the left pane map the whole machine, not just one folder.
#[tauri::command]
pub fn list_drives() -> Vec<TreeDir> {
    let mut out: Vec<TreeDir> = Vec::new();
    #[cfg(windows)]
    {
        for c in b'A'..=b'Z' {
            let p = format!("{}:\\", c as char);
            if Path::new(&p).is_dir() {
                out.push(TreeDir {
                    name: format!("{}:\\", c as char),
                    path: p,
                    has_children: true,
                });
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            out.push(TreeDir {
                name: "Home".into(),
                path: home,
                has_children: true,
            });
        }
        let mut root_name = "/".to_string();
        let mut volumes: Vec<TreeDir> = Vec::new();
        if let Ok(rd) = std::fs::read_dir("/Volumes") {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                // The boot volume shows up here as a symlink back to `/`. Listing
                // it too put the same disk in the tree twice; instead it lends
                // its name ("Macintosh HD") to the `/` entry.
                if is_boot_root(&e.path()) {
                    root_name = name;
                    continue;
                }
                if e.path().is_dir() {
                    volumes.push(TreeDir {
                        name,
                        path: e.path().to_string_lossy().to_string(),
                        has_children: true,
                    });
                }
            }
        }
        out.push(TreeDir {
            name: root_name,
            path: "/".into(),
            has_children: true,
        });
        out.extend(volumes);
    }
    out
}

/// All media under `dir` (optionally recursing into subfolders, Lightroom-style),
/// with stored culling decisions joined in via a single catalog query. Folders
/// are excluded — the tree handles navigation. This is the import path; it only
/// enumerates paths (no decode), so even a 10k-image year folder returns quickly.
/// **`async` is load-bearing, not decoration.** Tauri runs a *synchronous*
/// command on the main thread — the same thread that pumps the native window's
/// messages. This walk used to be synchronous, which was invisible on a normal
/// folder (390 ms for 8,403 files) and catastrophic on a drive root: opening
/// `D:\` sent it into `node_modules`, a shared cargo target dir and a Steam
/// library, and the window went "Not Responding" for minutes with the app
/// otherwise healthy (`foxcull.exe Responding=False` while every WebView2
/// process stayed responsive — that asymmetry is the fingerprint).
///
/// The walk now runs on a blocking worker and is cancelled by a folder switch,
/// so no folder can ever freeze the window again.
#[tauri::command]
pub async fn list_folder_media(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    dir: String,
    recursive: bool,
    // More folders of the same drive, shown together with `dir` as one list.
    also: Option<Vec<String>>,
) -> Result<Vec<MediaItem>, String> {
    let mut dirs = vec![dir.clone()];
    dirs.extend(also.unwrap_or_default());
    dirs.retain(|d| Path::new(d).is_dir());
    if dirs.is_empty() {
        return Err(format!("not a directory: {dir}"));
    }
    // Cancel any in-flight warming for the folder we're leaving, so a rapid
    // folder switch can't leave two warm floods thrashing the disk at once.
    state.warm_gen.fetch_add(1, Ordering::SeqCst);
    // This walk's own cancellation token: the NEXT folder open bumps it, and
    // this walk notices and abandons itself.
    let my_gen = state.scan_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let root = state.root.lock().clone();
    // As the disk spells them: opened under an old name ("trip" is "Trip" now),
    // every file in them would be looked up under that.
    if let Some(root) = &root {
        for d in &mut dirs {
            *d = drives::spelled(root, Path::new(d.as_str())).to_string_lossy().to_string();
        }
    }

    let t0 = Instant::now();
    let walk_dirs = crate::folders::to_walk(&dirs.iter().map(PathBuf::from).collect::<Vec<_>>(), recursive);
    let gen_handle = state.scan_gen.clone();
    let scan_label = if dirs.len() > 1 {
        format!("Opening {} folders", dirs.len())
    } else {
        format!(
            "Opening {}",
            Path::new(&dir).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| dir.clone())
        )
    };
    let app_for_walk = app.clone();
    let label_for_walk = scan_label.clone();
    let paths: Vec<(PathBuf, i64, u64)> = tauri::async_runtime::spawn_blocking(move || {
        let mut out: Vec<(PathBuf, i64, u64)> = Vec::new();
        // A drive-root walk can run for minutes. Report a live file count so the
        // activity chip proves the app is working rather than wedged — this is
        // the only feedback the user gets while the folder is still empty.
        // `Cell` because the walker takes a `Fn`, not a `FnMut`.
        let last_tick = std::cell::Cell::new(Instant::now());
        let announced = std::cell::Cell::new(false);
        let stop = job_token("scan-folder");
        for walk_dir in &walk_dirs {
            collect_cancellable(walk_dir, recursive, &mut out, &|found| {
                if gen_handle.load(Ordering::SeqCst) != my_gen || stop.load(Ordering::SeqCst) {
                    return true;
                }
                if last_tick.get().elapsed().as_millis() >= 400 {
                    last_tick.set(Instant::now());
                    announced.set(true);
                    emit_job(
                        &app_for_walk,
                        Activity {
                            id: "scan-folder".into(),
                            label: label_for_walk.clone(),
                            state: "running".into(), // no total: unknowable until it is done
                            detail: Some(format!("{found} photos and videos so far")),
                            cancellable: true,
                            ..Default::default()
                        },
                    );
                }
                false
            });
        }
        job_finished("scan-folder", &stop);
        if announced.get() {
            let state = if stop.load(Ordering::SeqCst) { "cancelled" } else { "done" };
            let detail = (state == "cancelled").then(|| format!("Showing the {} files found so far", out.len()));
            emit_job(&app_for_walk, Activity { id: "scan-folder".into(), label: label_for_walk.clone(), done: 1, total: 1, state: state.into(), detail, ..Default::default() });
        }
        out
    })
    .await
    .map_err(|e| e.to_string())?;
    // Abandoned mid-walk because the user moved on. An error, never an empty
    // list: "nothing here" is a statement about the folder, and this walk
    // doesn't know that. (The frontend ignores the answer; a newer open owns
    // the view.)
    if state.scan_gen.load(Ordering::SeqCst) != my_gen {
        emit_activity(&app, "scan-folder", &scan_label, 1, 1, "done");
        crate::log::line(&format!("SCAN cancelled dir={dir:?} after {}ms", t0.elapsed().as_millis()));
        return Err("superseded by a newer folder open".into());
    }
    let walk_ms = t0.elapsed().as_millis();
    let file_count = paths.len();

    let mut items: Vec<MediaItem> = paths
        .into_iter()
        .map(|(path, mtime, size)| {
            let abs = path.to_string_lossy().to_string();
            MediaItem {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                rel: rel_of(&root, &abs),
                kind: media::classify(&path).as_str().to_string(),
                ext: media::ext_lower(&path),
                mtime,
                size,
                path: abs,
                rating: 0,
                label: None,
                flag: None,
                tags: Vec::new(),
                events: Vec::new(),
                missing: false,
                ranges: Vec::new(),
                apart: false,
                clip_of: None,
            }
        })
        .collect();

    // Sort by full path (groups each subfolder's shots together, ordered within).
    items.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));

    // One query for the whole subtree, then attach.
    let rels: Vec<String> = dirs.iter().map(|d| rel_of(&root, d)).collect();
    let prefix = crate::folders::common(&rels);
    // Marks that are under another spelling of these files' names.
    {
        let listed: HashSet<&str> = items.iter().map(|i| i.rel.as_str()).collect();
        let tracked = catalog.tracked_rels();
        if tracked.iter().any(|t| !listed.contains(t.as_str()) && drives::same_letters(t.get(..prefix.len()).unwrap_or(""), &prefix)) {
            crate::respell::on_opening(&app, &tracked, &listed);
        }
    }
    crate::faces::cmds::listed(&prefix, recursive && dirs.len() == 1, &items);
    let decisions = catalog.get_under(&prefix);
    let map: HashMap<&str, _> = decisions.iter().map(|d| (d.rel.as_str(), d)).collect();
    let apart = catalog.apart_all();
    for item in &mut items {
        item.apart = apart.contains(&item.rel);
        if let Some(d) = map.get(item.rel.as_str()) {
            item.rating = d.rating;
            item.label = d.label.clone();
            item.flag = d.flag.clone();
        }
    }
    // Attach tags (separate many-to-many table) in one query for the subtree.
    let mut tagmap = catalog.tags_under(&prefix);
    for item in &mut items {
        if let Some(tags) = tagmap.remove(&item.rel) {
            item.tags = tags;
        }
    }
    // Attach event membership the same way — one query for the whole subtree.
    let mut evmap = catalog.events_under(&prefix);
    for item in &mut items {
        if let Some(events) = evmap.remove(&item.rel) {
            item.events = events;
        }
    }
    // And each video's marked in/out ranges.
    let mut rangemap = catalog.ranges_under(&prefix);
    for item in items.iter_mut().filter(|i| i.kind == "video") {
        if let Some(r) = rangemap.remove(&item.rel) {
            item.ranges = r;
        }
    }

    // Lightroom's "?" photos: catalog entries under this folder whose file is
    // gone. They are appended as placeholder items so their marks stay visible
    // and reachable (relink / forget) instead of vanishing with the file. Only
    // entries whose parent folder matches the current scope are shown, so a
    // non-recursive view doesn't inherit a whole subtree's ghosts.
    let missing_rels = catalog.missing_under(&prefix);
    if !missing_rels.is_empty() {
        let root_path = root.clone();
        let decision_map: HashMap<&str, _> = decisions.iter().map(|d| (d.rel.as_str(), d)).collect();
        let mut tagmap_missing = catalog.tags_under(&prefix);
        let mut evmap_missing = catalog.events_under(&prefix);
        for rel in missing_rels {
            if !crate::folders::shows(&rels, &rel, recursive) {
                continue;
            }
            let abs = match &root_path {
                Some(r) => r.join(&rel).to_string_lossy().to_string(),
                None => rel.clone(),
            };
            let as_path = PathBuf::from(&abs);
            let d = decision_map.get(rel.as_str());
            items.push(MediaItem {
                name: rel.rsplit('/').next().unwrap_or(&rel).to_string(),
                kind: media::classify(&as_path).as_str().to_string(),
                ext: media::ext_lower(&as_path),
                mtime: 0,
                size: 0,
                path: abs,
                rel: rel.clone(),
                rating: d.map(|d| d.rating).unwrap_or(0),
                label: d.and_then(|d| d.label.clone()),
                flag: d.and_then(|d| d.flag.clone()),
                tags: tagmap_missing.remove(&rel).unwrap_or_default(),
                events: evmap_missing.remove(&rel).unwrap_or_default(),
                missing: true,
                ranges: Vec::new(),
                apart: false,
                clip_of: None,
            });
        }
    }
    if let Some(root) = &root {
        crate::clips::link(root, &catalog, &mut items);
    }
    crate::log::line(&format!(
        "SCAN dir={:?} folders={} recursive={} files={} walk={}ms total={}ms",
        Path::new(&dir).file_name().unwrap_or_default(),
        dirs.len(),
        recursive,
        file_count,
        walk_ms,
        t0.elapsed().as_millis()
    ));
    Ok(items)
}

fn parse_duration_token(token: &str) -> Option<f64> {
    if token.starts_with("N/A") {
        return None;
    }
    let mut parts = token.split(':');
    let h: f64 = parts.next()?.trim().parse().ok()?;
    let m: f64 = parts.next()?.trim().parse().ok()?;
    let s: f64 = parts.next()?.trim().parse().ok()?;
    let secs = h * 3600.0 + m * 60.0 + s;
    (secs > 0.0).then_some(secs)
}

pub(crate) fn parse_banner_duration(err: &str) -> f64 {
    err.find("Duration:")
        .and_then(|idx| {
            err[idx + "Duration:".len()..]
                .trim_start()
                .split(',')
                .next()
                .and_then(|s| parse_duration_token(s.trim()))
        })
        .unwrap_or(0.0)
}

fn parse_iso_token(s: &str) -> Option<i64> {
    let token = s.trim().split_whitespace().next()?;
    if token.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| -> Option<i64> { token.get(a..z)?.parse().ok() };
    let y = num(0, 4)?;
    let mo = num(5, 7)?;
    let d = num(8, 10)?;
    let h = num(11, 13)?;
    let mi = num(14, 16)?;
    let se = num(17, 19)?;
    if y < 1970 || !(1..=12).contains(&mo) {
        return None;
    }
    Some(media::civil_to_unix(y, mo, d, h, mi, se))
}

fn parse_banner_creation(err: &str) -> Option<i64> {
    for line in err.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("creation_time") {
            if let Some((_, val)) = line.split_once(':') {
                if let Some(ts) = parse_iso_token(val) {
                    return Some(ts);
                }
            }
        }
    }
    None
}

pub(crate) fn parse_video_stream(err: &str) -> (u32, u32, f64, Option<String>, bool) {
    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps = 0.0f64;
    let mut codec = None;
    let mut hdr = false;
    for line in err.lines() {
        if !line.contains("Video:") {
            continue;
        }
        if let Some(after) = line.split("Video:").nth(1) {
            // HDR transfer characteristics show up in the stream's colour block,
            // e.g. `yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67)`.
            let low = after.to_ascii_lowercase();
            hdr = low.contains("smpte2084") || low.contains("arib-std-b67");
            codec = after
                .trim()
                .split(|c: char| c == ',' || c.is_whitespace())
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_uppercase());
            for raw in after.split(|c: char| c == ',' || c.is_whitespace()) {
                let token = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != 'x');
                if let Some((w, h)) = token.split_once('x') {
                    if let (Ok(ww), Ok(hh)) = (w.parse::<u32>(), h.parse::<u32>()) {
                        if ww >= 120 && hh >= 120 {
                            width = ww;
                            height = hh;
                            break;
                        }
                    }
                }
            }
            if let Some(idx) = after.find(" fps") {
                let before = after[..idx].trim_end();
                if let Some(tok) = before.split_whitespace().last() {
                    fps = tok.parse::<f64>().unwrap_or(0.0);
                }
            }
            break;
        }
    }
    (width, height, fps, codec, hdr)
}

/// Is the video stored on its side, to be turned a quarter when shown? Phones
/// record an upright clip as 1920×1080 plus "rotate by -90". ffmpeg turns it
/// while decoding, so every size we reason about has to be the turned one.
pub(crate) fn stored_sideways(err: &str) -> bool {
    err.lines()
        .find_map(|l| l.split("rotation of").nth(1))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse::<f64>().ok())
        .is_some_and(|deg| (deg.abs().round() as i64) % 180 == 90)
}

/// Best-effort probe of a single clip's source dimensions, HDR flag, whether it
/// carries an audio stream, and its video codec (used at export time to decide
/// tone-mapping, soft-crop sharpening, multi-clip audio preservation, and
/// concat compatibility). Reads ffmpeg's `-i` banner; zeros/false/None on any
/// error. An audio stream shows up as `Audio:` on a `Stream` line of the banner.
/// Returns (width, height, hdr, has_audio, codec, pq). `pq` distinguishes the
/// HDR transfer function: true = PQ/HDR10 (smpte2084, e.g. S23 Ultra HDR10+),
/// false = HLG (arib-std-b67, e.g. Osmo Pocket 3) — the Keep-HDR export must
/// tag the output with the SOURCE's transfer or players decode the gamma wrong.
fn clip_probe(ffmpeg: &Path, src: &Path) -> (u32, u32, bool, bool, Option<String>, bool) {
    let mut cmd = Command::new(ffmpeg);
    cmd.arg("-i")
        .arg(src)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    match crate::procs::output(&mut cmd) {
        Ok(out) => {
            let banner = String::from_utf8_lossy(&out.stderr);
            let (w, h, _, codec, hdr) = parse_video_stream(&banner);
            let (w, h) = if stored_sideways(&banner) { (h, w) } else { (w, h) };
            let has_audio = banner
                .lines()
                .any(|l| l.contains("Stream") && l.contains("Audio:"));
            let pq = banner.to_ascii_lowercase().contains("smpte2084");
            (w, h, hdr, has_audio, codec, pq)
        }
        Err(_) => (0, 0, false, false, None, false),
    }
}

fn guess_camera(path: &Path, err: &str) -> Option<String> {
    for key in ["com.apple.quicktime.model", "model", "handler_name"] {
        if let Some(idx) = err.to_ascii_lowercase().find(key) {
            let after = &err[idx..];
            if let Some((_, val)) = after.split_once(':') {
                let cleaned = val.trim().lines().next().unwrap_or("").trim();
                if !cleaned.is_empty() && cleaned.len() <= 64 {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    let name = path.file_name()?.to_string_lossy().to_ascii_uppercase();
    if name.starts_with("DJI_") || name.starts_with("DJI-") {
        Some("DJI".into())
    } else if name.starts_with("VID_") || name.starts_with("PXL_") {
        Some("Phone".into())
    } else {
        None
    }
}

#[tauri::command]
pub async fn probe_media_info(
    state: State<'_, AppState>,
    path: String,
) -> Result<MediaProbe, String> {
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let src = canonical_file(Path::new(&path))?;
    if !matches!(media::classify(&src), Kind::Video) && !is_audio_file(&src) {
        return Err("not an editable media file".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = Command::new(ffmpeg);
        cmd.arg("-i")
            .arg(&src)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        let out = crate::procs::output(&mut cmd).map_err(|e| e.to_string())?;
        let err = String::from_utf8_lossy(&out.stderr);
        let (width, height, fps, codec, hdr) = parse_video_stream(&err);
        let (width, height) = if stored_sideways(&err) { (height, width) } else { (width, height) };
        Ok(MediaProbe {
            duration: parse_banner_duration(&err),
            width,
            height,
            fps,
            codec,
            camera: guess_camera(&src, &err),
            captured: parse_banner_creation(&err),
            hdr,
            pq: err.to_ascii_lowercase().contains("smpte2084"),
            audio: err.lines().any(|l| l.contains("Stream") && l.contains("Audio:")),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Frontend-side timing/diagnostic events, funneled into the same logfile.
#[tauri::command]
pub fn log_event(msg: String) {
    crate::log::line(&format!("UI {msg}"));
}

/// Cap for a single `read_file_range` request. The scrub engine reads MP4
/// metadata in ~2 MB chunks and individual video samples (a 4K60 HEVC keyframe
/// is single-digit MB); anything near this cap indicates a caller bug, not a
/// bigger need.
const READ_RANGE_MAX: u64 = 64 * 1024 * 1024;

/// Read `len` bytes at `offset` from a file, returned as a **raw binary** IPC
/// response (an ArrayBuffer on the JS side — no JSON array-of-numbers
/// overhead). This is the I/O primitive of the WebCodecs scrub engine (see
/// docs/design/video-player-migration.md): the frontend parses the MP4 sample
/// tables itself and fetches exactly the bytes of the samples it decodes.
/// A short (or empty) result means EOF was hit — that is the caller's EOF
/// signal, not an error.
#[tauri::command]
pub async fn read_file_range(
    path: String,
    offset: u64,
    len: u64,
) -> Result<tauri::ipc::Response, String> {
    use std::io::{Read, Seek, SeekFrom};
    if len > READ_RANGE_MAX {
        return Err(format!("read_file_range: len {len} exceeds {READ_RANGE_MAX}"));
    }
    let mut f = std::fs::File::open(&path).map_err(|e| format!("open {path}: {e}"))?;
    f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; len as usize];
    let mut filled = 0usize;
    while filled < buf.len() {
        match f.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) => return Err(e.to_string()),
        }
    }
    buf.truncate(filled);
    Ok(tauri::ipc::Response::new(buf))
}

/// Let the frontend write one line into the app log. Used for decisions that
/// are invisible from the Rust side but matter when diagnosing a machine we
/// can't sit in front of — above all whether the live scrub decoder accepted a
/// clip, and if not, why. Cheap enough to call once per clip opened.
#[tauri::command]
pub fn log_note(msg: String) {
    crate::log::line(&format!("UI {msg}"));
}

/// Dev-only: persist the WebCodecs feasibility-probe verdict somewhere the
/// agent driving the dev loop can read it (the webview console isn't visible
/// from the terminal that runs `tauri dev`). Also mirrored into the app log.
#[tauri::command]
pub fn scrub_probe_report(report: String) -> Result<String, String> {
    let path = std::env::temp_dir().join("foxcull-scrub-probe.json");
    std::fs::write(&path, &report).map_err(|e| e.to_string())?;
    crate::log::line(&format!("SCRUB-PROBE {report}"));
    Ok(path.to_string_lossy().into_owned())
}

/// Cached, orientation-corrected thumbnail for the grid/filmstrip. Returns a
/// filesystem path the frontend converts via `convertFileSrc`.
#[tauri::command]
pub async fn thumbnail(
    state: State<'_, AppState>,
    path: String,
    max: u32,
) -> Result<String, String> {
    let p = PathBuf::from(&path);
    let kind = media::classify(&p);
    // Never decode videos/unknowns for a thumbnail (poster frames are phase 2);
    // the frontend renders a placeholder instead and shouldn't even call this.
    if matches!(kind, Kind::Video | Kind::Other) {
        return Err("no thumbnail for this kind".into());
    }
    let cache_dir = state.cache_dir.lock().clone();
    // Run the CPU-bound decode/resize on the blocking pool so concurrent
    // thumbnail requests genuinely parallelize across cores instead of
    // serializing on a runtime worker.
    tauri::async_runtime::spawn_blocking(move || {
        thumbs::ensure(&cache_dir, &p, kind, max)
            .map(|o| o.to_string_lossy().to_string())
            .inspect_err(|e| crate::log::line(&format!("THUMB-FAIL {p:?} max={max}: {e}")))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Source path for the large loupe/focus view. Images and RAW serve a generated,
/// orientation-baked, **capped** preview (long edge: `loupe_edge(max)`): RAW because the
/// webview can't render `.NEF`, and ordinary images because handing the webview a
/// 50MP original makes it paint top-down over several seconds — the capped preview
/// decodes via the DCT fast path and appears at once. Videos serve the original.
#[tauri::command]
pub async fn loupe_src(state: State<'_, AppState>, path: String, max: Option<u32>) -> Result<String, String> {
    let p = PathBuf::from(&path);
    let kind = media::classify(&p);
    match kind {
        Kind::Raw | Kind::Image => {
            let cache_dir = state.cache_dir.lock().clone();
            tauri::async_runtime::spawn_blocking(move || {
                thumbs::ensure(&cache_dir, &p, kind, loupe_edge(max))
                    .map(|o| o.to_string_lossy().to_string())
                    .inspect_err(|e| crate::log::line(&format!("PREVIEW-FAIL {p:?}: {e}")))
            })
            .await
            .map_err(|e| e.to_string())?
        }
        _ => Ok(path),
    }
}

/// Cached poster frame for a video (grid/strip/loupe). Generated by the bundled
/// ffmpeg and cached beside the catalog (on the SSD), so it's made once and
/// reused across machines. Errors (no ffmpeg, read-only cache on a Mac, an
/// undecodable clip) leave the frontend showing the film placeholder.
#[tauri::command]
pub async fn video_poster(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let src = PathBuf::from(&path);
    tauri::async_runtime::spawn_blocking(move || {
        video::ensure_poster(&cache_dir, ffmpeg.as_deref(), &src)
            .map(|o| o.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Sharp ~1280px poster for Focus/full-screen view (the grid keeps `video_poster`
/// at 480px). Generated lazily, only for clips actually opened in Focus.
#[tauri::command]
pub async fn video_poster_hires(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let src = PathBuf::from(&path);
    tauri::async_runtime::spawn_blocking(move || {
        video::ensure_poster_hires(&cache_dir, ffmpeg.as_deref(), &src)
            .map(|o| o.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct FilmstripInfo {
    /// Filesystem path of the sprite JPEG (frontend converts via convertFileSrc).
    pub src: String,
    pub cols: u32,
    pub rows: u32,
    pub count: u32,
    pub tile_w: u32,
    pub tile_h: u32,
    pub duration: f64,
}

fn filmstrip_info(sprite: PathBuf, fs: video::Filmstrip) -> FilmstripInfo {
    FilmstripInfo {
        src: sprite.to_string_lossy().to_string(),
        cols: fs.cols,
        rows: fs.rows,
        count: fs.count,
        tile_w: fs.tile_w,
        tile_h: fs.tile_h,
        duration: fs.duration,
    }
}

// ── sprite build cancellation ────────────────────────────────────────────────
// Every filmstrip/scrubstrip request registers a cancel token keyed by
// `<kind>:<path>`. Hover-away calls `cancel_sprite`; a folder switch calls
// `cancel_all_sprites`; a NEW request for the same clip supersedes (cancels)
// the old one. The build polls its token between frame extractions, so a
// cancelled hover stops burning the disk within a frame or two — the fix for
// "sweep across a row of clips and the app chews for minutes".

fn sprite_tokens() -> &'static Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>> {
    static TOKENS: std::sync::OnceLock<Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>> =
        std::sync::OnceLock::new();
    TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn new_sprite_token(kind: &str, path: &str) -> Arc<std::sync::atomic::AtomicBool> {
    let token = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut m = sprite_tokens().lock();
    if let Some(old) = m.insert(format!("{kind}:{path}"), token.clone()) {
        old.store(true, Ordering::SeqCst);
    }
    token
}

fn drop_sprite_token(kind: &str, path: &str, token: &Arc<std::sync::atomic::AtomicBool>) {
    let mut m = sprite_tokens().lock();
    let key = format!("{kind}:{path}");
    if m.get(&key).is_some_and(|cur| Arc::ptr_eq(cur, token)) {
        m.remove(&key);
    }
}

/// Cancel the in-flight/queued sprite build for one clip. `kind` is "film"
/// (Focus filmstrip) or "scrub" (grid hover strip).
#[tauri::command]
pub fn cancel_sprite(kind: String, path: String) {
    let k = if kind == "film" { "f" } else { "s" };
    if let Some(t) = sprite_tokens().lock().get(&format!("{k}:{path}")) {
        t.store(true, Ordering::SeqCst);
    }
}

/// Cancel every pending sprite build — called on folder switch so the old
/// folder's hover backlog can't sit on the disk while the new folder loads.
#[tauri::command]
pub fn cancel_all_sprites() {
    let mut m = sprite_tokens().lock();
    for t in m.values() {
        t.store(true, Ordering::SeqCst);
    }
    m.clear();
}

/// Build (or fetch the cached) filmstrip sprite for a video — a tiled grid of
/// frames the loupe shows under the scrub cursor for instant, decode-free
/// scrubbing. Generated lazily on first open; cached beside the poster on the
/// SSD. Errors (no ffmpeg, unreadable duration) leave the timeline as a plain
/// seek bar with no hover preview; a cancelled build surfaces as an error the
/// frontend silently ignores.
#[tauri::command]
pub async fn video_filmstrip(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<FilmstripInfo, String> {
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let src = PathBuf::from(&path);
    let token = new_sprite_token("f", &path);
    tauri::async_runtime::spawn_blocking(move || {
        let cached = video::filmstrip_path(&cache_dir, &src).exists();
        let act_id = format!("strip:{}", src.to_string_lossy());
        if !cached {
            emit_activity(&app, &act_id, "Making the filmstrip", 0, 0, "running");
        }
        let cancel = {
            let t = token.clone();
            move || t.load(Ordering::SeqCst)
        };
        let progress = |done: u32, total: u32| {
            if done % 5 == 0 || done == total {
                emit_activity(
                    &app,
                    &act_id,
                    "Making the filmstrip",
                    done as u64,
                    total as u64,
                    "running",
                );
            }
        };
        let res = video::ensure_filmstrip(&cache_dir, ffmpeg.as_deref(), &src, &cancel, &progress);
        if !cached {
            emit_activity(&app, &act_id, "Making the filmstrip", 1, 1, "done");
        }
        drop_sprite_token("f", &src.to_string_lossy(), &token);
        res.map(|(sprite, fs)| filmstrip_info(sprite, fs))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A frame strip of one part of a clip (the Reel window's beat board shows a
/// marked segment with frames of its own). Frame times run from `in_s`.
#[tauri::command]
pub async fn video_range_strip(state: State<'_, AppState>, path: String, in_s: f64, out_s: f64) -> Result<FilmstripInfo, String> {
    let len = out_s - in_s;
    if len.is_nan() || len <= 0.05 {
        return Err("empty range".into());
    }
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let src = validate_media_anywhere(&state, &path)?;
    tauri::async_runtime::spawn_blocking(move || {
        video::ensure_range_strip(&cache_dir, ffmpeg.as_deref(), &src, in_s, out_s, &|| false, &|_, _| {})
            .map(|(sprite, fs)| filmstrip_info(sprite, fs))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Lighter sprite for grid/source-thumbnail hover scrubbing. This is separate
/// from the denser Focus filmstrip so Live Scrub can stay responsive on older
/// laptops.
#[tauri::command]
pub async fn video_scrubstrip(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<FilmstripInfo, String> {
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let src = PathBuf::from(&path);
    let token = new_sprite_token("s", &path);
    tauri::async_runtime::spawn_blocking(move || {
        let cached = video::scrubstrip_path(&cache_dir, &src).exists();
        let act_id = format!("scrub:{}", src.to_string_lossy());
        if !cached {
            emit_activity(&app, &act_id, "Getting the clip ready to skim", 0, 0, "running");
        }
        let cancel = {
            let t = token.clone();
            move || t.load(Ordering::SeqCst)
        };
        let progress = |done: u32, total: u32| {
            if done % 4 == 0 || done == total {
                emit_activity(&app, &act_id, "Getting the clip ready to skim", done as u64, total as u64, "running");
            }
        };
        let res = video::ensure_scrubstrip(&cache_dir, ffmpeg.as_deref(), &src, &cancel, &progress);
        if !cached {
            emit_activity(&app, &act_id, "Getting the clip ready to skim", 1, 1, "done");
        }
        drop_sprite_token("s", &src.to_string_lossy(), &token);
        res.map(|(sprite, fs)| filmstrip_info(sprite, fs))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The hover strip's geometry IF it's already cached — never builds. The Focus
/// view uses this as an instant coarse scrub layer while the dense filmstrip
/// renders in the background.
#[tauri::command]
pub fn video_scrubstrip_cached(
    state: State<'_, AppState>,
    path: String,
) -> Option<FilmstripInfo> {
    let cache_dir = state.cache_dir.lock().clone();
    video::sprite_cached(&cache_dir, Path::new(&path), false)
        .map(|(sprite, fs)| filmstrip_info(sprite, fs))
}

/// The DENSE Focus filmstrip's geometry IF it's already cached — never builds.
/// Focus view always calls this (a strip built in an earlier session shows for
/// free); the BUILDING `video_filmstrip` call is gated in the UI on the Live
/// Scrub setting + first scrub intent (see the 2026-07-20 RCA: unconditional
/// builds on Focus open were ~70s of unwanted work per clip on HDD libraries).
#[tauri::command]
pub fn video_filmstrip_cached(
    state: State<'_, AppState>,
    path: String,
) -> Option<FilmstripInfo> {
    let cache_dir = state.cache_dir.lock().clone();
    video::sprite_cached(&cache_dir, Path::new(&path), true)
        .map(|(sprite, fs)| filmstrip_info(sprite, fs))
}

/// How many items the background warmer pre-generates per folder. Bounded so a
/// huge folder can't keep the USB SSD's read queue saturated for a minute — past
/// this the viewport-prioritized on-demand loader handles whatever you scroll to.
const WARM_CAP: usize = 600;

/// Proactively generate (and disk-cache) grid thumbnails for the FIRST part of a
/// folder, so initial scrolling is smooth instead of decoding lazily under the
/// cursor. Fire-and-forget from the frontend right after a folder loads; cancels
/// itself when the user switches folders (the generation token moved on).
///
/// CRITICAL: by default this only warms ordinary images, and only the first
/// `WARM_CAP` of them. Videos (ffmpeg poster extraction) and RAW (whole-file
/// ~25 MB reads) are deliberately LEFT to on-demand loading — pre-reading a
/// whole folder of those pinned the USB SSD's serial command queue for ~a minute
/// and starved the foreground thumbnails you were actually looking at (the "not
/// responding that recovers if you wait" bug). On-demand stays bounded to the
/// viewport, so heavy reads only happen for the handful of RAW/video cells
/// actually on screen.
///
/// `heavy` opts in to RAW previews and video posters — used ONLY by the explicit
/// "Prepare folder" button, where the user has asked for the up-front disk work
/// (it runs in small chunks on the same bounded pool, so it still can't flood
/// the drive). Without it, preparing a RAW/video folder was silently a no-op.
#[tauri::command]
pub async fn warm_thumbnails(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    max: u32,
    heavy: Option<bool>,
) -> Result<(), String> {
    let my_gen = state.warm_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let gen = state.warm_gen.clone();
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let heavy = heavy.unwrap_or(false);
    // Only the cheap kind (ordinary images) unless heavy; only the first WARM_CAP.
    let work: Vec<(PathBuf, Kind)> = paths
        .iter()
        .map(PathBuf::from)
        .map(|p| { let k = media::classify(&p); (p, k) })
        .filter(|(_, k)| match k {
            Kind::Image => true,
            Kind::Raw | Kind::Video => heavy,
            Kind::Other => false,
        })
        .take(WARM_CAP)
        .collect();
    let total = work.len();
    let t0 = Instant::now();
    crate::log::line(&format!(
        "WARM start items={} (of {} files) max={} heavy={} gen={}",
        total,
        paths.len(),
        max,
        heavy,
        my_gen
    ));
    // Surface big warming passes in the activity indicator. Small batches (the
    // chunked "Prepare folder" calls report their own combined progress) stay
    // quiet to avoid a churn of micro-jobs.
    let announce = total >= 24;
    let act_id = format!("warm:{my_gen}");
    if announce {
        emit_activity(&app, &act_id, "Making thumbnails", 0, total as u64, "running");
    }
    let done = tauri::async_runtime::spawn_blocking(move || {
        let count = std::sync::atomic::AtomicUsize::new(0);
        // Run on the small dedicated pool so we never monopolize the cores the
        // foreground (loupe + visible cells) needs.
        warm_pool().install(|| {
            work.par_iter().for_each(|(p, kind)| {
                // Abandon the moment a newer folder selection supersedes us.
                if gen.load(Ordering::SeqCst) != my_gen {
                    return;
                }
                let ok = match kind {
                    // Videos get their grid poster; images and RAW get the
                    // requested-size preview (the RAW path extracts the embedded
                    // camera JPEG, same as loupe_src).
                    //
                    // Prepare NO LONGER pre-builds scrub sprites (2026-07-21).
                    // Both Focus and armed grid tiles now decode frames live, so
                    // a sprite built here would be extracted, written and cached
                    // for nobody — the sprite path survives only as the
                    // per-clip fallback for codecs the decoder rejects, and that
                    // builds on demand. This is the bulk of what Prepare used to
                    // spend its time on for video folders.
                    Kind::Video => video::ensure_poster(&cache_dir, ffmpeg.as_deref(), p).is_ok(),
                    kind => thumbs::ensure(&cache_dir, p, *kind, max).is_ok(),
                };
                if ok {
                    let n = count.fetch_add(1, Ordering::Relaxed) + 1;
                    if announce && n % 16 == 0 {
                        emit_activity(
                            &app,
                            &act_id,
                            "Making thumbnails",
                            n as u64,
                            total as u64,
                            "running",
                        );
                    }
                }
            });
        });
        if announce {
            let n = count.load(Ordering::Relaxed) as u64;
            emit_activity(&app, &act_id, "Making thumbnails", n, total as u64, "done");
        }
        count.load(Ordering::Relaxed)
    })
    .await
    .unwrap_or(0);
    crate::log::line(&format!(
        "WARM done warmed={}/{} elapsed={}ms gen={}{}",
        done,
        total,
        t0.elapsed().as_millis(),
        my_gen,
        if state.warm_gen.load(Ordering::SeqCst) != my_gen {
            " (cancelled)"
        } else {
            ""
        }
    ));
    Ok(())
}

/// Abandon any in-flight background warming (bump the generation token). Called
/// when the user enters Focus / starts a video, so previews and video playback
/// get the USB SSD's read bandwidth to themselves instead of stuttering behind
/// the warmer.
#[tauri::command]
pub fn cancel_warm(state: State<'_, AppState>) {
    state.warm_gen.fetch_add(1, Ordering::SeqCst);
}

#[derive(Serialize)]
pub struct CaptureDate {
    pub path: String,
    pub captured: i64,
}

/// Real capture timestamps for a set of files — EXIF DateTimeOriginal for
/// images/RAW, container `creation_time` for video, falling back to the file
/// mtime when neither is present. Results are cached in the catalog (validated
/// by mtime+size), so the FIRST call on a folder does the extraction (kept OFF
/// the folder-open path, which never reads EXIF) and every later call returns
/// instantly. Extraction runs on the bounded warm pool so it never floods the
/// USB SSD or starves the foreground.
#[tauri::command]
pub async fn capture_dates(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    dir: String,
    paths: Vec<String>,
) -> Result<Vec<CaptureDate>, String> {
    let root = state.root.lock().clone();
    let prefix = rel_of(&root, &dir);
    let cached = catalog.captures_under(&prefix);
    let ffmpeg = state.ffmpeg.clone();

    struct Pending {
        path: String,
        rel: String,
        mtime: i64,
        size: i64,
        kind: Kind,
    }
    let mut results: Vec<CaptureDate> = Vec::with_capacity(paths.len());
    let mut pending: Vec<Pending> = Vec::new();
    for path in &paths {
        let p = Path::new(path);
        let rel = rel_of(&root, path);
        let (mtime, size) = match std::fs::metadata(p) {
            Ok(m) => (
                m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0),
                m.len() as i64,
            ),
            Err(_) => (0, 0),
        };
        if let Some(&(captured, cm, cs)) = cached.get(&rel) {
            if cm == mtime && cs == size {
                results.push(CaptureDate {
                    path: path.clone(),
                    captured,
                });
                continue;
            }
        }
        pending.push(Pending {
            path: path.clone(),
            rel,
            mtime,
            size,
            kind: media::classify(p),
        });
    }

    if !pending.is_empty() {
        // First pass on a folder reads EXIF / probes clips for every file —
        // exactly the kind of invisible disk work the activity chip is for.
        let announce = pending.len() >= 24;
        let act_id = format!("captures:{}", prefix);
        let act_total = pending.len() as u64;
        if announce {
            emit_activity(&app, &act_id, "Reading when photos were taken", 0, act_total, "running");
        }
        let extracted: Vec<(CaptureDate, (String, i64, i64, i64))> =
            tauri::async_runtime::spawn_blocking(move || {
                let counter = std::sync::atomic::AtomicUsize::new(0);
                let res = warm_pool().install(|| {
                    pending
                        .par_iter()
                        .map(|pd| {
                            let p = Path::new(&pd.path);
                            let captured = match pd.kind {
                                Kind::Image | Kind::Raw => media::capture_date(p),
                                Kind::Video => ffmpeg
                                    .as_deref()
                                    .and_then(|ff| video::creation_time(ff, p)),
                                Kind::Other => None,
                            }
                            .unwrap_or(pd.mtime);
                            let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
                            if announce && n % 16 == 0 {
                                emit_activity(
                                    &app,
                                    &act_id,
                                    "Reading when photos were taken",
                                    n as u64,
                                    act_total,
                                    "running",
                                );
                            }
                            (
                                CaptureDate {
                                    path: pd.path.clone(),
                                    captured,
                                },
                                (pd.rel.clone(), captured, pd.mtime, pd.size),
                            )
                        })
                        .collect()
                });
                if announce {
                    emit_activity(&app, &act_id, "Reading when photos were taken", act_total, act_total, "done");
                }
                res
            })
            .await
            .map_err(|e| e.to_string())?;

        let rows: Vec<(String, i64, i64, i64)> =
            extracted.iter().map(|(_, r)| r.clone()).collect();
        let _ = catalog.set_capture_many(&rows);
        for (cd, _) in extracted {
            results.push(cd);
        }
    }

    Ok(results)
}

// ── Video lengths (grid duration badge) ────────────────────────────────────

#[derive(Serialize)]
pub struct VideoLength {
    pub path: String,
    pub duration: f64,
}

/// (mtime secs, size) — the cache validity stamp used by `captures` too.
pub(crate) fn file_stamp(p: &Path) -> (i64, i64) {
    match std::fs::metadata(p) {
        Ok(m) => (
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            m.len() as i64,
        ),
        Err(_) => (0, 0),
    }
}

/// ffmpeg's `-i` banner (stderr) for one file, or None if ffmpeg won't run.
pub(crate) fn ffmpeg_banner(ffmpeg: &Path, src: &Path) -> Option<String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.arg("-hide_banner")
        .arg("-i")
        .arg(src)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let out = crate::procs::output(&mut cmd).ok()?;
    Some(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Length of one clip: the MP4/MOV header when there is one (a few reads),
/// else ffmpeg's banner.
fn clip_length(ffmpeg: Option<&Path>, p: &Path) -> Option<f64> {
    video::mp4_duration(p).or_else(|| {
        let d = parse_banner_duration(&ffmpeg_banner(ffmpeg?, p)?);
        (d > 0.0).then_some(d)
    })
}

/// Lengths for the videos among `paths`, from the per-drive cache when the
/// file's (mtime, size) still match, else measured and cached. Measuring runs
/// on the bounded warm pool, so a grid full of SD-card clips never takes more
/// than its share of the card from the thumbnails.
#[tauri::command]
pub async fn video_durations(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    dir: String,
    paths: Vec<String>,
) -> Result<Vec<VideoLength>, String> {
    let root = state.root.lock().clone();
    let cached = catalog.durations_under(&rel_of(&root, &dir));
    let ffmpeg = state.ffmpeg.clone();
    let mut out: Vec<VideoLength> = Vec::with_capacity(paths.len());
    let mut pending: Vec<(String, String, i64, i64)> = Vec::new();
    for path in paths {
        let p = Path::new(&path);
        if !matches!(media::classify(p), Kind::Video) {
            continue;
        }
        let rel = rel_of(&root, &path);
        let (mtime, size) = file_stamp(p);
        if let Some(&(d, cm, cs)) = cached.get(&rel) {
            if cm == mtime && cs == size {
                out.push(VideoLength { path, duration: d });
                continue;
            }
        }
        pending.push((path, rel, mtime, size));
    }
    if !pending.is_empty() {
        let measured: Vec<(String, String, f64, i64, i64)> = tauri::async_runtime::spawn_blocking(move || {
            warm_pool().install(|| {
                pending
                    .par_iter()
                    .filter_map(|(path, rel, mtime, size)| {
                        let d = clip_length(ffmpeg.as_deref(), Path::new(path))?;
                        Some((path.clone(), rel.clone(), d, *mtime, *size))
                    })
                    .collect()
            })
        })
        .await
        .map_err(|e| e.to_string())?;
        let rows: Vec<(String, f64, i64, i64)> =
            measured.iter().map(|(_, rel, d, m, s)| (rel.clone(), *d, *m, *s)).collect();
        let _ = catalog.set_duration_many(&rows);
        out.extend(measured.into_iter().map(|(path, _, duration, _, _)| VideoLength { path, duration }));
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct MediaShape {
    pub path: String,
    pub w: u32,
    pub h: u32,
}

/// Display sizes for `paths`, from the per-drive cache or the files' headers.
/// With `cached_only` nothing is read from the files, so a folder seen before is
/// laid out right from the first moment; the grid then asks for the rest in the
/// order it shows them. These have their own two threads: behind the warm pool's
/// queue they would arrive after the thumbnails they are meant to place.
#[tauri::command]
pub async fn media_shapes(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    dir: String,
    paths: Vec<String>,
    cached_only: bool,
) -> Result<Vec<MediaShape>, String> {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    let root = state.root.lock().clone();
    let cached = catalog.shapes_under(&rel_of(&root, &dir));
    let ffmpeg = state.ffmpeg.clone();
    let mut out: Vec<MediaShape> = Vec::with_capacity(paths.len());
    let mut pending: Vec<(String, String, i64, i64)> = Vec::new();
    for path in paths {
        let rel = rel_of(&root, &path);
        let (mtime, size) = file_stamp(Path::new(&path));
        match cached.get(&rel) {
            Some(&(w, h, cm, cs)) if cm == mtime && cs == size => out.push(MediaShape { path, w, h }),
            _ => pending.push((path, rel, mtime, size)),
        }
    }
    if cached_only || pending.is_empty() {
        return Ok(out);
    }
    let read: Vec<(MediaShape, String, i64, i64)> = tauri::async_runtime::spawn_blocking(move || {
        let pool = POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(2).build().expect("shape pool"));
        pool.install(|| {
            pending
                .into_par_iter()
                .filter_map(|(path, rel, mtime, size)| {
                    let p = Path::new(&path);
                    let kind = media::classify(p);
                    let (w, h) = crate::shapes::shape_of(p, kind).or_else(|| {
                        // MTS, AVI and MKV have no MP4 index: ask ffmpeg.
                        let banner = (kind == Kind::Video).then(|| ffmpeg_banner(ffmpeg.as_deref()?, p)).flatten()?;
                        let (w, h, ..) = parse_video_stream(&banner);
                        let (w, h) = if stored_sideways(&banner) { (h, w) } else { (w, h) };
                        (w > 0 && h > 0).then_some((w, h))
                    })?;
                    Some((MediaShape { path, w, h }, rel, mtime, size))
                })
                .collect()
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    let rows: Vec<_> = read.iter().map(|(s, rel, m, z)| (rel.clone(), s.w, s.h, *m, *z)).collect();
    let _ = catalog.set_shape_many(&rows);
    out.extend(read.into_iter().map(|(s, ..)| s));
    Ok(out)
}

// ── Merge videos end to end, losslessly ───────────────────────────────────
//
// The Osmo Pocket 3 workflow: a trip's worth of clips joined in shooting order
// into one file for YouTube, with no re-encode, so it keeps the camera's
// native ~70-110 Mbps HEVC and is as good as anything YouTube will ever be
// given. A stream-copy join is only valid when every clip shares codec,
// profile, pixel format, frame size, frame rate, rotation and audio format;
// the Osmo mixes 59.94 and 29.97 fps, 8- and 10-bit, landscape, vertical and
// square in one folder, so the probe below reports each clip's signature and
// the dialog keeps only the clips that match the main set.

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct MergeClip {
    pub path: String,
    pub name: String,
    /// "video", "photo" or "other". Everything selected is listed, photos
    /// included, so the owner sees what can't go in and why, rather than
    /// FoxCull silently leaving things out.
    pub kind: String,
    pub size: u64,
    pub duration: f64,
    /// Recording time (the container's creation_time), for chronological order.
    pub captured: Option<i64>,
    pub width: u32,
    pub height: u32,
    /// ffmpeg's AVERAGE rate. Phones and glasses record variable frame rate,
    /// so a 30 fps clip can read 29.73; compare `fps_class`, not this.
    pub fps: f64,
    /// The nominal rate the clip was shot at (see `fps_class`).
    pub fps_class: u32,
    pub rotation: i32,
    pub vcodec: String,
    pub profile: String,
    pub pix_fmt: String,
    /// Video stream bitrate in kb/s (0 when ffmpeg doesn't say).
    pub vbitrate: u32,
    /// "hlg", "pq" or "sdr": HDR and SDR can't share one file.
    pub color: String,
    pub acodec: Option<String>,
    pub arate: u32,
    pub alayout: String,
    /// Everything that must match for a stream-copy join, as one comparable string.
    pub signature: String,
    pub error: Option<String>,
}

/// The nominal frame rate a clip was shot at, from ffmpeg's average rate.
/// Phones and glasses record variable frame rate: frames are dropped in low
/// light, so a 30 fps clip averages 29.73 or 29.94, and NTSC 29.97 is a "30"
/// too. A stream copy carries every frame's own timestamp, so clips in one
/// class join cleanly (checked on Meta glasses clips of 29.73-30 fps,
/// 2026-09-29: every frame kept, no decode errors); only a different class
/// (30 vs 60) is a real difference. Averages only ever fall below the nominal
/// rate, so the class is the first one at or above the average.
pub fn fps_class(fps: f64) -> u32 {
    const CLASSES: [u32; 13] = [12, 15, 24, 25, 30, 48, 50, 60, 72, 90, 100, 120, 240];
    if fps.is_nan() || fps <= 0.0 {
        return 0;
    }
    CLASSES
        .iter()
        .copied()
        .find(|&c| c as f64 >= fps * 0.995)
        .unwrap_or(fps.round() as u32)
}

/// Split on commas that aren't inside (...) or [...], as ffmpeg's stream lines
/// nest commas in parentheses: `yuv420p10le(tv, bt709), 3840x2160, ...`.
fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Fill a MergeClip's stream fields from an ffmpeg `-i` banner. The first video
/// stream that isn't an attached picture is the clip (DJI files also carry a
/// 1280x720 JPEG cover as a second "video" stream).
fn parse_merge_streams(err: &str, clip: &mut MergeClip) {
    clip.duration = parse_banner_duration(err);
    clip.captured = parse_banner_creation(err);
    for line in err.lines() {
        let l = line.trim();
        if !l.starts_with("Stream #") {
            if clip.rotation == 0 && l.contains("rotation of") {
                if let Some(v) = l.split("rotation of").nth(1) {
                    let deg = v.trim().split_whitespace().next().and_then(|t| t.parse::<f64>().ok());
                    clip.rotation = deg.map(|d| d.round() as i32).unwrap_or(0);
                }
            }
            continue;
        }
        if clip.vcodec.is_empty() && l.contains("Video:") && !l.contains("attached pic") {
            let parts = split_top(l.split("Video:").nth(1).unwrap_or(""));
            if let Some(first) = parts.first() {
                clip.vcodec = first.split_whitespace().next().unwrap_or("").to_string();
                // `hevc (Main 10) (hvc1 / 0x...)`: the profile is the first
                // parenthesised group that isn't the `tag / fourcc` one.
                clip.profile = first
                    .split('(')
                    .skip(1)
                    .map(|g| g.split(')').next().unwrap_or("").trim())
                    .find(|g| !g.contains('/'))
                    .unwrap_or("")
                    .to_string();
            }
            if let Some(pix) = parts.get(1) {
                clip.pix_fmt = pix.split('(').next().unwrap_or("").trim().to_string();
                // `yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67)`
                let low = pix.to_ascii_lowercase();
                clip.color = if low.contains("arib-std-b67") {
                    "hlg"
                } else if low.contains("smpte2084") {
                    "pq"
                } else {
                    "sdr"
                }
                .into();
            }
            for part in &parts {
                let tok = part.split_whitespace().next().unwrap_or("");
                if let Some((w, h)) = tok.split_once('x') {
                    if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                        if clip.width == 0 && w >= 16 && h >= 16 {
                            clip.width = w;
                            clip.height = h;
                        }
                    }
                }
                if let Some(f) = part.strip_suffix(" fps") {
                    clip.fps = f.trim().parse().unwrap_or(0.0);
                }
                if let Some(k) = part.strip_suffix(" kb/s") {
                    clip.vbitrate = k.trim().parse().unwrap_or(0);
                }
            }
        } else if clip.acodec.is_none() && l.contains("Audio:") {
            let parts = split_top(l.split("Audio:").nth(1).unwrap_or(""));
            clip.acodec = parts
                .first()
                .and_then(|p| p.split_whitespace().next())
                .map(|s| s.to_string());
            for part in &parts {
                if let Some(hz) = part.strip_suffix(" Hz") {
                    clip.arate = hz.trim().parse().unwrap_or(0);
                }
            }
            clip.alayout = parts.get(2).cloned().unwrap_or_default();
        }
    }
    clip.fps_class = fps_class(clip.fps);
    clip.signature = format!(
        "{}|{}|{}|{}x{}|{}|{}|{}|{}|{}|{}",
        clip.vcodec,
        clip.profile,
        clip.pix_fmt,
        clip.width,
        clip.height,
        clip.fps_class,
        clip.rotation,
        clip.color,
        clip.acodec.as_deref().unwrap_or("none"),
        clip.arate,
        clip.alayout
    );
}

/// Describe every selected item for the merge list: videos get their stream
/// signature, length and recording time; photos and anything else are listed
/// with their kind and capture date so they sort into place and can be
/// flagged. Returned in shooting order (recording time, then name).
#[tauri::command]
pub async fn merge_probe(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<MergeClip>, String> {
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let mut files: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for p in &paths {
        files.push(validate_media_anywhere(&state, p).map_err(|e| format!("{}: {e}", file_label(p)))?);
    }
    let mut clips: Vec<MergeClip> = tauri::async_runtime::spawn_blocking(move || {
        warm_pool().install(|| {
            files
                .par_iter()
                .map(|src| {
                    let kind = media::classify(src);
                    let mut clip = MergeClip {
                        path: src.to_string_lossy().to_string(),
                        name: src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                        kind: match kind {
                            Kind::Video => "video",
                            Kind::Image | Kind::Raw => "photo",
                            Kind::Other => "other",
                        }
                        .into(),
                        size: std::fs::metadata(src).map(|m| m.len()).unwrap_or(0),
                        ..Default::default()
                    };
                    if !matches!(kind, Kind::Video) {
                        clip.captured = media::capture_date(src);
                        return clip;
                    }
                    match ffmpeg_banner(&ffmpeg, src) {
                        Some(err) => parse_merge_streams(&err, &mut clip),
                        None => clip.error = Some("could not read this file".into()),
                    }
                    if clip.vcodec.is_empty() && clip.error.is_none() {
                        clip.error = Some("no video stream found".into());
                    }
                    clip
                })
                .collect()
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    clips.sort_by(|a, b| {
        let ka = a.captured.unwrap_or(i64::MAX);
        let kb = b.captured.unwrap_or(i64::MAX);
        ka.cmp(&kb).then_with(|| a.name.cmp(&b.name))
    });
    Ok(clips)
}

/// Free bytes on the volume holding `path` (the merge destination check).
#[tauri::command]
pub fn disk_free(path: String) -> Result<u64, String> {
    let dir = canonical_dir(Path::new(&path))?;
    fs4::available_space(&dir).map_err(|e| e.to_string())
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MergeRequest {
    /// Clips in the order they should play.
    pub paths: Vec<String>,
    pub dest_dir: String,
    /// File name without extension; the first clip's container decides that.
    pub name: String,
    /// Re-encode everything to one format instead of a stream copy. None is
    /// the lossless join.
    #[serde(default)]
    pub convert: Option<MergeConvert>,
    /// What actually goes in, in play order, when some clips contribute only
    /// their marked in/out segments. None = every clip in `paths`, whole.
    #[serde(default)]
    pub parts: Option<Vec<MergePart>>,
}

/// One piece of a merge: a whole clip, or one in/out segment of it.
#[derive(Deserialize, Clone, Debug)]
pub struct MergePart {
    pub path: String,
    #[serde(default)]
    pub in_s: Option<f64>,
    #[serde(default)]
    pub out_s: Option<f64>,
}

/// A validated merge part: the clip, and the cut if it's a segment.
#[derive(Clone, Debug)]
struct MergeItem {
    path: PathBuf,
    cut: Option<(f64, f64)>,
}

/// The one format every clip is re-encoded to when the owner chooses
/// "Convert to match": for clips a stream copy can't join, such as Meta
/// glasses footage, where each clip is cropped to a slightly different size
/// (1376×1824 … 1488×1984). A stream copy of mixed sizes decodes the later
/// clips with the first clip's parameter sets and turns them to green
/// garbage (seen 2026-09-29), so there is no lossless way to join those.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MergeConvert {
    pub width: u32,
    pub height: u32,
    /// ffmpeg rate: "30" or "30000/1001".
    pub fps: String,
    pub ten_bit: bool,
    /// "hlg", "pq" or "sdr" — kept as the source's, never tone-mapped.
    pub color: String,
    /// Video bitrate target for the hardware encoders.
    pub bitrate_kbps: u32,
}

impl MergeConvert {
    fn validate(&self) -> Result<(), String> {
        let even = |v: u32| (64..=8192).contains(&v) && v.is_multiple_of(2);
        if !even(self.width) || !even(self.height) {
            return Err(format!("unusable frame size {}x{}", self.width, self.height));
        }
        let rate_ok = {
            let mut it = self.fps.splitn(2, '/');
            let num_ok = it.next().is_some_and(|n| !n.is_empty() && n.len() <= 6 && n.bytes().all(|b| b.is_ascii_digit()));
            let den_ok = it.next().is_none_or(|d| !d.is_empty() && d.len() <= 6 && d.bytes().all(|b| b.is_ascii_digit()));
            num_ok && den_ok
        };
        if !rate_ok {
            return Err(format!("unusable frame rate {}", self.fps));
        }
        if !matches!(self.color.as_str(), "hlg" | "pq" | "sdr") {
            return Err(format!("unknown colour {}", self.color));
        }
        Ok(())
    }

    /// Bytes the converted file will take, for the space check.
    fn estimate_bytes(&self, secs: f64) -> u64 {
        let kbps = self.bitrate_kbps.clamp(2_000, 200_000) as f64 + 320.0;
        (secs * kbps * 1000.0 / 8.0) as u64
    }
}

/// The ffmpeg arguments for one attempt at the conversion encode.
/// `encoder` is "videotoolbox" (Mac hardware), "nvenc" (NVIDIA) or "x265"
/// (software, everywhere; slow but always there).
fn merge_convert_encoder_args(c: &MergeConvert, encoder: &str) -> (Vec<String>, &'static str) {
    let kbps = c.bitrate_kbps.clamp(2_000, 200_000);
    let b = format!("{kbps}k");
    let max = format!("{}k", kbps + kbps / 2);
    let mut a: Vec<String> = match encoder {
        "videotoolbox" => vec![
            "-c:v".into(), "hevc_videotoolbox".into(),
            "-profile:v".into(), if c.ten_bit { "main10" } else { "main" }.into(),
            "-b:v".into(), b,
            "-allow_sw".into(), "1".into(),
        ],
        "nvenc" => vec![
            "-c:v".into(), "hevc_nvenc".into(),
            "-preset".into(), "p5".into(),
            "-rc".into(), "vbr".into(),
            "-b:v".into(), b,
            "-maxrate".into(), max,
            "-profile:v".into(), if c.ten_bit { "main10" } else { "main" }.into(),
        ],
        _ => vec![
            "-c:v".into(), "libx265".into(),
            "-preset".into(), "medium".into(),
            "-crf".into(), "18".into(),
        ],
    };
    let (trc, prim, matrix) = match c.color.as_str() {
        "hlg" => ("arib-std-b67", "bt2020", "bt2020nc"),
        "pq" => ("smpte2084", "bt2020", "bt2020nc"),
        _ => ("bt709", "bt709", "bt709"),
    };
    a.extend(
        ["-tag:v", "hvc1", "-color_primaries", prim, "-color_trc", trc, "-colorspace", matrix, "-color_range", "tv"]
            .iter()
            .map(|s| s.to_string()),
    );
    // The pixel format each encoder takes natively, so the filter chain hands
    // it frames without another conversion.
    let pix = match (encoder, c.ten_bit) {
        ("x265", true) => "yuv420p10le",
        ("x265", false) => "yuv420p",
        (_, true) => "p010le",
        (_, false) => "nv12",
    };
    (a, pix)
}

#[derive(Serialize)]
pub struct MergeOutcome {
    pub path: String,
    pub bytes: u64,
}

/// A filename the user typed, made safe for every filesystem FoxCull writes to
/// (FAT/exFAT cards included) while keeping spaces and punctuation readable.
fn friendly_file_stem(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim().to_string();
    if trimmed.is_empty() {
        "Merged video".into()
    } else {
        trimmed.chars().take(180).collect()
    }
}

/// The merge that's running or just finished: one at a time, owned by the
/// backend so the Merge window can be closed mid-merge and reopened onto it.
#[derive(Serialize, Clone, Default)]
pub struct MergeStatus {
    /// "idle" | "running" | "done" | "error" | "cancelled"
    pub state: String,
    pub paused: bool,
    pub label: String,
    /// Output file name and folder.
    pub name: String,
    pub out_path: String,
    pub dest_dir: String,
    pub clips: usize,
    /// Pieces joined: more than `clips` when some go in as their segments.
    pub parts: usize,
    pub total_s: f64,
    pub in_bytes: u64,
    pub convert: bool,
    pub pct: u64,
    pub detail: Option<String>,
    pub started_ms: i64,
    pub finished_ms: i64,
    pub out_bytes: u64,
    pub error: Option<String>,
}

static MERGE: std::sync::LazyLock<Mutex<MergeStatus>> = std::sync::LazyLock::new(|| Mutex::new(MergeStatus::default()));

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub fn merge_status() -> MergeStatus {
    let mut m = MERGE.lock().clone();
    if m.state.is_empty() {
        m.state = "idle".into();
    }
    m.paused = m.state == "running" && crate::procs::paused("merge");
    m
}

/// The merge that was asked for last, for "Try again".
static LAST_MERGE: Mutex<Option<MergeRequest>> = Mutex::new(None);

/// Do the last merge again, after one that failed or got stuck.
#[tauri::command]
pub async fn merge_again(app: AppHandle, state: State<'_, AppState>) -> Result<MergeOutcome, String> {
    let req = LAST_MERGE.lock().clone().ok_or("there is no merge to do again")?;
    merge_videos(app, state, req).await
}

/// Pause or resume the running merge (its ffmpeg is suspended in place).
#[tauri::command]
pub fn merge_pause(app: AppHandle, paused: bool) -> Result<MergeStatus, String> {
    if MERGE.lock().state != "running" {
        return Err("no merge is running".into());
    }
    crate::procs::set_paused("merge", paused);
    let m = merge_status();
    emit_job(
        &app,
        Activity {
            id: "merge".into(),
            label: m.label.clone(),
            done: m.pct,
            total: 100,
            state: "running".into(),
            detail: if paused { Some("Paused".into()) } else { m.detail.clone() },
            cancellable: true,
            paused,
            ..Default::default()
        },
    );
    crate::log::line(&format!("MERGE {}", if paused { "paused" } else { "resumed" }));
    Ok(m)
}

/// Forget a finished merge (the window's "Done").
#[tauri::command]
pub fn merge_dismiss() {
    let mut m = MERGE.lock();
    if m.state != "running" {
        *m = MergeStatus::default();
    }
}

/// What went wrong, in words the owner can act on. ffmpeg's last stderr line
/// ("Error writing trailer: No space left on device") is accurate but says
/// nothing about which drive or what to do.
fn friendly_merge_error(raw: &str, files: &[PathBuf], dest: &Path) -> String {
    let lower = raw.to_lowercase();
    if let Some(gone) = files.iter().find(|f| !f.exists()) {
        let name = gone.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        return format!("Lost access to {name} partway through (was the card or drive removed?). Nothing was saved.");
    }
    if !dest.parent().is_some_and(|d| d.is_dir()) {
        return "The destination folder disappeared partway through (was the drive removed?). Nothing was saved.".into();
    }
    if lower.contains("no space left") || lower.contains("disk full") || lower.contains("not enough space") {
        return "The destination drive ran out of space. Nothing was saved: free some space or pick a bigger drive.".into();
    }
    if lower.contains("input/output error") || lower.contains("device not configured") {
        return format!("A drive stopped responding while merging ({raw}). Nothing was saved. Check the cable or card and try again.");
    }
    if lower.contains("invalid data found") || lower.contains("moov atom not found") {
        return format!("One of the clips is damaged or incomplete ({raw}). Nothing was saved. Remove it from the list and try again.");
    }
    if lower.contains("permission denied") || lower.contains("operation not permitted") {
        let mac = if cfg!(target_os = "macos") { ", or allow FoxCull in System Settings → Privacy & Security" } else { "" };
        return format!("FoxCull isn't allowed to write to that folder. Pick another one{mac}.");
    }
    format!("The merge failed: {raw}. Nothing was saved.")
}

/// Join clips end to end with a stream copy (ffmpeg's concat demuxer): no
/// re-encode, so the result is exactly the camera's video and audio, and the
/// work is a straight file copy (about as fast as the disks allow). Only the
/// main video and first audio stream are kept; DJI's ~5 Mbps debug track,
/// timecode, metadata track and cover JPEG are dropped. Refuses up front if
/// the destination volume can't hold the result, rather than failing an hour in.
/// Runs as job "merge" with its own Stop and Pause (see `MergeStatus`), so the
/// Merge window can close while it works.
#[tauri::command]
pub async fn merge_videos(
    app: AppHandle,
    state: State<'_, AppState>,
    req: MergeRequest,
) -> Result<MergeOutcome, String> {
    // Two pieces at least: two clips, or two segments of one.
    let pieces = req.parts.as_ref().map(|p| p.len()).filter(|&n| n > 0).unwrap_or(req.paths.len());
    if req.paths.is_empty() || pieces < 2 {
        return Err("pick at least two videos (or two segments of one) to merge".into());
    }
    let mut files: Vec<PathBuf> = Vec::with_capacity(req.paths.len());
    for p in &req.paths {
        let src = validate_media_anywhere(&state, p).map_err(|e| {
            if !Path::new(p).exists() {
                format!("{} isn't there any more (was the card or drive removed?)", file_label(p))
            } else {
                format!("{}: {e}", file_label(p))
            }
        })?;
        if !matches!(media::classify(&src), Kind::Video) {
            return Err(format!("not a video: {}", file_label(p)));
        }
        files.push(src);
    }
    let dest_dir = canonical_dir(Path::new(&req.dest_dir))
        .map_err(|_| "That destination folder isn't available (was the drive removed?). Pick another one.".to_string())?;
    if dest_dir
        .components()
        .any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(LIB_DIRNAME))
        || within(&dest_dir, &state.data_root)
    {
        return Err("choose a folder outside FoxCull's library".into());
    }
    let ext = files[0]
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| e == "mp4" || e == "mov" || e == "m4v")
        .unwrap_or_else(|| "mp4".into());
    if let Some(c) = &req.convert {
        c.validate()?;
    }
    // A conversion always writes MP4 (HEVC in it is what YouTube and Apple
    // players expect); a stream copy keeps the first clip's container.
    let ext = if req.convert.is_some() { "mp4".to_string() } else { ext };
    let dest = uniquify(dest_dir.join(format!("{}.{ext}", friendly_file_stem(&req.name))));
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;

    // The pieces in play order: whole clips, or their marked segments.
    let items: Vec<MergeItem> = match &req.parts {
        Some(parts) if !parts.is_empty() => {
            let mut v = Vec::with_capacity(parts.len());
            for p in parts {
                let src = validate_media_anywhere(&state, &p.path).map_err(|e| format!("{}: {e}", file_label(&p.path)))?;
                let cut = match (p.in_s, p.out_s) {
                    (Some(a), Some(b)) if b - a >= 0.04 => Some((a.max(0.0), b)),
                    _ => None,
                };
                v.push(MergeItem { path: src, cut });
            }
            v
        }
        _ => files.iter().map(|f| MergeItem { path: f.clone(), cut: None }).collect(),
    };
    let full_len = |p: &Path| clip_length(Some(&ffmpeg), p).unwrap_or(0.0);
    let size_of = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let lengths: Vec<f64> = items
        .iter()
        .map(|it| match it.cut {
            Some((a, b)) => (b - a).max(0.0),
            None => full_len(&it.path),
        })
        .collect();
    let total_s: f64 = lengths.iter().sum();
    // Bytes a piece brings: a segment, its share of the clip.
    let piece_bytes = |it: &MergeItem, len: f64| -> u64 {
        match it.cut {
            None => size_of(&it.path),
            Some(_) => {
                let d = full_len(&it.path);
                if d > 0.0 {
                    (size_of(&it.path) as f64 * (len / d).min(1.0)) as u64
                } else {
                    size_of(&it.path)
                }
            }
        }
    };
    let out_estimate: u64 = items.iter().zip(&lengths).map(|(it, &l)| piece_bytes(it, l)).sum();
    let cut_bytes: u64 = items.iter().zip(&lengths).filter(|(it, _)| it.cut.is_some()).map(|(it, &l)| piece_bytes(it, l)).sum();
    let need: u64 = match &req.convert {
        // The converted parts stay until they're joined: twice the result.
        Some(c) => c.estimate_bytes(total_s) * 2,
        // With segments every piece is copied to a temporary file first, then
        // joined: the whole result is there twice for a moment.
        None if cut_bytes > 0 => out_estimate * 2,
        None => out_estimate,
    };
    if let Ok(free) = fs4::available_space(&dest_dir) {
        // The copy drops the debug/metadata tracks, so `need` over-estimates a
        // little; keep a 1 GB margin for the filesystem anyway.
        if free < need + (1 << 30) {
            let gb = |b: u64| b as f64 / 1e9;
            return Err(format!(
                "Not enough space in that folder: the merged file needs about {:.1} GB and only {:.1} GB is free. Pick a folder on a bigger drive.",
                gb(need),
                gb(free)
            ));
        }
    }

    // One merge at a time: it has its own job-centre entry and Stop button, and
    // the window can be hidden while it runs, so a second one would be easy to
    // start by accident and would halve both on the same disks.
    if JOB_CANCELS.lock().contains_key("merge") {
        return Err("A merge is already running. Wait for it to finish, or stop it from the progress panel.".into());
    }
    let flag = job_token("merge");
    crate::procs::set_paused("merge", false);
    *LAST_MERGE.lock() = Some(req.clone());
    let in_bytes: u64 = out_estimate;
    let segments = items.iter().filter(|it| it.cut.is_some()).count();
    let label = {
        let out_name = dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let clips = if files.len() == 1 { "1 clip".to_string() } else { format!("{} clips", files.len()) };
        if segments > 0 {
            format!("Merging {clips} ({segments} segments) → {out_name}")
        } else {
            format!("Merging {clips} → {out_name}")
        }
    };
    {
        let out_name = dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        *MERGE.lock() = MergeStatus {
            state: "running".into(),
            label: label.clone(),
            name: out_name,
            out_path: dest.to_string_lossy().to_string(),
            dest_dir: dest_dir.to_string_lossy().to_string(),
            clips: files.len(),
            parts: items.len(),
            total_s,
            in_bytes,
            convert: req.convert.is_some(),
            started_ms: now_ms(),
            ..Default::default()
        };
    }
    tauri::async_runtime::spawn_blocking(move || {
        let watch = ExportWatch {
            app: app.clone(),
            job: "merge",
            flag: Some(flag.clone()),
            label,
            detail: None,
            total_s,
            base_pct: 0.0,
            span_pct: 100.0,
            // A stream copy writes about what it reads (minus DJI's debug
            // track), so the clips' size is the honest "of" for the bytes line.
            expect_bytes: if req.convert.is_some() { 0 } else { in_bytes },
            started: Instant::now(),
        };
        watch.emit(0, "running");
        let how = if req.convert.is_some() { "converted" } else { "copy" };
        crate::log::line(&format!(
            "MERGE start ({how}) clips={} in_bytes={in_bytes} secs={total_s:.0} src={:?} dest={dest:?}",
            files.len(),
            files[0].parent()
        ));

        // Written under another name until it is whole, like Edit's exports, so a
        // crash can't leave half a merge that looks like the real one.
        let part = crate::exports::part_path(&dest);
        crate::procs::scratch_add(&part);
        let res = match &req.convert {
            Some(conv) => merge_convert(&ffmpeg, &items, conv, &part, Some(&watch)),
            None => merge_items_copy(&ffmpeg, &items, &part, Some(&watch)),
        }
        .and_then(|()| crate::exports::finish(&part, &dest).map_err(|e| format!("the merged file is ready but couldn't be given its name: {e}")));
        if res.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        crate::procs::scratch_remove(&part);
        job_finished("merge", &flag);
        crate::procs::set_paused("merge", false);
        let res = res.map_err(|e| if e == EXPORT_CANCELLED { e } else { friendly_merge_error(&e, &files, &dest) });
        {
            let mut m = MERGE.lock();
            m.finished_ms = now_ms();
            match &res {
                Ok(()) => {
                    m.state = "done".into();
                    m.pct = 100;
                    m.out_bytes = std::fs::metadata(&dest).map(|x| x.len()).unwrap_or(0);
                    m.detail = None;
                }
                Err(e) if e == EXPORT_CANCELLED => m.state = "cancelled".into(),
                Err(e) => {
                    m.state = "error".into();
                    m.error = Some(e.clone());
                }
            }
        }
        let out_name = dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match res {
            Ok(()) => {
                let bytes = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
                let secs = watch.started.elapsed().as_secs_f64();
                // Any window showing that folder (the library) refreshes.
                let _ = app.emit("media-output", dest.to_string_lossy().to_string());
                emit_job(
                    &app,
                    Activity {
                        id: "merge".into(),
                        label: if files.len() == 1 { format!("Merged 1 clip's segments → {out_name}") } else { format!("Merged {} clips → {out_name}", files.len()) },
                        done: 100,
                        total: 100,
                        state: "done".into(),
                        detail: Some(format!("{} in {}", fmt_bytes(bytes), fmt_secs(secs))),
                        path: Some(dest.to_string_lossy().to_string()),
                        ..Default::default()
                    },
                );
                // Throughput in the log: merges are bound by the slower of the
                // two disks, and this is how to tell which one it was.
                crate::log::line(&format!(
                    "MERGE ok ({how}) clips={} bytes={bytes} secs={secs:.1} MBps={:.0} dest={dest:?}",
                    files.len(),
                    (in_bytes as f64 / 1e6) / secs.max(0.001)
                ));
                Ok(MergeOutcome { path: dest.to_string_lossy().to_string(), bytes })
            }
            Err(e) if e == EXPORT_CANCELLED => {
                emit_job(
                    &app,
                    Activity {
                        id: "merge".into(),
                        label: "Merge stopped".into(),
                        done: 0,
                        total: 100,
                        state: "cancelled".into(),
                        detail: Some("Nothing was saved".into()),
                        ..Default::default()
                    },
                );
                crate::log::line("MERGE cancelled");
                Err(e)
            }
            Err(e) => {
                emit_job(
                    &app,
                    Activity {
                        id: "merge".into(),
                        label: "The clips couldn't be merged".into(),
                        done: 0,
                        total: 100,
                        state: "error".into(),
                        detail: Some(e.trim_start_matches("The merge failed: ").to_string()),
                        ..Default::default()
                    },
                );
                crate::log::line(&format!("MERGE failed: {e}"));
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "45 s", "3 min 20 s", "1 h 12 min".
fn fmt_secs(s: f64) -> String {
    let s = s.round().max(1.0) as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

/// The lossless join of whole clips and in/out segments.
///
/// With no segments it's `merge_copy` on the originals, unchanged. With
/// segments, every piece is first stream-copied to MPEG-TS (a segment with
/// `-ss in -t len`, a whole clip as it is), then the TS pieces are joined into
/// the MP4/MOV. Measured 2026-10-04 (docs/changes/…-segments-and-reel.md):
///   * the concat demuxer's own inpoint/outpoint, and cut MP4 parts joined
///     with whole MP4 clips, both gave backwards timestamps at the joins on
///     B-frame footage;
///   * TS pieces joined cleanly: on a real Osmo Pocket 3 clip (HEVC 10-bit,
///     a keyframe every 0.5 s), segment + whole clip + segment → 794 frames,
///     no gaps, nothing backwards, zero decode errors.
///
/// A stream copy can only start at a keyframe, so each segment starts at the
/// keyframe at or before its in point (within 0.5 s on Osmo footage); the
/// window says so, and Convert gives frame-exact cuts.
fn merge_items_copy(ffmpeg: &Path, items: &[MergeItem], dest: &Path, watch: Option<&ExportWatch>) -> Result<(), String> {
    if items.iter().all(|it| it.cut.is_none()) {
        let files: Vec<PathBuf> = items.iter().map(|it| it.path.clone()).collect();
        return merge_copy(ffmpeg, &files, dest, watch);
    }
    static CUT_SEQ: AtomicU64 = AtomicU64::new(0);
    let work = dest
        .parent()
        .ok_or("no destination folder")?
        .join(format!(".foxcull-cuts-{}-{}-{}", std::process::id(), now(), CUT_SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    crate::procs::scratch_add(&work);
    let res = (|| -> Result<(), String> {
        // The recording time and codec come from the first original: TS
        // carries neither the creation_time nor the hvc1 tag through.
        let first_banner = ffmpeg_banner(ffmpeg, &items[0].path).unwrap_or_default();
        let created = parse_banner_creation(&first_banner).map(|t| t + items[0].cut.map(|c| c.0 as i64).unwrap_or(0));
        let lens: Vec<f64> = items
            .iter()
            .map(|it| match it.cut {
                Some((a, b)) => (b - a).max(0.04),
                None => clip_length(Some(ffmpeg), &it.path).unwrap_or(1.0),
            })
            .collect();
        let total: f64 = lens.iter().sum::<f64>().max(0.1);
        const PIECE_SHARE: f64 = 50.0;
        let mut done = 0.0;
        let mut pieces: Vec<PathBuf> = Vec::with_capacity(items.len());
        for (i, (it, &len)) in items.iter().zip(&lens).enumerate() {
            let piece = work.join(format!("piece{i:04}.ts"));
            let w = watch.map(|w| ExportWatch {
                app: w.app.clone(),
                job: w.job,
                flag: w.flag.clone(),
                label: w.label.clone(),
                detail: Some(if it.cut.is_some() {
                    format!("Cutting piece {} of {}", i + 1, items.len())
                } else {
                    format!("Copying piece {} of {}", i + 1, items.len())
                }),
                total_s: len,
                base_pct: PIECE_SHARE * done / total,
                span_pct: PIECE_SHARE * len / total,
                expect_bytes: 0,
                started: w.started,
            });
            let mut cmd = Command::new(ffmpeg);
            cmd.args(["-v", "error"]);
            if let Some((a, _)) = it.cut {
                cmd.args(["-ss", &format!("{a:.3}")]);
            }
            cmd.arg("-i").arg(&it.path);
            if it.cut.is_some() {
                cmd.args(["-t", &format!("{len:.3}")]);
            }
            cmd.args(["-map", "0:V:0", "-map", "0:a:0?", "-c", "copy", "-avoid_negative_ts", "make_zero", "-f", "mpegts"]);
            cmd.args(["-progress", "pipe:1", "-nostats"]).arg(&piece);
            run_ffmpeg_watched(cmd, w.as_ref(), &piece)?;
            pieces.push(piece);
            done += len;
        }
        let w = watch.map(|w| ExportWatch {
            app: w.app.clone(),
            job: w.job,
            flag: w.flag.clone(),
            label: w.label.clone(),
            detail: None,
            total_s: total,
            base_pct: PIECE_SHARE,
            span_pct: 100.0 - PIECE_SHARE,
            expect_bytes: w.expect_bytes,
            started: w.started,
        });
        merge_copy_with(ffmpeg, &pieces, dest, w.as_ref(), first_banner.contains("Video: hevc"), created)
    })();
    let _ = std::fs::remove_dir_all(&work);
    crate::procs::scratch_remove(&work);
    res
}

/// The lossless join: ffmpeg's concat demuxer with a stream copy. Each file is
/// offset by its own length, video and audio together, so sound stays with
/// picture across every join.
fn merge_copy(ffmpeg: &Path, files: &[PathBuf], dest: &Path, watch: Option<&ExportWatch>) -> Result<(), String> {
    let first_banner = ffmpeg_banner(ffmpeg, &files[0]).unwrap_or_default();
    merge_copy_with(ffmpeg, files, dest, watch, first_banner.contains("Video: hevc"), parse_banner_creation(&first_banner))
}

/// `merge_copy` with the codec tag and recording time given (the join of TS
/// pieces can't read them off its first file).
fn merge_copy_with(ffmpeg: &Path, files: &[PathBuf], dest: &Path, watch: Option<&ExportWatch>, hevc: bool, created: Option<i64>) -> Result<(), String> {
    static MERGE_SEQ: AtomicU64 = AtomicU64::new(0);
    let list_path = std::env::temp_dir().join(format!(
        "foxcull-merge-{}-{}-{}.txt",
        std::process::id(),
        now(),
        MERGE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let write_list = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&list_path)?;
        for clip in files {
            writeln!(f, "file '{}'", concat_list_escape(clip))?;
        }
        Ok(())
    };
    write_list().map_err(|e| e.to_string())?;

    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list_path)
        // `V` = video that isn't an attached picture, so DJI's cover JPEG
        // can never be picked over the real stream.
        .args(["-map", "0:V:0", "-map", "0:a:0?", "-c", "copy"])
        .args(["-avoid_negative_ts", "make_zero"]);
    if hevc {
        // Apple players and YouTube expect HEVC in MP4 tagged hvc1.
        cmd.args(["-tag:v", "hvc1"]);
    }
    if let Some(ts) = created {
        cmd.args(["-metadata", &format!("creation_time={}", iso_utc(ts))]);
    }
    cmd.args(["-progress", "pipe:1", "-nostats"]).arg(dest);
    let res = run_ffmpeg_watched(cmd, watch, dest);
    let _ = std::fs::remove_file(&list_path);
    res
}

/// The ffmpeg command that converts ONE clip to the merge's target format.
fn merge_convert_part_cmd(ffmpeg: &Path, src: &Path, info: &MergeClip, conv: &MergeConvert, encoder: &str, out: &Path, cut: Option<(f64, f64)>) -> Command {
    let (enc_args, pix) = merge_convert_encoder_args(conv, encoder);
    let has_audio = info.acodec.is_some();
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error"]);
    // A segment: seek on the input (fast), and because this re-encodes, the
    // cut is frame-exact (ffmpeg decodes from the keyframe and drops the
    // frames before the in point).
    if let Some((a, _)) = cut {
        cmd.args(["-ss", &format!("{a:.3}")]);
    }
    cmd.arg("-i").arg(src);
    if let Some((a, b)) = cut {
        cmd.args(["-t", &format!("{:.3}", (b - a).max(0.04))]);
    }
    if !has_audio {
        // Silence for the clip's length, so every part has the same streams.
        cmd.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]);
    }
    cmd.args(["-map", "0:V:0", "-map", if has_audio { "0:a:0" } else { "1:a:0" }]);
    // Fill the frame, then centre-crop the few pixels of aspect difference;
    // one constant frame rate for the whole file (phones and glasses record
    // a variable one).
    cmd.arg("-vf").arg(format!(
        "scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h},setsar=1,fps={fps},format={pix}",
        w = conv.width,
        h = conv.height,
        fps = conv.fps,
    ));
    cmd.args(&enc_args);
    // A keyframe every 2 s: what YouTube asks for.
    let rate = {
        let mut it = conv.fps.splitn(2, '/');
        let num: f64 = it.next().and_then(|n| n.parse().ok()).unwrap_or(30.0);
        let den: f64 = it.next().and_then(|d| d.parse().ok()).unwrap_or(1.0);
        (num / den.max(1.0)).round().max(1.0)
    };
    cmd.args(["-g", &format!("{}", (rate * 2.0) as u32)]);
    // AAC 48 kHz stereo is what the merged file carries; copy it when it's
    // already that (no generation loss), otherwise encode to it.
    let copy_audio = has_audio && info.acodec.as_deref() == Some("aac") && info.arate == 48_000 && info.alayout == "stereo";
    if copy_audio {
        cmd.args(["-c:a", "copy"]);
    } else {
        cmd.args(["-c:a", "aac", "-b:a", "320k", "-ar", "48000", "-ac", "2"]);
    }
    if !has_audio {
        cmd.arg("-shortest");
    }
    // ffmpeg drops creation_time when it re-encodes; keep the recording time
    // so the join (which reads it off the first part) stamps the real one.
    if let Some(ts) = info.captured {
        cmd.args(["-metadata", &format!("creation_time={}", iso_utc(ts))]);
    }
    cmd.args(["-progress", "pipe:1", "-nostats"]).arg(out);
    cmd
}

/// "Convert to match": every clip re-encoded ON ITS OWN to one format, then
/// the parts joined by `merge_copy`, the same stream copy as the lossless
/// merge.
///
/// Why not a single ffmpeg with every clip as an input and the concat filter:
/// ffmpeg 9 mis-times segments when many inputs feed one filtergraph. On 12
/// Meta glasses clips it left 3 min 16 s of frozen picture at six of the
/// joins (2026-09-29). Converting clip by clip keeps each clip's own
/// timeline, and the concat demuxer offsets video and audio together.
///
/// A stream-copy join needs every part to carry byte-identical parameter
/// sets. The same encoder with the same settings gives exactly that (checked
/// on VideoToolbox with 4 clips of 4 different sizes), so the encoder is
/// chosen on the first clip and kept for the rest, and the parts' decoder
/// configs are compared before joining: a mismatch fails with nothing
/// written, rather than a file that turns to garbage at a join.
fn merge_convert(ffmpeg: &Path, items: &[MergeItem], conv: &MergeConvert, dest: &Path, watch: Option<&ExportWatch>) -> Result<(), String> {
    let n = items.len();
    // One probe per clip, however many of its segments go in.
    let mut probed: HashMap<PathBuf, MergeClip> = HashMap::new();
    for it in items {
        probed.entry(it.path.clone()).or_insert_with(|| {
            let mut c = MergeClip::default();
            if let Some(b) = ffmpeg_banner(ffmpeg, &it.path) {
                parse_merge_streams(&b, &mut c);
            }
            c
        });
    }
    let infos: Vec<&MergeClip> = items.iter().map(|it| &probed[&it.path]).collect();
    let secs_of = |it: &MergeItem, c: &MergeClip| match it.cut {
        Some((a, b)) => (b - a).max(0.1),
        None => c.duration.max(0.1),
    };
    let total: f64 = items.iter().zip(&infos).map(|(it, c)| secs_of(it, c)).sum();
    // Parts go next to the destination (the drive whose space was checked),
    // in a dot-folder the library scan skips; always removed afterwards.
    static CONVERT_SEQ: AtomicU64 = AtomicU64::new(0);
    let work = dest
        .parent()
        .ok_or("no destination folder")?
        .join(format!(".foxcull-merge-{}-{}-{}", std::process::id(), now(), CONVERT_SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    crate::procs::scratch_add(&work);
    let sub_watch = |detail: String, secs: f64, base: f64, span: f64| {
        watch.map(|w| ExportWatch {
            app: w.app.clone(),
            job: w.job,
            flag: w.flag.clone(),
            label: w.label.clone(),
            detail: Some(detail),
            total_s: secs,
            base_pct: base,
            span_pct: span,
            expect_bytes: 0,
            started: w.started,
        })
    };
    const CONVERT_SHARE: f64 = 95.0;
    let res = (|| -> Result<(), String> {
        let ladder: &[&str] = if cfg!(target_os = "macos") { &["videotoolbox", "x265"] } else { &["nvenc", "x265"] };
        let mut chosen: Option<&str> = None;
        let mut parts: Vec<PathBuf> = Vec::with_capacity(n);
        let mut done_s = 0.0;
        for (i, (item, info)) in items.iter().zip(infos.iter().copied()).enumerate() {
            let src = &item.path;
            let part = work.join(format!("part{i:04}.mp4"));
            let secs = secs_of(item, info);
            let w = sub_watch(
                format!("Converting clip {} of {n}", i + 1),
                secs,
                CONVERT_SHARE * done_s / total,
                CONVERT_SHARE * secs / total,
            );
            let candidates: Vec<&str> = match chosen {
                Some(e) => vec![e],
                None => ladder.to_vec(),
            };
            let mut last_err = String::from("no encoder worked");
            for enc in candidates {
                let cmd = merge_convert_part_cmd(ffmpeg, src, info, conv, enc, &part, item.cut);
                match run_ffmpeg_watched(cmd, w.as_ref(), &part) {
                    Ok(()) => {
                        chosen = Some(enc);
                        break;
                    }
                    Err(e) if e == EXPORT_CANCELLED => return Err(e),
                    Err(e) => {
                        let _ = std::fs::remove_file(&part);
                        crate::log::line(&format!("MERGE convert with {enc} failed on {src:?}: {e}"));
                        last_err = e;
                    }
                }
            }
            if !part.is_file() {
                let name = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                return Err(format!("Couldn't convert {name}: {last_err}"));
            }
            parts.push(part);
            done_s += secs;
        }
        let first = crate::video::mp4_codec_config(&parts[0]);
        if first.is_none() || parts[1..].iter().any(|p| crate::video::mp4_codec_config(p) != first) {
            return Err("The converted clips came out with different encoder settings, so joining them would corrupt the video. Nothing was saved.".into());
        }
        crate::log::line(&format!("MERGE converted {n} clips with {}", chosen.unwrap_or("?")));
        // Space was checked before starting, but a conversion takes minutes
        // and other copies can fill the drive meanwhile (seen 2026-09-30: the
        // join ran out of room on an external SSD at 4.3 GB). Check again,
        // for the joined file, which is the size of the parts.
        let parts_bytes: u64 = parts.iter().map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)).sum();
        if let Ok(free) = fs4::available_space(&work) {
            if free < parts_bytes + (256 << 20) {
                return Err(format!(
                    "The drive filled up while converting: joining needs about {:.1} GB and only {:.1} GB is free. Free some space or pick another folder.",
                    parts_bytes as f64 / 1e9,
                    free as f64 / 1e9
                ));
            }
        }
        let w = sub_watch("Joining the converted clips".into(), total, CONVERT_SHARE, 100.0 - CONVERT_SHARE);
        // Each part carries its clip's recording time, so the join stamps the
        // first clip's, as the lossless merge does.
        merge_copy(ffmpeg, &parts, dest, w.as_ref())
    })();
    let _ = std::fs::remove_dir_all(&work);
    crate::procs::scratch_remove(&work);
    res
}

/// Unix seconds → `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn iso_utc(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", secs / 3600, (secs % 3600) / 60, secs % 60)
}

#[cfg(test)]
mod transfer_tests {
    use super::{copy_file_progress, transfer_files, Destination, Drive, TransferPlan, TRANSFER_CANCELLED};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// One test drive: a root folder with media files and its own catalog.
    fn drive(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("foxcull-xfer-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Trip")).unwrap();
        d
    }

    #[cfg(windows)]
    /// A mark for a file on another drive has no place in this catalog.
    #[test]
    fn marks_only_for_files_of_the_open_drive() {
        let key = |root: &str, p: &str| super::key_to_mark(Some(std::path::Path::new(root)), p);
        if cfg!(windows) {
            assert_eq!(key("E:\\", "E:\\Trip\\a.jpg"), Ok("Trip/a.jpg".into()));
            assert_eq!(key("E:\\", "\\\\?\\E:\\Trip\\a.jpg"), Ok("Trip/a.jpg".into()));
            assert!(key("E:\\", "F:\\Trip\\a.jpg").is_err());
        } else {
            assert_eq!(key("/", "/Users/me/a.jpg"), Ok("Users/me/a.jpg".into()));
            assert_eq!(key("/Volumes/Card", "/Volumes/Card/Trip/a.jpg"), Ok("Trip/a.jpg".into()));
        }
        if cfg!(target_os = "macos") {
            assert!(key("/", "/Volumes/Card/Trip/a.jpg").is_err());
        }
        assert!(super::key_to_mark(None, "/a.jpg").is_err());
    }

    #[test]
    fn a_drive_is_the_same_in_the_long_form() {
        for p in [r"\\?\P:\Trip\a.jpg", r"P:\Trip", "P:/Trip"] {
            assert_eq!(super::drive_root(p), std::path::PathBuf::from(r"P:\"), "{p}");
        }
    }

    fn files(root: &std::path::Path) -> Vec<(String, Vec<u8>)> {
        (0..3)
            .map(|i| {
                let name = format!("DSC_{i:04}.JPG");
                let data: Vec<u8> = (0..(3u32 << 20) + i * 7919).map(|b| ((b + i) * 131 % 251) as u8).collect();
                let p = root.join("Trip").join(&name);
                std::fs::write(&p, &data).unwrap();
                let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 + i as u64);
                std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
                (name, data)
            })
            .collect()
    }

    fn as_drive(d: &std::path::Path) -> Drive {
        std::fs::create_dir_all(d.join("_FoxCull")).unwrap();
        Drive::for_tests(crate::catalog::Catalog::open(&d.join("_FoxCull/catalog.sqlite")).unwrap(), d, &std::fs::canonicalize(d).unwrap())
    }
    fn plan(src_root: &std::path::Path, dest_root: &std::path::Path, copy_mode: bool) -> TransferPlan {
        let dest_dir = dest_root.join("Picks");
        std::fs::create_dir_all(&dest_dir).unwrap();
        TransferPlan {
            from: as_drive(src_root),
            lib: None,
            dest_dir: std::fs::canonicalize(&dest_dir).unwrap(),
            dest_key: "Picks".into(),
            to: if src_root == dest_root { Destination::SameDrive } else { Destination::Drive(as_drive(dest_root)) },
            copy_mode,
            names: Default::default(),
        }
    }

    /// Moves files from `src_root` to `dest_root/Picks` and checks every
    /// promise a move makes: bytes, times, originals gone, marks carried.
    fn run_move(src_root: &std::path::Path, dest_root: &std::path::Path, copy: bool) {
        let originals = files(src_root);
        let plan = plan(src_root, dest_root, copy);
        for (name, _) in &originals {
            plan.from.db.set_rating(&format!("Trip/{name}"), 4).unwrap();
        }
        let paths: Vec<String> = originals.iter().map(|(n, _)| src_root.join("Trip").join(n).to_string_lossy().to_string()).collect();
        let never = AtomicBool::new(false);
        let seen = std::cell::Cell::new(0u64);
        let out = transfer_files(&plan, paths.clone(), &never, &|a| seen.set(seen.get().max(a.done)));
        assert_eq!(out.moved, 3, "{:?} {:?}", out.errors, out.stopped_by);
        assert!(out.failed.is_empty() && out.stopped_by.is_none());
        assert_eq!(out.files.iter().map(|f| f.from.clone()).collect::<Vec<_>>(), paths, "as the library writes them");
        for (i, (name, data)) in originals.iter().enumerate() {
            let at = plan.dest_dir.join(name);
            assert_eq!(&std::fs::read(&at).unwrap(), data, "bytes of {name}");
            let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 + i as u64);
            assert_eq!(std::fs::metadata(&at).unwrap().modified().unwrap(), t, "mtime of {name}");
            assert_eq!(src_root.join("Trip").join(name).exists(), copy, "original of {name}");
        }
        // The marks are where the files are now, and nothing is under way.
        let there = if let Destination::Drive(d) = &plan.to { &d.db } else { &plan.from.db };
        for (name, _) in &originals {
            let got = there.export_entries(&[format!("Picks/{name}")]).unwrap();
            assert_eq!(got[0].decision.as_ref().map(|d| d.0), Some(4), "mark on moved {name}");
            let left = plan.from.db.export_entries(&[format!("Trip/{name}")]).unwrap();
            assert_eq!(left[0].decision.is_some(), copy, "mark left on the original {name}");
        }
        assert!(there.under_way().unwrap().is_empty() && plan.from.db.under_way().unwrap().is_empty());
        let parts = std::fs::read_dir(&plan.dest_dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("foxcull-part")).count();
        assert_eq!(parts, 0);
        if copy {
            assert!(seen.get() > 0, "a copy reports its bytes");
        }
    }

    /// A clip stays with its video on another drive, also when there are more files
    /// than one batch between them; without its video it is just a film there.
    #[test]
    fn a_clip_finds_its_video_on_the_other_drive() {
        for copy in [false, true] {
            let (a, b) = (drive("clip-a"), drive("clip-b"));
            let plan = plan(&a, &b, copy);
            let mut names = vec!["x 1.mp4".to_string(), "alone 1.mp4".to_string()];
            names.extend((0..crate::moves::TOGETHER * 2).map(|i| format!("{i:03}.jpg")));
            names.push("x.mp4".to_string());
            names.iter().for_each(|n| std::fs::write(a.join("Trip").join(n), n).unwrap());
            plan.from.db.set_clip("Trip/x 1.mp4", "Trip/x.mp4", 1.0, 2.0).unwrap();
            plan.from.db.set_clip("Trip/alone 1.mp4", "Trip/alone.mp4", 1.0, 2.0).unwrap();
            let paths = names.iter().map(|n| a.join("Trip").join(n).to_string_lossy().to_string()).collect();
            let out = transfer_files(&plan, paths, &AtomicBool::new(false), &|_| {});
            assert_eq!(out.moved, names.len(), "{:?}", out.errors);
            let Destination::Drive(there) = &plan.to else { unreachable!() };
            assert_eq!(there.db.clip_sources(), [("Picks/x 1.mp4".to_string(), "Picks/x.mp4".to_string())], "copy: {copy}");
            drop(plan);
            let _ = (std::fs::remove_dir_all(&a), std::fs::remove_dir_all(&b));
        }
    }

    /// Two photos of one name in one go, one of them as somebody asked for it.
    #[test]
    fn names_that_are_asked_for_or_taken() {
        let d = drive("names");
        std::fs::create_dir_all(d.join("Day 2")).unwrap();
        std::fs::write(d.join("Trip/a.jpg"), b"one").unwrap();
        std::fs::write(d.join("Day 2/a.jpg"), b"two").unwrap();
        std::fs::write(d.join("Trip/b (2).jpg"), b"three").unwrap();
        let mut plan = plan(&d, &d, false);
        plan.names.insert(std::fs::canonicalize(d.join("Trip/b (2).jpg")).unwrap().to_string_lossy().to_string(), "b.jpg".into());
        let paths = ["Trip/a.jpg", "Day 2/a.jpg", "Trip/b (2).jpg"].iter().map(|p| d.join(p).to_string_lossy().to_string()).collect();
        let out = transfer_files(&plan, paths, &AtomicBool::new(false), &|_| {});
        assert_eq!(out.moved, 3, "{:?}", out.errors);
        for (n, b) in [("a.jpg", "one"), ("a (2).jpg", "two"), ("b.jpg", "three")] {
            assert_eq!(std::fs::read_to_string(d.join("Picks").join(n)).unwrap(), b);
        }
        drop(plan);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Stop, just as the first file's bytes are there: what is whole gets its
    /// place and its marks, the rest isn't touched, and nothing is left lying.
    #[test]
    fn a_stop_leaves_whole_files_or_none() {
        let (a, b) = (drive("stop-a"), drive("stop-b"));
        let originals = files(&a);
        let mut plan = plan(&a, &b, true);
        plan.copy_mode = true;
        let stop = AtomicBool::new(false);
        let paths: Vec<String> = originals.iter().map(|(n, _)| a.join("Trip").join(n).to_string_lossy().to_string()).collect();
        let first = originals[0].1.len() as u64;
        let out = transfer_files(&plan, paths, &stop, &|x| stop.store(x.done >= first, Ordering::Relaxed));
        assert!(out.cancelled);
        assert_eq!((out.moved, out.failed.len()), (1, 0));
        assert_eq!(std::fs::read_dir(&plan.dest_dir).unwrap().count(), 1);
        drop(plan);
        let _ = (std::fs::remove_dir_all(&a), std::fs::remove_dir_all(&b));
    }

    #[test]
    fn a_move_on_one_drive_renames_and_rekeys_the_marks() {
        let d = drive("same");
        run_move(&d, &d, false);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_copy_on_one_drive_keeps_the_original_and_its_marks() {
        let d = drive("copy");
        run_move(&d, &d, true);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Another drive, for real: set FOXCULL_XFER_DEST to a folder on a
    /// different volume (an exFAT disk image works) and run with --ignored.
    /// The move then copies across devices, flushes, verifies, deletes, and
    /// the marks go into that drive's own `_FoxCull/catalog.sqlite`.
    /// Each catalog its own, on one disk here: a rename across.
    #[test]
    fn a_move_to_another_drive_takes_the_marks_into_its_catalog() {
        for copy in [false, true] {
            let (a, b) = (drive("across-a"), drive("across-b"));
            run_move(&a, &b, copy);
            let _ = (std::fs::remove_dir_all(&a), std::fs::remove_dir_all(&b));
        }
    }

    #[test]
    #[ignore]
    fn real_cross_drive_move() {
        let dest = std::path::PathBuf::from(std::env::var("FOXCULL_XFER_DEST").expect("FOXCULL_XFER_DEST"));
        let d = drive("x");
        run_move(&d, &dest, false);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(dest.join("Picks"));
        let _ = std::fs::remove_dir_all(dest.join("_FoxCull"));
    }

    /// Drops land only where the tree can show a folder: never in a library,
    /// a Trash, ~/Library or the OS, and `/Volumes` under `/` isn't a reason
    /// to refuse an external drive.
    #[cfg(unix)]
    #[test]
    fn move_destinations_follow_the_trees_rules() {
        use super::hidden_dest_component as h;
        use std::path::Path;
        assert_eq!(h(Path::new("/Users/me/Movies")), None);
        assert_eq!(h(Path::new("/Volumes/MAHINDRA/USA Trip 2026 Sep/Meta AI")), None);
        assert_eq!(h(Path::new("/Volumes/MAHINDRA")), None);
        assert_eq!(h(Path::new("/Volumes/MAHINDRA/_FoxCull/thumbs")).as_deref(), Some("_FoxCull"));
        assert_eq!(h(Path::new("/Volumes/MAHINDRA/FoxCull Trash")).as_deref(), Some("FoxCull Trash"));
        assert_eq!(h(Path::new("/Users/me/Library/Caches")).as_deref(), Some("Library"));
        assert_eq!(h(Path::new("/Volumes/SSD/Library")), None, "a drive's own Library folder is someone's photos");
        assert_eq!(h(Path::new("/Users/me/.hidden")).as_deref(), Some(".hidden"));
    }

    #[test]
    fn a_copy_keeps_bytes_and_times_and_a_cancel_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("foxcull-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.mp4");
        let data: Vec<u8> = (0..(9u32 << 20)).map(|i| (i * 31 % 251) as u8).collect();
        std::fs::write(&src, &data).unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&src).unwrap().set_modified(old).unwrap();

        let dst = dir.join("b.mp4");
        let never = AtomicBool::new(false);
        let mut seen = 0u64;
        copy_file_progress(&src, &dst, true, &never, &mut |b| seen += b).unwrap();
        assert_eq!(seen, data.len() as u64);
        assert_eq!(std::fs::read(&dst).unwrap(), data);
        assert_eq!(std::fs::metadata(&dst).unwrap().modified().unwrap(), old);

        // Refuses to overwrite.
        assert!(copy_file_progress(&src, &dst, false, &never, &mut |_| {}).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), data);

        // Stopped after the first chunk: no partial file is left behind.
        let stop = AtomicBool::new(false);
        let dst2 = dir.join("c.mp4");
        let r = copy_file_progress(&src, &dst2, false, &stop, &mut |_| stop.store(true, Ordering::Relaxed));
        assert_eq!(r.unwrap_err(), TRANSFER_CANCELLED);
        assert!(!dst2.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod merge_tests {
    use super::{fps_class, iso_utc, merge_convert, merge_convert_part_cmd, parse_merge_streams, MergeClip, MergeConvert};
    use std::path::Path;

    const OSMO_60: &str = r#"
  Duration: 00:05:34.38, start: 0.000000, bitrate: 115381 kb/s
    creation_time   : 2026-09-21T19:07:48.000000Z
  Stream #0:0[0x1](und): Video: hevc (Main 10) (hvc1 / 0x31637668), yuv420p10le(tv, bt709), 3840x2160, 109895 kb/s, 59.94 fps, 59.94 tbr, 60k tbn (default)
  Stream #0:1[0x2](und): Audio: aac (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 317 kb/s (default)
  Stream #0:2[0x3](und): Data: none (djmd / 0x646D6A64), 27 kb/s
  Stream #0:5[0x0]: Video: mjpeg (Baseline), yuvj420p(pc, bt470bg/unknown/unknown), 1280x720 [SAR 1:1 DAR 16:9], 90k tbr, 90k tbn (attached pic)
"#;

    #[test]
    fn parses_an_osmo_clip() {
        let mut c = MergeClip::default();
        parse_merge_streams(OSMO_60, &mut c);
        assert_eq!(c.vcodec, "hevc");
        assert_eq!(c.profile, "Main 10");
        assert_eq!(c.pix_fmt, "yuv420p10le");
        assert_eq!((c.width, c.height), (3840, 2160));
        assert!((c.fps - 59.94).abs() < 0.001);
        assert_eq!(c.acodec.as_deref(), Some("aac"));
        assert_eq!(c.arate, 48000);
        assert_eq!(c.alayout, "stereo");
        assert!((c.duration - 334.38).abs() < 0.01);
        assert_eq!(iso_utc(c.captured.unwrap()), "2026-09-21T19:07:48Z");
    }

    #[test]
    fn a_30fps_8bit_clip_has_a_different_signature() {
        let other = OSMO_60
            .replace("hevc (Main 10)", "hevc (Main)")
            .replace("yuv420p10le", "yuv420p")
            .replace("59.94 fps", "29.97 fps");
        let (mut a, mut b) = (MergeClip::default(), MergeClip::default());
        parse_merge_streams(OSMO_60, &mut a);
        parse_merge_streams(&other, &mut b);
        assert_ne!(a.signature, b.signature);
        assert_eq!(b.profile, "Main");
        assert!((b.fps - 29.97).abs() < 0.001);
    }

    #[test]
    fn cover_art_never_wins_and_vertical_is_distinct() {
        let vertical = OSMO_60.replace("3840x2160", "1728x3072");
        let mut v = MergeClip::default();
        parse_merge_streams(&vertical, &mut v);
        assert_eq!((v.width, v.height), (1728, 3072));
        let mut c = MergeClip::default();
        parse_merge_streams(OSMO_60, &mut c);
        assert_ne!(v.signature, c.signature);
    }

    // Meta Ray-Ban Display glasses, 2026-09: HLG, variable frame rate, and a
    // slightly different crop per clip.
    const META: &str = r#"
  Duration: 00:01:25.06, start: 0.000000, bitrate: 15241 kb/s
    creation_time   : 2026-09-25T15:47:22.000000Z
  Stream #0:0[0x1](eng): Video: hevc (Main 10) (hvc1 / 0x31637668), yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 1392x1856, 15076 kb/s, SAR 1:1 DAR 3:4, 29.88 fps, 120 tbr, 90k tbn (default)
  Stream #0:1[0x2](eng): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 128 kb/s (default)
"#;

    #[test]
    fn frame_rate_classes_absorb_variable_rate_and_ntsc() {
        for (avg, class) in [
            (29.73, 30), (29.88, 30), (29.97, 30), (30.02, 30), (30.0, 30),
            (23.976, 24), (24.0, 24), (25.0, 25), (59.94, 60), (50.0, 50),
            (119.88, 120), (26.5, 30),
        ] {
            assert_eq!(fps_class(avg), class, "{avg}");
        }
        assert_eq!(fps_class(0.0), 0);
    }

    #[test]
    fn meta_clips_differ_only_where_they_really_differ() {
        let mut a = MergeClip::default();
        parse_merge_streams(META, &mut a);
        assert_eq!((a.width, a.height, a.fps_class, a.vbitrate), (1392, 1856, 30, 15076));
        assert_eq!(a.color, "hlg");
        // Same size, a different average rate: the same signature.
        let mut b = MergeClip::default();
        parse_merge_streams(&META.replace("29.88 fps", "30 fps").replace("120 tbr", "30 tbr"), &mut b);
        assert_eq!(a.signature, b.signature);
        // A different crop: a different signature (a stream copy would corrupt).
        let mut c = MergeClip::default();
        parse_merge_streams(&META.replace("1392x1856", "1376x1840"), &mut c);
        assert_ne!(a.signature, c.signature);
        // HDR and SDR never share a signature.
        let mut d = MergeClip::default();
        parse_merge_streams(&META.replace("bt2020nc/bt2020/arib-std-b67", "bt709"), &mut d);
        assert_eq!(d.color, "sdr");
        assert_ne!(a.signature, d.signature);
    }

    fn conv() -> MergeConvert {
        MergeConvert { width: 1488, height: 1984, fps: "30".into(), ten_bit: true, color: "hlg".into(), bitrate_kbps: 37_000 }
    }

    #[test]
    fn convert_requests_are_validated() {
        assert!(conv().validate().is_ok());
        assert!(MergeConvert { fps: "30000/1001".into(), ..conv() }.validate().is_ok());
        assert!(MergeConvert { width: 1487, ..conv() }.validate().is_err());
        assert!(MergeConvert { fps: "30;rm".into(), ..conv() }.validate().is_err());
        assert!(MergeConvert { fps: "/1".into(), ..conv() }.validate().is_err());
        assert!(MergeConvert { color: "bt601".into(), ..conv() }.validate().is_err());
    }

    #[test]
    fn a_part_keeps_hdr_copies_matching_audio_and_fills_missing_audio() {
        let mut clip = MergeClip::default();
        parse_merge_streams(META, &mut clip);
        let args = |c: &MergeClip, enc: &str| -> Vec<String> {
            merge_convert_part_cmd(Path::new("ffmpeg"), Path::new("in.mp4"), c, &conv(), enc, Path::new("out.mp4"), None)
                .get_args()
                .map(|a| a.to_string_lossy().to_string())
                .collect()
        };
        let vt = args(&clip, "videotoolbox").join(" ");
        assert!(vt.contains("-c:v hevc_videotoolbox -profile:v main10 -b:v 37000k"), "{vt}");
        assert!(vt.contains("scale=1488:1984:force_original_aspect_ratio=increase:flags=lanczos,crop=1488:1984,setsar=1,fps=30,format=p010le"), "{vt}");
        assert!(vt.contains("-color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc"), "{vt}");
        assert!(vt.contains("-c:a copy"), "{vt}");
        assert!(vt.contains("-g 60"), "{vt}");
        assert!(vt.contains("-metadata creation_time=2026-09-25T15:47:22Z"), "{vt}");
        let x = args(&clip, "x265").join(" ");
        assert!(x.contains("libx265") && x.contains("format=yuv420p10le"), "{x}");
        clip.acodec = None;
        let silent = args(&clip, "videotoolbox").join(" ");
        assert!(silent.contains("anullsrc") && silent.contains("-map 1:a:0") && silent.contains("-shortest"), "{silent}");
        clip.acodec = Some("pcm_s16le".into());
        assert!(args(&clip, "videotoolbox").join(" ").contains("-c:a aac -b:a 320k"));
    }

    /// Opt-in: a real lossless merge of whole clips and segments.
    /// FOXCULL_FFMPEG, FOXCULL_MERGE_DEST, and FOXCULL_MERGE_PARTS as lines of
    /// `path` or `path|in|out`.
    #[test]
    #[ignore]
    fn real_segment_merge() {
        let ffmpeg = std::env::var("FOXCULL_FFMPEG").expect("FOXCULL_FFMPEG");
        let dest = std::path::PathBuf::from(std::env::var("FOXCULL_MERGE_DEST").expect("FOXCULL_MERGE_DEST"));
        let items: Vec<super::MergeItem> = std::env::var("FOXCULL_MERGE_PARTS")
            .expect("FOXCULL_MERGE_PARTS")
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split('|').collect();
                super::MergeItem {
                    path: f[0].into(),
                    cut: (f.len() == 3).then(|| (f[1].parse().unwrap(), f[2].parse().unwrap())),
                }
            })
            .collect();
        super::merge_items_copy(Path::new(&ffmpeg), &items, &dest, None).unwrap();
        assert!(dest.is_file());
    }

    /// Opt-in: a real reel export. FOXCULL_FFMPEG, FOXCULL_REEL_DEST (a
    /// folder), FOXCULL_REEL_SONG, FOXCULL_REEL_START (seconds into the song),
    /// and FOXCULL_REEL_PARTS as lines of `path|in|out`.
    #[test]
    #[ignore]
    fn real_reel_export() {
        let ffmpeg = std::env::var("FOXCULL_FFMPEG").expect("FOXCULL_FFMPEG");
        let dest = std::env::var("FOXCULL_REEL_DEST").expect("FOXCULL_REEL_DEST");
        let song = std::env::var("FOXCULL_REEL_SONG").expect("FOXCULL_REEL_SONG");
        let start: f64 = std::env::var("FOXCULL_REEL_START").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let clips: Vec<super::EditClip> = std::env::var("FOXCULL_REEL_PARTS")
            .expect("FOXCULL_REEL_PARTS")
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split('|').collect();
                super::EditClip { path: f[0].into(), in_s: f[1].parse().unwrap(), out_s: f[2].parse().unwrap(), crop_x: 0.5, crop_y: 0.5, zoom: 1.0, adjustments: None, photo: None, gap: false, picture: None }
            })
            .collect();
        let req = super::reel_edit_request(clips, song, start, Some(30), "standard".into(), dest, "Test reel".into());
        let out = super::edit_output_path(&req, true).unwrap();
        super::export_reencoded(Path::new(&ffmpeg), &req, &out, "x264", false, false, None).unwrap();
        assert!(out.is_file());
        eprintln!("REEL {}", out.display());
    }

    /// Opt-in: a range strip of a real clip. FOXCULL_FFMPEG, FOXCULL_STRIP_SRC
    /// (a video at least 8 s long), FOXCULL_STRIP_CACHE (a scratch folder).
    #[test]
    #[ignore]
    fn real_range_strip() {
        let ffmpeg = std::env::var("FOXCULL_FFMPEG").expect("FOXCULL_FFMPEG");
        let src = std::path::PathBuf::from(std::env::var("FOXCULL_STRIP_SRC").expect("FOXCULL_STRIP_SRC"));
        let cache = std::path::PathBuf::from(std::env::var("FOXCULL_STRIP_CACHE").expect("FOXCULL_STRIP_CACHE"));
        let (sprite, fs) = crate::video::ensure_range_strip(&cache, Some(Path::new(&ffmpeg)), &src, 3.0, 8.0, &|| false, &|_, _| {}).unwrap();
        assert!(sprite.is_file());
        assert!((fs.duration - 5.0).abs() < 1e-6);
        assert!(fs.count >= 10, "{} frames", fs.count);
        // It goes with the clip.
        let all = super::cache_files_for(&cache, &src.to_string_lossy());
        assert!(all.contains(&sprite));
        for c in all {
            super::remove_cache_path(&c);
        }
        assert!(!crate::video::range_strip_dir(&cache, &src).exists());
    }

    /// The whole convert-merge on real files. Opt-in:
    /// FOXCULL_FFMPEG=… FOXCULL_MERGE_FILES="a.mp4\nb.mp4" FOXCULL_MERGE_DEST=out.mp4
    /// FOXCULL_MERGE_CONVERT="1488x1984@30,hlg,10,37000" cargo test --lib real_convert_merge -- --ignored
    #[test]
    #[ignore]
    fn real_convert_merge() {
        let ffmpeg = std::env::var("FOXCULL_FFMPEG").expect("FOXCULL_FFMPEG");
        let files: Vec<std::path::PathBuf> = std::env::var("FOXCULL_MERGE_FILES").expect("FOXCULL_MERGE_FILES").lines().map(Into::into).collect();
        let dest = std::path::PathBuf::from(std::env::var("FOXCULL_MERGE_DEST").expect("FOXCULL_MERGE_DEST"));
        let spec = std::env::var("FOXCULL_MERGE_CONVERT").expect("FOXCULL_MERGE_CONVERT");
        let (size, rest) = spec.split_once('@').unwrap();
        let (w, h) = size.split_once('x').unwrap();
        let f: Vec<&str> = rest.split(',').collect();
        let c = MergeConvert {
            width: w.parse().unwrap(),
            height: h.parse().unwrap(),
            fps: f[0].into(),
            color: f[1].into(),
            ten_bit: f[2] == "10",
            bitrate_kbps: f[3].parse().unwrap(),
        };
        c.validate().unwrap();
        assert!(!dest.exists(), "refusing to overwrite {dest:?}");
        let items: Vec<super::MergeItem> = files.iter().map(|f| super::MergeItem { path: f.clone(), cut: None }).collect();
        merge_convert(Path::new(&ffmpeg), &items, &c, &dest, None).unwrap();
        assert!(dest.is_file());
    }
}

#[tauri::command(async)]
pub fn set_rating(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
    rating: i64,
) -> Result<(), String> {
    marking(&state, &[path], |rels| catalog.set_rating(&rels[0], rating))
}

#[tauri::command(async)]
pub fn set_label(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
    label: Option<String>,
) -> Result<(), String> {
    marking(&state, &[path], |rels| catalog.set_label(&rels[0], label))
}

#[tauri::command(async)]
pub fn set_flag(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
    flag: Option<String>,
) -> Result<(), String> {
    marking(&state, &[path], |rels| catalog.set_flag(&rels[0], flag))
}

/// The key of a file that gets marks. One on another drive than the open one has
/// none: it used to be saved under its whole path, where nobody looks for it.
fn key_to_mark(root: Option<&Path>, path: &str) -> Result<String, String> {
    let root = root.ok_or("open a folder first")?;
    if drives::root_of(path).as_deref() != Some(root) {
        return Err("this file is on another drive than the one that is open".into());
    }
    let plain = path.strip_prefix(r"\\?\").filter(|p| !p.starts_with("UNC")).unwrap_or(path);
    Ok(rel_of(&Some(root.to_path_buf()), plain))
}

/// Save marks of these files. The drive can't be changed for another in between:
/// their keys and the catalog are of the same one.
pub(crate) fn marking<T>(state: &AppState, paths: &[String], save: impl FnOnce(&[String]) -> rusqlite::Result<T>) -> Result<T, String> {
    let _whole = drives::SWITCH.read();
    let root = state.root.lock().clone();
    let rels = paths.iter().map(|p| key_to_mark(root.as_deref(), p)).collect::<Result<Vec<_>, _>>()?;
    save(&rels).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn set_rating_many(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
    rating: i64,
) -> Result<(), String> {
    marking(&state, &paths, |rels| catalog.set_rating_many(rels, rating))
}

#[tauri::command(async)]
pub fn set_label_many(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
    label: Option<String>,
) -> Result<(), String> {
    marking(&state, &paths, |rels| catalog.set_label_many(rels, label))
}

#[tauri::command(async)]
pub fn set_flag_many(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
    flag: Option<String>,
) -> Result<(), String> {
    marking(&state, &paths, |rels| catalog.set_flag_many(rels, flag))
}

#[tauri::command(async)]
pub fn add_tag(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
    tag: String,
) -> Result<(), String> {
    let tag = tag.trim().to_string();
    if tag.is_empty() {
        return Ok(());
    }
    marking(&state, &paths, |rels| catalog.add_tag_many(rels, &tag))
}

#[tauri::command(async)]
pub fn remove_tag(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
    tag: String,
) -> Result<(), String> {
    marking(&state, &paths, |rels| catalog.remove_tag_many(rels, &tag))
}

/// Distinct tags with usage counts, for the filter UI.
#[tauri::command]
pub fn list_tags(catalog: State<'_, Catalog>) -> Vec<(String, i64)> {
    catalog.all_tags()
}

// ── video trim (in/out points + lossless cut) ───────────────────────────────

#[tauri::command]
pub fn get_trim(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
) -> Option<(f64, f64)> {
    let rel = rel_of(&state.root.lock().clone(), &path);
    catalog.get_trim(&rel)
}

#[tauri::command(async)]
pub fn set_trim(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
    in_s: f64,
    out_s: f64,
) -> Result<(), String> {
    marking(&state, &[path], |rels| catalog.set_trim(&rels[0], in_s, out_s))
}

#[tauri::command(async)]
pub fn clear_trim(state: State<'_, AppState>, catalog: State<'_, Catalog>, path: String) {
    let _ = marking(&state, &[path], |rels| {
        catalog.clear_trim(&rels[0]);
        Ok(())
    });
}

/// Already-built H.264 proxy for a clip, if one is cached — lets the player
/// fall back to it instantly on a decode failure without asking the user again.
// ── quick editor export (timeline/crop/music) ───────────────────────────────

fn clean_segments(segments: Vec<VideoSegment>) -> Vec<VideoSegment> {
    let mut out: Vec<VideoSegment> = segments
        .into_iter()
        .filter(|s| s.in_s.is_finite() && s.out_s.is_finite() && s.out_s > s.in_s)
        .map(|s| VideoSegment {
            in_s: s.in_s.max(0.0),
            out_s: s.out_s.max(0.0),
            more: s.more,
        })
        .collect();
    out.sort_by(|a, b| a.in_s.partial_cmp(&b.in_s).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[tauri::command]
pub fn get_video_segments(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
) -> Result<Vec<VideoSegment>, String> {
    let rel = rel_of(&state.root.lock().clone(), &path);
    catalog.get_video_segments(&rel).map_err(|e| e.to_string())
}

/// Each clip's marked in/out ranges (its segments, else its trim), read from
/// the catalog of the drive the clip is on, whichever drive the library is
/// showing now. For the Merge and Reel windows, which outlive the library's
/// folder: "nothing marked" must mean nothing is marked, not "another drive".
/// With the rejected parts, marked as such: a video that has only those is not a
/// video without any.
#[tauri::command]
pub fn video_ranges(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    paths: Vec<String>,
) -> HashMap<String, Vec<VideoSegment>> {
    let root = state.root.lock().clone();
    let mut others: HashMap<PathBuf, Option<Catalog>> = HashMap::new();
    let mut out = HashMap::new();
    for p in paths {
        let path = Path::new(&p);
        let droot = drive_root(&p);
        // Same drive, not just "under the root": the Mac's own disk is "/",
        // which every /Volumes path is under too.
        let ranges = match &root {
            Some(r) if r.to_string_lossy().trim_end_matches(['/', '\\']).eq_ignore_ascii_case(droot.to_string_lossy().trim_end_matches(['/', '\\'])) => {
                let rel = rel_under(r, path);
                catalog.ranges_under(&rel).remove(&rel).unwrap_or_default()
            }
            _ => {
                let rel = rel_under(&droot, path);
                let cat = others.entry(droot.clone()).or_insert_with(|| {
                    // Never create a catalog just to read from it.
                    let lib = resolve_library(&state.data_root, &droot);
                    if let Some(own) = &lib.look {
                        let _ = crate::away::copy_to_look(own, &lib.catalog);
                    }
                    if lib.catalog.exists() { Catalog::open(&lib.catalog).ok() } else { None }
                });
                cat.as_ref().map(|c| c.ranges_under(&rel).remove(&rel).unwrap_or_default()).unwrap_or_default()
            }
        };
        out.insert(p, ranges);
    }
    out
}

#[tauri::command(async)]
pub fn set_video_segments(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    path: String,
    segments: Vec<VideoSegment>,
) -> Result<(), String> {
    if !matches!(media::classify(Path::new(&path)), Kind::Video) {
        return Err("not a video file".into());
    }
    marking(&state, &[path], |rels| catalog.set_video_segments(&rels[0], &clean_segments(segments)))
}

#[derive(Clone, Deserialize)]
pub struct EditClip {
    pub path: String,
    pub in_s: f64,
    pub out_s: f64,
    /// 0 = left/top, 0.5 = centered, 1 = right/bottom within the cropable range.
    pub crop_x: f64,
    pub crop_y: f64,
    /// 1 = widest crop that fills the target aspect, >1 pushes in.
    pub zoom: f64,
    /// This clip's own look; None = the request's.
    #[serde(default)]
    pub adjustments: Option<EditAdjustments>,
    /// A photo instead of a video (film_photos.rs).
    #[serde(default)]
    pub photo: Option<crate::film_photos::EditPhoto>,
    /// Nothing there: black from 0 to `out_s`. `path` is empty.
    #[serde(default)]
    pub gap: bool,
    /// The picture ffmpeg reads for it.
    #[serde(skip)]
    pub picture: Option<PathBuf>,
}
impl EditClip {
    fn source(&self) -> &Path {
        self.picture.as_deref().unwrap_or(Path::new(&self.path))
    }
}

/// One piece of sound in an Edit export: a clip's own sound, or a song. All of
/// them are mixed, each at its place in the film.
#[derive(Clone, Deserialize)]
pub struct EditSound {
    pub path: String,
    pub in_s: f64,
    pub out_s: f64,
    /// Where it starts in the film, in seconds.
    pub at_s: f64,
    /// 1 = as recorded.
    pub volume: f64,
    #[serde(default)]
    pub fade_in_s: f64,
    /// Seconds of the fade in that are over where this piece begins.
    #[serde(default)]
    pub faded_s: f64,
    /// Up to its end. Longer than the piece: the first part of it is over already.
    #[serde(default)]
    pub fade_out_s: f64,
}

#[derive(Clone, Deserialize)]
pub struct EditAdjustments {
    /// ffmpeg eq brightness, roughly -0.25..0.25.
    pub brightness: f64,
    /// ffmpeg eq contrast multiplier, 1.0 = neutral.
    pub contrast: f64,
    /// ffmpeg eq saturation multiplier, 1.0 = neutral.
    pub saturation: f64,
    /// Warm/cool tint, roughly -0.5..0.5.
    pub warmth: f64,
    /// Unsharp amount, 0 = off.
    pub sharpen: f64,
    /// Orange & teal split-tone strength, 0 = off. Defaulted so requests built
    /// before this field existed still deserialize.
    #[serde(default, rename = "splitTone")]
    pub split_tone: f64,
}

#[derive(Deserialize)]
pub struct EditExportRequest {
    pub clips: Vec<EditClip>,
    /// Output canvas. 1080x1920 is the Instagram/Reels preset; 0x0 means original.
    pub output_w: u32,
    pub output_h: u32,
    /// "crop" fills the output canvas; "original" keeps pixels and enables lossless paths.
    pub fit: String,
    /// "auto" tries NVIDIA NVENC first, then x264; "x264" and "nvenc" force one.
    pub encoder: String,
    /// "best" | "high" | "standard" | "small".
    pub quality: String,
    pub adjustments: EditAdjustments,
    /// Optional music bed. When present it replaces source audio and is cut to video length.
    pub music_path: Option<String>,
    pub preserve_source_audio: bool,
    pub destination: Option<String>,
    pub basename: Option<String>,
    /// Instagram/social normalisation: tone-map HDR sources down to SDR Rec.709
    /// (the resolution downscale is already handled by output_w/h).
    #[serde(default)]
    pub normalize: bool,
    /// Target frame rate. The frontend sends the source fps capped at 60
    /// (Instagram supports 60 fps and drone/action footage is shot at it — never
    /// silently halve it to 30). None/0 = keep source timing untouched.
    #[serde(default)]
    pub fps: Option<u32>,
    /// When normalising, preserve HDR (HLG) instead of tone-mapping to SDR —
    /// outputs 10-bit HEVC with HLG tags. Falls back to SDR if that encode fails.
    #[serde(default)]
    pub keep_hdr: bool,
    /// Where in the music track the export starts (the Reel window's chosen
    /// section of the song). 0 = its beginning.
    #[serde(default)]
    pub music_start_s: f64,
    /// Fade the music out over this many seconds at the end (0 = hard stop).
    #[serde(default)]
    pub music_fade_s: f64,
    /// Keep the name as typed (spaces and all) instead of the Edit window's
    /// file-safe underscores.
    #[serde(default)]
    pub friendly_name: bool,
    /// The film's sound, piece by piece. None = each clip with its own sound as
    /// recorded, which is what still allows an exact copy.
    #[serde(default)]
    pub sounds: Option<Vec<EditSound>>,
    /// Hold the bitrate under Instagram's 25 Mbps. None = whenever normalising.
    #[serde(default)]
    pub cap_bitrate: Option<bool>,
}

#[derive(Deserialize)]
pub struct EditSnapshotRequest {
    pub path: String,
    pub time_s: f64,
    pub output_w: u32,
    pub output_h: u32,
    pub fit: String,
    pub crop_x: f64,
    pub crop_y: f64,
    pub zoom: f64,
    pub adjustments: EditAdjustments,
    pub basename: Option<String>,
}

#[derive(Serialize)]
pub struct EditExportOutcome {
    pub path: String,
    pub mode: String,
    pub reencoded: bool,
}

fn clean_name(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "foxcull_edit".into()
    } else {
        out
    }
}

fn neutral_adjustments(a: &EditAdjustments) -> bool {
    a.brightness.abs() < 0.001
        && (a.contrast - 1.0).abs() < 0.001
        && (a.saturation - 1.0).abs() < 0.001
        && a.warmth.abs() < 0.001
        && a.sharpen.abs() < 0.001
        && a.split_tone.abs() < 0.001
}

// The colour block below is duplicated between the video pipeline and the
// single-frame snapshot path, so the three primitives that must stay pixel-for-
// pixel identical to the preview (src/lib/edit/looks.ts) live here.

// Brightness is a multiplicative gain (1+b), matching CSS `brightness(1+b)`.
// Folding it into eq's contrast+brightness reproduces `brightness(1+b) contrast(c)`
// exactly: out = ((in*(1+b)) - 0.5)*c + 0.5 == contrast=(1+b)*c, brightness=0.5*c*b.
fn eq_folded(a: &EditAdjustments) -> String {
    let b = a.brightness.clamp(-0.5, 0.5);
    let c = a.contrast.clamp(0.2, 3.0);
    let g = 1.0 + b;
    format!(
        "eq=brightness={:.4}:contrast={:.4}:saturation={:.4}",
        0.5 * c * b,
        (g * c).clamp(0.0, 3.0),
        a.saturation.clamp(0.0, 3.0)
    )
}

// Warmth as a per-channel gain (red up / blue down for warm) so it mirrors the
// preview's SVG feColorMatrix instead of the old shadows/mids colorbalance shift.
// The 0.5 coefficient (a ±25% R/B swing at full range) must stay identical to the
// preview's warmthMatrix in src/lib/edit/looks.ts — that parity is the whole point.
fn warmth_filter(w: f64) -> Option<String> {
    if w.abs() < 0.001 {
        return None;
    }
    let w = w.clamp(-0.5, 0.5);
    Some(format!(
        "colorchannelmixer=rr={:.4}:gg=1.0:bb={:.4}",
        1.0 + 0.5 * w,
        1.0 - 0.5 * w
    ))
}

// Orange & teal split-tone: warm highlights, cool/teal shadows. The control
// points mirror the preview's feComponentTransfer tableValues; ffmpeg splines
// them where the SVG ramps linearly, a negligible difference at these deltas.
fn splittone_filter(a: f64) -> Option<String> {
    if a < 0.001 {
        return None;
    }
    let a = a.clamp(0.0, 1.5);
    let xs = [0.0, 0.25, 0.5, 0.75, 1.0];
    // These deltas must stay identical to splitTables in src/lib/edit/looks.ts so the
    // exported orange/teal split matches the preview channel-for-channel.
    let rd = [-0.08, -0.03, 0.05, 0.13, 0.09];
    let gd = [0.04, 0.02, 0.0, -0.03, -0.05];
    let bd = [0.13, 0.07, 0.0, -0.07, -0.12];
    let pts = |d: &[f64; 5]| -> String {
        xs.iter()
            .zip(d)
            .map(|(x, dv)| format!("{x:.3}/{:.4}", (x + a * dv).clamp(0.0, 1.0)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some(format!(
        "curves=r='{}':g='{}':b='{}'",
        pts(&rd),
        pts(&gd),
        pts(&bd)
    ))
}

fn edit_requires_reencode(req: &EditExportRequest) -> bool {
    req.normalize
        || req.fit != "original"
        || req.output_w > 0
        || req.output_h > 0
        || !neutral_adjustments(&req.adjustments)
        || req.clips.iter().any(|c| c.adjustments.as_ref().is_some_and(|a| !neutral_adjustments(a)))
        || req.sounds.is_some()
        || req.clips.iter().any(|c| c.photo.is_some() || c.gap)
        || req.music_path.as_ref().is_some_and(|p| !p.trim().is_empty())
        // An explicit fps target can't be stream-copied.
        || req.fps.is_some_and(|f| f > 0)
}

fn clip_duration(c: &EditClip) -> Result<f64, String> {
    if !c.in_s.is_finite() || !c.out_s.is_finite() {
        return Err("clip has invalid in/out points".into());
    }
    if c.out_s <= c.in_s {
        return Err("clip out point must be after its in point".into());
    }
    Ok(c.out_s - c.in_s)
}

/// The first clip there is: it names the film and says where it goes.
fn first_clip(req: &EditExportRequest) -> Result<&EditClip, String> {
    req.clips.iter().find(|c| !c.gap).ok_or_else(|| "nothing to export".to_string())
}

fn default_edit_dest(req: &EditExportRequest) -> Result<PathBuf, String> {
    let first = first_clip(req)?;
    if let Some(d) = req.destination.as_ref().filter(|d| !d.trim().is_empty()) {
        return Ok(PathBuf::from(d));
    }
    Ok(Path::new(&first.path)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".")))
}

fn edit_output_path(req: &EditExportRequest, reencode: bool) -> Result<PathBuf, String> {
    let first = first_clip(req)?;
    let dest_dir = default_edit_dest(req)?;
    std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let stem = req
        .basename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|b| if req.friendly_name { friendly_file_stem(b) } else { clean_name(b) })
        .or_else(|| {
            Path::new(&first.path)
                .file_stem()
                .map(|s| format!("{}_edit", clean_name(&s.to_string_lossy())))
        })
        .unwrap_or_else(|| "foxcull_edit".into());
    let ext = if reencode {
        "mp4".to_string()
    } else {
        Path::new(&first.path)
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_else(|| "mp4".into())
    };
    Ok(uniquify(dest_dir.join(format!("{stem}.{ext}"))))
}

fn concat_list_escape(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace('\'', "'\\''")
}

fn run_ffmpeg(mut cmd: Command) -> Result<(), String> {
    let out = crate::procs::output(&mut cmd).map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(ffmpeg_reason(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// Sentinel error for a user-cancelled export — callers must NOT retry/fall back
/// past it (a cancel should end the whole ladder, not trigger the x264 retry).
pub const EXPORT_CANCELLED: &str = "export cancelled";

/// Progress + cancellation context for a watched export run.
#[derive(Clone)]
pub(crate) struct ExportWatch {
    pub(crate) app: AppHandle,
    /// Activity id the run reports under: "edit-export" or "merge".
    pub(crate) job: &'static str,
    /// This run's own Stop.
    pub(crate) flag: Option<Arc<AtomicBool>>,
    pub(crate) label: String,
    /// Second line in the job centre ("Converting clip 3 of 12").
    pub(crate) detail: Option<String>,
    /// Total output seconds (sum of clip durations) — drives the percentage.
    pub(crate) total_s: f64,
    /// The slice of the whole job's 0-100 this run covers: a convert-merge
    /// runs one ffmpeg per clip and each reports only its own share.
    pub(crate) base_pct: f64,
    pub(crate) span_pct: f64,
    /// Size the finished file should come to (a lossless merge: the clips'
    /// sizes), so the job centre can say "12.4 of 44.1 GB · 410 MB/s".
    /// 0 = don't show sizes.
    pub(crate) expect_bytes: u64,
    pub(crate) started: Instant,
}

impl ExportWatch {
    fn cancelled(&self) -> bool {
        self.flag.as_ref().is_some_and(|f| f.load(Ordering::SeqCst))
            || crate::procs::quitting()
    }
    pub(crate) fn emit(&self, pct: u64, state: &str) {
        self.emit_with(pct as f64, state, 0);
    }
    /// `at`: percent of the whole job. `written`: bytes ffmpeg has written so far
    /// (its `total_size`), 0 if unknown.
    fn emit_with(&self, at: f64, state: &str, written: u64) {
        let pct = at as u64;
        let paused = state == "running" && crate::procs::paused(self.job);
        let detail = if paused {
            Some("Paused".to_string())
        } else if self.expect_bytes > 0 && written > 0 && state == "running" {
            let secs = self.started.elapsed().as_secs_f64().max(0.001);
            Some(format!(
                "{} of {} · {}/s",
                fmt_bytes(written),
                fmt_bytes(self.expect_bytes),
                fmt_bytes((written as f64 / secs) as u64)
            ))
        } else {
            self.detail.clone()
        };
        emit_job(
            &self.app,
            Activity {
                id: self.job.to_string(),
                label: self.label.clone(),
                done: pct,
                total: 100,
                state: state.to_string(),
                detail: detail.clone(),
                cancellable: state == "running",
                paused,
                exact: Some(at / 100.0),
                ..Default::default()
            },
        );
        if self.job == "merge" && state == "running" {
            let mut m = MERGE.lock();
            m.pct = pct;
            m.detail = detail;
        }
        if self.job == "edit-export" {
            crate::exports::progress(&self.app, pct);
        }
    }
}

/// A file's name for a message ("DJI_0123.MP4"), or the path if it has none.
fn file_label(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

/// "830 MB", "12.4 GB" — decimal units, as Finder and Explorer's drive sizes.
pub(crate) fn fmt_bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

/// Like `run_ffmpeg`, but streams `-progress pipe:1` (the caller must add those
/// args before the output path), emits percentage events, and kills the child +
/// deletes the partial `dest` when the run is stopped.
/// stderr is drained on a side thread so a chatty ffmpeg can't deadlock the pipe.
pub(crate) fn run_ffmpeg_watched(mut cmd: Command, watch: Option<&ExportWatch>, dest: &Path) -> Result<(), String> {
    let Some(w) = watch else {
        return run_ffmpeg(cmd);
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Reachable by Pause (a merge) and by Quit (kill it, delete `dest`).
    let token = crate::procs::register(&child, Some(dest), w.job);
    // Stop works at once, also while ffmpeg says nothing: a drive that went
    // away can hold it for a minute.
    let over = Arc::new(AtomicBool::new(false));
    // All frames are in: ffmpeg now finishes the file (for a large one it moves
    // the index to the front, minutes of copying) and says nothing about it.
    let last_bit = Arc::new(AtomicBool::new(false));
    {
        let (over, last_bit, w) = (over.clone(), last_bit.clone(), w.clone());
        std::thread::spawn(move || {
            let mut work = None;
            let mut looked = Instant::now();
            while !over.load(Ordering::SeqCst) {
                if w.flag.as_ref().is_some_and(|f| f.load(Ordering::SeqCst)) {
                    return crate::procs::kill(token);
                }
                if last_bit.load(Ordering::SeqCst) && looked.elapsed().as_secs() >= 3 {
                    looked = Instant::now();
                    let now = crate::procs::work_of(token);
                    if now != work && work.is_some() {
                        let w = ExportWatch { detail: Some("Finishing the file".into()), expect_bytes: 0, ..w.clone() };
                        w.emit_with(w.base_pct + w.span_pct, "running", 0);
                    }
                    work = now;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        });
    }
    let stderr_thread = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = String::new();
            let _ = err.read_to_string(&mut buf);
            buf
        })
    });
    let mut cancelled = false;
    if let Some(stdout) = child.stdout.take() {
        use std::io::BufRead;
        let mut last = -1.0;
        let mut written = 0u64;
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            if w.cancelled() {
                cancelled = true;
                let _ = child.kill();
                break;
            }
            // Each progress block lists total_size= before out_time_us=.
            if let Some(v) = line.strip_prefix("total_size=") {
                written = v.trim().parse().unwrap_or(written);
            }
            if w.total_s > 0.0 {
                if let Some(v) = line.strip_prefix("out_time_us=") {
                    if let Ok(us) = v.trim().parse::<f64>() {
                        let at = w.base_pct + (us / 1_000_000.0 / w.total_s).clamp(0.0, 1.0) * w.span_pct;
                        if at != last {
                            last = at;
                            w.emit_with(at, "running", written);
                        }
                        last_bit.store(us / 1_000_000.0 >= w.total_s * 0.98, Ordering::SeqCst);
                    }
                }
            }
        }
    }
    let status = child.wait();
    over.store(true, Ordering::SeqCst);
    crate::procs::unregister(token);
    let status = status.map_err(|e| e.to_string())?;
    let err_text = stderr_thread
        .and_then(|t| t.join().ok())
        .unwrap_or_default();
    if cancelled || w.cancelled() {
        let _ = std::fs::remove_file(dest);
        return Err(EXPORT_CANCELLED.into());
    }
    if status.success() {
        Ok(())
    } else {
        Err(ffmpeg_reason(&err_text))
    }
}

/// Why ffmpeg gave up, from what it printed. It names the cause first and ends
/// with a pile of consequences ("Conversion failed!"), so those are left out,
/// and so are the "[h264_nvenc @ 000001fb2b8352c0]" in front.
fn ffmpeg_reason(err_text: &str) -> String {
    const AFTERMATH: [&str; 11] = [
        "Conversion failed",
        "Nothing was written",
        "Terminating thread",
        "Task finished with error",
        "before EOF",
        "Error while opening encoder",
        "Error while filtering",
        "Error sending frames",
        "Error submitting",
        "Error opening input files",
        "Error opening output file",
    ];
    let clean = |line: &str| {
        let mut l = line.trim();
        while l.starts_with('[') {
            match l.split_once("] ") {
                Some((_, rest)) => l = rest.trim_start(),
                None => break,
            }
        }
        l.to_string()
    };
    let all: Vec<String> = err_text.lines().map(clean).filter(|l| !l.is_empty()).collect();
    let causes: Vec<&String> = all.iter().filter(|l| !AFTERMATH.iter().any(|a| l.contains(a))).collect();
    match (causes.as_slice(), all.last()) {
        ([.., a, b], _) if a != b => format!("{a} / {b}"),
        ([.., a], _) => a.to_string(),
        (_, Some(last)) => last.clone(),
        _ => "the converter stopped without saying why".into(),
    }
}

#[cfg(test)]
mod ffmpeg_reason_tests {
    use super::ffmpeg_reason;

    #[test]
    fn names_the_cause_not_the_aftermath() {
        let nvenc = "[h264_nvenc @ 000001fb2b8352c0] Driver does not support the required nvenc API version. Required: 13.1 Found: 13.0\n\
            [h264_nvenc @ 000001fb2b8352c0] The minimum required Nvidia driver for nvenc is 610.00 or newer\n\
            [vost#0:0/h264_nvenc @ 000001fb2b834a00] [enc:h264_nvenc @ 000001fb298a6900] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.\n\
            [vost#0:0/h264_nvenc @ 000001fb2b834a00] [enc:h264_nvenc @ 000001fb298a6900] Could not open encoder before EOF\n\
            [vost#0:0/h264_nvenc @ 000001fb2b834a00] Task finished with error: Invalid argument\n\
            [out#0/mp4 @ 000001fb2b834a00] Nothing was written into output file, because at least one of its streams received no packets.\n\
            Conversion failed!\n";
        assert_eq!(
            ffmpeg_reason(nvenc),
            "Driver does not support the required nvenc API version. Required: 13.1 Found: 13.0 / The minimum required Nvidia driver for nvenc is 610.00 or newer"
        );
        assert_eq!(ffmpeg_reason("a.mp4: No such file or directory\n"), "a.mp4: No such file or directory");
        assert_eq!(
            ffmpeg_reason("[out#0/mp4 @ 0000020a] Error opening output Q:/z.mp4: No such file or directory\nError opening output file Q:/z.mp4.\nError opening output files: No such file or directory\n"),
            "Error opening output Q:/z.mp4: No such file or directory"
        );
        assert_eq!(ffmpeg_reason("\nConversion failed!\n"), "Conversion failed!");
        assert_eq!(ffmpeg_reason("  \n"), "the converter stopped without saying why");
    }
}

/// Stream-copy concat requires every clip to share one frame size AND codec —
/// mixing resolutions (an FHD Mavic clip + a 4K Osmo clip) or codecs (an S23
/// HEVC clip + a Mavic H.264 clip) stream-copies into a broken/glitchy file.
/// Probe multi-clip lossless exports and force the re-encode path when dims or
/// codec differ; 0×0 dims / unknown codec are treated as unknown/compatible so
/// lossless stays the default.
fn concat_needs_reencode(ffmpeg: &Path, req: &EditExportRequest) -> bool {
    if req.clips.len() < 2 {
        return false;
    }
    let mut dims: Option<(u32, u32)> = None;
    let mut codecs: Option<String> = None;
    for clip in &req.clips {
        let (w, h, _, _, codec, _) = clip_probe(ffmpeg, Path::new(&clip.path));
        if w > 0 && h > 0 {
            match dims {
                Some(d) if d != (w, h) => return true,
                Some(_) => {}
                None => dims = Some((w, h)),
            }
        }
        // Codec matters too: e.g. an S23 HEVC clip + a Mavic H.264 clip at the
        // same 1920×1080 still stream-copy into a broken file.
        if let Some(c) = codec {
            match &codecs {
                Some(seen) if *seen != c => return true,
                Some(_) => {}
                None => codecs = Some(c),
            }
        }
    }
    false
}

/// A throwaway list for ffmpeg in the temp folder, with a name never used twice:
/// two exports in the same second (or a quick cancel and restart) used to share
/// one and overwrite each other's.
fn scratch_file(what: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("foxcull-{what}-{}-{}-{seq}.txt", std::process::id(), now()))
}

fn export_lossless_concat(
    ffmpeg: &Path,
    req: &EditExportRequest,
    dest: &Path,
    watch: Option<&ExportWatch>,
) -> Result<(), String> {
    let list_path = scratch_file("concat");
    let mut f = std::fs::File::create(&list_path).map_err(|e| e.to_string())?;
    for clip in &req.clips {
        clip_duration(clip)?;
        writeln!(f, "file '{}'", concat_list_escape(Path::new(&clip.path))).map_err(|e| e.to_string())?;
        writeln!(f, "inpoint {:.6}", clip.in_s.max(0.0)).map_err(|e| e.to_string())?;
        writeln!(f, "outpoint {:.6}", clip.out_s).map_err(|e| e.to_string())?;
    }
    drop(f);

    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list_path)
        .args(["-c", "copy", "-avoid_negative_ts", "make_zero"])
        .args(["-progress", "pipe:1", "-nostats", "-y"])
        .arg(dest);
    let res = run_ffmpeg_watched(cmd, watch, dest);
    let _ = std::fs::remove_file(&list_path);
    res
}

fn export_lossless_single(ffmpeg: &Path, req: &EditExportRequest, dest: &Path) -> Result<(), String> {
    let clip = req.clips.first().ok_or_else(|| "nothing to export".to_string())?;
    clip_duration(clip)?;
    video::trim(ffmpeg, Path::new(&clip.path), clip.in_s, clip.out_s, dest)
}

fn quality_args(encoder: &str, quality: &str) -> Vec<String> {
    let crf = match quality {
        "best" => "16",
        "standard" => "20",
        "small" => "23",
        _ => "18",
    };
    if encoder == "nvenc" {
        // The same number isn't the same quality on both. These match x264 by
        // VMAF on real clips (1080p, GTX 1070): cq 25 scores as crf 18 does. With
        // x264's own numbers here, a film came out 1.4 times the size at High and
        // twice at Standard, for nothing anyone could see.
        let cq = match quality {
            "best" => "22",
            "standard" => "28",
            "small" => "31",
            _ => "25",
        };
        vec![
            "-c:v".into(),
            "h264_nvenc".into(),
            "-preset".into(),
            "p5".into(),
            "-cq".into(),
            cq.into(),
            "-b:v".into(),
            "0".into(),
        ]
    } else {
        vec![
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "veryfast".into(),
            "-crf".into(),
            crf.into(),
        ]
    }
}

/// HDR-passthrough encoder: 10-bit HEVC in BT.2020, tagged with the SOURCE's
/// transfer function — HLG (Osmo Pocket 3) stays HLG, PQ/HDR10 (S23 Ultra
/// HDR10+) stays PQ. Blanket-tagging PQ footage as HLG decodes with the wrong
/// gamma (dim/washed). `hvc1` tag keeps it playable in QuickTime/Instagram.
/// `card`: on the graphics card, many times as fast. x265's crf 20 (SSIM 0.985 on
/// 4K60) lies between its cq 24 (0.987) and cq 26 (0.984). Without a highest rate and
/// the high tier it stays at 33 Mbit/s, whatever quality is asked for.
fn hdr_encoder_args(pq: bool, card: bool) -> Vec<String> {
    let trc = if pq { "smpte2084" } else { "arib-std-b67" };
    let encoder: &[&str] = if card {
        &[
            "-c:v", "hevc_nvenc", "-preset", "p5", "-profile:v", "main10", "-tier", "high", "-pix_fmt", "p010le",
            "-rc", "vbr", "-cq", "25", "-b:v", "0", "-maxrate", "180M", "-bufsize", "360M",
        ]
    } else {
        &["-c:v", "libx265", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p10le"]
    };
    encoder
        .iter()
        .chain(&["-tag:v", "hvc1", "-color_primaries", "bt2020", "-color_trc", trc, "-colorspace", "bt2020nc"])
        .map(|s| s.to_string())
        .collect()
}

/// The CPU tone-map chain (PQ/HLG → SDR Rec.709, filmic `hable`). Standard zscale
/// path; if the bundled ffmpeg lacks zscale the caller falls back to no tone-map.
const TONEMAP_CHAIN: &[&str] = &[
    "zscale=transfer=linear:npl=100",
    "format=gbrpf32le",
    "zscale=primaries=bt709",
    "tonemap=tonemap=hable:desat=0",
    "zscale=transfer=bt709:matrix=bt709:range=tv",
    "format=yuv420p",
];

fn build_video_filter(
    req: &EditExportRequest,
    hdr_flags: &[bool],
    src_dims: &[(u32, u32)],
    conform: Option<(u32, u32)>,
    pix10: bool,
) -> Result<String, String> {
    let mut chains = Vec::new();
    let mut labels = Vec::new();
    let mut film_s = 0.0f64;
    let crop = req.fit != "original" && req.output_w > 0 && req.output_h > 0;
    let aspect = if crop {
        req.output_w as f64 / req.output_h as f64
    } else {
        1.0
    };
    for (i, clip) in req.clips.iter().enumerate() {
        let from_s = film_s;
        film_s += clip_duration(clip)?;
        let a = clip.adjustments.as_ref().unwrap_or(&req.adjustments);
        let mut filters = Vec::new();
        if clip.photo.is_some() {
            filters.push(crate::film_photos::TO_FILM.to_string());
        }
        // HDR → SDR first, before any spatial/colour work, so the rest of the
        // chain operates on Rec.709.
        if req.normalize && hdr_flags.get(i).copied().unwrap_or(false) {
            for f in TONEMAP_CHAIN {
                filters.push((*f).to_string());
            }
        }
        if clip.gap {
            // It comes in at the right size already, but without a word about its
            // colours, and `concat` then converts every clip of the film to that:
            // all of it came out 2% darker because of one gap.
            filters.push(format!(
                "setparams=range=tv:{}",
                if pix10 { "colorspace=bt2020nc:color_primaries=bt2020:color_trc=arib-std-b67" } else { "colorspace=bt709:color_primaries=bt709:color_trc=bt709" }
            ));
        } else if crop {
            let x = clip.crop_x.clamp(0.0, 1.0);
            let y = clip.crop_y.clamp(0.0, 1.0);
            let zoom = clip.zoom.clamp(1.0, 4.0);
            filters.push(format!(
                "crop=w='trunc(min(iw,ih*{aspect:.8})/{zoom:.6}/2)*2':h='trunc(min(ih,iw/{aspect:.8})/{zoom:.6}/2)*2':x='min(max((iw-ow)*{x:.6},0),iw-ow)':y='min(max((ih-oh)*{y:.6},0),ih-oh)'"
            ));
            filters.push(format!("scale={}:{}:flags=lanczos", req.output_w, req.output_h));
            // Soft-crop recovery: a vertical crop of a low-res landscape (e.g. a
            // 1080p Mavic/S23 clip) contains fewer pixels than 1080 wide and has
            // to upscale. A mild unsharp is a cheap way to claw back perceived
            // crispness (AI upscaling isn't worth it — Instagram recompresses it
            // away). Only when the user hasn't dialled their own sharpen.
            let (sw, sh) = src_dims.get(i).copied().unwrap_or((0, 0));
            if sw > 0 && sh > 0 && a.sharpen < 0.01 {
                let crop_w = (sw as f64).min(sh as f64 * aspect);
                if crop_w + 1.0 < req.output_w as f64 {
                    filters.push("unsharp=5:5:0.5:5:5:0.0".into());
                }
            }
        } else if let Some((cw, ch)) = conform {
            // Mixed-resolution composite (fit=original, >1 clip): concat needs every
            // frame at one identical size. Fit each clip into the shared canvas
            // (largest-area clip's dims) preserving aspect, then letterbox-pad the
            // remainder so nothing is cropped and small clips aren't blown up past
            // their own resolution beyond the fit.
            filters.push(format!(
                "scale={cw}:{ch}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=lanczos"
            ));
            // A photo is held before it gets its bars: it grows inside them.
            if clip.photo.is_none() {
                filters.push(format!("pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:black"));
            }
        }
        if !clip.gap && !neutral_adjustments(a) {
            filters.push(eq_folded(a));
            if let Some(f) = warmth_filter(a.warmth) {
                filters.push(f);
            }
            if let Some(f) = splittone_filter(a.split_tone) {
                filters.push(f);
            }
            if a.sharpen > 0.001 {
                filters.push(format!("unsharp=5:5:{:.3}", a.sharpen.clamp(0.0, 1.5)));
            }
        }
        // Frame rate: the frontend sends the target (source fps capped at 60 —
        // Instagram accepts up to 60 fps and 60 uploads play smoother than a
        // pre-halved 30). Multi-clip composites get one common rate so concat
        // stays consistent. Legacy fallback (no fps in the request): 30 only for
        // normalised exports, source timing otherwise.
        //
        // Each piece is then cut to a whole number of frames counted from the
        // start of the film. Rounding every piece on its own (what `fps` does)
        // lets picture and sound drift apart over many cuts. A clip whose last
        // frame comes before its stated end holds that frame.
        let rate = match req.fps.filter(|f| *f > 0) {
            Some(f) => Some(f.min(60)),
            None if req.normalize || clip.photo.is_some() => Some(30),
            None => None,
        };
        let frames_at = |f: u32| ((film_s * f as f64).round() - (from_s * f as f64).round()).max(1.0) as u64;
        if let (Some(p), Some(f)) = (&clip.photo, rate) {
            let (x, y) = if crop { (clip.crop_x, clip.crop_y) } else { (0.5, 0.5) };
            filters.push(crate::film_photos::hold(p, f, frames_at(f), x, y));
            if let Some((cw, ch)) = conform.filter(|_| !crop) {
                filters.push(format!("pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:black"));
            }
        } else if let Some(f) = rate {
            let frames = frames_at(f);
            filters.push(format!(
                "fps={f}:start_time=0,tpad=stop_mode=clone:stop_duration=1,trim=end_frame={frames},setpts=PTS-STARTPTS"
            ));
        }
        filters.push("setsar=1".into());
        filters.push(if pix10 { "format=yuv420p10le".into() } else { "format=yuv420p".to_string() });
        let label = if req.clips.len() == 1 {
            "vout".to_string()
        } else {
            format!("v{i}")
        };
        labels.push(label.clone());
        chains.push(format!("[{i}:v]{}[{label}]", filters.join(",")));
    }
    if req.clips.len() > 1 {
        let inputs = labels.iter().map(|l| format!("[{l}]")).collect::<String>();
        chains.push(format!("{inputs}concat=n={}:v=1:a=0[vout]", req.clips.len()));
    }
    Ok(chains.join(";"))
}

/// The film's sound when the request doesn't spell it out: every clip's own,
/// one after another.
fn own_sounds(clips: &[EditClip]) -> Vec<EditSound> {
    let mut at = 0.0;
    clips
        .iter()
        .filter_map(|c| {
            let s = EditSound { path: c.path.clone(), in_s: c.in_s, out_s: c.out_s, at_s: at, volume: 1.0, fade_in_s: 0.0, faded_s: 0.0, fade_out_s: 0.0 };
            at += (c.out_s - c.in_s).max(0.0);
            (c.photo.is_none() && !c.gap).then_some(s)
        })
        .collect()
}

/// Mix `sounds` (whose inputs start at `first_input`) into `[aout]`, exactly
/// `total_s` long. Every piece is put at its own time, so one that is silent,
/// short or missing never moves the others.
fn build_sound_filter(sounds: &[EditSound], first_input: usize, total_s: f64) -> String {
    let mut chains = Vec::new();
    let mut labels = String::new();
    for (k, s) in sounds.iter().enumerate() {
        let len = (s.out_s - s.in_s).max(0.0);
        // The same sums as `gainOf` in model.ts, which the window plays by. How long a
        // fade may be is decided there (`voices`), not here.
        // 6 ms at each end: inaudible, and no click where a cut lands mid-wave.
        let rise = if s.fade_in_s - s.faded_s > 0.006 {
            format!("afade=t=in:d={:.6}:silence={:.6}", s.fade_in_s - s.faded_s, s.faded_s / s.fade_in_s)
        } else {
            "afade=t=in:d=0.006".to_string()
        };
        let fall = if s.fade_out_s > len {
            format!("afade=t=out:st=0:d={len:.6}:unity={:.6}", len / s.fade_out_s)
        } else {
            let d = s.fade_out_s.max(0.006);
            format!("afade=t=out:st={:.6}:d={d:.6}", (len - d).max(0.0))
        };
        chains.push(format!(
            "[{}:a:0]aresample=48000:async=1:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo,atrim=0:{len:.6},\
             volume={:.4},{rise},{fall},adelay={}S:all=1[s{k}]",
            first_input + k,
            s.volume.clamp(0.0, 2.0),
            (s.at_s.max(0.0) * 48000.0).round() as u64,
        ));
        labels.push_str(&format!("[s{k}]"));
    }
    // A song over loud wind adds up to more than fits: held just under full
    // scale, the way static/limiter.js does it in the window.
    let mix = if sounds.len() > 1 {
        format!("amix=inputs={}:duration=longest:normalize=0,alimiter=level=disabled:limit=0.97:attack=5:release=80:latency=1,", sounds.len())
    } else {
        String::new()
    };
    // Silence up to the exact length, never a bare `apad`: that one is endless,
    // and with `atrim` cutting it off ffmpeg could spend forever making silence
    // while the picture waited (7 of 13 exports stuck, against 0 of 13).
    chains.push(format!("{labels}{mix}apad=whole_dur={total_s:.6},atrim=0:{total_s:.6}[aout]"));
    chains.join(";")
}

#[cfg(test)]
mod sound_filter_tests {
    use super::*;

    #[test]
    fn silence_is_never_endless() {
        let one = |at_s| EditSound { path: "a.mp4".into(), in_s: 0.0, out_s: 3.0, at_s, volume: 1.0, fade_in_s: 0.0, faded_s: 0.0, fade_out_s: 0.0 };
        for sounds in [vec![one(0.0)], vec![one(0.0), one(4.0)]] {
            let f = build_sound_filter(&sounds, 2, 9.0);
            assert!(f.ends_with("apad=whole_dur=9.000000,atrim=0:9.000000[aout]"), "{f}");
            assert!(!f.contains("apad,"), "{f}");
        }
    }

    #[test]
    fn a_fade_can_be_partly_over() {
        let one = |fade_in_s, faded_s, fade_out_s| EditSound { path: "a.mp3".into(), in_s: 0.0, out_s: 1.0, at_s: 0.0, volume: 1.0, fade_in_s, faded_s, fade_out_s };
        let f = build_sound_filter(&[one(2.0, 0.5, 1.6)], 1, 1.0);
        assert!(f.contains("afade=t=in:d=1.500000:silence=0.250000,afade=t=out:st=0:d=1.000000:unity=0.625000,"), "{f}");
        let f = build_sound_filter(&[one(0.0, 0.0, 0.25)], 1, 1.0);
        assert!(f.contains("afade=t=in:d=0.006,afade=t=out:st=0.750000:d=0.250000,"), "{f}");
    }
}

fn build_single_frame_filter(
    output_w: u32,
    output_h: u32,
    fit: &str,
    crop_x: f64,
    crop_y: f64,
    zoom: f64,
    adjustments: &EditAdjustments,
) -> String {
    let mut filters = Vec::new();
    let crop = fit != "original" && output_w > 0 && output_h > 0;
    if crop {
        let aspect = output_w as f64 / output_h as f64;
        let x = crop_x.clamp(0.0, 1.0);
        let y = crop_y.clamp(0.0, 1.0);
        let zoom = zoom.clamp(1.0, 4.0);
        filters.push(format!(
            "crop=w='trunc(min(iw,ih*{aspect:.8})/{zoom:.6}/2)*2':h='trunc(min(ih,iw/{aspect:.8})/{zoom:.6}/2)*2':x='min(max((iw-ow)*{x:.6},0),iw-ow)':y='min(max((ih-oh)*{y:.6},0),ih-oh)'"
        ));
        filters.push(format!("scale={output_w}:{output_h}:flags=lanczos"));
    }
    if !neutral_adjustments(adjustments) {
        filters.push(eq_folded(adjustments));
        if let Some(f) = warmth_filter(adjustments.warmth) {
            filters.push(f);
        }
        if let Some(f) = splittone_filter(adjustments.split_tone) {
            filters.push(f);
        }
        if adjustments.sharpen > 0.001 {
            filters.push(format!("unsharp=5:5:{:.3}", adjustments.sharpen.clamp(0.0, 1.5)));
        }
    }
    filters.push("setsar=1".into());
    filters.join(",")
}

fn snapshot_output_path(req: &EditSnapshotRequest, src: &Path) -> PathBuf {
    let stem = req
        .basename
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(clean_name)
        .or_else(|| {
            src.file_stem()
                .map(|s| format!("{}_frame", clean_name(&s.to_string_lossy())))
        })
        .unwrap_or_else(|| "foxcull_frame".into());
    let dest_dir = src.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    uniquify(dest_dir.join(format!("{stem}.jpg")))
}

fn export_snapshot(ffmpeg: &Path, req: &EditSnapshotRequest, src: &Path, dest: &Path) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error"]); // so what it prints is why it failed
    let vf = build_single_frame_filter(
        req.output_w,
        req.output_h,
        &req.fit,
        req.crop_x,
        req.crop_y,
        req.zoom,
        &req.adjustments,
    );
    cmd.args(["-v", "error", "-ss"])
        .arg(format!("{:.6}", req.time_s.max(0.0)))
        .arg("-i")
        .arg(src);
    if !vf.is_empty() {
        cmd.args(["-vf", &vf]);
    }
    cmd.args(["-frames:v", "1", "-q:v", "2", "-y"])
        .arg(dest)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    run_ffmpeg(cmd)
}

fn export_reencoded(
    ffmpeg: &Path,
    req: &EditExportRequest,
    dest: &Path,
    encoder: &str,
    tonemap: bool,
    passthrough: bool,
    watch: Option<&ExportWatch>,
) -> Result<(), String> {
    let has_music = req.music_path.as_ref().is_some_and(|p| !p.trim().is_empty());
    // Size, HDR and sound of every file in the film, each read once: a film cut
    // from two clips can hold thirty pieces of them.
    let mut seen: HashMap<String, (u32, u32, bool, bool, Option<String>, bool)> = HashMap::new();
    let probes: Vec<(u32, u32, bool, bool, Option<String>, bool)> = req
        .clips
        .iter()
        .map(|c| {
            if c.gap {
                return (0, 0, false, false, None, false);
            }
            seen.entry(c.path.clone()).or_insert_with(|| clip_probe(ffmpeg, c.source())).clone()
        })
        .collect();
    // Tone-map HDR→SDR only when normalising, tone-mapping this attempt, and NOT
    // keeping HDR (passthrough). The caller retries with tonemap=false if the
    // tone-map filter is unavailable.
    let hdr_flags: Vec<bool> = if req.normalize && tonemap && !passthrough {
        probes.iter().map(|p| p.2).collect()
    } else {
        vec![false; req.clips.len()]
    };
    let src_dims: Vec<(u32, u32)> = probes.iter().map(|p| (p.0, p.1)).collect();
    // Shared conform canvas for mixed-resolution composites: only when >1 clip AND
    // the crop path isn't already forcing everything to output_w×output_h. Size =
    // largest-area probed clip (even-rounded), fallback 1920×1080 if probes are 0.
    let crop_conforms = req.fit != "original" && req.output_w > 0 && req.output_h > 0;
    let conform: Option<(u32, u32)> = if req.fit == "original" && req.output_w > 0 && req.output_h > 0 {
        // Nothing cropped, but a size was chosen: fit everything into it.
        Some((req.output_w & !1, req.output_h & !1))
    } else if req.clips.len() > 1 && !crop_conforms {
        let (cw, ch) = src_dims
            .iter()
            .filter(|(w, h)| *w > 0 && *h > 0)
            .max_by_key(|(w, h)| (*w as u64) * (*h as u64))
            .copied()
            .unwrap_or((1920, 1080));
        Some((cw & !1, ch & !1))
    } else {
        None
    };
    // The sound: spelled out by the request, else each clip's own. Pieces cut
    // from a file without a sound track (every drone clip) are left out here;
    // they used to silence the whole film.
    let sounds: Vec<EditSound> = match &req.sounds {
        Some(s) => s.clone(),
        None if req.preserve_source_audio && !has_music => own_sounds(&req.clips),
        None => Vec::new(),
    }
    .into_iter()
    .filter(|s| {
        s.volume > 0.0005
            && s.out_s - s.in_s > 0.01
            && seen.entry(s.path.clone()).or_insert_with(|| clip_probe(ffmpeg, Path::new(&s.path))).3
    })
    .collect();
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error"]); // so what it prints is why it failed
    for clip in &req.clips {
        let dur = clip_duration(clip)?;
        if clip.gap {
            let (w, h) = if crop_conforms { (req.output_w, req.output_h) } else { conform.unwrap_or((1920, 1080)) };
            let f = req.fps.filter(|f| *f > 0).map_or(30, |f| f.min(60));
            cmd.args(["-f", "lavfi", "-t"]).arg(format!("{dur:.6}")).arg("-i").arg(format!("color=c=black:s={w}x{h}:r={f}"));
            continue;
        }
        if clip.photo.is_some() {
            cmd.arg("-i").arg(clip.source());
            continue;
        }
        cmd.arg("-ss")
            .arg(format!("{:.6}", clip.in_s.max(0.0)))
            .arg("-t")
            .arg(format!("{dur:.6}"))
            .arg("-i")
            .arg(&clip.path);
    }
    let music = req.music_path.as_ref().filter(|p| !p.trim().is_empty());
    if let Some(music_path) = music {
        if req.music_start_s > 0.0 {
            cmd.arg("-ss").arg(format!("{:.6}", req.music_start_s));
        }
        cmd.args(["-stream_loop", "-1", "-i"]).arg(music_path);
    }
    // Sound pieces are inputs of their own, with the picture switched off: read
    // from the picture's inputs, the mixer would pull every clip at once and
    // the frames waiting their turn would fill the memory.
    if music.is_none() {
        for s in &sounds {
            cmd.arg("-vn")
                .arg("-ss")
                .arg(format!("{:.6}", s.in_s.max(0.0)))
                .arg("-t")
                .arg(format!("{:.6}", s.out_s - s.in_s))
                .arg("-i")
                .arg(&s.path);
        }
    }
    let film_s: f64 = req.clips.iter().map(|c| (c.out_s - c.in_s).max(0.0)).sum();
    let mut filter = build_video_filter(req, &hdr_flags, &src_dims, conform, passthrough)?;
    if music.is_none() && !sounds.is_empty() {
        filter.push(';');
        filter.push_str(&build_sound_filter(&sounds, req.clips.len(), film_s));
    }
    // Windows allows 32,767 characters for a whole command, and forty cuts of
    // filters pass that: a long list goes in a file (ffmpeg 7 and later).
    let filter_file = (filter.len() > 6000).then(|| scratch_file("filter"));
    match &filter_file {
        Some(p) => {
            std::fs::write(p, &filter).map_err(|e| e.to_string())?;
            cmd.arg("-/filter_complex").arg(p);
        }
        None => {
            cmd.args(["-filter_complex", &filter]);
        }
    }
    cmd.args(["-map", "[vout]"]);
    if music.is_some() {
        let music_index = req.clips.len();
        cmd.arg("-map").arg(format!("{music_index}:a:0")).arg("-shortest");
        // A 20 ms fade in (no click on the first cut) and the requested fade
        // out, timed against the video's length.
        let fade = req.music_fade_s.clamp(0.0, film_s / 2.0);
        let mut af = String::from("afade=t=in:d=0.02");
        if fade > 0.0 {
            af.push_str(&format!(",afade=t=out:st={:.3}:d={fade:.3}", (film_s - fade).max(0.0)));
        }
        cmd.args(["-af", &af]);
    } else if !sounds.is_empty() {
        cmd.args(["-map", "[aout]"]);
    } else {
        cmd.arg("-an");
    }
    if passthrough {
        // Tag with the source's transfer (any PQ clip → PQ; else HLG).
        let pq = probes.iter().any(|p| p.5);
        for arg in hdr_encoder_args(pq, encoder == "nvenc") {
            cmd.arg(arg);
        }
    } else {
        for arg in quality_args(encoder, &req.quality) {
            cmd.arg(arg);
        }
        // Instagram ingest caps at VBR 25 Mbps — belt-and-braces so a grain- or
        // confetti-heavy CRF encode can never spike past what Meta accepts.
        if req.cap_bitrate.unwrap_or(req.normalize) {
            cmd.args(["-maxrate", "25M", "-bufsize", "50M"]);
        }
    }
    if music.is_some() || !sounds.is_empty() {
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }
    cmd.args(["-movflags", "+faststart"])
        .args(["-progress", "pipe:1", "-nostats", "-y"])
        .arg(dest);
    let done = run_ffmpeg_watched(cmd, watch, dest);
    if let Some(p) = filter_file {
        let _ = std::fs::remove_file(p);
    }
    done.map_err(|e| {
        if e.contains("(os error 206)") {
            format!("This edit has {} pieces, more than Windows allows in one export. Export it in two halves, then merge them.", req.clips.len())
        } else {
            e
        }
    })
}

/// Another encoder wouldn't help: the owner stopped it, a file went away, the
/// drive is full.
fn export_over(e: &str, req: &EditExportRequest, dest: &Path) -> bool {
    e == EXPORT_CANCELLED || export_why(e, req, dest).is_some()
}
fn export_why(e: &str, req: &EditExportRequest, dest: &Path) -> Option<String> {
    let sources: Vec<&str> = req.clips.iter().filter(|c| !c.gap).map(|c| c.path.as_str()).chain(req.sounds.iter().flatten().map(|s| s.path.as_str())).chain(req.music_path.as_deref()).collect();
    crate::exports::why(e, &sources, dest, dest.parent().and_then(|d| fs4::available_space(d).ok()))
}

/// Run a re-encode, honouring the encoder choice (auto = NVENC then x264 on
/// failure). Returns the mode string. `tonemap` controls whether HDR clips are
/// tone-mapped this attempt.
pub(crate) fn reencode_pick_encoder(
    ffmpeg: &Path,
    req: &EditExportRequest,
    dest: &Path,
    tonemap: bool,
    watch: Option<&ExportWatch>,
) -> Result<String, String> {
    match req.encoder.as_str() {
        "auto" => match export_reencoded(ffmpeg, req, dest, "nvenc", tonemap, false, watch) {
            Ok(()) => Ok("reencoded-nvenc".into()),
            // A user cancel ends the ladder — never "retry" a cancelled export —
            // and so does a cause the processor can't get around either.
            Err(e) if export_over(&e, req, dest) => Err(e),
            Err(e) => {
                crate::log::line(&format!("EXPORT nvenc failed, using the processor: {e}"));
                export_reencoded(ffmpeg, req, dest, "x264", tonemap, false, watch)?;
                Ok("reencoded-x264".into())
            }
        },
        "nvenc" => {
            export_reencoded(ffmpeg, req, dest, "nvenc", tonemap, false, watch)?;
            Ok("reencoded-nvenc".into())
        }
        _ => {
            export_reencoded(ffmpeg, req, dest, "x264", tonemap, false, watch)?;
            Ok("reencoded-x264".into())
        }
    }
}

#[tauri::command]
pub async fn edit_export(
    app: AppHandle,
    state: State<'_, AppState>,
    mut req: EditExportRequest,
) -> Result<u64, String> {
    if req.clips.iter().all(|c| c.gap) {
        return Err("nothing to export".into());
    }
    for clip in req.clips.iter_mut().filter(|c| !c.gap) {
        let p = validate_media_anywhere(&state, &clip.path).map_err(|e| {
            if !Path::new(&clip.path).exists() {
                format!("{} isn't there any more (was the card or drive removed?)", file_label(&clip.path))
            } else {
                format!("{}: {e}", file_label(&clip.path))
            }
        })?;
        let right = match media::classify(&p) {
            Kind::Video => clip.photo.is_none(),
            Kind::Raw | Kind::Image => clip.photo.is_some(),
            _ => false,
        };
        if !right {
            return Err(format!("a film can't use {}", file_label(&clip.path)));
        }
        clip.path = p.to_string_lossy().to_string();
    }
    if let Some(path) = &mut req.music_path {
        let p = canonical_file(Path::new(path))?;
        if !is_audio_file(&p) {
            return Err("music track must be an audio file".into());
        }
        *path = p.to_string_lossy().to_string();
    }
    for s in req.sounds.iter_mut().flatten() {
        // A song is any audio file the owner picked; a clip's sound comes from
        // a video that passes the same check as the picture.
        let song = canonical_file(Path::new(&s.path)).ok().filter(|p| is_audio_file(p));
        let p = match song {
            Some(p) => p,
            None => validate_media_anywhere(&state, &s.path).map_err(|e| {
                if !Path::new(&s.path).exists() {
                    format!("{} isn't there any more. Remove it from the edit, or bring it back.", file_label(&s.path))
                } else {
                    format!("{}: {e}", file_label(&s.path))
                }
            })?,
        };
        if !s.in_s.is_finite() || !s.out_s.is_finite() || !s.at_s.is_finite() || !s.volume.is_finite() {
            return Err(format!("the sound of {} has an invalid time", file_label(&s.path)));
        }
        s.path = p.to_string_lossy().to_string();
    }
    if let Some(dest) = &mut req.destination {
        let p = canonical_dir(Path::new(dest)).map_err(|_| format!("The folder {} isn't there any more. Choose another one.", file_label(dest)))?;
        *dest = p.to_string_lossy().to_string();
    }
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let cache_dir = state.cache_dir.lock().clone();
    // It waits for the exports before it; how it ends reaches the window as an
    // event, so a window opened since then hears it too.
    let name = req.basename.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| first_clip(&req).map(|c| file_label(&c.path)).unwrap_or_default());
    let place = crate::exports::join(Some(app.clone()), &name);
    let id = place.id;
    std::thread::spawn(move || {
        let went = place.wait();
        let from = Instant::now();
        let res = if went {
            film_pictures(&cache_dir, &mut req).and_then(|()| run_edit_export(app.clone(), &ffmpeg, req, "edit-export", place.stop.clone(), Some(format!("Exporting {name}"))))
        } else {
            Err(EXPORT_CANCELLED.into())
        };
        drop(place);
        let mut end = crate::exports::ExportEnded { id, name, seconds: from.elapsed().as_secs_f64(), ..Default::default() };
        match res {
            Ok(out) => {
                end.hdr_lost = out.mode.ends_with("-sdr-fallback");
                (end.path, end.reencoded) = (Some(out.path), out.reencoded);
            }
            Err(e) if e == EXPORT_CANCELLED => end.stopped = true,
            Err(e) => end.error = Some(e),
        }
        let _ = app.emit("export-ended", end);
    });
    Ok(id)
}

/// The upright picture of every photo in the film: the one the Edit window shows.
fn film_pictures(cache_dir: &Path, req: &mut EditExportRequest) -> Result<(), String> {
    for c in req.clips.iter_mut().filter(|c| c.photo.is_some()) {
        let p = Path::new(&c.path);
        c.picture = Some(thumbs::ensure(cache_dir, p, media::classify(p), thumbs::LOUPE_4K).map_err(|e| format!("{} can't be read: {e}.", file_label(&c.path)))?);
    }
    Ok(())
}

/// The body of an Edit export (and a Reel export, which is one with its own
/// job id and Stop): pick lossless or re-encode, run ffmpeg watched, report.
fn run_edit_export(
    app: AppHandle,
    ffmpeg: &Path,
    req: EditExportRequest,
    job: &'static str,
    stop: Arc<AtomicBool>,
    label: Option<String>,
) -> Result<EditExportOutcome, String> {
    let ffmpeg = ffmpeg.to_path_buf();
    let total_s: f64 = req
        .clips
        .iter()
        .map(|c| (c.out_s - c.in_s).max(0.0))
        .sum();
    let first_name = Path::new(&first_clip(&req)?.path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "clip".into());
    let watch = ExportWatch {
        app,
        job,
        flag: Some(stop),
        label: label.unwrap_or_else(|| format!("Exporting {first_name}")),
        detail: None,
        total_s,
        base_pct: 0.0,
        span_pct: 100.0,
        expect_bytes: 0,
        started: Instant::now(),
    };
    watch.emit(0, "running");
    // Decide re-encode BEFORE picking the output path — it selects the
    // container extension. A "lossless" multi-clip export still has to
    // re-encode when the clips' resolutions don't match (stream-copy concat
    // would produce a broken file).
    let reencode =
        edit_requires_reencode(&req) || concat_needs_reencode(&ffmpeg, &req);
    let dest = match edit_output_path(&req, reencode) {
        Ok(d) => d,
        Err(e) => {
            emit_activity(&watch.app, job, &e, 0, 100, "error");
            return Err(e);
        }
    };
    let w = Some(&watch);
    // Written under another name until it is whole (exports.rs).
    let final_dest = dest;
    crate::exports::sweep(final_dest.parent().unwrap_or(&final_dest));
    let dest = crate::exports::part_path(&final_dest);
    let run = || -> Result<EditExportOutcome, String> {
        if reencode {
            let mode = if req.normalize && req.keep_hdr {
                // Keep HDR: 10-bit HEVC, on the graphics card if it can, else on the
                // processor. If neither works, fall back to SDR so the export still
                // succeeds — the mode string records what actually happened.
                let hdr = |encoder: &str| export_reencoded(&ffmpeg, &req, &dest, encoder, false, true, w);
                let kept = match if req.encoder == "x264" { Err(String::new()) } else { hdr("nvenc") } {
                    Err(e) if e.is_empty() || !export_over(&e, &req, &dest) => {
                        if !e.is_empty() {
                            crate::log::line(&format!("EXPORT HDR on the graphics card failed, using the processor: {e}"));
                        }
                        hdr("x265")
                    }
                    done => done,
                };
                match kept {
                    Ok(()) => "reencoded-hdr".to_string(),
                    Err(e) if export_over(&e, &req, &dest) => return Err(e),
                    Err(_) => match reencode_pick_encoder(&ffmpeg, &req, &dest, true, w) {
                        Ok(m) => format!("{m}-sdr-fallback"),
                        Err(e) if export_over(&e, &req, &dest) => return Err(e),
                        Err(_) => reencode_pick_encoder(&ffmpeg, &req, &dest, false, w)?,
                    },
                }
            } else {
                // Try HDR tone-mapping first; if that attempt fails while
                // normalising (e.g. the bundled ffmpeg lacks zscale), retry without
                // it so the export still succeeds — just without HDR→SDR.
                match reencode_pick_encoder(&ffmpeg, &req, &dest, true, w) {
                    Ok(m) => m,
                    Err(e) if export_over(&e, &req, &dest) => return Err(e),
                    Err(e) => {
                        if req.normalize {
                            reencode_pick_encoder(&ffmpeg, &req, &dest, false, w)?
                        } else {
                            return Err(e);
                        }
                    }
                }
            };
            Ok(EditExportOutcome {
                path: dest.to_string_lossy().to_string(),
                mode,
                reencoded: true,
            })
        } else {
            if req.clips.len() == 1 {
                export_lossless_single(&ffmpeg, &req, &dest)?;
            } else {
                export_lossless_concat(&ffmpeg, &req, &dest, w)?;
            }
            Ok(EditExportOutcome {
                path: dest.to_string_lossy().to_string(),
                mode: "stream-copy".into(),
                reencoded: false,
            })
        }
    };
    let res = run()
        .and_then(|mut out| {
            // ffmpeg calls it a success when a source stops being readable half
            // way: it just ends the film there.
            let got = ffmpeg_banner(&ffmpeg, &dest).map(|e| parse_banner_duration(&e)).unwrap_or(0.0);
            if got > 0.0 && got + 1.0 + total_s * 0.02 < total_s {
                return Err(format!("The film came out {} long instead of {}: one of its clips can't be read to the end.", fmt_secs(got), fmt_secs(total_s)));
            }
            let named = uniquify(final_dest.clone());
            crate::exports::finish(&dest, &named).map_err(|e| format!("The film is ready but couldn't be given its name: {e}"))?;
            out.path = named.to_string_lossy().to_string();
            Ok(out)
        })
        .map_err(|e| {
            if e != EXPORT_CANCELLED {
                crate::log::line(&format!("EXPORT failed: {e}"));
            }
            export_why(&e, &req, &dest).filter(|_| e != EXPORT_CANCELLED).unwrap_or(e)
        });
    match &res {
        Ok(out) => {
            let name = Path::new(&out.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            emit_job(
                &watch.app,
                Activity {
                    id: job.into(),
                    label: format!("Exported {name}"),
                    done: 100,
                    total: 100,
                    state: "done".into(),
                    detail: Some(format!("{} in {}", fmt_bytes(std::fs::metadata(&out.path).map(|m| m.len()).unwrap_or(0)), fmt_secs(watch.started.elapsed().as_secs_f64()))),
                    path: Some(out.path.clone()),
                    ..Default::default()
                },
            );
            let _ = watch.app.emit("media-output", out.path.clone());
        }
        // Terminal state reaches the frontend via the command result — only
        // the activity chip needs closing here.
        Err(e) if e == EXPORT_CANCELLED => {
            let _ = std::fs::remove_file(&dest);
            emit_job(&watch.app, Activity { id: job.into(), label: "Export stopped".into(), done: 0, total: 100, state: "cancelled".into(), detail: Some("Nothing was saved".into()), ..Default::default() });
        }
        Err(e) => {
            let _ = std::fs::remove_file(&dest);
            let what = final_dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            emit_job(&watch.app, Activity { id: job.into(), label: format!("Couldn't export {what}"), done: 0, total: 100, state: "error".into(), detail: Some(e.clone()), ..Default::default() });
        }
    }
    res
}

// ── Reel (docs/design/segments-and-reel-mode.md §C) ─────────────────────────

/// A song's analysis by path, with the size and modified time it was made from.
type BeatsEntry = (u64, u64, crate::beats::BeatInfo);
static BEATS_CACHE: std::sync::LazyLock<Mutex<HashMap<String, BeatsEntry>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// Beats of a song for the Reel window: every beat, the downbeats ("major"),
/// the tempo and a loudness outline to draw. Remembered per file (size and
/// time), so going back and forth costs nothing. Also lets the window play
/// the song: a file the owner dropped or picked, outside any library drive.
#[tauri::command]
pub async fn analyze_beats(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<crate::beats::BeatInfo, String> {
    let p = canonical_file(Path::new(&path)).map_err(|_| "That song isn't there any more.".to_string())?;
    if !is_audio_file(&p) {
        return Err("That isn't an audio file FoxCull can use (MP3, M4A, AAC, WAV, FLAC, OGG, Opus, AIFF).".into());
    }
    let _ = app.asset_protocol_scope().allow_file(&p);
    let meta = std::fs::metadata(&p).map_err(|e| e.to_string())?;
    let stamp = (meta.len(), meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0));
    let key = p.to_string_lossy().to_string();
    if let Some((len, mtime, info)) = BEATS_CACHE.lock().get(&key) {
        if (*len, *mtime) == stamp {
            return Ok(info.clone());
        }
    }
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let src = p.clone();
    let info = tauri::async_runtime::spawn_blocking(move || -> Result<crate::beats::BeatInfo, String> {
        let t0 = Instant::now();
        let x = crate::beats::decode(&ffmpeg, &src)?;
        let info = crate::beats::analyze_samples(&x);
        crate::log::line(&format!(
            "BEATS {:?} dur={:.1}s bpm={} beats={} major={} in {:.2}s",
            src.file_name().unwrap_or_default(),
            info.duration,
            info.bpm,
            info.beats.len(),
            info.major.len(),
            t0.elapsed().as_secs_f64()
        ));
        Ok(info)
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut cache = BEATS_CACHE.lock();
    if cache.len() > 16 {
        cache.clear();
    }
    cache.insert(key, (stamp.0, stamp.1, info.clone()));
    Ok(info)
}

#[derive(Deserialize)]
pub struct ReelPiece {
    pub path: String,
    pub in_s: f64,
    pub out_s: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReelExportRequest {
    /// The clips in reel order, each cut to its window.
    pub pieces: Vec<ReelPiece>,
    pub music_path: String,
    /// Where in the song the reel starts.
    pub music_start_s: f64,
    /// Output frame rate (the clips' own, at most 60).
    pub fps: Option<u32>,
    /// "best" | "high" | "standard" | "small", as in Edit.
    pub quality: String,
    pub dest_dir: String,
    pub name: String,
}

/// A reel as an Edit export: 1080×1920 filled (centre crop), SDR, the song
/// from `music_start_s` faded out over the last second, the name as typed.
fn reel_edit_request(
    clips: Vec<EditClip>,
    music: String,
    music_start_s: f64,
    fps: Option<u32>,
    quality: String,
    dest: String,
    name: String,
) -> EditExportRequest {
    EditExportRequest {
        clips,
        output_w: 1080,
        output_h: 1920,
        fit: "crop".into(),
        encoder: "auto".into(),
        quality: if quality.is_empty() { "high".into() } else { quality },
        adjustments: EditAdjustments { brightness: 0.0, contrast: 1.0, saturation: 1.0, warmth: 0.0, sharpen: 0.0, split_tone: 0.0 },
        music_path: Some(music),
        preserve_source_audio: false,
        destination: Some(dest),
        basename: Some(name),
        normalize: true,
        fps: fps.map(|f| f.clamp(1, 60)),
        keep_hdr: false,
        music_start_s: music_start_s.max(0.0),
        music_fade_s: 1.0,
        friendly_name: true,
        sounds: None,
        cap_bitrate: None,
    }
}

/// Export a reel: the pieces one after another, filling a 1080×1920 portrait
/// frame (landscape clips are cropped to their centre for now; choosing the
/// crop is a later step), SDR for Instagram, with the song from the chosen
/// point, faded out over the last second. Runs as job "reel-export" with its
/// own Stop, so it can't cancel (or be cancelled by) an Edit export.
#[tauri::command]
pub async fn reel_export(app: AppHandle, state: State<'_, AppState>, req: ReelExportRequest) -> Result<EditExportOutcome, String> {
    if req.pieces.is_empty() {
        return Err("Add some clips to the reel first.".into());
    }
    let mut clips = Vec::with_capacity(req.pieces.len());
    for p in &req.pieces {
        let src = validate_media_anywhere(&state, &p.path).map_err(|e| {
            if !Path::new(&p.path).exists() {
                format!("{} isn't there any more (was the card or drive removed?)", file_label(&p.path))
            } else {
                format!("{}: {e}", file_label(&p.path))
            }
        })?;
        if !matches!(media::classify(&src), Kind::Video) {
            return Err(format!("not a video: {}", file_label(&p.path)));
        }
        let len = p.out_s - p.in_s;
        if len.is_nan() || len < 0.05 {
            return Err(format!("{}: its part of the reel is empty", file_label(&p.path)));
        }
        clips.push(EditClip {
            path: src.to_string_lossy().to_string(),
            in_s: p.in_s.max(0.0),
            out_s: p.out_s,
            crop_x: 0.5,
            crop_y: 0.5,
            zoom: 1.0,
            adjustments: None,
            photo: None,
            gap: false,
            picture: None,
        });
    }
    let music = canonical_file(Path::new(&req.music_path)).map_err(|_| "The song isn't there any more. Choose it again.".to_string())?;
    if !is_audio_file(&music) {
        return Err("The song has to be an audio file.".into());
    }
    let dest = canonical_dir(Path::new(&req.dest_dir))
        .map_err(|_| "That folder isn't available (was the drive removed?). Pick another one.".to_string())?;
    if dest.components().any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(LIB_DIRNAME)) || within(&dest, &state.data_root) {
        return Err("choose a folder outside FoxCull's library".into());
    }
    if JOB_CANCELS.lock().contains_key("reel-export") {
        return Err("A reel is already exporting. Wait for it to finish, or stop it from the progress panel.".into());
    }
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let name = if req.name.trim().is_empty() { "Reel".to_string() } else { req.name.trim().to_string() };
    let edit = reel_edit_request(
        clips,
        music.to_string_lossy().to_string(),
        req.music_start_s,
        req.fps,
        req.quality.clone(),
        dest.to_string_lossy().to_string(),
        name.clone(),
    );
    let flag = job_token("reel-export");
    let label = format!("Exporting reel → {name}.mp4");
    let res = tauri::async_runtime::spawn_blocking({
        let flag = flag.clone();
        move || run_edit_export(app, &ffmpeg, edit, "reel-export", flag, Some(label))
    })
    .await
    .map_err(|e| e.to_string());
    job_finished("reel-export", &flag);
    res?
}

/// Does a path already exist? Used by the export dialog to warn that the chosen
/// name is taken (the export itself still auto-uniquifies, so nothing is ever
/// overwritten either way).
#[tauri::command]
pub fn path_exists(path: String) -> bool {
    Path::new(&path).exists()
}

#[tauri::command]
pub async fn edit_snapshot(
    app: AppHandle,
    state: State<'_, AppState>,
    mut req: EditSnapshotRequest,
) -> Result<String, String> {
    let src = validate_media_anywhere(&state, &req.path)?;
    let kind = media::classify(&src);
    if matches!(kind, Kind::Other) {
        return Err("not a video or a photo".into());
    }
    let cache_dir = state.cache_dir.lock().clone();
    req.path = src.to_string_lossy().to_string();
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let dest = snapshot_output_path(&req, &src);
    tauri::async_runtime::spawn_blocking(move || {
        if matches!(kind, Kind::Video) {
            export_snapshot(&ffmpeg, &req, &src, &dest)?;
        } else {
            req.time_s = 0.0;
            export_snapshot(&ffmpeg, &req, &thumbs::ensure(&cache_dir, &src, kind, thumbs::LOUPE_4K)?, &dest)?;
        }
        let out = dest.to_string_lossy().to_string();
        let _ = app.emit("media-output", out.clone());
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn video_proxy_cached(state: State<'_, AppState>, path: String) -> Option<String> {
    let cache_dir = state.cache_dir.lock().clone();
    let p = video::proxy_path(&cache_dir, Path::new(&path));
    p.exists().then(|| p.to_string_lossy().to_string())
}

/// Convert a clip the webview can't decode (HEVC without the OS codec) into a
/// cached H.264 preview via the bundled ffmpeg, reporting progress through the
/// activity indicator. One transcode runs at a time; the result is cached on
/// the drive so it's converted once, ever, per clip.
#[tauri::command]
pub async fn video_proxy(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<String, String> {
    let cache_dir = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone();
    let src = PathBuf::from(&path);
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "clip".into());
    let id = format!("proxy:{path}");
    let label = format!("Making {name} playable");
    tauri::async_runtime::spawn_blocking(move || {
        let tell = |frac: f64, state: &str, detail: Option<String>| {
            emit_job(&app, Activity { id: id.clone(), label: label.clone(), done: (frac * 100.0) as u64, total: 100, state: state.into(), detail, cancellable: state == "running", exact: Some(frac), ..Default::default() });
        };
        let stop = job_token(&id);
        let res = video::ensure_proxy(&cache_dir, ffmpeg.as_deref(), &src, &id, |frac| {
            tell(frac, "running", None);
            if stop.load(Ordering::SeqCst) {
                crate::procs::kill_job(&id);
            }
        });
        let stopped = stop.load(Ordering::SeqCst);
        job_finished(&id, &stop);
        match &res {
            Ok(_) => tell(1.0, "done", None),
            Err(_) if stopped => tell(0.0, "cancelled", None),
            Err(e) => tell(0.0, "error", Some(e.clone())),
        }
        res.map(|p| p.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct MoveRecord {
    pub from: String,
    pub to: String,
}

#[derive(Serialize)]
pub struct MoveOutcome {
    pub moved: usize,
    pub dest: String,
    pub files: Vec<MoveRecord>,
    pub failed: Vec<String>,
    pub errors: Vec<String>,
    /// The originals were kept (a copy, not a move).
    pub copied: bool,
    /// The destination is on another drive (so another catalog took the marks).
    pub cross_drive: bool,
    /// Stopped from the job centre; `files` lists what got through first.
    pub cancelled: bool,
    /// A drive that is full or gone ended it: what happened and what to do. The
    /// files that aren't in `files` weren't touched.
    pub stopped_by: Option<String>,
}

const TRANSFER_CANCELLED: &str = "transfer cancelled";

/// Copy one file in 8 MB chunks, reporting bytes as they land, keeping its
/// modified/created times (capture-date fallbacks and the catalog's
/// (mtime, size) caches depend on them), and checking the size at the end.
/// `durable` flushes it to the device first: a move deletes the original right
/// after, so "copied" must mean on the disk, not in a write cache. Any failure
/// or a cancel removes the partial copy.
fn copy_file_progress(
    src: &Path,
    dst: &Path,
    durable: bool,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), String> {
    use std::io::Read;
    let mut input = std::fs::File::open(src).map_err(|e| e.to_string())?;
    let meta = input.metadata().map_err(|e| e.to_string())?;
    // create_new: never write over a file that's already there, and only a
    // file this call created is ever cleaned up below.
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)
        .map_err(|e| e.to_string())?;
    let res = (|| -> Result<(), String> {
        let mut buf = vec![0u8; 8 << 20];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(TRANSFER_CANCELLED.into());
            }
            let n = match input.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.to_string()),
            };
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            on_bytes(n as u64);
        }
        // Before the times are set: this changes them. A move deletes the
        // original, so what can't come along keeps it where it is.
        if let (Err(what), true) = (crate::place::carry_extras(src, dst), durable) {
            return Err(format!("it has something attached that the other drive can't keep ({what}), so it stayed where it is"));
        }
        if durable {
            out.sync_all().map_err(|e| e.to_string())?;
        }
        let mut times = std::fs::FileTimes::new();
        if let Ok(m) = meta.modified() {
            times = times.set_modified(m);
        }
        if let Ok(a) = meta.accessed() {
            times = times.set_accessed(a);
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::macos::fs::FileTimesExt;
            if let Ok(c) = meta.created() {
                times = times.set_created(c);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTimesExt;
            if let Ok(c) = meta.created() {
                times = times.set_created(c);
            }
        }
        let _ = out.set_times(times);
        let len = out.metadata().map(|m| m.len()).map_err(|e| e.to_string())?;
        if len != meta.len() {
            return Err(format!("the copy came out at {len} bytes instead of {}", meta.len()));
        }
        Ok(())
    })();
    // Closed before any cleanup: Windows can't delete a file that's still open.
    drop(out);
    if res.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    res
}

/// Same volume = a move is a rename (instant) and a copy can be a clone.
fn same_volume(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let first = |p: &Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
        first(a).is_some() && first(a) == first(b)
    }
}

/// Never move files into FoxCull's own data or a place the folder tree hides
/// (another drive's `_FoxCull`, a Trash folder, `~/Library`, the OS folders):
/// the tree can't show those, so a drop there could only be a bug.
fn transfer_dest_allowed(state: &AppState, dest: &Path) -> Result<(), String> {
    if within(dest, &state.data_root) {
        return Err("that folder belongs to FoxCull".into());
    }
    match hidden_dest_component(dest) {
        Some(name) => Err(format!("FoxCull doesn't move files into “{name}”")),
        None => Ok(()),
    }
}

/// The first folder on the way to `dest` that the tree hides, if any. Checked
/// from the drive root down: `/Volumes` itself is hidden under `/` (it holds
/// the other drives), so the walk must start at the destination's own drive.
fn hidden_dest_component(dest: &Path) -> Option<String> {
    let droot = drive_root(&dest.to_string_lossy());
    let rest = dest.strip_prefix(&droot).unwrap_or(dest);
    let mut parent = droot.clone();
    for comp in rest.components() {
        if let Component::Normal(name) = comp {
            let name = name.to_string_lossy();
            if skip_dir(&parent, &name) || is_trash_dirname(&name) {
                return Some(name.to_string());
            }
            parent.push(name.as_ref());
        }
    }
    None
}

/// Where a move/copy goes and how. Built by `move_media_files`; kept apart
/// from Tauri so the transfer itself can be tested against real volumes.
struct TransferPlan {
    /// The drive the files are on, as it was when the job began.
    from: Drive,
    /// FoxCull's own folder there: nothing in it is ever moved.
    lib: Option<PathBuf>,
    dest_dir: PathBuf,
    /// That folder in the catalog of its drive.
    dest_key: String,
    /// The destination's drive: its catalog takes the records.
    to: Destination,
    copy_mode: bool,
    /// The name each file gets there, by its path; missing = the one it has.
    names: HashMap<String, String>,
}

enum Destination {
    SameDrive,
    Drive(Drive),
    /// Its catalog can't be opened or written to (root, why): only files without
    /// marks can go there.
    Closed(PathBuf, String),
}

impl TransferPlan {
    fn there(&self) -> There<'_> {
        match &self.to {
            Destination::SameDrive => There::Same,
            Destination::Drive(d) => There::Other(d),
            Destination::Closed(_, why) => There::Shut(why),
        }
    }
    fn dest_root(&self) -> &Path {
        match &self.to {
            Destination::SameDrive => &self.from.root,
            Destination::Drive(d) => &d.root,
            Destination::Closed(root, _) => root,
        }
    }
}

/// Move or copy the files of a plan, reporting progress through `emit` (the
/// caller fills in the job id). The bytes are copied to hidden files first; names,
/// marks and originals follow in batches (`moves.rs`).
fn transfer_files(plan: &TransferPlan, paths: Vec<String>, cancel: &AtomicBool, emit: &dyn Fn(Activity)) -> MoveOutcome {
    struct Src {
        path: PathBuf,
        key: String,
        /// A rename didn't do: its bytes have to be copied.
        copy: bool,
    }
    let d = &plan.from;
    let mut out = MoveOutcome {
        moved: 0,
        dest: plan.dest_dir.to_string_lossy().to_string(),
        files: Vec::new(),
        failed: Vec::new(),
        errors: Vec::new(),
        copied: plan.copy_mode,
        cross_drive: !matches!(plan.to, Destination::SameDrive),
        cancelled: false,
        stopped_by: None,
    };
    let mut seen = HashSet::new();
    let mut queue: std::collections::VecDeque<Src> = std::collections::VecDeque::new();
    for p in paths {
        match validate_active_media_file(&d.real, plan.lib.as_ref(), &p) {
            Ok(src) if !seen.insert(src.clone()) => {}
            Ok(src) if src.parent() == Some(plan.dest_dir.as_path()) && !plan.copy_mode => {
                out.failed.push(p);
                out.errors.push("already in that folder".into());
            }
            Ok(src) => queue.push_back(Src { key: drives::key_seen(&d.root, &d.real, Path::new(&p), Some(&src)), path: src, copy: plan.copy_mode }),
            Err(e) => {
                out.failed.push(p);
                out.errors.push(e);
            }
        }
    }
    // Videos before the clips that were made of them, so that these can be linked
    // to them where they go, in whichever batch that is.
    let clip_of: HashMap<String, String> = d.db.clip_sources().into_iter().collect();
    let sources: HashSet<&String> = clip_of.values().collect();
    let mut went: Vec<(String, String)> = Vec::new();
    if !clip_of.is_empty() {
        let depth = |key: &String| std::iter::successors(clip_of.get(key), |k| clip_of.get(*k)).take(9).count();
        queue.make_contiguous().sort_by_cached_key(|s| depth(&s.key));
    }
    // A move within one volume is a rename; everything else copies bytes.
    let renames = !plan.copy_mode && queue.front().is_some_and(|s| same_volume(&s.path, &plan.dest_dir));
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let mut total: u64 = if renames { 0 } else { queue.iter().map(|s| size(&s.path)).sum() };
    let n = queue.len();
    let mut done: u64 = 0;
    let mut last_emit = Instant::now() - std::time::Duration::from_secs(1);
    let report = |done: u64, total: u64, i: usize, name: &str, force: bool, last: &mut Instant| {
        if !force && last.elapsed().as_millis() < 150 {
            return;
        }
        *last = Instant::now();
        emit(Activity {
            id: String::new(),
            label: String::new(), // the frontend owns the title
            done,
            total,
            state: "running".into(),
            detail: Some(format!("{} of {n} · {name}", (i + 1).min(n))),
            unit: (total > 0).then_some("bytes"),
            cancellable: true,
            ..Default::default()
        });
    };
    let shown = |root: &Path, key: &str| drives::shown(root, key).to_string_lossy().to_string();
    // Files whose bytes are there (or needn't be copied), with their previews'
    // files, waiting for the rest of their batch.
    let mut ready: Vec<(Load, Vec<PathBuf>)> = Vec::new();
    let mut since = Instant::now();
    let mut i = 0usize;
    loop {
        let next = if out.stopped_by.is_some() || out.cancelled { None } else { queue.pop_front() };
        let full = ready.len() >= crate::moves::TOGETHER || (!ready.is_empty() && since.elapsed().as_secs() >= 2);
        if next.is_none() || full {
            // Their place, their marks, and then the originals. Those that are
            // here get it whatever happened to the others.
            let some = std::mem::take(&mut ready);
            let batch = |by_name: bool| some.iter().filter(|(l, _)| (l.ready == l.src) == by_name).map(|(l, _)| l.clone()).collect::<Vec<_>>();
            let (by_name, by_copy) = (batch(true), batch(false));
            let caches: HashMap<PathBuf, Vec<PathBuf>> = some.into_iter().map(|(l, c)| (l.src, c)).collect();
            let mut each: Vec<(Load, std::io::Result<crate::moves::Done>)> = Vec::new();
            for loads in [by_name, by_copy] {
                let there = plan.there();
                let res = if matches!(there, There::Same) && loads.iter().all(|l| l.ready == l.src) {
                    let items: Vec<Item> = loads.iter().map(|l| Item { src: l.src.clone(), key: l.key.clone(), dir: l.dir.clone(), dir_key: l.dir_key.clone(), name: l.name.clone() }).collect();
                    crate::moves::rename_batch(d, crate::moves::Kind::Move, false, &items, &crate::place::rename_new)
                } else {
                    crate::moves::carry_batch(d, &there, plan.copy_mode, &loads, &went).map(|c| {
                        if let Some(why) = c.note {
                            out.errors.push(format!("their stars, picks and tags couldn't go along: {why}"));
                        }
                        c.each
                    })
                };
                match res {
                    Ok(r) => each.extend(loads.iter().cloned().zip(r)),
                    Err(why) => {
                        crate::log::line(&format!("MOVE gave up with {} files at hand: {why}", loads.len()));
                        out.stopped_by.get_or_insert(format!("{why}."));
                    }
                }
                for l in loads.iter().filter(|l| l.ready != l.src) {
                    // One that has got its name isn't there any more.
                    let _ = std::fs::remove_file(&l.ready);
                    crate::procs::scratch_remove(&l.ready);
                }
            }
            for (l, r) in each {
                match r {
                    Ok(at) => {
                        if sources.contains(&l.key) {
                            went.push((l.key.clone(), at.key.clone()));
                        }
                        for c in caches.get(&l.src).into_iter().flatten() {
                            remove_cache_path(c);
                        }
                        out.moved += 1;
                        out.files.push(MoveRecord { from: shown(&d.root, &l.key), to: shown(plan.dest_root(), &at.key) });
                    }
                    // Not the volume we thought (a mount point inside a folder).
                    Err(e) if l.ready == l.src && crate::place::other_drive(&e) => {
                        total += size(&l.src);
                        queue.push_back(Src { path: l.src, key: l.key, copy: true });
                    }
                    Err(e) => {
                        out.failed.push(shown(&d.root, &l.key));
                        out.errors.push(if crate::place::in_use(&e) { in_use(&l.name, "move") } else { e.to_string() });
                    }
                }
            }
            if next.is_none() && (queue.is_empty() || out.stopped_by.is_some() || out.cancelled) {
                break;
            }
        }
        let Some(s) = next else { continue };
        if cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            continue;
        }
        let Some(name) = s.path.file_name() else { continue };
        let shown_name = name.to_string_lossy().to_string();
        report(done, total, i, &shown_name, true, &mut last_emit);
        let name = plan.names.get(&*s.path.to_string_lossy()).cloned().unwrap_or(shown_name.clone());
        let caches = if plan.copy_mode { Vec::new() } else { cache_files_for(&d.cache, &s.path.to_string_lossy()) };
        let mut load = Load { ready: s.path.clone(), src: s.path, key: s.key, dir: plan.dest_dir.clone(), dir_key: plan.dest_key.clone(), name };
        if ready.is_empty() {
            since = Instant::now();
        }
        if !renames || s.copy {
            // Copied under a hidden name and renamed into place only when it's
            // complete and checked, so a quit or crash mid-copy can't leave a
            // truncated file that looks like the real one.
            let part = plan.dest_dir.join(format!(".{}.{i}.foxcull-part", load.name));
            crate::procs::scratch_add(&part);
            let mut on_bytes = |b: u64| {
                done += b;
                report(done, total, i, &shown_name, false, &mut last_emit);
            };
            if let Err(e) = copy_file_progress(&load.src, &part, !plan.copy_mode, cancel, &mut on_bytes) {
                crate::procs::scratch_remove(&part);
                if e == TRANSFER_CANCELLED {
                    out.cancelled = true;
                    continue;
                }
                // Not this file but its drive: the others would fail alike.
                out.stopped_by = crate::jobs::drive_fault(&e, &load.src, &plan.dest_dir);
                if out.stopped_by.is_some() {
                    crate::log::line(&format!("MOVE gave up at {:?}: {e}", load.src));
                } else {
                    out.failed.push(shown(&d.root, &load.key));
                    out.errors.push(e);
                }
                i += 1;
                continue;
            }
            load.ready = part;
        }
        i += 1;
        ready.push((load, caches));
    }
    out
}

/// Move (or, with `copy`, copy) media into `dest`, like dragging in Finder or
/// Explorer, with the catalog following each file.
///
/// - Same drive: a rename, instant whatever the size. Marks move with it.
/// - Another drive (or `copy`): the bytes are copied in chunks with progress
///   in the job centre (`job` is its activity id), each copy is flushed and
///   size-checked, and only then is the original removed. The marks, tags,
///   trims and events go into the destination drive's own catalog, before that.
/// - The job centre's Stop ends it between chunks: the file in flight is
///   removed from the destination and everything before it stays done.
/// - The drive it began on is the one it works for, whichever is open meanwhile.
///
/// `async` + a blocking worker, so a thousand files never wedge the window.
#[tauri::command]
pub async fn move_media_files(
    app: AppHandle,
    paths: Vec<String>,
    dest: String,
    copy: Option<bool>,
    job: Option<String>,
    // The name each of `paths` gets there: taking a move back gives a file that
    // had to be called "a (2).jpg" its own name again.
    names: Option<Vec<String>>,
) -> Result<MoveOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _work = crate::procs::working();
        let copy = copy.unwrap_or(false);
        plan_transfer(&app, &paths, &dest, copy, names).map_or_else(
            |e| MoveOutcome {
                moved: 0,
                dest: dest.clone(),
                files: Vec::new(),
                failed: paths.clone(),
                errors: vec![e],
                copied: copy,
                cross_drive: false,
                cancelled: false,
                stopped_by: None,
            },
            |plan| transfer(&app, &plan, paths.clone(), job.unwrap_or_else(|| "move".into())),
        )
    })
    .await
    .map_err(|e| e.to_string())
}

fn plan_transfer(app: &AppHandle, paths: &[String], dest: &str, copy_mode: bool, names: Option<Vec<String>>) -> Result<TransferPlan, String> {
    let state = app.state::<AppState>();
    let from = crate::library::drive_of_files(app, paths)?;
    let lib = canonical_lib_dir(&from.lib);
    let dest_dir = canonical_dir(Path::new(dest))?;
    if lib.as_ref().is_some_and(|l| within(&dest_dir, l)) {
        return Err("refusing to use the app library folder as a destination".into());
    }
    transfer_dest_allowed(&state, &dest_dir)?;
    // Which catalog the destination belongs to: that of the drive it was chosen
    // on. On a Mac the boot volume's catalog covers everything under `/` except
    // `/Volumes/*`, so this — not "is it below the root" — is the test.
    let root = drives::root_of(dest).ok_or("that folder isn't on a drive FoxCull knows")?;
    let real = canonical_dir(&root)?;
    let dest_key = drives::key_seen(&root, &real, Path::new(dest), Some(&dest_dir));
    let to = if root == from.root {
        Destination::SameDrive
    } else {
        match crate::library::drive_at(&state.data_root, &root) {
            Ok(d) => Destination::Drive(d),
            Err(why) => Destination::Closed(root, why),
        }
    };
    let plain = |n: &str| !n.is_empty() && !n.contains(['/', '\\', ':']) && media::is_media(Path::new(n));
    let names = paths
        .iter()
        .zip(names.unwrap_or_default())
        .filter(|(_, n)| plain(n))
        .filter_map(|(p, n)| Some((canonical_file(Path::new(p)).ok()?.to_string_lossy().to_string(), n)))
        .collect();
    Ok(TransferPlan { from, lib, dest_dir, dest_key, to, copy_mode, names })
}

fn transfer(app: &AppHandle, plan: &TransferPlan, paths: Vec<String>, job: String) -> MoveOutcome {
    let cancel = job_token(&job);
    // Called every 8 MB, and before each file: the place to wait when paused.
    let emit = |a: Activity| {
        emit_job(app, Activity { id: job.clone(), ..a });
        crate::procs::hold(&job, &cancel);
    };
    let out = transfer_files(plan, paths, &cancel, &emit);
    job_finished(&job, &cancel);
    crate::procs::set_paused(&job, false);
    crate::library::reread_catalog(app);
    crate::log::line(&format!(
        "MOVE {} n={} failed={} cross_drive={} cancelled={} dest={:?}{}",
        if plan.copy_mode { "copy" } else { "move" },
        out.moved,
        out.failed.len(),
        out.cross_drive,
        out.cancelled,
        out.dest,
        out.stopped_by.as_ref().map(|w| format!(" stopped: {w}")).unwrap_or_default()
    ));
    if !plan.copy_mode {
        crate::films::moved(app, out.files.iter().map(|f| (f.from.clone(), f.to.clone())).collect());
    }
    out
}

// ── folder management (Lightroom-style: the app owns the moves) ─────────────

/// Create `name` as a direct child of `parent` and return its absolute path.
/// Restricted to the active library (never the `_FoxCull` folder), and the name
/// must be a single plain segment — no separators, no `..`, no drive prefix —
/// so a typed name can never escape the folder the user right-clicked.
#[tauri::command]
pub fn create_folder(
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> Result<String, String> {
    let trimmed = name.trim().trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() {
        return Err("folder name is empty".into());
    }
    if trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(r#"a folder name cannot contain \ / : * ? " < > |"#.into());
    }
    if has_unsafe_components(Path::new(&trimmed)) || trimmed == ".." || trimmed == "." {
        return Err("invalid folder name".into());
    }
    let root_state = state.root.lock().clone();
    let root = canonical_active_root(&root_state)?;
    let lib = canonical_lib_dir(&state.lib_dir.lock().clone());
    let parent_dir = validate_active_dir(&root, lib.as_ref(), &parent)?;
    let target = parent_dir.join(&trimmed);
    if target.exists() {
        return Err(format!("\"{trimmed}\" already exists here"));
    }
    std::fs::create_dir(&target).map_err(|e| format!("could not create folder: {e}"))?;
    Ok(target.to_string_lossy().to_string())
}

// ── catalog integrity: find, flag and relink moved/renamed files ────────────

#[derive(Serialize)]
pub struct ScanReport {
    /// Rel-paths carrying user metadata that were checked.
    pub tracked: usize,
    /// How many of those were absent from disk when the scan began.
    pub missing: usize,
    /// Absences the scan resolved by itself (folder moved, file renamed away).
    pub relinked: usize,
    /// Still unresolved — these are the "?" items the user can relink by hand.
    pub still_missing: usize,
    /// Media files walked while hunting for relink candidates (0 = no walk was
    /// needed because nothing was missing — the fast, common path).
    pub scanned_files: usize,
    pub elapsed_ms: u64,
    /// Those it resolved: old path, new path, as the library shows them.
    pub moved: Vec<(String, String)>,
}

fn rel_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Verify every metadata-carrying catalog entry still points at a real file and,
/// when it doesn't, try to find where the file went (`relink::scan`) — the
/// guarantee that makes moving photos outside FoxCull survivable.
#[tauri::command]
pub async fn catalog_scan(app: AppHandle, relink: bool) -> Result<ScanReport, String> {
    tauri::async_runtime::spawn_blocking(move || crate::relink::scan(&app, relink)).await.map_err(|e| e.to_string())?
}

/// Every unresolved "?" entry, so the UI can offer a relink list.
#[tauri::command]
pub fn list_missing(catalog: State<'_, Catalog>) -> Vec<String> {
    catalog.missing_under("")
}

/// Point one missing catalog entry at the file the user picked. Refused when that
/// one has marks of its own.
#[tauri::command(async)]
pub fn relink_missing(app: AppHandle, rel: String, path: String) -> Result<String, String> {
    let d = crate::library::drive(&app)?;
    let lib = canonical_lib_dir(&d.lib);
    let target = validate_active_media_file(&d.real, lib.as_ref(), &path)?;
    let to = drives::key_seen(&d.root, &d.real, Path::new(&path), Some(&target));
    crate::relink::one(&app, &d, &rel, &to)?;
    Ok(to)
}

#[derive(Serialize)]
pub struct RelinkOutcome {
    pub relinked: usize,
    pub unresolved: Vec<String>,
    /// Old path, new path.
    pub moved: Vec<(String, String)>,
}

/// Relink every missing entry that used to live under `rel_dir` by looking for
/// each one inside `new_dir` — the "I know where that folder went" action. The
/// sub-path below `rel_dir` is preserved first (a whole tree that moved), with a
/// flat filename match in `new_dir` as the fallback.
#[tauri::command(async)]
pub fn relink_folder(
    app: AppHandle,
    // Invoked from JS as `relDir` / `newDir` — Tauri 2 camelCases argument
    // lookup (see the note in src/lib/api.ts).
    rel_dir: String,
    new_dir: String,
) -> Result<RelinkOutcome, String> {
    let d = crate::library::drive(&app)?;
    let lib = canonical_lib_dir(&d.lib);
    let dest = validate_active_dir(&d.real, lib.as_ref(), &new_dir)?;
    let dest_rel = drives::key_seen(&d.root, &d.real, Path::new(&new_dir), Some(&dest));
    let (done, unresolved) = crate::relink::folder(&app, &d, &rel_dir, &dest, &dest_rel)?;
    Ok(RelinkOutcome { relinked: done.len(), unresolved, moved: crate::relink::shown_pairs(&d, &done) })
}

/// Drop the metadata for entries the user confirms are gone for good. This is
/// the ONLY path that deletes marks for a missing file — a scan never does. How
/// many were: a file that is there again keeps its marks.
#[tauri::command(async)]
pub fn forget_missing(app: AppHandle, rels: Vec<String>) -> Result<usize, String> {
    let d = crate::library::drive(&app)?;
    let gone = {
        let _hold = crate::moves::files();
        d.same_as_before()?;
        crate::relink::forget_gone(&d.db, &d.real, &rels)?
    };
    if crate::faces::cmds::on(&d.root) {
        crate::faces::cmds::forgotten(&gone);
    }
    crate::library::reread_catalog(&app);
    Ok(gone.len())
}

// ── events (virtual collections spanning folders) ───────────────────────────

#[tauri::command]
pub fn list_events(catalog: State<'_, Catalog>) -> Vec<crate::catalog::EventInfo> {
    // Sweep before listing: `forget` and a bulk removal can both empty an event,
    // and an event with no photos should be as gone as an unused tag.
    catalog.prune_empty_events();
    catalog.list_events()
}

#[tauri::command(async)]
pub fn create_event(catalog: State<'_, Catalog>, name: String) -> Result<i64, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("event name is empty".into());
    }
    catalog.create_event(&name).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn rename_event(catalog: State<'_, Catalog>, id: i64, name: String) -> Result<(), String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("event name is empty".into());
    }
    catalog.rename_event(id, &name).map_err(|e| e.to_string())
}

/// Delete the event itself. Member files are untouched — an event is metadata
/// about photos, never a container that owns them.
#[tauri::command(async)]
pub fn delete_event(catalog: State<'_, Catalog>, id: i64) {
    catalog.delete_event(id);
}

#[tauri::command(async)]
pub fn add_to_event(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    id: i64,
    paths: Vec<String>,
) -> Result<(), String> {
    marking(&state, &paths, |rels| catalog.add_to_event(id, rels))
}

#[tauri::command(async)]
pub fn remove_from_event(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    id: i64,
    paths: Vec<String>,
) -> Result<(), String> {
    marking(&state, &paths, |rels| catalog.remove_from_event(id, rels))
}

/// Choose the shot that fronts an event's block in the grid ("album art").
/// `path = None` reverts to "let the grid pick the first member".
#[tauri::command(async)]
pub fn set_event_cover(
    state: State<'_, AppState>,
    catalog: State<'_, Catalog>,
    id: i64,
    path: Option<String>,
) -> Result<(), String> {
    marking(&state, &path.into_iter().collect::<Vec<_>>(), |rels| catalog.set_event_cover(id, rels.first().map(String::as_str)))
}

/// Absolute paths of every file currently flagged `reject`, across the whole
/// catalog — the input to the delete sweep.
#[tauri::command]
pub fn list_rejected(state: State<'_, AppState>, catalog: State<'_, Catalog>) -> Vec<String> {
    let root = state.root.lock().clone();
    catalog
        .list_by_flag("reject")
        .into_iter()
        .map(|rel| match &root {
            Some(r) => r.join(&rel).to_string_lossy().to_string(),
            None => rel,
        })
        .collect()
}

/// Every cache file FoxCull may have generated for `src` (grid thumb, loupe
/// preview, video poster). Computed while the original still exists so the
/// content-hashed keys resolve, then removed after the file is disposed — so the
/// cache never accumulates orphaned "ghost" thumbnails.
fn cache_files_for(cache_dir: &Path, src: &str) -> Vec<PathBuf> {
    let p = Path::new(src);
    let mut out = Vec::new();
    for max in thumbs::TIERS {
        if let Some(cp) = thumbs::cache_path(cache_dir, p, max) {
            out.push(cp);
        }
    }
    if let Some(d) = crate::developed::of(p) {
        out.extend(thumbs::TIERS.iter().filter_map(|max| thumbs::developed_path(cache_dir, p, *max, &d)));
    }
    out.extend(thumbs::retired_paths(cache_dir, p));
    out.push(video::poster_path(cache_dir, p));
    out.push(video::poster_hires_path(cache_dir, p));
    // Filmstrip sprite + its geometry sidecar, so a deleted clip leaves no orphan.
    let strip = video::filmstrip_path(cache_dir, p);
    out.push(strip.with_extension("json"));
    out.push(strip);
    let scrub = video::scrubstrip_path(cache_dir, p);
    out.push(scrub.with_extension("json"));
    out.push(scrub);
    // H.264 playback proxy (HEVC-without-codec machines) — can be sizable.
    out.push(video::proxy_path(cache_dir, p));
    // Range strips (the Reel window's segments): the files, then their folder
    // last, so removing the list in order leaves nothing behind.
    let ranges = video::range_strip_dir(cache_dir, p);
    if let Ok(rd) = std::fs::read_dir(&ranges) {
        out.extend(rd.flatten().map(|e| e.path()));
        out.push(ranges);
    }
    out
}

/// Remove one of `cache_files_for`'s paths (a file, or an emptied folder).
fn remove_cache_path(p: &Path) {
    if std::fs::remove_file(p).is_err() {
        let _ = std::fs::remove_dir(p);
    }
}

/// Volume/drive root of an absolute path: `C:\` on Windows; `/Volumes/<name>`
/// (or `/`) on macOS/Linux. Also the library root for catalog keys, and the base
/// the recycle folder mirrors structure from
/// (`C:\…\alpha\beta\x.jpg` → `<recycle>\alpha\beta\x.jpg`).
///
/// For showing and comparing. Whatever writes to a catalog asks
/// `drives::root_of`, which says so when it doesn't know.
fn drive_root(path: &str) -> PathBuf {
    drives::root_of(path).unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

/// How a file gets into the Trash. The Trash folder is ALWAYS on the same volume
/// as the file (it lives at `<drive-root>/FoxCull Trash`), so this is a
/// metadata-only move that's instant even for a 17 GB clip — and a failure means
/// the file is *locked* (a preview or playback still holds it open) or
/// permission-denied. An old version then fell back to a copy, which on a huge
/// locked file copied gigabytes and failed the remove anyway, the exact path
/// that made deleting a big in-use HEVC clip hang the app.
fn into_the_trash(src: &Path, to: &Path) -> std::io::Result<()> {
    crate::place::rename_new(src, to).or_else(|e| {
        // A read-only attribute denies the move exactly like an ACL does, but is
        // ours to clear — do that once and retry before blaming the user.
        if is_permission_denied(&e) && clear_readonly(src) {
            return crate::place::rename_new(src, to);
        }
        Err(e)
    })
}

fn is_permission_denied(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::PermissionDenied
}

/// Drop the read-only attribute so a retry can proceed. Returns whether anything
/// changed (false = it wasn't read-only, so the denial is a real ACL problem).
pub(crate) fn clear_readonly(src: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(src) else {
        return false;
    };
    let mut perms = meta.permissions();
    if !perms.readonly() {
        return false;
    }
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(src, perms).is_ok()
}

/// Explain a failed dispose in terms the user can act on.
///
/// The previous version called EVERY failure "file is in use", which sent the
/// owner hunting a phantom lock when the real cause was an ACL: media copied to
/// a data drive BEFORE a Windows reinstall carries the old installation's SID,
/// so the new account inherits no delete right. The tell is that Explorer also
/// refuses — "File Access Denied · You'll need to provide administrator
/// permission to delete this file" — while playback works fine, because reading
/// is allowed and only the directory write is not. A sharing violation and a
/// permission denial need opposite responses from the user, so name them apart.
fn describe_move_failure(src: &Path, e: &std::io::Error) -> String {
    let name = src
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if crate::place::in_use(e) {
        return in_use(&name, "delete");
    }
    if is_permission_denied(e) {
        return format!(
            "{name}: Windows denied permission to move this file. Its folder's security settings don't grant your account delete rights — Explorer asks for administrator permission on it too. This usually means the files predate a Windows reinstall. Take ownership of the folder once (Properties → Security → Advanced → Change owner, apply to contents) and it will delete normally."
        );
    }
    format!("{name}: could not be moved to Trash ({e})")
}

/// Dispose of rejected files. `mode` = "recycle" (OS Recycle Bin / Trash) or
/// "folder" (move into the active drive's `_FoxCull/recycle`, tracked by the
/// in-app Trash so it can be previewed, restored or purged). Drops catalog
/// decision rows for disposed files; records folder-mode deletes in `trash`.
///
/// ASYNC deliberately: synchronous commands run on the main thread, and this one
/// touches the filesystem per file — when a huge in-use clip made the old
/// copy-fallback grind for minutes, the whole window went "not responding".
/// Async keeps the UI alive no matter how slow a dispose turns out to be.
#[tauri::command]
pub async fn dispose_rejected(app: AppHandle, paths: Vec<String>, mode: String) -> Result<TrashOutcome, String> {
    let handle = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || dispose(&handle, paths, &mode)).await.map_err(|e| e.to_string());
    crate::library::read_removed_soon(&app, 1);
    out
}

fn dispose(app: &AppHandle, paths: Vec<String>, mode: &str) -> TrashOutcome {
    let drive = match crate::library::drive(app) {
        Ok(d) => d,
        Err(e) => return TrashOutcome { deleted: 0, failed: paths, errors: vec![e], trashed: Vec::new(), cancelled: false },
    };
    let lib = canonical_lib_dir(&drive.lib);
    let folder = mode == "folder";
    let at = now();
    let many = format!("{} file{}", paths.len(), if paths.len() == 1 { "" } else { "s" });
    // Into the Recycle Bin nothing can be followed, so those are read first.
    let total: u64 = if folder {
        paths.len() as u64
    } else {
        paths.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum()
    };
    let progress = crate::library::Progress::new(app, "trash-delete", format!("Deleting {many}"), if folder { None } else { Some("bytes") }, 500).stoppable();
    let mut done = 0u64;
    let mut out = TrashOutcome { deleted: 0, failed: Vec::new(), errors: Vec::new(), trashed: Vec::new(), cancelled: false };
    // The Trash is made when the first file goes there.
    if folder {
        let _ = std::fs::create_dir_all(&drive.recycle);
    }
    // Little by little, each with a note of where it was: whatever happens to the
    // app or the drive, no file is in the Trash that nobody knows about.
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut at_hand = 0usize; // the first of `paths` in this batch
    'all: for some in paths.chunks(crate::moves::TOGETHER) {
        let next = at_hand + some.len();
        let mut batch: Vec<(&String, Item, Vec<PathBuf>)> = Vec::new();
        for (i, p) in some.iter().enumerate() {
            if progress.stopped() {
                out.cancelled = true;
                break;
            }
            let src = match validate_active_media_file(&drive.real, lib.as_ref(), p) {
                Ok(src) => src,
                Err(e) => {
                    out.failed.push(p.clone());
                    out.errors.push(e);
                    continue;
                }
            };
            if !seen.insert(src.clone()) {
                continue;
            }
            let key = drives::key_seen(&drive.root, &drive.real, Path::new(p), Some(&src));
            // Compute the cache files NOW, while the original still exists (the keys
            // hash its metadata) — we remove them only after a successful dispose.
            let caches = cache_files_for(&drive.cache, &src.to_string_lossy());
            if folder {
                done += 1;
                progress.at(done, total);
                // FLAT: the Trash is somewhere the user browses, and where each
                // file came from is in the catalog and in the index beside them.
                let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                batch.push((p, Item { src, key, dir: drive.recycle.clone(), dir_key: String::new(), name }, caches));
                continue;
            }
            let row = crate::removed::note(&src, key.clone(), at, &mut |n| {
                done += n;
                progress.at(done, total);
            });
            let gone = {
                let _hold = crate::moves::files();
                drive.same_as_before().and_then(|_| trash::delete(&src).map_err(|e| e.to_string())).map(|_| {
                    let _ = drive.db.add_removed(&[row]);
                    let _ = drive.db.forget(&[key.clone()]);
                    if crate::faces::cmds::on(&drive.root) {
                        crate::faces::cmds::forgotten(&[key]);
                    }
                })
            };
            match gone {
                Ok(()) => {
                    out.deleted += 1;
                    caches.iter().for_each(|c| remove_cache_path(c));
                }
                Err(e) => {
                    out.failed.push(p.clone());
                    if let Some(why) = crate::jobs::drive_fault(&e, &src, &drive.recycle) {
                        // The rest wasn't touched: say so, or they'd leave the grid.
                        out.failed.extend(paths[at_hand + i + 1..].iter().cloned());
                        out.errors = vec![why];
                        break 'all;
                    }
                    out.errors.push(e);
                }
            }
        }
        let items: Vec<Item> = batch.iter().map(|b| b.1.clone()).collect();
        match crate::moves::rename_batch(&drive, crate::moves::Kind::Trash, false, &items, &into_the_trash) {
            Ok(each) => {
                for ((p, item, caches), r) in batch.into_iter().zip(each) {
                    match r {
                        Ok(to) => {
                            out.deleted += 1;
                            out.trashed.push(to.key);
                            caches.iter().for_each(|c| remove_cache_path(c));
                        }
                        Err(e) => {
                            out.failed.push(p.clone());
                            out.errors.push(crate::jobs::drive_fault(&e.to_string(), &item.src, &drive.recycle).unwrap_or_else(|| describe_move_failure(&item.src, &e)));
                        }
                    }
                }
            }
            Err(why) => {
                out.failed.extend(batch.iter().map(|b| b.0.clone()));
                out.failed.extend(paths[next..].iter().cloned());
                out.errors = vec![format!("{why}. These files are where they were.")];
                break;
            }
        }
        if out.cancelled {
            break;
        }
        at_hand = next;
    }
    if !out.trashed.is_empty() {
        crate::trash_can::write_index(&drive.recycle, &drive.db);
    }
    crate::library::reread_catalog(app);
    let n = out.deleted;
    if out.cancelled {
        progress.end_with("cancelled", None, Some(if n == 0 { "Nothing was deleted".into() } else { format!("{n} of {} were deleted before that", paths.len()) }));
    } else if let Some(why) = out.errors.first() {
        progress.end_with("error", Some(format!("{} of {} files couldn't be deleted", paths.len() - n, paths.len())), Some(why.clone()));
    } else {
        progress.end_with("done", Some(format!("Deleted {n} file{}", if n == 1 { "" } else { "s" })), None);
    }
    out
}

// ── in-app Trash (per-drive recycle folder) ─────────────────────────────────

#[derive(Serialize)]
pub struct TrashItem {
    pub stored: String,
    pub orig: String,
    /// Absolute path of the file in the recycle dir (for the thumbnail/preview).
    pub path: String,
    pub name: String,
    pub kind: String,
    pub ext: String,
    pub deleted_at: i64,
}

/// Everything in the active drive's Trash, most recently rejected first. Files
/// that got there with no row are taken in, so nothing sits there unseen (that is
/// how an 18 GB merged clip went unaccounted for once), and rows whose file has
/// vanished (emptied outside the app) are dropped (`trash_can.rs`).
#[tauri::command]
pub async fn list_trash(app: AppHandle) -> Result<Vec<TrashItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let d = crate::library::drive(&app)?;
        let item = |(r, path): (crate::catalog::TrashRow, PathBuf)| TrashItem {
            kind: media::classify(&path).as_str().to_string(),
            ext: media::ext_lower(&path),
            path: path.to_string_lossy().to_string(),
            stored: r.stored,
            orig: r.orig,
            name: r.name,
            deleted_at: r.deleted_at,
        };
        Ok(crate::trash_can::list(&d.db, &d.recycle).into_iter().map(item).collect())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct RestoreOutcome {
    pub restored: usize,
    pub failed: Vec<String>,
    /// Why the first of them couldn't be.
    pub why: Option<String>,
    /// Stopped half way: the rest is still in the Trash.
    pub cancelled: bool,
}

/// Move trashed files back to their original location on the drive, under the
/// next free name if something now occupies it. Removes restored trash rows.
///
/// Their stars, tags, events and cuts come back with them; the reject only with
/// `undo` (Ctrl+Z after a delete), which puts everything back as it was.
#[tauri::command]
pub async fn restore_trash(app: AppHandle, stored: Vec<String>, undo: Option<bool>) -> Result<RestoreOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || restore(&app, stored, undo.unwrap_or(false))).await.map_err(|e| e.to_string())
}

fn restore(app: &AppHandle, stored: Vec<String>, undo: bool) -> RestoreOutcome {
    let mut out = RestoreOutcome { restored: 0, failed: Vec::new(), why: None, cancelled: false };
    let d = match crate::library::drive(app) {
        Ok(d) => d,
        Err(why) => return RestoreOutcome { failed: stored, why: Some(why), ..out },
    };
    let orig_of: HashMap<String, String> = match d.db.trash_rows() {
        Ok(rows) => rows.into_iter().map(|r| (r.stored, r.orig)).collect(),
        Err(e) => return RestoreOutcome { failed: stored, why: Some(crate::away::said(&d.root, &e.to_string())), ..out },
    };
    let progress = crate::library::Progress::new(app, "trash-restore", format!("Restoring {} file{}", stored.len(), if stored.len() == 1 { "" } else { "s" }), None, 500).stoppable();
    let mut asked = 0usize;
    for some in stored.chunks(crate::moves::TOGETHER) {
        let mut items: Vec<Item> = Vec::new();
        for s in some {
            if progress.stopped() {
                out.cancelled = true;
                break;
            }
            progress.at(asked as u64, stored.len() as u64);
            asked += 1;
            let item = || -> Result<Item, String> {
                let orig = orig_of.get(s).ok_or("nobody knows where it was")?;
                let src = safe_recycle_child(&d.recycle, s)?;
                let to = restore_target(&d.real, orig)?;
                let dir = to.parent().ok_or("invalid restore target")?.to_path_buf();
                // Its folder may be spelled differently by now.
                Ok(Item { src, key: s.clone(), dir_key: drives::key(&d.root, &d.real, &dir), dir, name: rel_name(orig).to_string() })
            };
            match item() {
                Ok(item) => items.push(item),
                Err(why) => {
                    out.failed.push(s.clone());
                    out.why.get_or_insert(why);
                }
            }
        }
        match crate::moves::rename_batch(&d, crate::moves::Kind::Back, undo, &items, &out_of_the_trash) {
            Ok(each) => {
                for (item, r) in items.into_iter().zip(each) {
                    match r {
                        Ok(_) => out.restored += 1,
                        Err(e) => {
                            let why = crate::jobs::drive_fault(&e.to_string(), &item.src, &item.dir).unwrap_or_else(|| restore_failure(&item.name, &e));
                            out.failed.push(item.key);
                            out.why.get_or_insert(why);
                        }
                    }
                }
            }
            Err(why) => {
                out.failed.extend(items.into_iter().map(|i| i.key));
                out.failed.extend(stored[asked..].iter().cloned());
                out.why = Some(format!("{why}."));
                break;
            }
        }
        if out.cancelled {
            break;
        }
    }
    crate::library::reread_catalog(app);
    crate::trash_can::write_index(&d.recycle, &d.db);
    if let Some(why) = &out.why {
        crate::log::line(&format!("RESTORE {} of {} stayed in the Trash: {why}", out.failed.len(), stored.len()));
    }
    let said = format!("Restored {} file{}", out.restored, if out.restored == 1 { "" } else { "s" });
    progress.end_with(if out.cancelled { "cancelled" } else { "done" }, (!out.cancelled).then_some(said.clone()), out.cancelled.then_some(said));
    out
}

/// Out of the Trash: a rename. Only where the Trash had to be on another drive
/// (one that couldn't be written to) are the bytes copied, whole and checked
/// before the file gets its name.
fn out_of_the_trash(from: &Path, to: &Path) -> std::io::Result<()> {
    crate::place::rename_new(from, to).or_else(|e| {
        if !crate::place::other_drive(&e) {
            return Err(e);
        }
        let part = to.with_file_name(format!(".{}.foxcull-part", to.file_name().unwrap_or_default().to_string_lossy()));
        crate::procs::scratch_add(&part);
        let copied = copy_file_progress(from, &part, true, &AtomicBool::new(false), &mut |_| {}).map_err(std::io::Error::other);
        let placed = copied.and_then(|_| crate::place::rename_new(&part, to));
        if placed.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        crate::procs::scratch_remove(&part);
        placed?;
        // It must not be at both places: a second restore would make a "(2)".
        std::fs::remove_file(from).inspect_err(|_| drop(std::fs::remove_file(to)))
    })
}

fn in_use(name: &str, what: &str) -> String {
    format!("{name} is open in another program. Close it there, then {what} it again.")
}

fn restore_failure(name: &str, e: &std::io::Error) -> String {
    match e.kind() {
        _ if crate::place::in_use(e) => in_use(name, "restore"),
        std::io::ErrorKind::NotFound => format!("{name} isn't in the Trash any more."),
        _ => format!("{name} couldn't be moved back ({e})."),
    }
}

/// Permanently delete trashed files (and their cached thumbs/posters). Returns
/// the number removed.
#[tauri::command]
pub async fn purge_trash(app: AppHandle, stored: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || purge(&app, stored)).await.map_err(|e| e.to_string())
}

fn purge(app: &AppHandle, stored: Vec<String>) -> usize {
    let Ok(d) = crate::library::drive(app) else {
        return 0;
    };
    // Last chance to note what they were for the Google Photos list.
    let progress = crate::library::Progress::new(app, "trash-purge", format!("Emptying {} file{} from the Trash", stored.len(), if stored.len() == 1 { "" } else { "s" }), Some("bytes"), 500).stoppable();
    crate::removed::finish(&d.db, &d.recycle, Some(&stored.iter().cloned().collect()), &|done, total| {
        progress.at(done, total);
        progress.stopped()
    });
    let mut n = 0usize;
    for some in stored.chunks(crate::moves::TOGETHER) {
        // (Asked before the lock is taken: a pause waits in there.)
        if progress.stopped() {
            break;
        }
        let _hold = crate::moves::files();
        // (On a drive that went, every file looks as if it were gone already.)
        if !d.recycle.is_dir() || d.same_as_before().is_err() {
            break;
        }
        // Asked for each batch: what was restored meanwhile isn't in the Trash.
        let Ok(rows) = d.db.trash_rows() else { break };
        let known: HashSet<String> = rows.into_iter().map(|r| r.stored).collect();
        let mut done = Vec::new();
        for s in some.iter().filter(|s| known.contains(*s)) {
            let Ok(p) = safe_recycle_child(&d.recycle, s) else { continue };
            let caches = cache_files_for(&d.cache, &p.to_string_lossy());
            if std::fs::remove_file(&p).is_ok() || (!p.exists() && d.recycle.is_dir()) {
                done.push(s.clone());
                caches.iter().for_each(|c| remove_cache_path(c));
            }
        }
        n += done.len();
        if let Err(e) = d.db.purged(&done) {
            // The rows of files that aren't there go when the Trash is opened.
            crate::log::line(&format!("TRASH emptied {} files, their rows stay for now: {e}", done.len()));
        }
    }
    crate::trash_can::write_index(&d.recycle, &d.db);
    if n < stored.len() && progress.stopped() {
        progress.end_with("cancelled", None, Some(format!("{n} of {} were deleted before that", stored.len())));
    } else {
        progress.end();
    }
    n
}

/// Where the active library lives (catalog + cache + recycle), and whether it's
/// on the drive or an app-data fallback.
#[tauri::command]
pub fn library_info(state: State<'_, AppState>) -> LibraryInfo {
    let dir = state.lib_dir.lock().clone();
    let catalog = state.catalog_path.lock().clone();
    let recycle = state.recycle_dir.lock().clone();
    let root = state.root.lock().clone();
    let writable = root.as_ref().map(|r| is_writable(r)).unwrap_or(false);
    let on_drive = !dir.starts_with(&state.data_root);
    LibraryInfo {
        root: root
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or_default(),
        dir: dir.to_string_lossy().to_string(),
        catalog: catalog.to_string_lossy().to_string(),
        recycle: recycle.to_string_lossy().to_string(),
        on_drive,
        writable,
        marks: marks_go(on_drive, &catalog),
        left_here: crate::away::left_here(),
    }
}

/// How much the active drive's preview cache (`_FoxCull/thumbs`: thumbnails,
/// Focus previews, posters, filmstrips, proxies) takes on disk. Settings shows
/// it beside "Build previews"; everything in there is rebuilt on demand.
#[derive(Serialize)]
pub struct CacheUsage {
    pub dir: String,
    pub bytes: u64,
    pub files: u64,
}

#[tauri::command]
pub async fn cache_usage(state: State<'_, AppState>) -> Result<CacheUsage, String> {
    let dir = state.cache_dir.lock().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (mut bytes, mut files) = (0u64, 0u64);
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    stack.push(e.path());
                } else if ft.is_file() {
                    if let Ok(m) = e.metadata() {
                        bytes += m.len();
                        files += 1;
                    }
                }
            }
        }
        CacheUsage { dir: dir.to_string_lossy().into_owned(), bytes, files }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Reveal a file in the OS file manager (Explorer / Finder), selected.
#[tauri::command]
pub fn reveal(app: AppHandle, path: String) -> Result<(), String> {
    // Windows: drive Explorer directly with `/select,` so the file lands
    // SELECTED in its folder. The opener plugin's reveal reuses an already-open
    // Explorer window on that folder and then leaves nothing highlighted, so
    // "Show in Explorer" on one shot out of six hundred dropped you in the
    // folder with no idea which one it meant. Directories still just open.
    #[cfg(windows)]
    {
        let p = Path::new(&path);
        if p.is_file() {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // explorer.exe parses its OWN command line and splits `/select,…` on
            // spaces, so an unquoted path with a space silently loses everything
            // after it and Explorer falls back to opening Documents. That is
            // exactly what "Show in Explorer" did on
            // `P:\All media MASTER\Pics\2010\…` — it looked like the external
            // drive was unsupported; the real trigger was the space in the
            // folder name, and it would have failed identically on any drive.
            //
            // The path therefore has to be quoted INSIDE the single `/select,`
            // token. `raw_arg` is required to do that: `arg()` applies Rust's
            // own MSVC-style quoting on top, producing a doubly-quoted token
            // Explorer rejects the same way. Backslashes are forced because
            // Explorer will not accept a forward-slash path here.
            let native = p.to_string_lossy().replace('/', "\\");
            return std::process::Command::new("explorer.exe")
                .raw_arg(format!("/select,\"{native}\""))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                // explorer.exe exits non-zero even when it worked, so only the
                // spawn itself is worth checking.
                .map(|_| ())
                .map_err(|e| e.to_string());
        }
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|e| e.to_string())
}

/// Open a file in the user's default application (e.g. a system video player for
/// HEVC clips the webview can't decode — the Osmo Pocket 3 footage).
#[tauri::command]
pub fn open_external(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Whether `dir` is writable — used to detect a read-only mount (e.g. NTFS on
/// macOS) so the UI can disable the delete sweep with an explanation.
#[tauri::command]
pub fn folder_writable(state: State<'_, AppState>, dir: String) -> bool {
    let root = match canonical_active_root(&state.root.lock().clone()) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let lib = canonical_lib_dir(&state.lib_dir.lock().clone());
    let dir = match validate_active_dir(&root, lib.as_ref(), &dir) {
        Ok(d) => d,
        Err(_) => return false,
    };
    let probe = dir.join(".foxcull_write_test.tmp");
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}
