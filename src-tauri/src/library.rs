//! Library commands about where files came from: their camera, and whether they
//! are copies from Google Photos. (`cameras.rs` reads the files, `library_db.rs`
//! remembers.)

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::cameras::{self, Shot, Sidecar};
use crate::catalog::Catalog;
use crate::commands::{rel_of, AppState};
use crate::library_db::CameraRow;
use crate::media;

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
