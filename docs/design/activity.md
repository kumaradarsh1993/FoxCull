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
5. **Ctrl+Z during a delete takes back the mark before it** (tested: "Undid: Reject", while the six files went
   on into the Trash).
6. **A full or missing drive fails a batch file by file**: a thousand files, a thousand errors.
7. Photo exports and subclips that failed were shown as done.
8. A failure was in view for 6 seconds, then became "1 problem"; twenty newer jobs pushed it out unread.
9. Nothing kept the PC awake, so a long merge could end in sleep.
10. Closing asked only about ffmpeg and copies, and could only stop the work, not finish it.
11. A job of more than about a quarter of an hour never showed its time left: it was worked out from whole
    percents of the last 8 seconds, and there weren't enough of them (read in the code).

## How it works

*(filled in with the building; see `docs/changes/`)*
