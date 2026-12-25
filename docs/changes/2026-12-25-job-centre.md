# 2026-12-25 — The job centre: nothing hangs, ends or fails in silence

**Intent:** his words: status messages, interruption, a process that is stuck and stopping one by hand "more
intuitive, more robust". The audit and how it works now: `docs/design/activity.md`. The marks came first:
`2026-12-25-marks-that-stay.md`.

## What changed for the user

| Before | Now |
|---|---|
| A job that stood still kept its bar and its "~50 s left" for ever | "No progress for 2 minutes", with Stop and Try again. No time left is shown that isn't true |
| Stop only on merges, moves and exports | On everything that can end between two files: also deleting, restoring, emptying the Trash, subclips, playable copies, previews, opening a large folder, looking for moved files, the list for Google Photos |
| Pause only on merges | Also moves, copies, photo exports, subclips, the Trash, the list for Google Photos. Film and reel exports: Stop and the queue |
| A failure was in view for 6 seconds, then "1 problem" | It stays on the card until it is read, with what happened, what to do and, where it helps, Try again (what is left, not what went already) |
| A full or missing drive: one error per file | The job ends with one sentence ("Drive E: is full. Make some room, then try again.") |
| Nothing said that the open drive was gone or full | The line over the photos says so for as long as it is so |
| Closing while something ran: stop it, or don't close | Finish first, then close / Stop and close / Cancel. FoxCull goes to the taskbar, closes itself, and stays when a job failed |
| The computer could fall asleep during a long merge | Not while a job he started runs. Not for housekeeping, not while paused |
| Long jobs showed no time left | They do: the progress is exact now, not whole percents |
| Marks kept on this computer, for a drive that couldn't be written to and had no catalog, stayed there for good | They go to the drive once it takes marks, and a message says so. Files that may be others of the same name are asked about: "Are these the same files?" |
| An edit, a crop, an in or out point, a stack taken apart or an event's cover that couldn't be saved: gone, or an error in a corner | The same as a mark: tried again, then taken back, and the line says what and why, with Try again |
| A clip whose in and out points couldn't be read showed none, and the next one set wrote over the real ones | It says so, and doesn't save |
| Progress only inside the window | Also on the button on the taskbar |

## Messages

**Removed**, because he sees it anyway: "Added N to the event", "cover set", "Created (folder)", "Emptied the Trash (N files)",
"Deleted N files" and "Restored N files" for the quick ones, "Removed N missing items from the catalog", "Catalog checked",
"Reconnected (one file)", the second notice after a photo export, the box *and* the notice for files that couldn't
be deleted (one of the two now, and it stays).

**Rewritten:**

| Was | Is |
|---|---|
| Scanning X — 1,200 files | Opening X · 1,200 photos and videos so far |
| Rendering thumbnails | Making thumbnails |
| Reading capture dates | Reading when photos were taken |
| Building scrub filmstrip / Building hover scrub | Making the filmstrip / Getting the clip ready to skim |
| Converting X for playback | Making X playable |
| Checking catalog… | Looking for moved files |
| Reconnected N moved files | Found N moved files, marks and all |
| Catalog check failed (error) | Nothing at start-up; when asked for: "Moved files couldn't be looked for", and why |
| Waiting for the previous move… | Starts when the one before it is done |
| Ready to move N files | N files cut. Open a folder and press Ctrl+V to put them there (a passing note) |
| Excluded X from scans | X is left out from now on. Settings has the list (a passing note) |
| X is hidden by the filters (a job in the list) | The same as a passing note, with what to do |
| Export stopped (as done) | Stopped: nothing was saved |
| Format error decoding Jpeg: Illegal start bytes… | X.jpg: it can't be read: the file is damaged, or isn't a photo |
| Export failed: error | The photos couldn't be exported, and why |
| Finished: Exporting 12 photos / 2 subclips | Exported 12 photos / Saved 2 subclips |
| Couldn't convert X: ffmpeg export failed | Couldn't convert X: the converter stopped without saying why |
| Quit while FoxCull is still working? Stop and quit | FoxCull is still working. Finish first, then close / Stop and close |

