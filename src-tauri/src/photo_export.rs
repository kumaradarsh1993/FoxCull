//! Photos out as JPEG files: from a RAW's own sensor data or from the JPEG, with
//! the Develop settings applied, the facts of the photo kept, and nothing ever
//! overwritten. This is how a RAW becomes a JPEG good enough to let the RAW go, so
//! a file only counts as exported once it has been read back.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::commands::{
    canonical_active_root, canonical_lib_dir, emit_job, job_finished, job_token, uniquify,
    validate_active_media_file, Activity, AppState,
};
use crate::develop::{self, Channels, Develop};
use crate::develop_cmds::{side_by_side, Failed};
use crate::exif_write::{self, Facts};
use crate::library::Drive;
use crate::media::{self, Kind};
use crate::raw_decode::Size;
use crate::{photo, raw};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// Next to the original.
    Beside,
    /// In a folder of the given name next to the original.
    Subfolder,
    /// In the given folder.
    Folder,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    High,
    Standard,
    Small,
}

impl Quality {
    /// JPEG quality, and whether colour is kept at full resolution.
    fn numbers(self) -> (u8, bool) {
        match self {
            Quality::High => (95, true),
            Quality::Standard => (88, false),
            Quality::Small => (80, false),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    pub place: Place,
    /// The subfolder's name, or the folder's full path.
    pub folder: Option<String>,
    /// Long side at most; none for full size.
    pub max_edge: Option<u32>,
    pub quality: Quality,
    /// Sharpen a little when the photo gets smaller.
    pub sharpen: bool,
    pub keep_location: bool,
    /// Rating, colour, pick, tags and events go to the new file too.
    pub copy_marks: bool,
    /// Mark a RAW as rejected once the JPEG made from its own data is there and
    /// checked. One made from the camera's preview is no reason to let the RAW go.
    pub reject_originals: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            place: Place::Beside,
            folder: None,
            max_edge: None,
            quality: Quality::High,
            sharpen: true,
            keep_location: true,
            copy_marks: true,
            reject_originals: false,
        }
    }
}

