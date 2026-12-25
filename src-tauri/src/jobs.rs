//! What long jobs have in common, apart from their ffmpeg side (`procs.rs`):
//! the computer stays awake for them, the taskbar shows how far they are,
//! FoxCull asks before it closes on them, and a drive that is gone or full ends
//! a whole job with one sentence instead of one error per file.
//!
//! See `docs/design/activity.md`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::away::drive_name;
use crate::commands::AppState;

// ── what is running ─────────────────────────────────────────────────────────

/// What the library window says is going on. It knows every job, its own ones
/// too, and which of them the owner is waiting for.
#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    /// Work the owner started and that isn't finished ("Copying 24 items").
    jobs: Vec<String>,
    /// How far all of it is, 0 to 1; missing when nobody can tell.
    done: Option<f64>,
    paused: bool,
    /// One of them failed and nobody has looked yet.
    trouble: bool,
}

static WORK: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Is there work the owner is waiting for? Asked before FoxCull closes.
pub fn waiting_for_us() -> bool {
    !WORK.lock().is_empty()
}

/// The library window reports what runs, whenever that changes.
#[tauri::command]
pub fn work_running(app: AppHandle, work: Work) {
    *WORK.lock() = work.jobs.clone();
    // A paused job needs nobody: let the computer sleep if it wants to.
    awake::keep(!work.jobs.is_empty() && !work.paused);
    show_on_taskbar(&app, &work);
}

/// The bar on FoxCull's button in the taskbar (the Dock on a Mac), for the
/// times its window is behind something else.
fn show_on_taskbar(app: &AppHandle, work: &Work) {
    use tauri::window::{ProgressBarState, ProgressBarStatus};
    let Some(main) = app.get_webview_window("main") else { return };
    let status = match work {
        w if w.jobs.is_empty() && w.trouble => ProgressBarStatus::Error,
        w if w.jobs.is_empty() => ProgressBarStatus::None,
        w if w.paused => ProgressBarStatus::Paused,
        w if w.done.is_none() => ProgressBarStatus::Indeterminate,
        _ => ProgressBarStatus::Normal,
    };
    let progress = match status {
        ProgressBarStatus::Error => Some(100),
        _ => work.done.map(|d| (d.clamp(0.0, 1.0) * 100.0) as u64),
    };
    let _ = main.set_progress_bar(ProgressBarState { status: Some(status), progress });
}

/// "Finish first, then close": every window goes to the taskbar and the work
/// goes on. The library closes FoxCull when the last job is done.
#[tauri::command]
pub fn out_of_the_way(app: AppHandle) {
    for w in app.webview_windows().values() {
        let _ = w.minimize();
    }
}

/// A job failed while FoxCull was waiting to close: say so on the taskbar, and
/// stay, instead of coming to the front.
#[tauri::command]
pub fn look_at_me(app: AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
}

/// Pause a running job, or let it go on. False when it was so already.
#[tauri::command]
pub fn pause_job(id: String, paused: bool) -> bool {
    crate::procs::set_paused(&id, paused)
}

// ── the computer stays awake ────────────────────────────────────────────────

/// While somebody waits for a job the computer doesn't fall asleep by itself.
/// The screen still may, and closing the lid still works as it always does.
mod awake {
    use super::*;

    static ON: AtomicBool = AtomicBool::new(false);

    pub fn keep(on: bool) {
        if ON.swap(on, Ordering::SeqCst) != on {
            crate::log::line(if on { "AWAKE while jobs run" } else { "AWAKE no longer needed" });
            set(on);
        }
    }

