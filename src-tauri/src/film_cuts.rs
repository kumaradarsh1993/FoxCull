//! Where a cut would really start if the file is copied and not re-encoded.
//!
//! A copy can only begin at a full frame. Phones write one every second, a Mavic
//! one every five: a copy cut there can start seconds before the film does. The
//! export sheet asks, says so, and re-encodes when it matters.

use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use tauri::State;

use crate::commands::AppState;

#[derive(Deserialize, Clone)]
pub struct Cut {
    pub path: String,
    pub in_s: f64,
}

/// The time of the first packet in ffmpeg's `framecrc` list:
/// "#tb 0: 1/25000" and "0, 240000, 240000, 1000, …".
fn first_at(list: &str) -> Option<f64> {
    let (n, d) = list.lines().find_map(|l| l.strip_prefix("#tb 0:"))?.trim().split_once('/')?;
    let row = list.lines().find(|l| l.starts_with("0,"))?;
    let pts: f64 = row.split(',').nth(2)?.trim().parse().ok()?;
    Some(pts * n.parse::<f64>().ok()? / d.parse::<f64>().ok()?)
}

fn start_of(ffmpeg: &Path, cut: &Cut) -> Option<f64> {
    if cut.in_s < 0.001 {
        return Some(0.0);
    }
    let src = crate::commands::canonical_file(Path::new(&cut.path)).ok()?;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{:.6}", cut.in_s), "-i"])
        .arg(&src)
        .args(["-map", "0:v:0", "-c", "copy", "-frames:v", "1", "-copyts", "-f", "framecrc", "-"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no window
    }
    let out = crate::procs::output_as_set(&mut cmd).ok()?;
    first_at(&String::from_utf8_lossy(&out.stdout)).map(|t| t.clamp(0.0, cut.in_s))
}

/// For each cut, when a copy of it would start (null: it couldn't be read).
#[tauri::command]
pub async fn copy_starts(state: State<'_, AppState>, cuts: Vec<Cut>) -> Result<Vec<Option<f64>>, String> {
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    tauri::async_runtime::spawn_blocking(move || {
        // Four at a time: sixty cuts take a few seconds.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let found = std::sync::Mutex::new(vec![None; cuts.len()]);
        std::thread::scope(|s| {
            for _ in 0..cuts.len().min(4) {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(cut) = cuts.get(i) else { break };
                    let at = start_of(&ffmpeg, cut);
                    found.lock().unwrap_or_else(|e| e.into_inner())[i] = at;
                });
            }
        });
        found.into_inner().unwrap_or_else(|e| e.into_inner())
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_packet_is_read() {
        let list = "#software: Lavf62\n#tb 0: 1/25000\n#media_type 0: video\n0,     240000,     240000,     1000,   720540, 0x2283ce3f\n";
        assert_eq!(first_at(list), Some(9.6));
        // Pictures shown in another order than they are stored.
        assert_eq!(first_at("#tb 0: 1001/30000\n0, 28, 30, 1, 5, 0x0\n"), Some(1.001));
        assert_eq!(first_at("#tb 0: 1/25000\n"), None);
    }
}
