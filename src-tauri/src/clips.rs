//! Clips: small files made of the good parts of long videos.
//!
//! They go to `FoxCull Clips` on the drive the video is on, and the catalog
//! remembers which video each came from. So a clip shows in its video's folder,
//! stacked with it, although it lies somewhere else (`linked`).
//!
//! "As filmed" copies the picture and sound as they are: at once, and nothing is
//! lost, but such a cut can only begin where the camera wrote a full picture, up
//! to a second or so before the part. Another shape (upright, 4:5, square) is
//! encoded anew by the same code as Edit's exports.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::catalog::{Catalog, CropFrame, MediaMeta};
use crate::commands::{
    canonical_active_root, canonical_lib_dir, emit_job, ffmpeg_banner, fmt_bytes, job_finished, job_token, parse_banner_duration, parse_video_stream, reencode_pick_encoder, rel_under,
    run_ffmpeg_watched, uniquify, validate_active_media_file, Activity, AppState, EditExportRequest, ExportWatch, MediaItem, EXPORT_CANCELLED,
};
use crate::media::{self, Kind};

pub const FOLDER: &str = "FoxCull Clips";

pub(crate) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clips (
    rel    TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    in_s   REAL NOT NULL,
    out_s  REAL NOT NULL
);";

/// A clip, or the video it came from, has another path now.
pub(crate) fn moved(conn: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE OR REPLACE clips SET rel = ?2 WHERE rel = ?1", params![from, to])?;
    conn.execute("UPDATE clips SET source = ?2 WHERE source = ?1", params![from, to])?;
    Ok(())
}

/// Files are copied, or go to another drive (`pairs`: from, to). A clip is linked
/// to its video there when that goes along. Otherwise it isn't linked at all: the
/// same path on another drive may be another film, and a copy of a clip would
/// show beside the clip.
pub(crate) fn along(metas: &mut [MediaMeta], pairs: &[(String, String)]) {
    for m in metas {
        let to = m.clip.as_ref().and_then(|c| pairs.iter().find(|p| p.0 == c.0)).map(|p| p.1.clone());
        m.clip = m.clip.take().zip(to).map(|((_, a, b), to)| (to, a, b));
    }
}

impl Catalog {
    /// Every clip and the video it came from.
    pub fn clip_sources(&self) -> Vec<(String, String)> {
        let conn = self.conn.lock();
        let Ok(mut st) = conn.prepare("SELECT rel, source FROM clips") else { return Vec::new() };
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)));
        rows.map(|it| it.flatten().collect()).unwrap_or_default()
    }
    pub fn set_clip(&self, rel: &str, source: &str, in_s: f64, out_s: f64) -> rusqlite::Result<()> {
        self.conn.lock().execute("INSERT OR REPLACE INTO clips(rel, source, in_s, out_s) VALUES(?1, ?2, ?3, ?4)", params![rel, source, in_s, out_s])?;
        Ok(())
    }
}

// ── showing them ────────────────────────────────────────────────────────────

/// Files as the library lists them, with their marks. For the few that are not
/// in the folder being listed.
fn items(root: &Path, catalog: &Catalog, files: Vec<(String, Option<String>)>) -> Vec<MediaItem> {
    let found: Vec<(String, Option<String>, PathBuf, std::fs::Metadata)> = files
        .into_iter()
        .filter_map(|(rel, source)| {
            let path = join(root, &rel);
            let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
            Some((rel, source, path, meta))
        })
        .collect();
    let marks = catalog.export_entries(&found.iter().map(|f| f.0.clone()).collect::<Vec<_>>()).unwrap_or_else(|_| vec![MediaMeta::default(); found.len()]);
    let apart = catalog.apart_all();
    found
        .into_iter()
        .zip(marks)
        .map(|((rel, source, path, meta), m)| {
            let (rating, label, flag) = m.decision.unwrap_or_default();
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            MediaItem {
                name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                kind: media::classify(&path).as_str().to_string(),
                ext: media::ext_lower(&path),
                path: path.to_string_lossy().to_string(),
                mtime,
                size: meta.len(),
                rating,
                label,
                flag,
                tags: m.tags,
                events: m.events,
                ranges: catalog.get_video_segments(&rel).unwrap_or_default(),
                apart: apart.contains(&rel),
                clip_of: source.map(|s| join(root, &s).to_string_lossy().to_string()),
                rel,
                ..Default::default()
            }
        })
        .collect()
}

