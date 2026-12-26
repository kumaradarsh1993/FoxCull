//! Films: what the Edit window keeps. One small JSON file per film in
//! `<app data>/films`, written by the window (its shape: `src/lib/edit/film-file.ts`).
//!
//! A film holds no media, only paths and times, so it is a few KB and can be
//! written after every change. What this file is for is not losing it:
//!
//! - **Written whole or not at all:** to a file beside it, flushed to the disk,
//!   then renamed over it. A crash or a power cut leaves the old one or the new.
//! - **The one before is kept** (`<id>.prev`, at least ten minutes older), and
//!   is what opens should the film itself ever be unreadable.
//! - **A film written by an older FoxCull is kept** as it was (`<id>.v3`), for
//!   good, when this one first writes it in its own form.
//! - **Deleting is a move** to `films/deleted`, emptied after 30 days.
//! - **Files that move take their films along:** a move or a relink in the
//!   library rewrites the paths here, and `film_find` looks for the rest.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::log;
use crate::media::{self, Kind};

const PREV_AGE: Duration = Duration::from_secs(10 * 60);
const DELETED_KEPT: Duration = Duration::from_secs(30 * 24 * 3600);
/// Far more than any film needs; a guard, not a budget.
const MAX_BYTES: usize = 4 << 20;

