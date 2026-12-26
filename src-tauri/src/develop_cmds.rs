//! The Develop commands: settings in and out of the catalog, Auto for many photos,
//! and the live preview. `docs/design/develop.md` is the contract for the UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use parking_lot::{Condvar, Mutex};
use rayon::prelude::*;
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager};

use crate::catalog::Catalog;
use crate::commands::{emit_job, job_finished, job_token, Activity, AppState};
use crate::develop::{self, Channels, Develop, Picture};
use crate::frame::Frame;
use crate::raw_decode::{Opened, Size};
use crate::{auto, looks, photo, thumbs};

// ─────────────────────────────────── settings ───────────────────────────────

/// The settings of those of `paths` that have any.
#[tauri::command]
pub fn develop_get(paths: Vec<String>) -> HashMap<String, Develop> {
    paths.into_iter().filter_map(|p| crate::developed::of(Path::new(&p)).map(|d| (p, (*d).clone()))).collect()
}

#[derive(Serialize, Clone)]
struct Changed {
    paths: Vec<String>,
    /// The new settings, or null when they were taken away.
    develop: Option<Develop>,
}

/// One photo's settings before and after a change.
#[derive(Serialize)]
pub struct Step {
    path: String,
    before: Option<Develop>,
    after: Option<Develop>,
}

/// Where settings are saved: the open library, or the drive a job began with.
struct Shelf<'a> {
    root: PathBuf,
    cache: PathBuf,
    db: &'a Catalog,
    /// `db` is a connection of the job's own.
    own: bool,
}

impl Shelf<'_> {
    /// The key of a photo in the catalog. One that isn't on this drive has none: it
    /// was saved under its whole path once, in a catalog that never knew it.
    fn rel(&self, path: &str) -> Result<String, String> {
        let rel = Path::new(path).strip_prefix(&self.root).map_err(|_| "this photo is on another drive than the one that is open")?;
        Ok(rel.to_string_lossy().replace('\\', "/"))
    }
    fn settings(&self, path: &str) -> Option<Develop> {
        let json = self.db.export_entries(&[self.rel(path).ok()?]).ok()?.pop()?.develop?;
        serde_json::from_str::<Develop>(&json).ok().map(Develop::clean).filter(|d| !d.is_neutral())
    }
}

/// Save (or take away) settings, drop the pictures made with the old ones and
/// tell the windows, which then ask for new thumbnails.
fn save(app: &AppHandle, shelf: &Shelf, rows: Vec<Step>) -> Result<(), String> {
    let entries: Vec<_> = rows.iter().map(|s| Ok((shelf.rel(&s.path)?, s.after.clone()))).collect::<Result<_, String>>()?;
    shelf.db.set_develops(&entries).map_err(|e| e.to_string())?;
    if shelf.own {
        crate::developed::changed_on(&shelf.root, entries.into_iter().map(|(rel, d)| (rel, d.map(Arc::new))).collect());
    }
    for s in &rows {
        if let Some(old) = s.before.as_ref().filter(|o| s.after.as_ref().map(Develop::key) != Some(o.key())) {
            thumbs::forget_developed(&shelf.cache, Path::new(&s.path), old);
        }
    }
    let mut groups: Vec<Changed> = Vec::new();
    for Step { path, after: develop, .. } in rows {
        match groups.iter_mut().find(|g| g.develop == develop) {
            Some(g) => g.paths.push(path),
            None => groups.push(Changed { paths: vec![path], develop }),
        }
    }
    for g in groups {
        let _ = app.emit("develop-changed", g);
    }
    Ok(())
}