/// `a/b.mp4` on `E:\` as the library writes it: `E:\a\b.mp4`.
pub(crate) fn join(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part))
}

/// The clips of videos that are listed, wherever they lie: added to the list, or
/// marked in it.
pub(crate) fn link(root: &Path, catalog: &Catalog, list: &mut Vec<MediaItem>) {
    let all = catalog.clip_sources();
    if all.is_empty() {
        return;
    }
    let listed: Vec<(String, bool)> = list.iter().map(|m| (m.rel.to_lowercase(), m.missing)).collect();
    let (here, away) = pair(&listed, all);
    for (clip, source) in here {
        list[clip].clip_of = Some(list[source].path.clone());
    }
    list.extend(items(root, catalog, away));
}

/// Which clips go with the files listed (name in small letters, missing or not):
/// the places of a clip and of its video, both listed; and the clips that lie
/// somewhere else. A clip made of a clip that isn't listed itself stays out: what
/// it was made of isn't here.
#[allow(clippy::type_complexity)]
fn pair(listed: &[(String, bool)], all: Vec<(String, String)>) -> (Vec<(usize, usize)>, Vec<(String, Option<String>)>) {
    let at: HashMap<&str, usize> = listed.iter().enumerate().map(|(i, l)| (l.0.as_str(), i)).collect();
    let mut added = HashSet::new();
    let (mut here, mut away) = (Vec::new(), Vec::new());
    for (rel, source) in all {
        let Some(&s) = at.get(source.to_lowercase().as_str()) else { continue };
        if listed[s].1 {
            continue;
        }
        let small = rel.to_lowercase();
        match at.get(small.as_str()) {
            Some(&c) if c != s => here.push((c, s)),
            Some(_) => {}
            None => {
                if added.insert(small) {
                    away.push((rel, Some(source)));
                }
            }
        }
    }
    (here, away)
}

/// Clips just made, for a library that is open: added to its list without
/// reading the folder again, which would start the video being watched anew.
#[tauri::command(async)]
pub fn clip_items(state: State<'_, AppState>, catalog: State<'_, Catalog>, paths: Vec<String>) -> Vec<MediaItem> {
    let Some(root) = state.root.lock().clone() else { return Vec::new() };
    let of: HashMap<String, String> = catalog.clip_sources().into_iter().collect();
    // Another drive may be open by now: its clips are none of this list.
    let rels = paths.iter().map(Path::new).filter(|p| p.starts_with(&root)).map(|p| rel_under(&root, p));
    items(&root, &catalog, rels.map(|r| (r.clone(), of.get(&r).cloned())).collect())
}

// ── making them ─────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct Wanted {
    path: String,
    /// Missing = the whole video.
    in_s: Option<f64>,
    out_s: Option<f64>,
    #[serde(default)]
    stars: u8,
    frame: Option<CropFrame>,
    /// The day it was filmed, for the name.
    date: String,
}

#[derive(Serialize, Default)]
pub struct Made {
    made: usize,
    /// Which of those asked for weren't made: what "Try again" is about.
    left: Vec<usize>,
}

/// Width and height of a clip in another shape. None = as filmed.
fn size_of(shape: &str) -> Option<(u32, u32)> {
    match shape {
        "9:16" => Some((1080, 1920)),
        "4:5" => Some((1080, 1350)),
        "1:1" => Some((1080, 1080)),
        _ => None,
    }
}

/// Edit's crop is a place in the room there is (0 = far left, 1 = far right);
/// a part remembers the middle of its frame, which means the same in any shape.
/// `src`: the picture as shown.
fn edit_crop(frame: CropFrame, src: (u32, u32), out: (u32, u32)) -> (f64, f64, f64) {
    let (w, h) = (src.0 as f64, src.1 as f64);
    let aspect = out.0 as f64 / out.1 as f64;
    let zoom = frame.zoom.clamp(1.0, 4.0);
    let cw = w.min(h * aspect) / zoom;
    let ch = cw / aspect;
    let at = |mid: f64, all: f64, part: f64| if all - part < 0.5 { 0.5 } else { ((mid * all - part / 2.0) / (all - part)).clamp(0.0, 1.0) };
    (at(frame.x, w, cw), at(frame.y, h, ch), zoom)
}

