# 2026-12-26 — A mark, an edit or a delete goes to the photo you're looking at

**Intent:** a review of the path used most (marking, Develop, export) found 21
faults. In most of them something went to a photo that wasn't on screen, or an
edit got lost on the way. They have a few rules in common, and each rule is now in
one place.

## What changed for the user

| Before | Now |
|---|---|
| Photos you had selected stayed selected when a filter hid them, and got the next mark too | What leaves the list leaves the selection |
| X held for a moment with "Undecided" on rejected a dozen photos nobody had seen | A key that is held marks once |
| Ctrl+click on a photo to take it out of the selection made it the one the next mark went to | You go to the next one still selected |
| While "Scanning…" showed, the old photos could still be marked, in the new drive's catalog | Nothing can be marked, moved or deleted until the new folder is there |
| Two folders clicked quickly on two drives could end with the wrong catalog open | Drives are opened one after the other, and the last click wins |
| An export or merge that ended in the background cleared your selection of twenty | The folder is read again without a trace: selection, place and open stacks stay |
| A slider still held while the photo changed went on in the next photo | The slider lets go |
| "Wedding-Export-1" to "-300" from another program were one stack, and X rejected them all | They are three hundred photos. Numbered versions of a photo that is there still stack, up to eight |
| A burst you had opened closed itself when its first frame was deleted, and the next X took all of it | It stays open |
| The JPEG of a rejected RAW was rejected too, and went with it | An exported file is never rejected |
| Another drive opened during an export or Auto: the rest came out without their edits | A job keeps the drive, the catalog and the settings it began with |
| An export could start before the last slider move was saved | It waits for it, and says so if it can't be saved |
| A second export mixed its results with the first, and Stop did nothing | Each has its own progress and result |
| PNG, WebP and GIF without changes always failed at full size | They are copied and checked |
| JPEGs whose RAW a filter hid were missing from an export without a word | Only files that are exported themselves count as doubles |
| "As previous" from another folder took the edits away | It gives you that photo's settings |
| Undo of a Develop step made on another drive said "Undid" and changed nothing there | It waits, and says which drive to open |
| Undo of "Auto for many" also took back what you had edited meanwhile | It takes back what Auto did |
| "Location off" left the clip of a motion photo in the file, with the place in it | Everything after the picture goes (see below) |
| Closing the window while marks were still being saved lost them | It waits up to four seconds, then asks |
| Every saved edit read all edits of the drive again | Only the photos it was about |
| "Stop and close" (while something is exported) closed the question and nothing else | It stops and closes, and the half-made file is gone at once, not at the next start |
| A clip made from a clip was called "2026-12-26 2026-01-15 …": the day of the export before the right one | It keeps the day of its video |

## Modules touched

| Where | Kind | What |
|---|---|---|
| `src/lib/place.ts` | logic | Your place and the selection: `Choice`, `aimedAt`, `toggle`, `reach`, `section`, class `Place`. Pure |
| `src/routes/+page.svelte` | logic | `setChoice` is the only writer; `openFolder`, `toDrive`, `bringUpToDate`; `nextStep` for undo; closing |
| `src/lib/stacks.ts`, `stack-view.svelte.ts` | logic | `noAlbums`; opened stacks are remembered by their files |
| `src/lib/saves.svelte.ts` | logic | `waiting`, `lost`, `hear`, `opening`, `leaves` (told before the first save goes out: with a locked catalog nothing gets through after it) |
| `src/lib/develop-session.svelte.ts` | logic | `previous` keeps the settings; undo of Auto from what Rust says it changed |
| `src/lib/photo-export.svelte.ts` | logic | One `Export` for each export |
| `src-tauri/src/photo_export.rs`, `develop_cmds.rs` | Rust | Jobs work on `library::drive()`; marks and rejects in one function |
| `src-tauri/src/exif_write.rs` | Rust | `without_location` reads the file part by part |
| `src-tauri/src/developed.rs`, `catalog.rs` | Rust | `changed`: only the rows that were saved |
| `src-tauri/src/tool_windows.rs`, `lib.rs` | Rust | `unsaved`, `hold_for_saves`, event `save-first` |
| `src-tauri/src/procs.rs`, `clips.rs` | Rust | Half-made files are tried for 1.5 s at the end; `name_for` |
| `scripts/check-targets.mjs` | checks | 1,000 random sessions: after every step an action goes to what is lit |
| `scripts/check-develop.mjs` | checks | The real Develop and export modules against a made-up catalog |

## Rules worth keeping

- **The photo you are on is always one of the selected ones, and everything
  selected is on screen.** Both follow from `place.ts`; the check fails if anything
  else in the page writes the selection.
- **The list on screen decides whether a folder is "read again"** (`listed`), not
  the folder that was clicked last.
- **A job never asks what is open now.** It takes `library::drive()` and what it
  needs when it starts.
- **Marks made while a folder is read again win over what was read** (`saves.hear`).

## "Location off", decided

Everything after the main picture is left out: the clip of a motion photo, second
pictures, and what Samsung writes at the end (with the country the phone was in).
The only thing that stays is the second picture that makes a photo HDR, because the
photo would look flat without it; a place written in it is blanked. Text facts (XMP)
that name a place are blanked where they stand, and a motion photo is marked as an
ordinary one. A JPEG that isn't whole is made anew instead of copied, because nothing
about it is sure.

Measured on eleven photos of a phone (three motion photos, two HDR, two with depth):
the picture is the same to the last pixel, no place is left, the HDR part is intact.

## Limits

- A mark set on the second screen in the moment another drive opens isn't refused
  there yet: that window doesn't know about it.
- After four seconds of waiting, closing asks. A catalog that is only slow will be
  saved while the question is there; "Try again" then closes.
