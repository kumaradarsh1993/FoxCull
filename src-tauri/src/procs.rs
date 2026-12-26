//! Running ffmpeg children and half-written files: what a Pause, a Stop, a
//! Quit or a crash has to reach.
//!
//! - **Pause/Resume**: the job's ffmpeg is suspended in place (SIGSTOP/SIGCONT;
//!   NtSuspendProcess/NtResumeProcess on Windows). Its files stay open and it
//!   carries on exactly where it was. A convert-merge runs one ffmpeg per clip,
//!   so the paused state is kept per job too: a part that starts while paused is
//!   suspended the moment it's registered. Jobs that are FoxCull's own code (a
//!   copy, a photo export) wait in `hold` between two pieces of work.
//! - **Quit**: a child process outlives its parent, so quitting FoxCull used to
//!   leave ffmpeg working for nobody. On exit every child is killed and what it
//!   was writing removed, along with scratch paths (a convert-merge's work
//!   folder, a copy that hadn't finished).
//! - **A crash, or End task**: nothing of ours runs then, so Windows does it.
//!   Every ffmpeg is in a job object that ends with FoxCull (players and
//!   Explorer windows opened from FoxCull are not in it, and stay). The
//!   half-written files are in a journal, removed at the next start.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::LazyLock;

use parking_lot::Mutex;

#[derive(Clone, Copy)]
struct Proc {
    #[cfg(unix)]
    pid: i32,
    #[cfg(windows)]
    handle: isize,
}

#[cfg(windows)]
#[link(name = "ntdll")]
extern "system" {
    fn NtSuspendProcess(process: *mut std::ffi::c_void) -> i32;
    fn NtResumeProcess(process: *mut std::ffi::c_void) -> i32;
}

#[cfg(windows)]
extern "system" {
    fn TerminateProcess(process: *mut std::ffi::c_void, exit_code: u32) -> i32;
    fn GetProcessIoCounters(process: *mut std::ffi::c_void, counters: *mut u64) -> i32;
    fn GetProcessTimes(process: *mut std::ffi::c_void, created: *mut u64, exited: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
}

impl Proc {
    fn of(child: &Child) -> Self {
        #[cfg(unix)]
        {
            Proc { pid: child.id() as i32 }
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            Proc { handle: child.as_raw_handle() as isize }
        }
    }

    fn suspend(self) -> bool {
        #[cfg(unix)]
        {
            unsafe { libc::kill(self.pid, libc::SIGSTOP) == 0 }
        }
        #[cfg(windows)]
        {
            unsafe { NtSuspendProcess(self.handle as *mut std::ffi::c_void) >= 0 }
        }
    }

    fn resume(self) -> bool {
        #[cfg(unix)]
        {
            unsafe { libc::kill(self.pid, libc::SIGCONT) == 0 }
        }
        #[cfg(windows)]
        {
            unsafe { NtResumeProcess(self.handle as *mut std::ffi::c_void) >= 0 }
        }
    }

    fn work(self) -> Option<u64> {
        #[cfg(windows)]
        {
            let (mut io, mut t) = ([0u64; 6], [0u64; 4]);
            let h = self.handle as *mut std::ffi::c_void;
            // SAFETY: an open handle, and room for IO_COUNTERS and four FILETIMEs.
            let ok = unsafe {
                GetProcessIoCounters(h, io.as_mut_ptr()) != 0
                    && GetProcessTimes(h, &mut t[0], &mut t[1], &mut t[2], &mut t[3]) != 0
            };
            // Bytes moved, and hundredths of a second of kernel and user time.
            ok.then(|| io[3].wrapping_add(io[4]).wrapping_add((t[2] + t[3]) / 100_000))
        }
        #[cfg(not(windows))]
        None
    }

    fn kill(self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(self.pid, libc::SIGKILL);
        }
        #[cfg(windows)]
        unsafe {
            TerminateProcess(self.handle as *mut std::ffi::c_void, 1);
        }
    }
}