/// `2026-10-12 DJI_0679 3.mp4`: the first number that is free, whatever the
/// ending of the files that have the others.
fn name_for(dir: &Path, date: &str, src: &Path, ext: &str, taken: &mut HashSet<String>) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "clip".into());
    let date: String = date.chars().filter(|c| c.is_ascii_digit() || *c == '-').take(10).collect();
    // A clip of a clip has the date already, and the right one: its own is the
    // day it was exported.
    let dated = stem.len() > 10 && stem.bytes().take(10).enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    let head = if date.is_empty() || dated { stem } else { format!("{date} {stem}") };
    if taken.is_empty() {
        taken.extend(std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| Path::new(&e.file_name()).with_extension("").to_string_lossy().to_lowercase()));
        taken.insert(String::new());
    }
    let n = (1..).find(|n| !taken.contains(&format!("{head} {n}").to_lowercase())).unwrap_or(1);
    taken.insert(format!("{head} {n}").to_lowercase());
    uniquify(dir.join(format!("{head} {n}.{ext}")))
}

/// Where clips of this drive go. The Mac's own disk can't be written at its top.
fn folder_on(root: &Path) -> PathBuf {
    if root == Path::new("/") {
        if let Some(home) = std::env::var_os("HOME") {
            return Path::new(&home).join("Movies").join(FOLDER);
        }
    }
    root.join(FOLDER)
}

/// What is known of a source, read once however many parts it has.
#[derive(Clone)]
struct Source {
    path: PathBuf,
    rel: String,
    size: u64,
    dur: f64,
    shown: (u32, u32),
    fps: f64,
    hdr: bool,
}

/// One exports at a time, in the order they were asked for.
static TURN: Mutex<()> = Mutex::new(());

/// The drive that was open when an export was asked for. It may wait a long time
/// for its turn, and by then another one can be open.
struct Drive {
    root: Option<PathBuf>,
    lib_dir: PathBuf,
    catalog: PathBuf,
}

/// Save parts of videos as files of their own. Runs as job `job`, with progress
/// and Stop; each clip that is done is told with `clip-made`.
#[tauri::command]
pub async fn export_clips(app: AppHandle, clips: Vec<Wanted>, shape: String, job: String) -> Result<Made, String> {
    let stop = job_token(&job);
    let drive = {
        let state = app.state::<AppState>();
        let root = state.root.lock().clone();
        let lib_dir = state.lib_dir.lock().clone();
        let catalog = state.catalog_path.lock().clone();
        Drive { root, lib_dir, catalog }
    };
    let out = tauri::async_runtime::spawn_blocking(move || {
        let n = clips.len();
        let label = format!("Exporting {}", many(n));
        let tell = |a: Activity| emit_job(&app, Activity { id: job.clone(), ..a });
        let _turn = loop {
            if stop.load(Ordering::SeqCst) {
                break None;
            }
            match TURN.try_lock() {
                Some(t) => break Some(t),
                None => {
                    tell(Activity { label: label.clone(), total: 100, state: "running".into(), detail: Some("Starts when the export before it is done".into()), cancellable: true, ..Default::default() });
                    std::thread::sleep(Duration::from_millis(400));
                }
            }
        };
        let end = |res: Result<Report, String>| -> Result<Made, String> {
            job_finished(&job, &stop);
            crate::procs::set_paused(&job, false);
            match res {
                Ok(r) => {
                    let (state, label, detail) = r.said(n, stop.load(Ordering::SeqCst));
                    tell(Activity { label, done: 100, total: 100, state: state.into(), detail, path: r.last.map(|p| p.to_string_lossy().to_string()), ..Default::default() });
                    Ok(Made { made: r.made, left: (0..n).filter(|i| !r.done.contains(i)).collect() })
                }
                Err(e) => {
                    crate::log::line(&format!("CLIPS {e}"));
                    tell(Activity { label: format!("Couldn't export {}", many(n)), total: 100, state: "error".into(), detail: Some(e.clone()), ..Default::default() });
                    Err(e)
                }
            }
        };
        end(run(&app, &drive, clips, &shape, &job, &label, &stop))
    });
    out.await.map_err(|e| e.to_string())?
}