#[derive(Serialize)]
pub struct Made {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhotosOutcome {
    /// Every new file, in the order they were finished.
    pub made: Vec<Made>,
    /// How many of those are the untouched original, copied.
    pub copied: usize,
    /// RAWs whose own data couldn't be read: made from the camera's JPEG inside.
    pub from_preview: Vec<Failed>,
    /// RAWs that were marked as rejected.
    pub rejected: Vec<String>,
    pub failed: Vec<Failed>,
    /// Not photos (videos).
    pub skipped: usize,
    pub cancelled: bool,
    /// A drive that is full or gone ended it: what happened and what to do.
    pub stopped_by: Option<String>,
    pub bytes: u64,
    pub original_bytes: u64,
}

/// Export `paths` as JPEGs. Shows in the job list under `job` and stops with
/// `cancel_job(job)`; what is finished by then stays.
#[tauri::command]
pub async fn export_photos(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    options: ExportOptions,
    job: String,
) -> Result<PhotosOutcome, String> {
    let root = canonical_active_root(&state.root.lock().clone())?;
    let lib = canonical_lib_dir(&state.lib_dir.lock().clone());
    let given = paths.len();
    // Everything that belongs to the open drive is taken now: another one may be
    // opened long before the last photo is done. Its photos went out without their
    // edits then, and the marks landed in the other drive's catalog.
    let drive = crate::library::drive(&app).map_err(|e| crate::log::line(&format!("EXPORT without marks: {e}"))).ok();
    let photos: Vec<Photo> = paths
        .into_iter()
        .filter(|p| crate::develop_cmds::is_photo(p))
        .map(|p| Photo { develop: crate::developed::of(Path::new(&p)), path: p })
        .collect();
    for Photo { path: p, .. } in &photos {
        // Refuses files outside the library. One that has gone missing is reported
        // with the others instead of stopping all of them.
        if Path::new(p).exists() {
            validate_active_media_file(&root, lib.as_ref(), p)?;
        }
    }
    if options.place != Place::Beside && options.folder.as_deref().is_none_or(|f| f.trim().is_empty()) {
        return Err("choose a folder first".into());
    }
    if options.place == Place::Subfolder && options.folder.as_deref().is_some_and(|f| f.contains(['/', '\\', ':']) || f.trim() == "..") {
        return Err("a subfolder needs a plain name".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = run(&app, drive.as_ref(), &photos, &options, &job);
        out.skipped = given - photos.len();
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A photo as it was when the export was asked for.
struct Photo {
    path: String,
    develop: Option<Arc<Develop>>,
}

fn run(app: &AppHandle, drive: Option<&Drive>, photos: &[Photo], o: &ExportOptions, job: &str) -> PhotosOutcome {
    let stop = job_token(job);
    let total = photos.len() as u64;
    let label = if total == 1 { "Exporting 1 photo".to_string() } else { format!("Exporting {total} photos") };
    let tell = |done: u64, state: &str, detail: Option<String>| {
        emit_job(app, Activity { id: job.to_string(), label: label.clone(), done, total, state: state.into(), detail, cancellable: state == "running", ..Default::default() });
    };
    tell(0, "running", None);
    let out = Mutex::new(PhotosOutcome::default());
    let done = AtomicUsize::new(0);
    side_by_side(photos, |Photo { path, develop }| {
        crate::procs::hold(job, &stop);
        if stop.load(Ordering::SeqCst) || out.lock().stopped_by.is_some() {
            return;
        }
        let src = Path::new(path);
        match one(src, develop.as_deref(), o, &|| stop.load(Ordering::SeqCst)) {
            Ok(Some(r)) => {
                let to = r.file.to_string_lossy().into_owned();
                let spare = o.reject_originals && r.note.is_none() && media::classify(src) == Kind::Raw;
                let marked = drive.map_or(Ok(false), |d| marks(d, path, &to, o.copy_marks, spare));
                let mut out = out.lock();
                match marked {
                    Ok(true) => out.rejected.push(path.clone()),
                    Ok(false) => {}
                    Err(e) => crate::log::line(&format!("EXPORT marks {path:?}: {e}")),
                }
                out.copied += r.copied as usize;
                out.bytes += r.bytes;
                out.original_bytes += std::fs::metadata(src).map_or(0, |m| m.len());
                out.from_preview.extend(r.note.map(|reason| Failed { path: path.clone(), reason }));
                out.made.push(Made { from: path.clone(), to });
            }
            Ok(None) => return, // stopped half way
            Err(reason) => {
                crate::log::line(&format!("EXPORT-FAIL {path:?}: {reason}"));
                // What the decoder says is for the log.
                let reason = if reason.contains("decoding") { "it can't be read: the file is damaged, or isn't a photo".into() } else { reason };
                let to = o.folder.as_deref().filter(|_| o.place == Place::Folder).map_or(src, Path::new);
                if let Some(why) = crate::jobs::drive_fault(&reason, src, to) {
                    out.lock().stopped_by = Some(why);
                    return;
                }
                out.lock().failed.push(Failed { path: path.clone(), reason });
            }
        }
        let n = done.fetch_add(1, Ordering::SeqCst) + 1;
        tell(n as u64, "running", src.file_name().map(|n| n.to_string_lossy().into_owned()));
    });
    let mut out = out.into_inner();
    out.cancelled = stop.load(Ordering::SeqCst);
    job_finished(job, &stop);
    crate::procs::set_paused(job, false);
    let done = done.into_inner() as u64;
    if let Some(why) = &out.stopped_by {
        let detail = Some(format!("{why} {} of {total} are done.", out.made.len()));
        emit_job(app, Activity { id: job.to_string(), label: "The export stopped half way".into(), done, total, state: "error".into(), detail, ..Default::default() });
    } else {
        match out.failed.first() {
            _ if out.cancelled => tell(done, "cancelled", Some(format!("{} of {total} were exported before that", out.made.len()))),
            None => {
                let n = out.made.len();
                let label = format!("Exported {n} photo{}", if n == 1 { "" } else { "s" });
                emit_job(app, Activity { id: job.to_string(), label, done, total, state: "done".into(), ..Default::default() })
            }
            Some(f) => emit_job(
                app,
                Activity {
                    id: job.to_string(),
                    label: if total == 1 { "The photo couldn't be exported".into() } else { format!("{} of {total} photos couldn't be exported", out.failed.len()) },
                    done,
                    total,
                    state: "error".into(),
                    detail: Some(format!("{}: {}", Path::new(&f.path).file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), f.reason)),
                    ..Default::default()
                },
            ),
        }
    }
    crate::log::line(&format!(
        "EXPORT photos={} made={} copied={} from-preview={} failed={} bytes={} of {}",
        total,
        out.made.len(),
        out.copied,
        out.from_preview.len(),
        out.failed.len(),
        out.bytes,
        out.original_bytes
    ));
    out
}

/// The new file inherits what was recorded about the original (`carry`), except
/// settings that are already in its pixels, and except a reject: a JPEG made from a
/// rejected RAW would go with it at the next "Delete rejected". Then the original is
/// marked as rejected, if it is no longer needed (`spare`): the answer.
fn marks(drive: &Drive, from: &str, to: &str, carry: bool, spare: bool) -> Result<bool, String> {
    let inside = |p: &str| Path::new(p).strip_prefix(&drive.root).ok().map(|rel| rel.to_string_lossy().replace('\\', "/"));
    let Some(from) = inside(from) else { return Ok(false) };
    if let Some(to) = inside(to).filter(|_| carry) {
        let mut rows = Vec::new();
        for mut m in drive.db.export_entries(&[from.clone()]).map_err(|e| e.to_string())? {
            m.develop = None;
            if let Some((_, _, flag)) = &mut m.decision {
                *flag = flag.take().filter(|f| f != "reject");
            }
            rows.push((to.clone(), m));
        }
        drive.db.import_entries(&rows).map_err(|e| e.to_string())?;
    }
    if spare {
        drive.db.set_flag(&from, Some("reject".into())).map_err(|e| e.to_string())?;
    }
    Ok(spare)
}

struct Done {
    file: PathBuf,
    bytes: u64,
    copied: bool,
    note: Option<String>,
}

/// Export one photo. `None` when it was stopped on the way.
fn one(src: &Path, d: Option<&Develop>, o: &ExportOptions, stopped: &dyn Fn() -> bool) -> Result<Option<Done>, String> {
    if !src.is_file() {
        return Err("the file is gone".into());
    }
    let dir = match o.place {
        Place::Beside => src.parent().ok_or("the file has no folder")?.to_path_buf(),
        Place::Subfolder => src.parent().ok_or("the file has no folder")?.join(o.folder.as_deref().unwrap_or_default().trim()),
        Place::Folder => PathBuf::from(o.folder.as_deref().unwrap_or_default()),
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("the folder can't be made: {e}"))?;
    let (bytes, expect, note, copied, facts) = match picture(src, d, o, stopped)? {
        None => return Ok(None),
        Some(p) => p,
    };
    if stopped() {
        return Ok(None);
    }
    check(&bytes, expect, !copied)?;
    let file = save(&dir, src, &bytes, copied)?;
    set_time(src, &file, facts.as_deref());
    Ok(Some(Done { bytes: bytes.len() as u64, file, copied, note }))
}

type Bytes = (Vec<u8>, (u32, u32), Option<String>, bool, Option<Vec<u8>>);

/// Files that need no work when nothing is asked of them: a JPEG, and the kinds
/// any program opens (a PNG would only lose by becoming a JPEG).
fn stays(src: &Path, o: &ExportOptions) -> bool {
    match media::ext_lower(src).as_str() {
        "jpg" | "jpeg" => true,
        // Only from a JPEG can the location be taken out without a new picture.
        "png" | "webp" | "gif" => o.keep_location,
        _ => false,
    }
}

/// The new file's bytes, its size in pixels, a note, whether it is a copy, and
/// the original's facts as an EXIF block.
fn picture(src: &Path, d: Option<&Develop>, o: &ExportOptions, stopped: &dyn Fn() -> bool) -> Result<Option<Bytes>, String> {
    if d.is_none() && stays(src, o) {
        let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
        let size = size_of(&bytes)?;
        if o.max_edge.is_none_or(|m| size.0.max(size.1) <= m) {
            // One the location can't be taken out of for sure is made anew instead.
            let bytes = if o.keep_location { Some(bytes) } else { exif_write::without_location(&bytes) };
            if let Some(bytes) = bytes {
                let facts = exif_write::for_copy_of(src, &Facts { w: size.0, h: size.1, location: false });
                return Ok(Some((bytes, size, None, true, facts)));
            }
        }
    }
    let size = o.max_edge.map_or(Size::Full, |e| Size::Edge(e as usize));
    let opened = photo::open_framed(src, size, d.and_then(Develop::frame))?;
    if stopped() {
        return Ok(None);
    }
    let p = &opened.picture;
    let plain = Develop::default();
    let d = d.unwrap_or(&plain);
    let smaller = p.w.max(p.h) < p.full_edge;
    let crisp = if smaller && o.sharpen { 0.5 } else { 0.0 };
    let quiet = (d.noise > 0.0).then(|| develop::denoise(p, d.noise / 100.0));
    let px = develop::render_quiet(quiet.as_ref().unwrap_or(p), d, Channels::Rgb, crisp);
    let (w, h) = (p.w, p.h);
    drop((quiet, opened.picture));
    if stopped() {
        return Ok(None);
    }
    let jpeg = encode(&px, w, h, o.quality.numbers(), true)?;
    let facts = exif_write::for_copy_of(src, &Facts { w: w as u32, h: h as u32, location: o.keep_location });
    let jpeg = facts.as_deref().and_then(|e| exif_write::put(&jpeg, e)).unwrap_or(jpeg);
    Ok(Some((jpeg, (w as u32, h as u32), opened.note, false, facts)))
}

/// The new file's time is the moment the photo was taken, so that a folder sorted
/// by date is in order.
fn set_time(src: &Path, file: &Path, facts: Option<&[u8]>) {
    let unix = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs() as i64);
    let written = std::fs::metadata(src).ok().and_then(|m| m.modified().ok()).and_then(unix);
    let taken = facts.and_then(exif_write::moment).map(|(clock, zone)| match (zone, written) {
        (Some(minutes), _) => clock - minutes * 60,
        // No time zone in the photo, but a file saved when it was taken has the
        // true time: the two differ by a time zone and nothing more.
        (None, Some(w)) if (-12 * 3600..=14 * 3600).contains(&(clock - w)) => w,
        _ => clock,
    });
    if let Some(t) = taken.or(written) {
        let _ = filetime::set_file_mtime(file, filetime::FileTime::from_unix_time(t, 0));
    }
}

/// Encode a JPEG on every core. The picture is cut into strips, each a whole
/// number of blocks high and encoded by itself; the format has markers for exactly
/// this ("restart"), after which decoding starts afresh, so the strips are put one
/// after the other into one ordinary file.
///
/// `q` is the JPEG quality, `full_colour` keeps colour at every pixel instead of
/// every other one, `tagged` says in the file that its colours are sRGB.
pub fn encode(px: &[u8], w: usize, h: usize, (q, full_colour): (u8, bool), tagged: bool) -> Result<Vec<u8>, String> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    let side = |v: usize| u16::try_from(v).map_err(|_| "the picture is too large for a JPEG".to_string());
    side(w)?;
    side(h)?;
    let block = if full_colour { 8 } else { 16 };
    let across = w.div_ceil(block);
    let strips = rayon::current_num_threads().max(1) * 2;
    let rows = h.div_ceil(block).div_ceil(strips).clamp(1, (65535 / across).max(1));
    let parts: Vec<Vec<u8>> = px
        .par_chunks(rows * block * w * 3)
        .enumerate()
        .map(|(i, part)| {
            let mut out = Vec::with_capacity(part.len() / 6);
            let mut e = Encoder::new(&mut out, q);
            e.set_sampling_factor(if full_colour { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 });
            e.set_restart_interval((rows * across) as u16);
            if i == 0 && tagged {
                e.add_icc_profile(&crate::icc::srgb()).map_err(|e| e.to_string())?;
            }
            e.encode(part, side(w)?, side(part.len() / (w * 3))?, ColorType::Rgb).map_err(|e| e.to_string())?;
            Ok(out)
        })
        .collect::<Result<_, String>>()?;
    let mut out = Vec::with_capacity(parts.iter().map(|p| p.len()).sum());
    for (i, part) in parts.iter().enumerate() {
        let (height_at, data_at) = inside(part).ok_or("the encoder's output can't be read")?;
        if i == 0 {
            out.extend(&part[..data_at]);
            out[height_at..height_at + 2].copy_from_slice(&(h as u16).to_be_bytes());
        } else {
            out.extend([0xFF, 0xD0 + ((i - 1) % 8) as u8]);
        }
        out.extend(&part[data_at..part.len() - 2]);
    }
    out.extend([0xFF, 0xD9]);
    Ok(out)
}

/// Where a JPEG says its height, and where its picture data starts.
fn inside(j: &[u8]) -> Option<(usize, usize)> {
    let (mut i, mut height) = (2, None);
    loop {
        let (m, len) = (*j.get(i + 1)?, u16::from_be_bytes([*j.get(i + 2)?, *j.get(i + 3)?]) as usize);
        match m {
            0xC0..=0xC2 => height = Some(i + 5),
            0xDA => return Some((height?, i + 2 + len)),
            _ => {}
        }
        i += 2 + len;
    }
}

/// Pixels across and down of a picture of any kind, whatever its name says.
fn size_of(file: &[u8]) -> Result<(u32, u32), String> {
    let r = image::ImageReader::new(std::io::Cursor::new(file)).with_guessed_format().map_err(|e| e.to_string())?;
    r.into_dimensions().map_err(|e| e.to_string())
}

/// Read the finished file back before it counts: the size of a copy (which can be a
/// PNG), and of a JPEG we made all of its data, at an eighth of the size.
fn check(jpeg: &[u8], size: (u32, u32), ours: bool) -> Result<(), String> {
    if !ours {
        return if size_of(jpeg)? == size { Ok(()) } else { Err("the new file has the wrong size".into()) };
    }
    let mut d = jpeg_decoder::Decoder::new(std::io::Cursor::new(jpeg));
    d.read_info().map_err(|e| format!("the new JPEG can't be read: {e}"))?;
    let i = d.info().ok_or("the new JPEG can't be read")?;
    if (i.width as u32, i.height as u32) != size {
        return Err("the new JPEG has the wrong size".into());
    }
    d.scale(i.width / 8 + 1, i.height / 8 + 1).map_err(|e| e.to_string())?;
    d.decode().map_err(|e| format!("the new JPEG can't be read: {e}"))?;
    Ok(())
}

/// Write under a name nobody else has: first as `.part`, then renamed.
fn save(dir: &Path, src: &Path, bytes: &[u8], copied: bool) -> Result<PathBuf, String> {
    static NAMING: Mutex<()> = Mutex::new(());
    static N: AtomicU64 = AtomicU64::new(0);
    let stem = src.file_stem().map_or("photo".into(), |s| s.to_string_lossy().into_owned());
    let ext = src.extension().filter(|_| copied).map_or("jpg".into(), |e| e.to_string_lossy().into_owned());
    let tmp = dir.join(format!("{stem}.{}-{}.part", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    crate::procs::scratch_add(&tmp);
    let write = || {
        std::fs::write(&tmp, bytes)?;
        if std::fs::metadata(&tmp)?.len() != bytes.len() as u64 {
            return Err(std::io::Error::other("the disk is full"));
        }
        // Two photos of the same name finishing together must not pick one name.
        let _one = NAMING.lock();
        let file = uniquify(dir.join(format!("{stem}.{ext}")));
        std::fs::rename(&tmp, &file)?;
        Ok(file)
    };
    let made = write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("the new file can't be written: {e}")
    });
    crate::procs::scratch_remove(&tmp);
    made
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub photos: usize,
    /// About how much the new files will take.
    pub bytes: u64,
    /// What the originals take now.
    pub original_bytes: u64,
}

/// How many photos are really encoded for an estimate, and how many headers are
/// read (thousands of files on a hard disk would take a minute).
const TRY: usize = 3;
const LOOK_AT: usize = 60;

/// How much space an export would take: a few of the photos are really made, in
/// memory, and the rest worked out from their size in pixels.
#[tauri::command]
pub async fn export_photos_estimate(paths: Vec<String>, options: ExportOptions) -> Result<Estimate, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let photos: Vec<&String> = paths.iter().filter(|p| crate::develop_cmds::is_photo(p)).collect();
        let original_bytes = photos.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
        // Even steps through the list, so one burst doesn't stand for all.
        let some: Vec<&String> = photos.iter().step_by(photos.len().div_ceil(LOOK_AT).max(1)).copied().collect();
        let sized: Vec<(&String, f64, Option<u64>)> = some.into_iter().filter_map(|p| outlook(Path::new(p), &options).map(|(px, copy)| (p, px, copy))).collect();
        let to_make: Vec<_> = sized.iter().filter(|s| s.2.is_none()).collect();
        let tries: Vec<_> = to_make.iter().step_by(to_make.len().div_ceil(TRY).max(1)).collect();
        let made: Vec<(f64, f64)> = tries
            .iter()
            .filter_map(|(p, px, _)| {
                let src = Path::new(p.as_str());
                let bytes = picture(src, crate::developed::of(src).as_deref(), &options, &|| false).ok()??.0;
                Some((*px, bytes.len() as f64))
            })
            .collect();
        let per_pixel = made.iter().map(|m| m.1).sum::<f64>() / made.iter().map(|m| m.0).sum::<f64>().max(1.0);
        let seen: f64 = sized.iter().map(|(_, px, copy)| copy.map_or(px * per_pixel, |b| b as f64)).sum();
        let bytes = if sized.is_empty() { 0.0 } else { seen / sized.len() as f64 * photos.len() as f64 };
        Ok(Estimate { photos: photos.len(), bytes: bytes as u64, original_bytes })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Pixels the new file will have, and its bytes if it is a plain copy.
fn outlook(src: &Path, o: &ExportOptions) -> Option<(f64, Option<u64>)> {
    let (w, h) = match media::classify(src) {
        Kind::Raw => raw::preview_size(src)?,
        _ => image::image_dimensions(src).unwrap_or((4000, 3000)),
    };
    let d = crate::developed::of(src);
    let (w, h) = match d.as_ref().and_then(|d| d.frame()) {
        Some(f) => photo::shape(src).map_or_else(|| f.size(w as usize, h as usize), |(w, h)| f.size(w, h)),
        None => (w as usize, h as usize),
    };
    let long = w.max(h) as f64;
    let k = o.max_edge.map_or(1.0, |m| (m as f64 / long).min(1.0));
    let copy = stays(src, o) && d.is_none() && k >= 1.0;
    let bytes = if copy { Some(std::fs::metadata(src).ok()?.len()) } else { None };
    Some((w as f64 * h as f64 * k * k, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: usize, h: usize) -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 255 / w) as u8, (y * 255 / h) as u8, if (x / 9 + y / 7) % 2 == 0 { 60 } else { 180 }])).collect()
    }

    /// Strips joined into one file decode to the picture that went in, whatever its
    /// size, and are what the encoder would have made in one go.
    #[test]
    fn a_jpeg_made_in_strips_is_one_jpeg() {
        for (w, h) in [(701, 523), (64, 16), (1200, 9), (33, 1000)] {
            for q in [Quality::High, Quality::Standard] {
                let px = scene(w, h);
                let j = encode(&px, w, h, q.numbers(), true).unwrap();
                check(&j, (w as u32, h as u32), true).unwrap();
                assert_eq!(media::icc_from_jpeg(&j), Some(crate::icc::srgb()));
                let back = image::load_from_memory(&j).unwrap().into_rgb8();
                let off = back.as_raw().iter().zip(&px).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / px.len() as f64;
                // Colour at half resolution can't follow the small squares of the scene.
                assert!(off < if q == Quality::High { 3.0 } else { 20.0 }, "{w}x{h} {q:?}: {off}");
                let mut one = Vec::new();
                let mut e = jpeg_encoder::Encoder::new(&mut one, q.numbers().0);
                e.set_sampling_factor(if q.numbers().1 { jpeg_encoder::SamplingFactor::F_1_1 } else { jpeg_encoder::SamplingFactor::F_2_2 });
                e.encode(&px, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).unwrap();
                assert_eq!(image::load_from_memory(&one).unwrap().into_rgb8(), back, "{w}x{h}");
            }
        }
    }

    #[test]
    fn a_broken_jpeg_never_counts() {
        let j = encode(&scene(400, 300), 400, 300, Quality::High.numbers(), true).unwrap();
        assert!(check(&j, (400, 300), true).is_ok());
        assert!(check(&j, (300, 400), true).is_err());
        assert!(check(&j[..200], (400, 300), true).is_err());
    }

    #[test]
    fn nothing_is_overwritten_and_nothing_left_behind() {
        let dir = std::env::temp_dir().join(format!("foxcull-photo-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.bmp");
        image::RgbImage::from_raw(400, 300, scene(400, 300)).unwrap().save(&src).unwrap();
        let go = |o: &ExportOptions| one(&src, None, o, &|| false).unwrap().unwrap();
        let o = ExportOptions::default();
        assert_eq!(go(&o).file, dir.join("a.jpg"));
        assert_eq!(go(&o).file, dir.join("a (2).jpg"));
        let small = ExportOptions { place: Place::Subfolder, folder: Some("Small".into()), max_edge: Some(200), quality: Quality::Small, ..o.clone() };
        let r = go(&small);
        assert_eq!(r.file, dir.join("Small").join("a.jpg"));
        assert_eq!(image::image_dimensions(&r.file).unwrap(), (200, 150));
        // A JPEG with nothing to do is the same file again.
        let copy = one(&dir.join("a.jpg"), None, &o, &|| false).unwrap().unwrap();
        assert!(copy.copied);
        assert_eq!(std::fs::read(&copy.file).unwrap(), std::fs::read(dir.join("a.jpg")).unwrap());
        // A PNG, a WebP and a GIF nobody touched stay what they are.
        for ext in ["png", "webp", "gif"] {
            let src = dir.join(format!("b.{ext}"));
            image::DynamicImage::from(image::RgbImage::from_raw(400, 300, scene(400, 300)).unwrap()).save(&src).unwrap();
            let r = one(&src, None, &o, &|| false).unwrap().unwrap();
            assert_eq!((r.copied, r.file), (true, dir.join(format!("b (2).{ext}"))));
        }
        // Stopped, or impossible: no file and no leftovers.
        let before = std::fs::read_dir(&dir).unwrap().count();
        assert!(one(&src, None, &o, &|| true).unwrap().is_none());
        assert!(one(&dir.join("gone.NEF"), None, &o, &|| false).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A JPEG made from a rejected RAW is no reject: "Delete rejected" would take it.
    #[test]
    fn a_reject_stays_with_the_original() {
        let dir = std::env::temp_dir().join(format!("foxcull-photo-marks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let drive = Drive::for_tests(crate::catalog::Catalog::open(&dir.join("c.sqlite")).unwrap(), &dir, &dir);
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let flag = |rel: &str| drive.db.export_entries(&[rel.to_string()]).unwrap().remove(0).decision.map(|d| (d.0, d.2));
        drive.db.set_rating("a.NEF", 4).unwrap();
        drive.db.set_flag("a.NEF", Some("reject".into())).unwrap();
        assert_eq!(marks(&drive, &at("a.NEF"), &at("a.jpg"), true, false), Ok(false));
        assert_eq!(flag("a.jpg"), Some((4, None)));
        drive.db.set_flag("b.NEF", Some("pick".into())).unwrap();
        assert_eq!(marks(&drive, &at("b.NEF"), &at("b.jpg"), true, true), Ok(true));
        assert_eq!((flag("b.jpg"), flag("b.NEF")), (Some((0, Some("pick".into()))), Some((0, Some("reject".into())))));
        drop(drive);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