struct Entry {
    proc: Proc,
    /// The file this child is writing, removed if FoxCull quits under it.
    partial: Option<PathBuf>,
    /// The job it works for ("merge"), which Pause goes by. Empty = a small
    /// helper (a poster, a probe) nobody asks about.
    job: String,
    /// Suspended by us. Tracked so Pause/Resume stay idempotent: Windows
    /// counts suspensions, so two suspends would need two resumes.
    suspended: bool,
}

static RUNNING: LazyLock<Mutex<HashMap<u64, Entry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static SCRATCH: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static SEQ: AtomicU64 = AtomicU64::new(0);
static PAUSED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Track a running ffmpeg. Hand the returned token back to `unregister`
/// before the `Child` is dropped (on Windows its handle dies with it).
/// `job`: whose Pause and Stop it follows; empty for a small helper.
pub fn register(child: &Child, partial: Option<&Path>, job: &str) -> u64 {
    let id = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    #[cfg(windows)]
    ends_with_us::add(child);
    if let Some(p) = partial {
        journal::add(p);
    }
    let mut map = RUNNING.lock();
    let mut e = Entry { proc: Proc::of(child), partial: partial.map(Path::to_path_buf), job: job.into(), suspended: false };
    // Started while its job is paused (the next clip of a conversion):
    // hold it until Resume.
    if !job.is_empty() && paused(job) {
        e.suspended = e.proc.suspend();
    }
    // Started in the moment between Quit and the end of the process.
    if quitting() {
        e.proc.kill();
    }
    map.insert(id, e);
    id
}

/// Track an ffmpeg that only reads (Faces looking at a video): it ends when
/// FoxCull does, and is no reason to ask before that.
pub fn register_quiet(child: &Child) -> u64 {
    register(child, None, "")
}

/// FoxCull is on its way out. A child that dies now was stopped, it didn't
/// fail: starting the next encoder in its place would leave that one running
/// with nobody to wait for it.
pub fn quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

/// Stop one child at once.
pub fn kill(id: u64) {
    if let Some(e) = RUNNING.lock().get(&id) {
        e.proc.kill();
    }
}

/// Stop whatever runs for `job`. False when nothing does.
pub fn kill_job(job: &str) -> bool {
    let map = RUNNING.lock();
    let mut any = false;
    for e in map.values().filter(|e| !job.is_empty() && e.job == job) {
        e.proc.kill();
        any = true;
    }
    any
}

pub fn unregister(id: u64) {
    let gone = RUNNING.lock().remove(&id);
    if let Some(p) = gone.and_then(|e| e.partial) {
        journal::remove(&p);
    }
}

/// How much work a child has done so far: bytes read and written, and time on
/// the processor. A number that stands still means it does nothing at all,
/// which its own progress lines don't tell (ffmpeg says nothing for minutes
/// while it finishes a large file). `None`: this system doesn't say.
pub fn work_of(id: u64) -> Option<u64> {
    RUNNING.lock().get(&id).and_then(|e| e.proc.work())
}

/// Pause or resume a job. Returns whether anything changed.
pub fn set_paused(job: &str, on: bool) -> bool {
    let changed = if on { PAUSED.lock().insert(job.into()) } else { PAUSED.lock().remove(job) };
    for e in RUNNING.lock().values_mut().filter(|e| e.job == job) {
        if on && !e.suspended {
            e.suspended = e.proc.suspend();
        } else if !on && e.suspended {
            e.proc.resume();
            e.suspended = false;
        }
    }
    changed
}

pub fn paused(job: &str) -> bool {
    PAUSED.lock().contains(job)
}