fn many(n: usize) -> String {
    if n == 1 { "1 clip".into() } else { format!("{n} clips") }
}

const WHY_EARLY: &str = "As filmed, a clip can only start where the camera saved a full picture.";

#[derive(Default)]
struct Report {
    made: usize,
    done: HashSet<usize>,
    bytes: u64,
    last: Option<PathBuf>,
    errors: Vec<String>,
    /// Clips as filmed that begin more than half a second early, and by how much.
    early: Vec<(String, f64)>,
    /// The drive went away or is full: the others weren't tried.
    over: Option<String>,
}

impl Report {
    fn said(&self, n: usize, stopped: bool) -> (&'static str, String, Option<String>) {
        let saved = format!("Saved {} in {FOLDER}", many(self.made));
        if let Some(why) = &self.over {
            return ("error", if self.made > 0 { format!("Saved {} of {n} clips", self.made) } else { format!("Couldn't export {}", many(n)) }, Some(why.clone()));
        }
        if stopped {
            return ("cancelled", format!("Exporting {}", many(n)), Some(if self.made > 0 { format!("{} of {n} saved before stopping", self.made) } else { "Nothing was saved".into() }));
        }
        if let Some(e) = self.errors.first() {
            let what = if self.made > 0 { format!("Saved {} of {n} clips", self.made) } else { format!("Couldn't export {}", many(n)) };
            return ("error", what, Some(e.clone()));
        }
        let detail = match self.early.as_slice() {
            [] => fmt_bytes(self.bytes),
            [(name, by)] => format!("{} · {name} begins {by:.1} s early. {WHY_EARLY}", fmt_bytes(self.bytes)),
            many => {
                let most = many.iter().map(|e| e.1).fold(0.0, f64::max);
                format!("{} · {} of them begin up to {most:.1} s early. {WHY_EARLY}", fmt_bytes(self.bytes), many.len())
            }
        };
        ("done", saved, Some(detail))
    }
}