/// Give every one of `paths` these settings, or none (`null`). Settings that do
/// nothing count as none.
#[tauri::command]
pub async fn develop_set(app: AppHandle, paths: Vec<String>, develop: Option<Develop>) -> Result<(), String> {
    let d = develop.map(Develop::clean).filter(|d| !d.is_neutral());
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        // No other drive is opened in between.
        let _whole = crate::drives::SWITCH.read();
        let root = state.root.lock().clone().ok_or("open a folder first")?;
        let cache = state.cache_dir.lock().clone();
        let step = |path: String| Step { before: crate::developed::of(Path::new(&path)).map(|d| (*d).clone()), after: d.clone(), path };
        let rows = paths.into_iter().map(step).collect();
        save(&app, &Shelf { root, cache, db: &app.state::<Catalog>(), own: false }, rows)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct Failed {
    pub path: String,
    pub reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoOutcome {
    pub done: usize,
    /// What it changed, for undo: only that, not what was edited while it worked.
    pub changed: Vec<Step>,
    pub failed: Vec<Failed>,
    pub cancelled: bool,
}

/// Photos worked on at the same time. Each one already uses every core for most of
/// its work; more would only make each take longer and use more memory.
pub const AT_ONCE: usize = 3;

/// Auto for every one of `paths`, saved photo by photo. A look, its strength, the
/// finishing touches (vignette, grain, sharpening, noise) and the crop stay as they
/// were.
/// Shows in the job list under `job`, and stops with `cancel_job(job)`.
#[tauri::command]
pub async fn develop_auto(app: AppHandle, paths: Vec<String>, job: String) -> Result<AutoOutcome, String> {
    let paths: Vec<String> = paths.into_iter().filter(|p| is_photo(p)).collect();
    // The drive it begins with: another one may be opened before it is done.
    let drive = crate::library::drive(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let shelf = Shelf { root: drive.root, cache: drive.cache, db: &drive.db, own: true };
        let stop = job_token(&job);
        let total = paths.len() as u64;
        let label = if total == 1 { "Auto for 1 photo".to_string() } else { format!("Auto for {total} photos") };
        let tell = |done: u64, state: &str, detail: Option<String>| {
            emit_job(&app, Activity { id: job.clone(), label: label.clone(), done, total, state: state.into(), detail, cancellable: state == "running", ..Default::default() });
        };
        tell(0, "running", None);
        let done = AtomicUsize::new(0);
        let failed = Mutex::new(Vec::new());
        let changed = Mutex::new(Vec::new());
        side_by_side(&paths, |path| {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            // Only what the frame keeps counts: not the sky that was cut off.
            let frame = shelf.settings(path);
            let result = photo::open_framed(Path::new(path), Size::Quick(960), frame.as_ref().and_then(|d| d.frame())).and_then(|o| {
                let mut d = auto::auto(&o.picture);
                d.auto = true;
                // As it is now: it may have been worked on since Auto was asked for.
                let old = shelf.settings(path);
                if let Some(old) = &old {
                    d.frame = old.frame.clone();
                    (d.look, d.amount) = (old.look.clone(), old.amount);
                    (d.vignette, d.grain, d.sharpen, d.noise) = (old.vignette, old.grain, old.sharpen, old.noise);
                }
                let step = |after| Step { path: path.clone(), before: old.clone(), after };
                let after = Some(d).filter(|d| !d.is_neutral());
                save(&app, &shelf, vec![step(after.clone())])?;
                changed.lock().push(step(after));
                Ok(())
            });
            if let Err(reason) = result {
                crate::log::line(&format!("AUTO-FAIL {path:?}: {reason}"));
                failed.lock().push(Failed { path: path.clone(), reason });
            }
            let n = done.fetch_add(1, Ordering::SeqCst) + 1;
            tell(n as u64, "running", Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()));
        });
        let cancelled = stop.load(Ordering::SeqCst);
        job_finished(&job, &stop);
        let failed = failed.into_inner();
        let seen = done.into_inner();
        let state = if cancelled { "cancelled" } else if failed.is_empty() { "done" } else { "error" };
        tell(seen as u64, state, failed.first().map(|f| format!("{} of {total} couldn't be done: {}", failed.len(), f.reason)));
        Ok(AutoOutcome { done: seen - failed.len(), changed: changed.into_inner(), failed, cancelled })
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn is_photo(path: &str) -> bool {
    use crate::media::Kind;
    matches!(crate::media::classify(Path::new(path)), Kind::Raw | Kind::Image)
}

/// Run `work` on every item, [`AT_ONCE`] at a time and in order. Plain threads: on
/// rayon's own, a photo waiting for its rows would start on the next photo.
pub fn side_by_side<T: Sync>(items: &[T], work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(items.len()) {
            s.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::SeqCst)) {
                    work(item);
                }
            });
        }
    });
}

