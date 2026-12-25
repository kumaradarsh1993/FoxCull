//! How loud a clip is along the way, for the outline the Edit window draws on
//! its sound. Kept beside the clip's other pictures, so it is worked out once.

use std::path::Path;
use std::process::Command;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;

/// Samples a second: plenty for an outline, and two hours still fit in memory.
const RATE: usize = 4000;
const PER_S: usize = 40;
const MOST: usize = 60_000;

/// The loudest moment (0..=100) of each short stretch, `wave_rate` of them a second.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ClipWave {
    pub wave: Vec<u8>,
    pub wave_rate: f64,
}

pub fn outline(samples: &[i16]) -> ClipWave {
    let per = (RATE / PER_S).max(samples.len().div_ceil(MOST));
    let wave = samples.chunks(per).map(|c| (c.iter().fold(0u32, |m, s| m.max(s.unsigned_abs() as u32)) * 100 / 32768) as u8).collect();
    ClipWave { wave, wave_rate: RATE as f64 / per as f64 }
}

fn keep(file: &Path, w: &ClipWave) {
    let mut bytes = w.wave_rate.to_le_bytes().to_vec();
    bytes.extend(&w.wave);
    let tmp = file.with_extension("wave.tmp");
    if std::fs::write(&tmp, bytes).is_err() || std::fs::rename(&tmp, file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}
fn kept(file: &Path) -> Option<ClipWave> {
    let b = std::fs::read(file).ok()?;
    let (rate, wave) = b.split_first_chunk::<8>()?;
    let wave_rate = f64::from_le_bytes(*rate);
    (wave_rate > 0.0 && wave_rate <= PER_S as f64).then(|| ClipWave { wave: wave.to_vec(), wave_rate })
}

/// One at a time: a film's worth of clips asks at once, from one drive.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn work_out(ffmpeg: &Path, src: &Path) -> Result<ClipWave, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-vn", "-dn", "-i"]).arg(src).args(["-map", "0:a:0", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No window, and below what the owner is doing.
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    let out = crate::procs::output_as_set(&mut cmd).map_err(|e| e.to_string())?;
    if out.stdout.len() < 2 {
        return Err("no sound in it".into());
    }
    let samples: Vec<i16> = out.stdout.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
    Ok(outline(&samples))
}

#[tauri::command]
pub async fn clip_wave(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<ClipWave, String> {
    let src = crate::commands::canonical_file(Path::new(&path))?;
    let cache = state.cache_dir.lock().clone();
    let ffmpeg = state.ffmpeg.clone().ok_or("ffmpeg not available")?;
    tauri::async_runtime::spawn_blocking(move || {
        let file = crate::video::wave_path(&cache, &src);
        if let Some(w) = kept(&file) {
            return Ok(w);
        }
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = kept(&file) {
            return Ok(w);
        }
        // Sixty clips can wait here; nobody looks at them once Edit is closed.
        if app.get_webview_window(crate::edit_screens::LABEL).is_none() {
            return Err("the Edit window is closed".into());
        }
        let w = work_out(&ffmpeg, &src)?;
        keep(&file, &w);
        Ok(w)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_says_how_loud() {
        let mut s = vec![0i16; RATE];
        s[RATE / 2] = i16::MIN;
        let w = outline(&s);
        assert_eq!((w.wave.len(), w.wave_rate), (PER_S, PER_S as f64));
        assert_eq!((w.wave[PER_S / 2], w.wave[0]), (100, 0));
        // Hours of it stay a size a page can draw.
        let long = outline(&vec![1000; RATE * 3600]);
        assert!(long.wave.len() <= MOST && (long.wave.len() as f64 / long.wave_rate - 3600.0).abs() < 1.0);
        let f = std::env::temp_dir().join(format!("foxcull-wave-{}", std::process::id()));
        keep(&f, &w);
        assert_eq!(kept(&f), Some(w));
        std::fs::remove_file(&f).unwrap();
    }
}