## Modules touched

| Where | Kind | What |
|---|---|---|
| `src-tauri/src/jobs.rs` | new | What runs (asked before closing), awake, the bar on the taskbar, faults of a drive |
| `src/lib/close-later.svelte.ts`, `src/lib/drive-watch.svelte.ts` | new | Finish first, then close; is the open drive there, has it room |
| `src-tauri/src/away.rs`, `StatusLine.svelte` | logic | `bring_home`: marks kept on this computer go to the drive |
| `src-tauri/src/procs.rs` | logic | Pause and Stop per job, whether an ffmpeg does anything at all |
| `src-tauri/src/library.rs` | logic | `Progress` with Stop, Pause, parts and an end that says what came of it |
| `src-tauri/src/commands.rs`, `photo_export.rs`, `video.rs` | logic, texts | Stop where it was missing; a batch ends at a fault of the drive; exact progress; the last merge again |
| `src/lib/saves.svelte.ts`, `develop-session.svelte.ts`, `Loupe.svelte`, `stack-view.svelte.ts` | logic | Every kind of change through one queue; what can't be saved goes back |
| `src/lib/activity.svelte.ts`, `ActivityBar.svelte` | logic, look | Standing still, read or not, Try again, the four parts of the list |
| `src/routes/+page.svelte` | logic, texts | The three ways to close; moves that ended at a drive; the messages above |

## Tested

In the real app on Windows, with copies of files on a test drive:

| What | Result |
|---|---|
| An ffmpeg frozen from outside | "No progress for 2 minutes" after 120 s; Try again starts over, Stop works, nothing half finished |
| A copy paused at 90 % | grew by 0 bytes, the computer may sleep meanwhile, Resume finishes it |
| Longest silence of healthy work | merges 2.6 s, photo exports from RAW 2.9 s |
| Closing: Finish first with a merge, also with a paused one | goes on, the film is whole, FoxCull closes by itself |
| The merge fails meanwhile | FoxCull stays open and says why, with Try again |
| Drive letter taken away | the line at once; Check again brings it back, and marks are saved after that |
| Catalog locked by another program | mark, edit with crop, in and out points, stack taken apart: taken back after 4 to 6 s with one line; Try again saves each |
| A folder that couldn't be written to, unlocked later | marks of 2 files went across by themselves, 1 doubtful file was asked about, one that is gone was left |
| Finding faces beside a folder of new clips | posters of 14 clips 17.2, 15.4 and 13.7 s with it, 19.6, 12.0 and 16.0 s without; opening the next clip 0.7 to 2.1 s either way. It stays as it is |

**Simulated:** the pulled drive (its letter taken away), the locked drive (rights on a folder). A full drive was only
tried as the line on screen and as Windows' own error in the tests of the code.

**Not tried:** a real card pulled out or filled up in the middle of a job; macOS.

## Rules worth keeping

- **A new long job reports often, or it will be said to stand still.** The times are in `docs/design/activity.md`.
- **ffmpeg's silence is not standing still.** With all frames in, it moves the index to the front of a large file and
  says nothing: `work_of` looks at what the process reads, writes and calculates.
- **Between two files, ask `progress.stopped()`**: it also waits there while the job is paused.
- **Is it this file or its drive?** `jobs::drive_fault` decides, and a batch ends there. Files it never reached are
  reported as not done.
- **Everything he does goes through `saves`**, edits and cuts too: `saves.put(kind, …)`, and `saves.on(kind, …)` says how
  it goes back on screen. A list that couldn't be read is not an empty list: don't save over it.
- **A drive letter is not a drive.** Cameras use the same names again and again, so marks kept here go only to files
  whose size and time are as they were when they were marked. The drive's own marks always win, and the catalog as it
  was stays on this computer (`kept-<time>.sqlite`).
- **An event for each thing he did is not a message.** A new message has to say something the screen doesn't.