/// Between two pieces of work: wait here while the job is paused. A Stop, or
/// FoxCull quitting, ends the wait.
pub fn hold(job: &str, stop: &AtomicBool) {
    while paused(job) && !stop.load(Ordering::SeqCst) && !quitting() {
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

/// A path to remove if FoxCull quits before it's finished with it.
pub fn scratch_add(p: &Path) {
    journal::add(p);
    SCRATCH.lock().insert(p.to_path_buf());
}

pub fn scratch_remove(p: &Path) {
    SCRATCH.lock().remove(p);
    journal::remove(p);
}

/// Files are being moved or copied: from the first byte to the last mark, also
/// between two files.
static WORKING: AtomicUsize = AtomicUsize::new(0);

pub struct Working;

pub fn working() -> Working {
    WORKING.fetch_add(1, Ordering::SeqCst);
    Working
}

impl Drop for Working {
    fn drop(&mut self) {
        WORKING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Anything still running or half-written that somebody waits for (asked
/// before quitting).
pub fn busy() -> bool {
    if WORKING.load(Ordering::SeqCst) > 0 {
        return true;
    }
    // A clip being made playable starts over by itself the next time.
    RUNNING.lock().values().any(|e| !e.job.is_empty() && !e.job.starts_with("proxy:")) || !SCRATCH.lock().is_empty()
}

/// Run a small ffmpeg to its end and return what it said, like
/// `Command::output`, except that it ends when FoxCull does.
pub fn output(cmd: &mut Command) -> std::io::Result<Output> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    output_as_set(cmd)
}

/// The same for a command that brings its own creation flags: Faces runs its
/// ffmpeg below normal priority, and `output` would take that away.
pub fn output_as_set(cmd: &mut Command) -> std::io::Result<Output> {
    if quitting() {
        return Err(std::io::Error::other("FoxCull is closing"));
    }
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let id = register(&child, None, "");
    let err = child.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = e.read_to_end(&mut b);
            b
        })
    });
    let mut stdout = Vec::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_end(&mut stdout);
    }
    let status = child.wait();
    unregister(id);
    let stderr = err.and_then(|t| t.join().ok()).unwrap_or_default();
    Ok(Output { status: status?, stdout, stderr })
}

/// The Windows job object every ffmpeg goes into. Closing its last handle ends
/// what is in it, and Windows closes ours however FoxCull ends.
#[cfg(windows)]
mod ends_with_us {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::sync::LazyLock;

    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        per_process_user_time: i64,
        per_job_user_time: i64,
        limit_flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Extended {
        basic: Basic,
        io: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const EXTENDED_LIMITS: i32 = 9;

    extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(job: *mut c_void, class: i32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    }

    static JOB: LazyLock<Option<isize>> = LazyLock::new(|| {
        let limits = Extended { basic: Basic { limit_flags: KILL_ON_JOB_CLOSE, ..Default::default() }, ..Default::default() };
        // SAFETY: plain calls on a handle that is never closed; `limits` has the
        // layout of JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let ok = !job.is_null()
                && SetInformationJobObject(job, EXTENDED_LIMITS, (&raw const limits).cast(), std::mem::size_of::<Extended>() as u32) != 0;
            ok.then_some(job as isize)
        }
    });

    pub fn add(child: &std::process::Child) {
        if let Some(job) = *JOB {
            // SAFETY: both handles are open.
            unsafe { AssignProcessToJobObject(job as *mut c_void, child.as_raw_handle().cast()) };
        }
    }
}

/// What is being written right now, on disk, so that the next start can remove
/// what a crash or a power cut left.
mod journal {
    use super::*;

    struct Journal {
        file: Option<PathBuf>,
        now: HashSet<PathBuf>,
        /// Left by an earlier run, on a drive that isn't connected.
        later: HashSet<PathBuf>,
    }
    static J: LazyLock<Mutex<Journal>> = LazyLock::new(|| Mutex::new(Journal { file: None, now: HashSet::new(), later: HashSet::new() }));

    /// Only names FoxCull gives to unfinished files, whatever the journal says.
    pub fn ours(p: &Path) -> bool {
        let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        n.starts_with('.') && (n.contains(".foxcull-") || n.starts_with(".foxcull-") || n.contains(".part.")) || n.ends_with(".part")
    }
    fn save(j: &Journal) {
        let Some(f) = &j.file else { return };
        let all: Vec<String> = j.now.iter().chain(&j.later).map(|p| p.to_string_lossy().to_string()).collect();
        let _ = if all.is_empty() { std::fs::remove_file(f) } else { std::fs::write(f, all.join("\n")) };
    }
    pub fn add(p: &Path) {
        if !ours(p) {
            return;
        }
        let mut j = J.lock();
        if j.now.insert(p.to_path_buf()) {
            save(&j);
        }
    }
    pub fn remove(p: &Path) {
        let mut j = J.lock();
        if j.now.remove(p) {
            save(&j);
        }
    }
    /// At start-up. Returns how many leftovers were removed.
    pub fn open(file: PathBuf) -> usize {
        let old: Vec<PathBuf> = std::fs::read_to_string(&file).unwrap_or_default().lines().map(PathBuf::from).filter(|p| ours(p)).collect();
        let mut gone = 0;
        let mut later = HashSet::new();
        for p in old {
            if !p.parent().is_some_and(Path::is_dir) {
                later.insert(p); // its drive isn't here
            } else if p.exists() {
                let done = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                match done {
                    Ok(()) => gone += 1,
                    Err(_) => drop(later.insert(p)),
                }
            }
        }
        let mut j = J.lock();
        j.file = Some(file);
        j.later = later;
        save(&j);
        gone
    }
}

