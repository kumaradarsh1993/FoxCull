//! Files copied in Explorer, for a paste in the Edit window.
//!
//! The library's own Ctrl+C keeps its clips in the app (`stash_set("clips")`),
//! so a paste has two possible sources and takes the newer one. Windows counts
//! every change of the clipboard: the count at the library's copy is noted, and
//! files on the clipboard only win if it has moved on since.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::media;

static AT_LAST_COPY: AtomicU32 = AtomicU32::new(0);

/// Clips were just copied inside FoxCull: they are the newest thing copied.
pub fn copied_here() {
    AT_LAST_COPY.store(sys::count(), Ordering::SeqCst);
}

/// A copied (or dropped) file, as the Edit window takes them (`ClipRef` in types.ts).
#[derive(Serialize, Clone)]
pub struct Copied {
    path: String,
    name: String,
    /// "video" | "image" | "raw" | "audio" | "other"
    kind: &'static str,
    ext: String,
    mtime: i64,
    size: u64,
}

fn describe(p: &Path) -> Option<Copied> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let kind = if crate::commands::is_audio_file(p) { "audio" } else { media::classify(p).as_str() };
    Some(Copied {
        path: p.to_string_lossy().to_string(),
        name: p.file_name()?.to_string_lossy().to_string(),
        kind,
        ext: media::ext_lower(p),
        mtime: m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0),
        size: m.len(),
    })
}

/// These files for the Edit window, which may play them from now on. A folder
/// isn't one.
pub fn described(app: &AppHandle, paths: &[PathBuf]) -> Vec<Copied> {
    let out: Vec<Copied> = paths.iter().filter_map(|p| describe(p)).collect();
    for c in out.iter().filter(|c| c.kind != "other") {
        let _ = app.asset_protocol_scope().allow_file(&c.path);
    }
    out
}

/// The files copied in Explorer, if that was after the last copy in FoxCull.
#[tauri::command]
pub async fn copied_files(app: AppHandle) -> Result<Vec<Copied>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if sys::count() == AT_LAST_COPY.load(Ordering::SeqCst) {
            return Vec::new();
        }
        described(&app, &sys::files())
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(windows)]
mod sys {
    use super::PathBuf;
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn GetClipboardSequenceNumber() -> u32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn DragQueryFileW(drop: *mut c_void, i: u32, buf: *mut u16, len: u32) -> u32;
    }
    const CF_HDROP: u32 = 15;

    pub fn count() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    pub fn files() -> Vec<PathBuf> {
        // Another program can hold the clipboard for a moment.
        let open = (0..10).any(|i| {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            unsafe { OpenClipboard(std::ptr::null_mut()) != 0 }
        });
        if !open {
            return Vec::new();
        }
        let mut out = Vec::new();
        unsafe {
            let drop = GetClipboardData(CF_HDROP);
            if !drop.is_null() {
                for i in 0..DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0) {
                    let n = DragQueryFileW(drop, i, std::ptr::null_mut(), 0);
                    let mut buf = vec![0u16; n as usize + 1];
                    let got = DragQueryFileW(drop, i, buf.as_mut_ptr(), n + 1);
                    out.push(PathBuf::from(OsString::from_wide(&buf[..got as usize])));
                }
            }
            CloseClipboard();
        }
        out
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn count() -> u32 {
        0
    }
    pub fn files() -> Vec<super::PathBuf> {
        Vec::new()
    }
}