pub fn dir(data_root: &Path) -> PathBuf {
    data_root.join("films")
}
fn good_id(id: &str) -> bool {
    (3..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn file(d: &Path, id: &str) -> PathBuf {
    d.join(format!("{id}.json"))
}
fn prev(d: &Path, id: &str) -> PathBuf {
    d.join(format!("{id}.prev"))
}
fn picture(d: &Path, id: &str) -> PathBuf {
    d.join(format!("{id}.jpg"))
}
fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
fn age(p: &Path) -> Option<Duration> {
    std::fs::metadata(p).ok()?.modified().ok()?.elapsed().ok()
}

/// All of `bytes` at `path`, or what was there before.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?; // on the disk before it takes the old one's name
    drop(f);
    std::fs::rename(&tmp, path)
}

fn parse(p: &Path) -> Option<Value> {
    let v: Value = serde_json::from_slice(&std::fs::read(p).ok()?).ok()?;
    v.is_object().then_some(v)
}
/// The film, or the version before it when the film can't be read.
fn read(d: &Path, id: &str) -> Option<Value> {
    if let Some(v) = parse(&file(d, id)) {
        return Some(v);
    }
    let old = parse(&prev(d, id))?;
    log::line(&format!("FILM {id} couldn't be read, the version before it was used"));
    Some(old)
}

fn write(d: &Path, id: &str, json: &str) -> Result<(), String> {
    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    let (now, old) = (file(d, id), prev(d, id));
    // Only a readable film is worth keeping as "the one before".
    if now.exists() && age(&old).is_none_or(|a| a > PREV_AGE) && parse(&now).is_some() {
        let keep = d.join(format!("{id}.keep"));
        if std::fs::copy(&now, &keep).is_ok() && std::fs::rename(&keep, &old).is_ok() {
            // A copy keeps the original's time; its age counts from now.
            let _ = filetime::set_file_mtime(&old, filetime::FileTime::now());
        }
    }
    // Written in an older form until now: that one stays, for good.
    let form = |v: &Value| v["v"].as_u64().unwrap_or(0);
    if let (Some(before), Ok(next)) = (parse(&now), serde_json::from_str::<Value>(json)) {
        let kept = d.join(format!("{id}.v{}", form(&before)));
        if form(&before) < form(&next) && !kept.exists() {
            std::fs::copy(&now, &kept).map_err(|e| e.to_string())?;
        }
    }
    write_whole(&now, json.as_bytes()).map_err(|e| e.to_string())
}

/// A film in the list: everything the start screen shows, without opening it.
#[derive(Serialize, Clone, Debug)]
pub struct FilmHead {
    pub id: String,
    pub name: String,
    pub clips: u64,
    pub seconds: f64,
    /// Milliseconds since 1970.
    pub edited: u64,
    /// Its picture, if it has one yet, and when that was made.
    pub picture: Option<String>,
    pub pictured: u64,
    /// The files it uses.
    pub paths: Vec<String>,
}

fn head(d: &Path, id: &str, v: &Value) -> FilmHead {
    let h = &v["head"];
    let pic = picture(d, id);
    FilmHead {
        id: id.into(),
        name: v["name"].as_str().unwrap_or("Film").into(),
        clips: h["clips"].as_u64().unwrap_or(0),
        seconds: h["seconds"].as_f64().unwrap_or(0.0),
        edited: v["edited"].as_u64().unwrap_or(0),
        picture: pic.exists().then(|| pic.to_string_lossy().to_string()),
        pictured: std::fs::metadata(&pic).and_then(|m| m.modified()).map(ms).unwrap_or(0),
        paths: v["files"].as_array().map(|a| a.iter().filter_map(|f| f["p"].as_str().map(String::from)).collect()).unwrap_or_default(),
    }
}

fn ids(d: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.to_string();
            let ext = p.extension()?;
            ((ext == "json" || ext == "prev") && good_id(&id)).then_some(id)
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn drop_old_deletes(d: &Path) {
    for e in std::fs::read_dir(d.join("deleted")).into_iter().flatten().flatten() {
        if age(&e.path()).is_some_and(|a| a > DELETED_KEPT) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[derive(Serialize)]
pub struct FilmList {
    /// Newest first.
    pub films: Vec<FilmHead>,
    /// The film that was open, if it still exists.
    pub open: Option<String>,
}

fn open_id(d: &Path) -> Option<String> {
    let id = std::fs::read_to_string(d.join("open.txt")).ok()?.trim().to_string();
    (good_id(&id) && (file(d, &id).exists() || prev(d, &id).exists())).then_some(id)
}

#[tauri::command]
pub async fn films_list(app: AppHandle, state: State<'_, AppState>) -> Result<FilmList, String> {
    let d = dir(&state.data_root);
    let _ = std::fs::create_dir_all(&d);
    // The start screen shows their pictures.
    let _ = app.asset_protocol_scope().allow_directory(&d, false);
    tauri::async_runtime::spawn_blocking(move || {
        drop_old_deletes(&d);
        let mut films: Vec<FilmHead> = ids(&d).iter().filter_map(|id| read(&d, id).map(|v| head(&d, id, &v))).collect();
        films.sort_by_key(|f| std::cmp::Reverse(f.edited));
        FilmList { films, open: open_id(&d) }
    })
    .await
    .map_err(|e| e.to_string())
}

/// The film that is open (or was, when the Edit window last closed).
#[tauri::command]
pub fn film_now(state: State<'_, AppState>) -> Option<FilmHead> {
    let d = dir(&state.data_root);
    let id = open_id(&d)?;
    read(&d, &id).map(|v| head(&d, &id, &v))
}

/// Which film is open: remembered so it comes back after a crash.
#[tauri::command]
pub fn film_set_open(state: State<'_, AppState>, id: Option<String>) -> Result<(), String> {
    let d = dir(&state.data_root);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    write_whole(&d.join("open.txt"), id.unwrap_or_default().as_bytes()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn film_load(state: State<'_, AppState>, id: String) -> Result<Value, String> {
    if !good_id(&id) {
        return Err("no such film".into());
    }
    read(&dir(&state.data_root), &id).ok_or_else(|| "That film isn't there any more.".into())
}

#[tauri::command]
pub async fn film_save(state: State<'_, AppState>, id: String, json: String) -> Result<(), String> {
    if !good_id(&id) || json.len() > MAX_BYTES || serde_json::from_str::<Value>(&json).map(|v| !v.is_object()).unwrap_or(true) {
        return Err("that isn't a film".into());
    }
    let d = dir(&state.data_root);
    tauri::async_runtime::spawn_blocking(move || write(&d, &id, &json)).await.map_err(|e| e.to_string())?
}

/// The version before this one, and when it was written.
#[tauri::command]
pub fn film_before(state: State<'_, AppState>, id: String) -> Option<(Value, u64)> {
    let p = good_id(&id).then(|| prev(&dir(&state.data_root), &id))?;
    let v = parse(&p)?;
    let when = v["edited"].as_u64().filter(|t| *t > 0).unwrap_or_else(|| std::fs::metadata(&p).and_then(|m| m.modified()).map(ms).unwrap_or(0));
    Some((v, when))
}

#[tauri::command]
pub fn film_rename(state: State<'_, AppState>, id: String, name: String) -> Result<(), String> {
    let d = dir(&state.data_root);
    let mut v = good_id(&id).then(|| read(&d, &id)).flatten().ok_or("That film isn't there any more.")?;
    v["name"] = Value::String(name);
    v["named"] = Value::Bool(true);
    write(&d, &id, &v.to_string())
}

fn shift(from: &Path, to: &Path, id: &str) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for ext in ["prev", "jpg", "v2", "v3", "json"] {
        let (a, b) = (from.join(format!("{id}.{ext}")), to.join(format!("{id}.{ext}")));
        if a.exists() {
            std::fs::rename(&a, &b).map_err(|e| e.to_string())?;
            // The 30 days count from here.
            let _ = filetime::set_file_mtime(&b, filetime::FileTime::now());
        }
    }
    Ok(())
}
#[tauri::command]
pub fn film_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let d = dir(&state.data_root);
    if good_id(&id) { shift(&d, &d.join("deleted"), &id) } else { Err("no such film".into()) }
}
#[tauri::command]
pub fn film_undelete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let d = dir(&state.data_root);
    if good_id(&id) { shift(&d.join("deleted"), &d, &id) } else { Err("no such film".into()) }
}

/// Make the film's picture from its first clip, small enough to keep: it shows
/// even while the clips' drive is unplugged.
#[tauri::command]
pub async fn film_picture(state: State<'_, AppState>, id: String, path: String) -> Result<(), String> {
    if !good_id(&id) {
        return Err("no such film".into());
    }
    let (d, cache, ffmpeg) = (dir(&state.data_root), state.cache_dir.lock().clone(), state.ffmpeg.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(&path);
        let made = match media::classify(&src) {
            Kind::Video => crate::video::ensure_poster(&cache, ffmpeg.as_deref(), &src)?,
            k @ (Kind::Image | Kind::Raw) => crate::thumbs::ensure(&cache, &src, k, 320)?,
            Kind::Other => return Err("no picture in that".into()),
        };
        let img = image::open(made).map_err(|e| e.to_string())?.thumbnail(320, 320).to_rgb8();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 72).encode_image(&img).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        write_whole(&picture(&d, &id), &out).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ── the files a film uses ──────────────────────────────────────────────────

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FileFacts {
    pub size: u64,
    /// Seconds since 1970.
    pub mtime: i64,
}
fn facts(p: &Path) -> Option<FileFacts> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let mtime = m.modified().ok()?.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    Some(FileFacts { size: m.len(), mtime })
}

/// Which of these are there, and as they were? Lets the window play the ones
/// that are: a film can use a drive the library hasn't opened since launch.
#[tauri::command]
pub async fn film_files(app: AppHandle, paths: Vec<String>) -> Result<Vec<Option<FileFacts>>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|p| {
                let p = Path::new(p);
                let f = facts(p)?;
                if media::is_media(p) {
                    let _ = app.asset_protocol_scope().allow_file(p);
                }
                Some(f)
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct Lost {
    pub path: String,
    /// 0 = not known (a film from before sizes were kept).
    #[serde(default)]
    pub size: u64,
}

/// Look for files a film can't find: under another drive letter first, then
/// wherever a FoxCull catalog on a connected drive knows the same name. Size
/// has to match; with no size known, only a single candidate will do.
#[tauri::command]
pub async fn film_find(state: State<'_, AppState>, lost: Vec<Lost>, letters: bool) -> Result<Vec<Option<String>>, String> {
    let data_root = state.data_root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let roots: Vec<PathBuf> = crate::commands::list_drives().into_iter().map(|d| PathBuf::from(d.path)).collect();
        let names: Vec<String> = lost.iter().map(|l| file_name(&l.path)).collect();
        let mut known: Vec<Vec<PathBuf>> = vec![Vec::new(); lost.len()];
        for root in &roots {
            for (i, rel) in crate::commands::catalog_names(&data_root, root, &names) {
                known[i].push(root.join(rel));
            }
        }
        lost.iter().zip(known).map(|(l, k)| pick(l, &roots, k, drive_there(&l.path), letters).map(|p| p.to_string_lossy().to_string())).collect()
    })
    .await
    .map_err(|e| e.to_string())
}

fn file_name(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

/// Is the drive this file is on connected?
fn drive_there(path: &str) -> bool {
    let p = path.replace('\\', "/");
    let end = |after: usize, parts: usize| p[after..].match_indices('/').nth(parts - 1).map_or(p.len(), |(i, _)| after + i);
    if p.as_bytes().get(1) == Some(&b':') {
        Path::new(&format!("{}\\", &path[..2])).exists()
    } else if p.starts_with("//") {
        Path::new(&format!("{}\\", &path[..end(2, 2)])).exists()
    } else if p.starts_with("/Volumes/") {
        Path::new(&p[..end(9, 1)]).exists()
    } else {
        true
    }
}

/// `here`: its drive is connected, so the file itself was moved. When the drive is
/// away, a copy somewhere else is not what the film was made of (it may be an old
/// backup): then only the same place on a drive with another letter counts, and
/// only if `letters` (a film being opened).
fn pick(l: &Lost, roots: &[PathBuf], known: Vec<PathBuf>, here: bool, letters: bool) -> Option<PathBuf> {
    let fits = |p: &Path| facts(p).is_some_and(|f| l.size == 0 || f.size == l.size);
    // "P:\Trip\a.mp4" is now "Q:\Trip\a.mp4": the card got another letter.
    if (here || letters) && l.path.as_bytes().get(1) == Some(&b':') {
        let rest = l.path[2..].trim_start_matches(['/', '\\']);
        let moved: Vec<PathBuf> = roots.iter().map(|r| r.join(rest)).filter(|p| fits(p)).collect();
        if moved.len() == 1 || (l.size > 0 && !moved.is_empty()) {
            return moved.into_iter().next();
        }
    }
    if !here {
        return None;
    }
    let mut hits: Vec<PathBuf> = known.into_iter().filter(|p| fits(p)).collect();
    hits.sort();
    hits.dedup();
    if hits.len() == 1 || l.size > 0 { hits.into_iter().next() } else { None }
}

fn same_path(a: &str, b: &str) -> bool {
    let n = |s: &str| {
        let s = s.replace('\\', "/");
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    n(a) == n(b)
}

/// Rewrite moved paths in one film. True if it used any of them.
fn follow(v: &mut Value, pairs: &[(String, String)]) -> bool {
    let mut hit = false;
    for f in v["files"].as_array_mut().into_iter().flatten() {
        let Some(to) = f["p"].as_str().and_then(|p| pairs.iter().find(|(from, _)| same_path(from, p))).map(|(_, to)| to.clone()) else { continue };
        f["n"] = Value::String(file_name(&to));
        f["p"] = Value::String(to);
        hit = true;
    }
    hit
}

/// A path as the library and the films write it. What moves files works with
/// Windows' long form (`\\?\P:\Trip\a.mp4`), and a drive letter can stand for a
/// folder somewhere else. `root`: the open library, as written and as it is.
pub(crate) fn spelled(p: &str, root: Option<&(PathBuf, PathBuf)>) -> String {
    if let Some(rest) = root.and_then(|(_, real)| Path::new(p).strip_prefix(real).ok()) {
        return root.unwrap().0.join(rest).to_string_lossy().to_string();
    }
    match p.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => p.strip_prefix(r"\\?\").unwrap_or(p).to_string(),
    }
}

/// Files moved or were found again (absolute paths, from → to): every film that
/// uses them follows, and both windows are told: Edit has one open.
pub fn moved(app: &AppHandle, pairs: Vec<(String, String)>) {
    if pairs.is_empty() {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else { return };
    let root = state.root.lock().clone().and_then(|r| Some((std::fs::canonicalize(&r).ok()?, r))).map(|(real, r)| (r, real));
    let pairs: Vec<(String, String)> = pairs.iter().map(|(a, b)| (spelled(a, root.as_ref()), spelled(b, root.as_ref()))).collect();
    let d = dir(&state.data_root);
    for id in ids(&d) {
        let Some(mut v) = read(&d, &id) else { continue };
        if follow(&mut v, &pairs) {
            if let Err(e) = write(&d, &id, &v.to_string()) {
                log::line(&format!("FILM {id} couldn't follow a move: {e}"));
            }
        }
    }
    let _ = app.emit("film-files-moved", pairs);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("foxcull-films-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn film(name: &str, paths: &[&str]) -> String {
        serde_json::json!({ "v": 3, "name": name, "edited": 5, "head": { "clips": 2, "seconds": 4.5 },
            "files": paths.iter().map(|p| serde_json::json!({ "p": p, "n": file_name(p) })).collect::<Vec<_>>() })
        .to_string()
    }

    #[test]
    fn a_broken_film_opens_as_the_version_before() {
        let d = scratch("broken");
        write(&d, "abc", &film("one", &[])).unwrap();
        write(&d, "abc", &film("two", &[])).unwrap();
        assert_eq!(read(&d, "abc").unwrap()["name"], "two");
        assert_eq!(parse(&prev(&d, "abc")).unwrap()["name"], "one");
        // Ten minutes haven't passed: the kept one stays the older one.
        write(&d, "abc", &film("three", &[])).unwrap();
        assert_eq!(parse(&prev(&d, "abc")).unwrap()["name"], "one");
        std::fs::write(file(&d, "abc"), b"{\"v\":3,\"na").unwrap();
        assert_eq!(read(&d, "abc").unwrap()["name"], "one");
        // And saving over a broken one doesn't keep the broken one.
        write(&d, "abc", &film("four", &[])).unwrap();
        assert_eq!(parse(&prev(&d, "abc")).unwrap()["name"], "one");
        // Only the version before is left (cut off between two renames).
        std::fs::remove_file(file(&d, "abc")).unwrap();
        assert_eq!(ids(&d), ["abc"]);
        assert_eq!(read(&d, "abc").unwrap()["name"], "one");
        assert!(!d.join("abc.tmp").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn deleting_can_be_undone() {
        let d = scratch("delete");
        write(&d, "abc", &film("one", &[])).unwrap();
        std::fs::write(picture(&d, "abc"), b"x").unwrap();
        shift(&d, &d.join("deleted"), "abc").unwrap();
        assert!(ids(&d).is_empty());
        drop_old_deletes(&d);
        shift(&d.join("deleted"), &d, "abc").unwrap();
        let h = head(&d, "abc", &read(&d, "abc").unwrap());
        assert_eq!((h.name.as_str(), h.clips, h.seconds), ("one", 2, 4.5));
        assert!(h.picture.is_some());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_older_form_of_a_film_stays() {
        let d = scratch("form");
        let newer = |name: &str| film(name, &[]).replace("\"v\":3", "\"v\":4");
        write(&d, "abc", &film("old", &[])).unwrap();
        assert!(!d.join("abc.v3").exists());
        write(&d, "abc", &newer("new")).unwrap();
        write(&d, "abc", &newer("newest")).unwrap();
        assert_eq!(parse(&d.join("abc.v3")).unwrap()["name"], "old");
        assert_eq!(ids(&d), ["abc"]);
        // It goes and comes back with its film.
        shift(&d, &d.join("deleted"), "abc").unwrap();
        assert!(!d.join("abc.v3").exists());
        shift(&d.join("deleted"), &d, "abc").unwrap();
        assert_eq!(parse(&d.join("abc.v3")).unwrap()["name"], "old");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_film_follows_its_files() {
        let mut v: Value = serde_json::from_str(&film("x", &["Y:/Trip/A.MP4", "Y:/Trip/b.mp4"])).unwrap();
        assert!(follow(&mut v, &[(if cfg!(windows) { "Y:\\Trip\\a.mp4" } else { "Y:/Trip/A.MP4" }.into(), "Y:\\Keep\\a (1).mp4".into())]));
        assert_eq!(v["files"][0]["p"], "Y:\\Keep\\a (1).mp4");
        assert_eq!(v["files"][0]["n"], "a (1).mp4");
        assert_eq!(v["files"][1]["p"], "Y:/Trip/b.mp4");
        assert!(!follow(&mut v, &[("Y:/Other/b.mp4".into(), "Z:/b.mp4".into())]));
    }

    #[cfg(windows)]
    #[test]
    fn long_paths_are_written_short() {
        assert_eq!(spelled(r"\\?\P:\Trip\a.mp4", None), r"P:\Trip\a.mp4");
        assert_eq!(spelled(r"\\?\UNC\nas\film\a.mp4", None), r"\\nas\film\a.mp4");
        assert_eq!(spelled(r"P:\Trip\a.mp4", None), r"P:\Trip\a.mp4");
        let root = (PathBuf::from(r"Y:\"), PathBuf::from(r"\\?\D:\lib"));
        assert_eq!(spelled(r"\\?\D:\lib\Trip\a.mp4", Some(&root)), r"Y:\Trip\a.mp4");
        assert_eq!(spelled(r"\\?\E:\Trip\a.mp4", Some(&root)), r"E:\Trip\a.mp4");
    }

    #[test]
    fn a_lost_file_is_found_by_name_and_size() {
        let d = scratch("find");
        let (a, b) = (d.join("one"), d.join("two"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("v.mp4"), b"12345").unwrap();
        std::fs::write(b.join("v.mp4"), b"123").unwrap();
        let known = vec![a.join("v.mp4"), b.join("v.mp4"), d.join("gone.mp4")];
        let lost = |size| Lost { path: "/x/v.mp4".into(), size };
        assert_eq!(pick(&lost(3), &[], known.clone(), true, false), Some(b.join("v.mp4")));
        // Its drive is unplugged: a copy elsewhere isn't it.
        assert_eq!(pick(&lost(3), &[], known.clone(), false, true), None);
        assert_eq!(pick(&lost(9), &[], known.clone(), true, true), None);
        // Two of that name and no size to tell them apart: ask, don't guess.
        assert_eq!(pick(&lost(0), &[], known.clone(), true, true), None);
        assert_eq!(pick(&lost(0), &[], known[..1].to_vec(), true, true), Some(a.join("v.mp4")));
        // Another drive letter.
        let l = Lost { path: "Q:\\one/v.mp4".into(), size: 5 };
        assert_eq!(pick(&l, &[d.clone()], vec![], false, true), Some(d.join("one/v.mp4")));
        assert_eq!(pick(&l, &[d.clone()], vec![], false, false), None);
        assert!(drive_there(&a.join("v.mp4").to_string_lossy()));
        assert!(!drive_there("/Volumes/no such drive/v.mp4"));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