/// Start keeping the journal in `dir`, after removing what an earlier run
/// didn't finish. Not on the main thread: a sleeping drive takes its time.
pub fn sweep_leftovers(dir: PathBuf) {
    std::thread::spawn(move || {
        let n = journal::open(dir.join("half-written.txt"));
        if n > 0 {
            crate::log::line(&format!("LEFTOVERS removed {n} unfinished file(s) of an earlier run"));
        }
    });
}

/// Quitting: stop every child and remove what it was writing.
pub fn kill_all_and_clean() {
    QUITTING.store(true, Ordering::SeqCst);
    PAUSED.lock().clear();
    let entries: Vec<Entry> = RUNNING.lock().drain().map(|(_, e)| e).collect();
    for e in &entries {
        // A suspended process can still be killed; resume anyway so it
        // releases its files promptly on every platform.
        if e.suspended {
            e.proc.resume();
        }
        e.proc.kill();
    }
    // Files that are getting their place and their marks right now get both.
    crate::moves::last_one();
    // The system closes the files of a killed program in its own time, on a busy
    // disk longer than a moment: tried again until they go, all of them within
    // 1.5 s. What still stays is in the journal, and the next start removes it.
    let till = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    let scratch: Vec<PathBuf> = SCRATCH.lock().drain().collect();
    for p in entries.into_iter().filter_map(|e| e.partial).chain(scratch) {
        loop {
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            if !p.exists() {
                journal::remove(&p);
                break;
            }
            if std::time::Instant::now() >= till {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A paused merge child really stops (its clock doesn't advance) and
    /// resumes; a child registered while paused starts suspended.
    #[test]
    fn pause_resume_and_quit_cleanup() {
        let dir = std::env::temp_dir().join(format!("foxcull-procs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let partial = dir.join("partial.mp4");
        std::fs::write(&partial, b"x").unwrap();
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let id = register(&child, Some(&partial), "merge");
        assert!(set_paused("merge", true));
        assert!(paused("merge"));
        // A second pause is a no-op, not a second suspend.
        assert!(!set_paused("merge", true));
        // Stopping and resuming are signals: the kernel applies them a moment
        // later, so wait for the state (up to 2 s) instead of reading it once.
        let becomes_stopped = |pid: u32, want: bool| {
            (0..100).any(|_| {
                let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
                let stat = String::from_utf8(out.stdout).unwrap().trim().to_string();
                assert!(!stat.is_empty(), "process {pid} is gone");
                let reached = stat.starts_with('T') == want;
                if !reached {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                reached
            })
        };
        assert!(becomes_stopped(child.id(), true), "paused");
        assert!(set_paused("merge", false));
        assert!(becomes_stopped(child.id(), false), "running again");

        // Registered while paused → suspended straight away.
        set_paused("merge", true);
        let mut late = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let late_id = register(&late, None, "merge");
        assert!(becomes_stopped(late.id(), true), "late part held");

        let scratch = dir.join(".foxcull-merge-test");
        std::fs::create_dir_all(&scratch).unwrap();
        scratch_add(&scratch);
        assert!(busy());
        kill_all_and_clean();
        assert!(child.wait().is_ok() && late.wait().is_ok());
        assert!(!partial.exists(), "partial output removed on quit");
        assert!(!scratch.exists(), "scratch removed on quit");
        assert!(!busy());
        unregister(id);
        unregister(late_id);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