fn run(app: &AppHandle, drive: &Drive, clips: Vec<Wanted>, shape: &str, job: &str, label: &str, stop: &Arc<AtomicBool>) -> Result<Report, String> {
    let mut report = Report::default();
    if stop.load(Ordering::SeqCst) || clips.is_empty() {
        return Ok(report);
    }
    let state = app.state::<AppState>();
    let catalog = app.state::<Catalog>();
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    let root = canonical_active_root(&drive.root)?;
    let shown_root = drive.root.clone().unwrap_or_else(|| root.clone());
    let lib = canonical_lib_dir(&drive.lib_dir);
    let out_size = size_of(shape);

    let mut sources: HashMap<String, Result<Source, String>> = HashMap::new();
    let mut todo: Vec<(usize, Wanted, Source, f64, f64)> = Vec::new();
    for (at, c) in clips.into_iter().enumerate() {
        if stop.load(Ordering::SeqCst) {
            return Ok(report);
        }
        let src = sources.entry(c.path.clone()).or_insert_with(|| {
            let path = validate_active_media_file(&root, lib.as_ref(), &c.path)?;
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !matches!(media::classify(&path), Kind::Video) {
                return Err(format!("{name} is not a video"));
            }
            let banner = ffmpeg_banner(&ffmpeg, &path).unwrap_or_default();
            let (w, h, fps, _, hdr) = parse_video_stream(&banner);
            let dur = parse_banner_duration(&banner);
            if dur <= 0.0 || w == 0 {
                return Err(format!("{name} can't be read"));
            }
            let shown = if crate::commands::stored_sideways(&banner) { (h, w) } else { (w, h) };
            Ok(Source { rel: rel_under(&root, &path), size: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0), path, dur, shown, fps, hdr })
        });
        match src {
            Ok(s) => {
                let a = c.in_s.unwrap_or(0.0).max(0.0);
                let b = c.out_s.unwrap_or(s.dur).min(s.dur);
                if b - a > 0.05 {
                    let s = s.clone();
                    todo.push((at, c, s, a, b));
                } else {
                    report.errors.push(format!("{} ends before this part begins", name_of(&s.path)));
                }
            }
            Err(e) => report.errors.push(e.clone()),
        }
    }
    let film: f64 = todo.iter().map(|t| t.4 - t.3).sum();
    if todo.is_empty() {
        return Ok(report);
    }

    let dir = folder_on(&root);
    std::fs::create_dir_all(&dir).map_err(|e| crate::jobs::drive_fault(&e.to_string(), &dir, &dir).unwrap_or_else(|| format!("The folder {FOLDER} can't be made on {}: {e}", crate::away::drive_name(&root))))?;
    crate::exports::sweep(&dir);
    if out_size.is_none() {
        // Copied as they are, so their size is known before anything is written.
        let need: f64 = todo.iter().map(|(_, _, s, a, b)| s.size as f64 * (b - a) / s.dur).sum();
        let free = fs4::available_space(&dir).unwrap_or(u64::MAX);
        if (free as f64) < need + 100e6 {
            return Err(format!("{} has {} left, and these clips need about {}. Nothing was saved.", crate::away::drive_name(&root), fmt_bytes(free), fmt_bytes(need as u64)));
        }
    }

    let mut taken = HashSet::new();
    let mut before = 0.0;
    let n = todo.len();
    // `ExportWatch` wants a name that lives as long as the app; a few bytes each.
    let job: &'static str = Box::leak(job.to_string().into_boxed_str());
    for (i, (at, c, src, a, b)) in todo.into_iter().enumerate() {
        crate::procs::hold(job, stop);
        if stop.load(Ordering::SeqCst) || crate::procs::quitting() {
            break;
        }
        let watch = ExportWatch {
            app: app.clone(),
            job,
            flag: Some(stop.clone()),
            label: label.to_string(),
            detail: Some(if n > 1 { format!("{} of {n} · {}", i + 1, name_of(&src.path)) } else { name_of(&src.path) }),
            total_s: b - a,
            base_pct: 100.0 * before / film,
            span_pct: 100.0 * (b - a) / film,
            expect_bytes: 0,
            started: Instant::now(),
        };
        watch.emit(watch.base_pct as u64, "running");
        before += b - a;
        let ext = if out_size.is_some() { "mp4".into() } else { media::ext_lower(&src.path) };
        let dest = name_for(&dir, &c.date, &src.path, &ext, &mut taken);
        let part = crate::exports::part_path(&dest);
        crate::procs::scratch_add(&part);
        let res = match out_size {
            None => as_filmed(&ffmpeg, &src, a, b, &part, &watch),
            Some(size) => reshaped(&ffmpeg, &src, a, b, c.frame.unwrap_or(CropFrame { x: 0.5, y: 0.5, zoom: 1.0 }), size, &part, &watch),
        }
        .and_then(|()| {
            // ffmpeg calls it a success when a source stops being readable half way.
            let got = ffmpeg_banner(&ffmpeg, &part).map(|e| parse_banner_duration(&e)).unwrap_or(0.0);
            if got + 0.5 + (b - a) * 0.02 < b - a {
                return Err(format!("{} can't be read to the end of this part", name_of(&src.path)));
            }
            crate::exports::finish(&part, &dest).map_err(|e| e.to_string())?;
            Ok(got - (b - a))
        });
        if res.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        crate::procs::scratch_remove(&part);
        match res {
            Ok(early) => {
                let rel = rel_under(&root, &dest);
                let keep = |cat: &Catalog| cat.set_clip(&rel, &src.rel, a, b).and_then(|()| if c.stars > 0 { cat.set_rating(&rel, c.stars.min(5) as i64) } else { Ok(()) });
                // This can take minutes. Is it still the catalog of this drive
                // that is open?
                let still = *state.catalog_path.lock() == drive.catalog;
                if let Err(e) = if still { keep(&catalog) } else { Catalog::open(&drive.catalog).and_then(|cat| keep(&cat)) } {
                    crate::log::line(&format!("CLIPS not linked: {e}"));
                }
                report.made += 1;
                report.done.insert(at);
                report.bytes += std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
                if out_size.is_none() && early > 0.5 {
                    report.early.push((name_of(&dest), early));
                }
                let shown = join(&shown_root, &rel);
                let _ = app.emit("clip-made", shown.to_string_lossy().to_string());
                report.last = Some(shown);
            }
            Err(e) if e == EXPORT_CANCELLED => break,
            Err(e) => {
                crate::log::line(&format!("CLIPS {}: {e}", name_of(&src.path)));
                report.over = crate::jobs::drive_fault(&e, &src.path, &dir);
                if report.over.is_some() {
                    break;
                }
                report.errors.push(format!("{}: {e}", name_of(&src.path)));
            }
        }
    }
    Ok(report)
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// The part's own bytes, from the full picture at or before its start.
fn as_filmed(ffmpeg: &Path, src: &Source, a: f64, b: f64, dest: &Path, watch: &ExportWatch) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error"]);
    // Nothing is said about the ends of a whole video, so nothing is cut off it.
    if a > 0.0005 {
        cmd.args(["-ss", &format!("{a:.3}")]);
    }
    cmd.arg("-i").arg(&src.path);
    if b < src.dur - 0.0005 {
        cmd.args(["-t", &format!("{:.3}", b - a)]);
    }
    // The picture and the sound. `V`: not the cover picture DJI puts in; and not
    // its flight data, which no other program can put into a file.
    cmd.args(["-map", "0:V:0", "-map", "0:a?", "-c", "copy", "-avoid_negative_ts", "make_zero"]);
    if matches!(media::ext_lower(&src.path).as_str(), "mp4" | "mov" | "m4v") {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.args(["-progress", "pipe:1", "-nostats", "-y"]).arg(dest);
    run_ffmpeg_watched(cmd, Some(watch), dest)
}