    /// Windows ties the request to a thread and drops it when that thread ends.
    #[cfg(windows)]
    fn set(on: bool) {
        extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const CONTINUOUS: u32 = 0x8000_0000;
        const SYSTEM_REQUIRED: u32 = 0x0000_0001;
        static HOLDER: Mutex<Option<std::thread::Thread>> = Mutex::new(None);
        if let Some(t) = HOLDER.lock().take() {
            t.unpark();
        }
        if on {
            let made = std::thread::Builder::new().name("awake".into()).spawn(|| {
                // SAFETY: takes flags, touches no memory.
                unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM_REQUIRED) };
                while ON.load(Ordering::SeqCst) {
                    std::thread::park_timeout(std::time::Duration::from_secs(30));
                }
            });
            *HOLDER.lock() = made.ok().map(|h| h.thread().clone());
        }
    }

    /// `caffeinate` ships with macOS; `-w` makes it end with FoxCull.
    #[cfg(target_os = "macos")]
    fn set(on: bool) {
        static CHILD: Mutex<Option<std::process::Child>> = Mutex::new(None);
        let mut child = CHILD.lock();
        if let Some(mut c) = child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if on {
            *child = std::process::Command::new("caffeinate").args(["-i", "-w", &std::process::id().to_string()]).spawn().ok();
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn set(_: bool) {}
}

// ── drives ──────────────────────────────────────────────────────────────────

/// The folder a drive starts at, for "is it still there?".
fn top_of(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
    match s.as_bytes() {
        [c, b':', ..] if c.is_ascii_alphabetic() => PathBuf::from(format!("{}:\\", *c as char)),
        _ => match s.strip_prefix("/Volumes/").and_then(|r| r.split('/').next()) {
            Some(n) => Path::new("/Volumes").join(n),
            None => PathBuf::from("/"),
        },
    }
}

/// The number in "There is not enough space on the disk. (os error 112)".
fn os_code(err: &str) -> Option<i32> {
    let at = err.rfind("(os error ")? + "(os error ".len();
    err[at..].split(')').next()?.trim().parse().ok()
}

enum Fault {
    Full,
    Locked,
    Silent,
}

fn fault_of(err: &str) -> Option<Fault> {
    let code = os_code(err);
    #[cfg(windows)]
    let known = match code {
        Some(39 | 112) => Some(Fault::Full),
        Some(19) => Some(Fault::Locked),
        // Not ready, a device that doesn't work or was taken away, an I/O error,
        // a network drive that went.
        Some(21 | 23 | 31 | 55 | 59 | 64 | 121 | 433 | 483 | 1006 | 1117 | 1167) => Some(Fault::Silent),
        _ => None,
    };
    #[cfg(not(windows))]
    let known = match code {
        Some(libc::ENOSPC | libc::EDQUOT) => Some(Fault::Full),
        Some(libc::EROFS) => Some(Fault::Locked),
        Some(libc::EIO | libc::ENXIO | libc::ENODEV | libc::ESTALE) => Some(Fault::Silent),
        _ => None,
    };
    known.or_else(|| err.contains("the disk is full").then_some(Fault::Full))
}

/// Is `err` about a drive and not about this one file? Then the rest of the job
/// would fail the same way: stop, and say this. `None`: go on with the next file.
pub fn drive_fault(err: &str, from: &Path, to: &Path) -> Option<String> {
    for p in [from, to] {
        if !top_of(p).is_dir() {
            return Some(format!("{} isn't connected any more. Plug it in, then try again.", drive_name(p)));
        }
    }
    Some(match fault_of(err)? {
        Fault::Full => format!("{} is full. Make some room, then try again.", drive_name(to)),
        Fault::Locked => format!("{} can't be written to: it is locked. Unlock it, or choose another folder.", drive_name(to)),
        Fault::Silent => format!("{} stopped answering. Check its cable or card, then try again.", drive_name(if std::fs::read_dir(top_of(from)).is_err() { from } else { to })),
    })
}

/// How the open drive is doing.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveState {
    name: String,
    connected: bool,
    /// Bytes free; missing when the drive doesn't say.
    free: Option<u64>,
}

/// Cheap enough to ask every few seconds: Windows and macOS answer both from
/// memory, so it doesn't wake a drive that is asleep. `async`: one that hangs
/// must not hold up the window.
#[tauri::command(async)]
pub fn drive_state(state: State<'_, AppState>) -> Option<DriveState> {
    let root = state.root.lock().clone()?;
    let connected = root.is_dir();
    Some(DriveState {
        name: drive_name(&root),
        connected,
        free: connected.then(|| fs4::available_space(&root).ok()).flatten(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_that_is_full_or_gone_ends_the_job() {
        let here = std::env::temp_dir();
        #[cfg(windows)]
        let (full, locked, silent) = (112, 19, 1167);
        #[cfg(not(windows))]
        let (full, locked, silent) = (libc::ENOSPC, libc::EROFS, libc::EIO);
        let say = |n: i32| drive_fault(&std::io::Error::from_raw_os_error(n).to_string(), &here, &here);
        assert!(say(full).unwrap().contains("is full"));
        assert!(say(locked).unwrap().contains("locked"));
        assert!(say(silent).unwrap().contains("stopped answering"));
        // One file that is in use, or gone, is that file's own problem.
        assert_eq!(say(2), None);
        assert_eq!(drive_fault("couldn't remove the original: in use (os error 32)", &here, &here), None);
        assert!(drive_fault("the new file can't be written: the disk is full", &here, &here).unwrap().contains("is full"));
    }

    #[test]
    fn drives_have_names() {
        assert_eq!(drive_name(Path::new(r"\\?\e:\Photos\a.jpg")), "Drive E:");
        assert_eq!(drive_name(Path::new("/Volumes/Samsung T7/a.jpg")), "Samsung T7");
        assert_eq!(drive_name(Path::new("/Users/me/a.jpg")), "The drive");
        assert_eq!(os_code("copy failed: no room (os error 112)"), Some(112));
        assert_eq!(os_code("odd"), None);
    }
}
