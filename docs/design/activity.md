# Long jobs and messages

How FoxCull shows what it is doing, and what happens when that goes wrong. The first half is the audit of
25 December 2026 (nightly.30); the second half is how it works since.

## The audit

"Tested" = seen in the running app. The rest was read in the code.

| Job | Shown, in plain words | Time left | Pause / Stop | After a Stop | FoxCull closes | Drive pulled or full |
|---|---|---|---|---|---|---|
| Opening a folder (scan) | yes, "Scanning X — N files" | no total | – / – | | ends | shows what it found |
| Thumbnails, hover strips | yes, small | yes | – / – | | ends | blank tiles |
| Capture dates | yes, small | yes | – / – | | ends | falls back to file dates |
| Building previews of a folder | yes | yes | – / yes | built ones stay | ends, not asked | counts on as if done |
| Playable copy of a clip | yes | yes (tested) | – / – | | ffmpeg ended, part removed (tested) | error, gone after 8 s |
| Merge, joining | yes | yes | yes / yes | file removed | asked; "Stop and quit" only | error in words |
| Merge, converting | yes | yes | yes / yes | work folder removed | asked | error in words |
| Subclips | yes | yes | – / – | | not asked, half file stays | shown as done |
| Film and reel export (Edit) | yes | yes | – / yes | part removed | asked | error in words |
| Photo export | yes | yes | – / yes | finished ones stay | not asked | one error per photo, shown as done |
| Auto on many photos | yes | yes | – / yes | finished ones stay | not asked | one error per photo |
| Move, copy | yes | yes | – / yes | half file removed | asked | one error per file |
| Delete, restore, empty Trash | yes | yes | – / – | | not asked | one error per file |
| List for Google Photos | yes | partly | – / – | | not asked | error in words |
| Look for moved files (relink) | "Looking…" | no | – / – | | ends | could mark every file as missing |

What was wrong, worst first:

1. **A mark that can't be saved is lost in silence** (tested: catalog locked by another program; the star
   appears, the save fails after 5.5 s, nothing says so). The same when the drive is gone or full.
2. **A drive that can't be written to opens an empty catalog** in FoxCull's own folder. Every star and edit
   looks gone, and what is marked there never reaches the drive.
3. **A crash leaves half a merge under its real name** (tested: 261 MB `joined.mp4` that looks finished), a
   work folder with parts, and ffmpeg running on for nobody (tested).
4. **A job that stands still looks like one that runs** (tested: ffmpeg suspended for 20 s, the card kept
   saying "15%, ~50 s left"). It would say so for ever.
5. **Ctrl+Z during a delete takes back the mark before it** (tested: "Undid: Reject", while the files went on
   into the Trash).
6. **A full or missing drive fails a batch file by file**: a thousand files, a thousand errors.
7. Photo exports and subclips that failed were shown as done.
8. A failure was in view for 6 seconds, then became "1 problem"; twenty newer jobs pushed it out unread.
9. Nothing kept the PC awake, so a long merge could end in sleep.
10. Closing asked only about ffmpeg and copies, and could only stop the work, not finish it.
11. A job of more than about a quarter of an hour never showed its time left: it was worked out from whole
    percents of the last 8 seconds, and there weren't enough of them (read in the code).

## How it works

Marks, and a drive that can't be written to: `docs/changes/2026-12-25-marks-that-stay.md`. The rest:

**One place for all of it**, the card at the foot of the sidebar; its list has Running, Waiting, Failed and
Finished. Each job says what it does, how far it is, how long it still takes, and has Stop.

**Words.** What he can see anyway (a folder that appeared, files that left the grid) gets no message. A job is
named after what it does for him ("Making thumbnails"). A failure is one sentence on what happened and one on
what to do; it stays in view until it is read, and in the list until it is dismissed. "Try again" does what is
left, not what went already.

**No progress.** Every report is a sign of life. A job without one for a while says "No progress for 2 minutes",
with Stop and Try again, instead of a time left that isn't true. ffmpeg says nothing for minutes while it
finishes a large file, so what counts there is whether the process still reads, writes or calculates.

*How long is too long.* Measured on the real app, the longest silence of healthy work:

| Work | Longest silence seen | Said to stand still after |
|---|---|---|
| Merge, joining and converting | 2.6 s | 2 minutes |
| Photo export from RAW files | 2.9 s | 2 minutes |
| Every other job he starts | not measured one by one | 2 minutes |
| Thumbnails, when photos were taken | not measured one by one | 1 minute |
| Finding faces | it waits on purpose while the computer is in use | 10 minutes, and only while it says it works |

**Stop** is there for every job that can end between two pieces of work: what is done stays, half a file never
does. **Pause** is there where nothing is lost by it: moves, copies, merges, photo exports, subclips, the Trash
and the list for Google Photos. Film and reel exports have Stop and the queue, no Pause (decided 25 December 2026).

**A drive that is full, locked or gone** ends the whole job with one sentence, instead of one error per file.
The open drive is looked at every ten seconds while the window is in use, and the line over the photos says so
for as long as it is gone or full.

**Closing** while he waits for something asks: Finish first, then close / Stop and close / Cancel. To finish,
FoxCull goes to the taskbar and closes itself; a job that fails meanwhile keeps it open, and its button on the
taskbar asks for a look. Housekeeping (thumbnails, dates, playable copies) never asks: it starts over by itself.

**Awake.** While a job he started runs, the computer doesn't fall asleep by itself. Not for housekeeping, and not
while the job is paused. The screen may go dark as always.

| Where | What |
|---|---|
| `src/lib/activity.svelte.ts` | Every job: progress, time left, standing still, Try again, read or not |
| `src/lib/components/ActivityBar.svelte` | The card and its list |
| `src/lib/close-later.svelte.ts`, `drive-watch.svelte.ts` | Finish first, then close; is the drive still there |
| `src-tauri/src/jobs.rs` | Awake, the bar on the taskbar, faults of a drive in plain words |
| `src-tauri/src/procs.rs` | Every ffmpeg: Pause, Stop, ending with FoxCull, half-written files, is it doing anything |