/// Encoded anew in another shape, the way Edit exports: on the graphics card if
/// it can, HDR turned into ordinary colours.
#[allow(clippy::too_many_arguments)]
fn reshaped(ffmpeg: &Path, src: &Source, a: f64, b: f64, frame: CropFrame, size: (u32, u32), dest: &Path, watch: &ExportWatch) -> Result<(), String> {
    let (x, y, zoom) = edit_crop(frame, src.shown, size);
    let fps = if src.fps > 1.0 { src.fps.round().min(60.0) as u32 } else { 30 };
    // As JSON: what Edit's request has besides keeps its defaults.
    let req: EditExportRequest = serde_json::from_value(json!({
        "clips": [{ "path": src.path.to_string_lossy(), "in_s": a, "out_s": b, "crop_x": x, "crop_y": y, "zoom": zoom }],
        "output_w": size.0, "output_h": size.1, "fit": "crop", "encoder": "auto", "quality": "high",
        "adjustments": { "brightness": 0.0, "contrast": 1.0, "saturation": 1.0, "warmth": 0.0, "sharpen": 0.0 },
        "preserve_source_audio": true, "normalize": true, "fps": fps,
    }))
    .map_err(|e| e.to_string())?;
    match reencode_pick_encoder(ffmpeg, &req, dest, true, Some(watch)) {
        // Without the colour conversion an HDR clip comes out grey: say so
        // rather than save that.
        Err(e) if src.hdr && e != EXPORT_CANCELLED => Err(format!("its HDR colours couldn't be converted ({e})")),
        r => r.map(|_| ()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_means_the_same_spot_in_every_shape() {
        let mid = CropFrame { x: 0.5, y: 0.5, zoom: 1.0 };
        assert_eq!(edit_crop(mid, (3840, 2160), (1080, 1920)), (0.5, 0.5, 1.0));
        // Someone at 30 % from the left: the crop is 1215 wide, 2625 to spare.
        let left = CropFrame { x: 0.3, ..mid };
        let (x, _, _) = edit_crop(left, (3840, 2160), (1080, 1920));
        assert!((x * (3840.0 - 1215.0) + 607.5 - 1152.0).abs() < 1.0, "{x}");
        let (x, _, _) = edit_crop(left, (3840, 2160), (1080, 1080));
        assert!((x * (3840.0 - 2160.0) + 1080.0 - 1152.0).abs() < 1.0, "{x}");
        // Too near the edge: as far as it goes.
        assert_eq!(edit_crop(CropFrame { x: 0.05, ..mid }, (3840, 2160), (1080, 1920)).0, 0.0);
        // Nothing to choose sideways in an upright clip.
        assert_eq!(edit_crop(left, (1080, 1920), (1080, 1920)).0, 0.5);
    }

    #[test]
    fn a_clip_goes_with_the_video_it_was_made_of() {
        let listed = |names: &[&str]| names.iter().map(|n| (n.to_lowercase(), false)).collect::<Vec<_>>();
        let all = || {
            let c = |rel: &str, source: &str| (rel.to_string(), source.to_string());
            // As the catalog may give them: the clip of a clip before and after.
            vec![c("Clips/a 1 1.mp4", "Clips/a 1.mp4"), c("Clips/a 1.mp4", "Trip/A.MP4"), c("Clips/a 1 2.mp4", "Clips/a 1.mp4")]
        };
        let (here, away) = pair(&listed(&["Trip/A.MP4", "Trip/B.MP4"]), all());
        assert!(here.is_empty());
        assert_eq!(away, [("Clips/a 1.mp4".to_string(), Some("Trip/A.MP4".to_string()))]);
        // Their own folder: a clip goes with the clip it was made of.
        let (here, away) = pair(&listed(&["Clips/a 1.mp4", "Clips/a 1 1.mp4", "Clips/a 1 2.mp4"]), all());
        assert_eq!((here, away.len()), (vec![(1, 0), (2, 0)], 0));
        // Gone from the disk, or its own source: nothing.
        assert_eq!(pair(&[("trip/a.mp4".into(), true)], all()), (vec![], vec![]));
        assert_eq!(pair(&listed(&["x.mp4"]), vec![("x.mp4".into(), "X.mp4".into())]), (vec![], vec![]));
        // One file under two spellings is added once.
        let twice = vec![("Clips/c.mp4".to_string(), "Trip/A.MP4".to_string()), ("clips/C.mp4".into(), "Trip/A.MP4".into())];
        assert_eq!(pair(&listed(&["Trip/A.MP4"]), twice).1.len(), 1);
    }

    #[test]
    fn a_copied_clip_keeps_to_a_copied_video() {
        let clip = || MediaMeta { clip: Some(("Trip/A.MP4".into(), 1.0, 5.0)), ..Default::default() };
        let mut alone = [clip()];
        along(&mut alone, &[("Clips/a 1.mp4".into(), "Phone/a 1.mp4".into())]);
        assert_eq!(alone[0].clip, None);
        let mut both = [MediaMeta::default(), clip()];
        along(&mut both, &[("Trip/A.MP4".into(), "B/A.MP4".into()), ("Clips/a 1.mp4".into(), "B/a 1.mp4".into())]);
        assert_eq!((both[0].clip.clone(), both[1].clip.clone()), (None, Some(("B/A.MP4".into(), 1.0, 5.0))));
    }

    #[test]
    fn names_count_on_and_never_repeat() {
        let dir = std::env::temp_dir().join(format!("foxcull-clips-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("2026-10-12 DJI_0679 1.MOV"), b"x").unwrap();
        let mut taken = HashSet::new();
        let mut next = |src: &str| name_of(&name_for(&dir, "2026-10-12", Path::new(src), "mp4", &mut taken));
        assert_eq!(next("E:/a/DJI_0679.MP4"), "2026-10-12 DJI_0679 2.mp4");
        assert_eq!(next("E:/a/DJI_0679.MP4"), "2026-10-12 DJI_0679 3.mp4");
        assert_eq!(next("E:/a/DJI_0680.MP4"), "2026-10-12 DJI_0680 1.mp4");
        assert_eq!(next("E:/FoxCull Clips/2026-10-12 DJI_0680 1.mp4"), "2026-10-12 DJI_0680 1 1.mp4");
        // The day of a clip is the day it was exported; its video's stays.
        assert_eq!(next("E:/FoxCull Clips/2026-01-15 DJI_0668 1.mp4"), "2026-01-15 DJI_0668 1 1.mp4");
        assert_eq!(next("E:/a/2026-notes.mp4"), "2026-10-12 2026-notes 1.mp4");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_the_job_says_at_its_end() {
        let ok = Report { made: 2, bytes: 5_000_000, ..Default::default() };
        assert_eq!(ok.said(2, false), ("done", "Saved 2 clips in FoxCull Clips".into(), Some("5 MB".into())));
        assert_eq!(Report { made: 1, ..Default::default() }.said(3, true).2.unwrap(), "1 of 3 saved before stopping");
        assert_eq!(Report { errors: vec!["x".into()], ..Default::default() }.said(1, false).0, "error");
    }
}