// ─────────────────────────────────── preview ────────────────────────────────

/// Cores of its own for what somebody is looking at. An export of five hundred, or a
/// folder of thumbnails, keeps every thread of the common pool busy, and a preview
/// would wait its turn there. Only sums go in: never something that waits for a
/// lock, which could wait for itself.
fn live<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    static POOL: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| rayon::ThreadPoolBuilder::new().thread_name(|i| format!("live-{i}")).build().ok());
    match &*POOL {
        Some(p) => p.install(work),
        None => work(),
    }
}

/// Photos read at the same time for looking at. Leafing through a folder asks for a
/// new one several times a second; reading them all at once made every one wait for
/// the last (two minutes, on a busy day).
const READING: usize = 2;
static READERS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());
struct Reader;
impl Reader {
    /// Wait for a turn; `current` gives up when nobody wants the photo any more.
    fn new(current: &dyn Fn() -> Result<(), String>) -> Result<Self, String> {
        let mut n = READERS.0.lock();
        loop {
            current()?;
            if *n < READING {
                *n += 1;
                return Ok(Self);
            }
            READERS.1.wait_for(&mut n, std::time::Duration::from_millis(100));
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        *READERS.0.lock() -= 1;
        READERS.1.notify_all();
    }
}

/// The newest request of each lane; older ones give up at the next step.
static NEWEST: LazyLock<Mutex<HashMap<String, Arc<AtomicU64>>>> = LazyLock::new(Default::default);
/// What a dropped request answers.
const STALE: &str = "stale";

/// Makes older requests of this lane stale. Ask the result whether this one still
/// counts.
fn newest(lane: String) -> impl Fn() -> Result<(), String> + Clone {
    let n = NEWEST.lock().entry(lane).or_default().clone();
    let mine = n.fetch_add(1, Ordering::SeqCst) + 1;
    move || if n.load(Ordering::SeqCst) == mine { Ok(()) } else { Err(STALE.to_string()) }
}

/// An open photo, kept so that moving a slider doesn't read it again.
struct Source {
    path: PathBuf,
    stamp: (i64, u64),
    size: Size,
    /// Filled by the first who needs it; the others wait for that one.
    opened: Mutex<Option<Arc<Opened>>>,
    /// What was made of it lately, newest first (see [`ready`]).
    made: Mutex<Vec<(Want, Arc<Picture>)>>,
}

/// A step between the open photo and the engine that few sliders change: cropped,
/// smaller, and with its noise taken out.
#[derive(Clone, PartialEq)]
struct Want {
    frame: Option<Frame>,
    /// Long side at most.
    edge: usize,
    noise: f32,
}
/// The picture on screen, the half-size one a drag uses, and one more. At full size
/// one is all that fits.
fn keep_made(size: Size) -> usize {
    if size == Size::Full { 1 } else { 3 }
}

/// An open photo or something made of it.
enum Ready {
    AsOpened(Arc<Opened>),
    Made(Arc<Picture>),
}
impl std::ops::Deref for Ready {
    type Target = Picture;
    fn deref(&self) -> &Picture {
        match self {
            Ready::AsOpened(o) => &o.picture,
            Ready::Made(p) => p,
        }
    }
}

/// The picture to run the engine on. `current` stops it when a newer request came
/// while it waited for another one.
fn ready(s: &Source, o: Arc<Opened>, want: Want, current: &impl Fn() -> Result<(), String>) -> Result<Ready, String> {
    if want.frame.is_none() && o.picture.w.max(o.picture.h) <= want.edge && want.noise == 0.0 {
        return Ok(Ready::AsOpened(o));
    }
    let mut made = s.made.lock();
    current()?;
    if let Some(i) = made.iter().position(|(w, _)| *w == want) {
        let hit = made.remove(i);
        made.insert(0, hit);
        return Ok(Ready::Made(made[0].1.clone()));
    }
    let p = Arc::new(live(|| {
        let small = match &want.frame {
            Some(f) => Some(f.of(&o.picture, want.edge)),
            None => (o.picture.w.max(o.picture.h) > want.edge).then(|| o.picture.shrunk(want.edge)),
        };
        let p = small.as_ref().unwrap_or(&o.picture);
        let quiet = (want.noise > 0.0).then(|| develop::denoise(p, want.noise / 100.0));
        quiet.or(small).unwrap_or_else(|| o.picture.shrunk(want.edge))
    }));
    made.insert(0, (want, p.clone()));
    made.truncate(keep_made(s.size));
    Ok(Ready::Made(p))
}

/// Long side of the picture a drag is answered with.
fn draft_edge(long: usize) -> usize {
    (long / 2).max(1000)
}

/// The photo on screen, the one before and after it, and one more.
const KEEP: usize = 4;
static SOURCES: LazyLock<Mutex<Vec<Arc<Source>>>> = LazyLock::new(Default::default);

fn stamp(path: &Path) -> Result<(i64, u64), String> {
    let m = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    Ok((t, m.len()))
}

/// Shapes of the photos cropped lately: every step of a slider asks.
static SHAPES: LazyLock<Mutex<HashMap<PathBuf, (i64, u64, Size, Frame, Size)>>> = LazyLock::new(Default::default);

/// The size to read a photo at for a picture `edge` long; 0 is every pixel.
fn size_for(path: &Path, stamp: (i64, u64), edge: u32, frame: Option<&Frame>) -> Size {
    let size = if edge == 0 { Size::Full } else { Size::Quick(edge as usize) };
    let Some(f) = frame else { return size };
    let mut known = SHAPES.lock();
    if let Some((_, _, _, _, s)) = known.get(path).filter(|k| (k.0, k.1) == stamp && k.2 == size && k.3 == *f) {
        return *s;
    }
    let s = photo::enlarged(path, size, f);
    if known.len() > 64 {
        known.clear();
    }
    known.insert(path.into(), (stamp.0, stamp.1, size, f.clone(), s));
    s
}

/// The largest version of a photo that is open already, every pixel aside.
fn at_hand(path: &Path) -> Option<(Arc<Source>, Arc<Opened>)> {
    let stamp = stamp(path).ok()?;
    let all = SOURCES.lock();
    let open = all.iter().filter(|s| s.path == path && s.stamp == stamp && s.size != Size::Full);
    open.filter_map(|s| s.opened.try_lock().and_then(|o| o.clone()).map(|o| (s.clone(), o))).max_by_key(|(_, o)| o.picture.w)
}

/// The photo, read so that what `frame` keeps of it is `edge` long. `edge` 0 is
/// every pixel.
fn source(path: &Path, edge: u32, frame: Option<&Frame>, current: &dyn Fn() -> Result<(), String>) -> Result<(Arc<Source>, Arc<Opened>), String> {
    let stamp = stamp(path)?;
    let size = size_for(path, stamp, edge, frame);
    let s = {
        let mut all = SOURCES.lock();
        let at = all.iter().position(|s| s.path == path && s.stamp == stamp && s.size == size);
        let s = match at {
            Some(i) => all.remove(i),
            None => Arc::new(Source { path: path.into(), stamp, size, opened: Mutex::default(), made: Mutex::default() }),
        };
        // One full-size photo is as heavy as eight previews: keep no other beside it.
        if size == Size::Full {
            all.retain(|s| s.size != Size::Full);
        }
        all.insert(0, s.clone());
        all.truncate(KEEP);
        s
    };
    let mut slot = s.opened.lock();
    let opened = match &*slot {
        Some(o) => o.clone(),
        None => {
            let _turn = Reader::new(current)?;
            let t = std::time::Instant::now();
            let o = Arc::new(live(|| photo::open(path, size)).inspect_err(|e| crate::log::line(&format!("DEVELOP-FAIL {path:?}: {e}")))?);
            crate::log::line(&format!(
                "DEVELOP-OPEN {} {}x{} in {}ms {}match={:.2} {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                o.picture.w,
                o.picture.h,
                t.elapsed().as_millis(),
                o.took,
                o.match_error.unwrap_or(f32::NAN),
                o.note.as_deref().unwrap_or_default()
            ));
            *slot = Some(o.clone());
            o
        }
    };
    drop(slot);
    Ok((s, opened))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedInfo {
    pub width: usize,
    pub height: usize,
    /// Long side of the photo itself.
    pub full_edge: usize,
    /// True when these are the sensor's own data: highlights can come back.
    pub raw: bool,
    /// Why a RAW shows the camera's JPEG instead of its own data.
    pub note: Option<String>,
}

/// Get a photo ready, so that its first preview comes at once: for the photo being
/// opened, and for the next one while this one is looked at. `develop` is what it
/// will be shown with: a cropped photo is read larger. The sizes in the answer are
/// those of the whole photo as it came. Asking for another photo in the same `lane`
/// before this one's turn came makes it fail with "stale".
#[tauri::command]
pub async fn develop_open(path: String, edge: u32, develop: Option<Develop>, lane: Option<String>) -> Result<OpenedInfo, String> {
    let current = newest(format!("open {}", lane.unwrap_or_default()));
    tauri::async_runtime::spawn_blocking(move || {
        let d = develop.unwrap_or_default().clean();
        let (_, o) = source(Path::new(&path), edge, d.frame(), &current)?;
        let p = &o.picture;
        Ok(OpenedInfo { width: p.w, height: p.h, full_edge: p.full_edge, raw: p.rendering.is_some(), note: o.note.clone() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The photo with these settings: 8 bytes (width and height, 32 bits each, low
/// byte first), then a JPEG. (Bare pixels took three times as long to arrive: the
/// webview takes in about 50 MB a second.) It keeps colour at every pixel, so that
/// reds and soft gradients look as they will in the export. Asking again before the answer came
/// makes the older request fail with "stale", so a dragged slider never queues up.
/// `lane` keeps two pictures on screen at once (before and after) apart. `draft` is
/// for a slider on the move: the same picture at about half the size.
#[tauri::command]
pub async fn develop_preview(path: String, develop: Option<Develop>, edge: u32, lane: Option<String>, draft: Option<bool>) -> Result<Response, String> {
    let current = newest(lane.unwrap_or_default());
    tauri::async_runtime::spawn_blocking(move || {
        current()?;
        let d = develop.unwrap_or_default().clean();
        let draft = draft == Some(true);
        let at_hand = if draft && edge != 0 { at_hand(Path::new(&path)) } else { None };
        let (s, o) = at_hand.map_or_else(|| source(Path::new(&path), edge, d.frame(), &current), Ok)?;
        current()?;
        let (w, h) = d.frame().map_or((o.picture.w, o.picture.h), |f| f.size(o.picture.w, o.picture.h));
        let long = if edge == 0 { w.max(h) } else { w.max(h).min(edge as usize) };
        let want = Want { frame: d.frame.clone(), edge: if draft { draft_edge(long) } else { long }, noise: d.noise };
        let p = ready(&s, o, want, &current)?;
        current()?;
        let px = live(|| develop::render_quiet(&p, &d, Channels::Rgb, 0.0));
        current()?;
        // Nobody sees the colour of single pixels in something that moves.
        let jpeg = live(|| crate::photo_export::encode(&px, p.w, p.h, if draft { (88, false) } else { (93, true) }, false))?;
        current()?;
        let mut out = Vec::with_capacity(8 + jpeg.len());
        out.extend((p.w as u32).to_le_bytes());
        out.extend((p.h as u32).to_le_bytes());
        out.extend(jpeg);
        Ok(Response::new(out))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ──────────────────────────────────── looks ─────────────────────────────────

#[derive(Serialize)]
pub struct LookInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub note: &'static str,
}

/// Every look, in the order to show them.
#[tauri::command]
pub fn looks_list() -> Vec<LookInfo> {
    looks::LOOKS.iter().map(|l| LookInfo { id: l.id, name: l.name, group: l.group, note: l.note }).collect()
}

/// This photo, `edge` long, once with each look at full strength and otherwise with
/// `develop`: 12 bytes (how many, width, height), then that many RGBA pictures in
/// the order of `looks_list`. Asking again in the same `lane` makes this one "stale".
#[tauri::command]
pub async fn look_strip(path: String, edge: u32, develop: Option<Develop>, lane: Option<String>) -> Result<Response, String> {
    let current = newest(format!("strip {}", lane.unwrap_or_default()));
    tauri::async_runtime::spawn_blocking(move || {
        // One at a time. A core that waits for the rest of its photo takes up other
        // work meanwhile, and with a new strip for every page turned it never got
        // back to the photo: that took as long as somebody kept leafing.
        static ONE: Mutex<()> = Mutex::new(());
        let _turn = ONE.lock();
        current()?;
        // The preview's source is most likely open already; if not, a tile will do.
        let path = Path::new(&path);
        let ready = SOURCES.lock().iter().find(|s| s.path == path).and_then(|s| s.opened.try_lock().and_then(|o| o.clone()));
        let mut base = develop.unwrap_or_default().clean();
        let p = live(|| Ok::<_, String>(match (ready, base.frame()) {
            (Some(o), Some(f)) => {
                let more = edge as f64 * f.zoom(o.picture.w, o.picture.h);
                f.of(&o.picture.shrunk(more.ceil() as usize), edge as usize)
            }
            (Some(o), None) => o.picture.shrunk(edge as usize),
            (None, f) => photo::open_tile_framed(path, crate::media::classify(path), edge as usize, f)?.picture,
        }))?;
        // Too small to see, and slow or misleading at this size.
        (base.noise, base.sharpen, base.grain) = (0.0, 0.0, 0.0);
        let tile = |l: &looks::Look| {
            let d = Develop { look: Some(l.id.into()), amount: 1.0, ..base.clone() };
            develop::render_quiet(&p, &d, Channels::Rgba, 0.0)
        };
        let tiles: Vec<Vec<u8>> = live(|| looks::LOOKS.par_iter().map(tile).collect());
        let mut out = Vec::with_capacity(12 + tiles.len() * p.w * p.h * 4);
        for v in [tiles.len(), p.w, p.h] {
            out.extend((v as u32).to_le_bytes());
        }
        tiles.iter().for_each(|t| out.extend(t));
        Ok(Response::new(out))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The colour part of `develop` as a table for video: 33 x 33 x 33 RGBA, red
/// fastest, then green, then blue (143,748 bytes).
#[tauri::command]
pub async fn look_lut(develop: Develop) -> Result<Response, String> {
    tauri::async_runtime::spawn_blocking(move || Response::new(develop::lut_rgba(&develop.clean()))).await.map_err(|e| e.to_string())
}

/// The same table as the text of a `.cube` file, for ffmpeg's `lut3d`.
#[tauri::command]
pub async fn look_cube(develop: Develop) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || develop::cube(&develop.clean())).await.map_err(|e| e.to_string())
}
