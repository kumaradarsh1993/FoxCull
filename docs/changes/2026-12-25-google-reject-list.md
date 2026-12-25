# 2026-12-25 — A list of deleted files, for Google Photos

**Intent:** he culls the drive in FoxCull and wants the same photos gone from
Google Photos later, without wiping it. FoxCull notes every file it deletes and
writes the list out. It never talks to Google.

## What changed for the user

- Settings → Files & catalog → **List of deleted files**: how many files were
  deleted on this drive, and "Save the list for Google Photos…". Files whose photo
  is still on the drive (another copy in any folder, the original of a Google
  copy, the RAW of a JPEG) are left out, and the result says how many.
- **A file taken out of the Trash gets its stars, colour, tags, events and cuts
  back.** Until now a delete dropped them for good. Ctrl+Z after a delete brings
  the rejects back as rejects; "Restore" brings them back undecided.
- Deleting, restoring and emptying the Trash run in the background with progress.
  They used to hold up the whole window.
- Deleting 300 files on a hard drive: see Verification.

## Modules touched

| Where | Kind | What |
|---|---|---|
| `src-tauri/src/removed.rs` | new | Reads a file for the list (SHA-1, size, camera, time, shape); which rows still have their photo on the drive; the JSON |
| `src-tauri/src/library_db.rs` | tables | `removed`, `trash_marks`; `for_each`, one write for many rows |
| `src-tauri/src/library.rs` | commands | `removed_count`, `save_removed_list`; the background reader; `Drive` (a catalog connection of a job's own) and `Progress` |
| `src-tauri/src/commands.rs` | logic | `dispose_rejected`, `restore_trash`, `purge_trash` run off the main thread and keep the notes; `set_library_root` starts the reader after 20 s |
| `src-tauri/src/catalog.rs` | speed | `forget` and `remove_trash` are one write each |
| `src/lib/components/RemovedList.svelte` | new | The settings row |
| `src/lib/tally.svelte.ts` | new | Counts of rejects and picks in groups of 400 |

`STORAGE.md` describes the tables, the rules and the file format.

## Why it works this way

- **The bytes are read after the move, from the Trash.** Reading first would make
  every delete as slow as reading the files (minutes for clips). The row is
  written with the move, in batches of 25, so nothing is forgotten; what hasn't
  been read when the app closes is read at the next start, and emptying the Trash
  reads what is left first. The Recycle Bin can't be followed, so there it reads
  first and shows progress in bytes.
- **In doubt a file is left out of the list.** A photo missing from the list costs
  a click in Google Photos; one too many costs the photo.
- **A job opens its own catalog connection.** The app has one active catalog, and
  a job that outlives a change of drive would write into the wrong one.

## Limits

- Files deleted before this version aren't on the list, nor files deleted outside
  FoxCull.
- A clip whose bytes changed on Google's side can only be found by time and shape.
  Some phones write the moment a recording ended.
- The list is per drive.

## Verification

In the real app, on copies of real files on a hard drive.

| What | Result |
|---|---|
| 300 rejects deleted from a folder of 19,366 files | 4.3 s (51 s before `forget` was one write); all fingerprints read 25 s later, in the background |
| Ctrl+Z after it | 3 s; 300 files back with their rejects, their rows gone |
| Fingerprints, camera, time and shape of deleted files | Same as computed outside the app (12 files, and 3 through the Recycle Bin) |
| System Trash (a RAW, a JPEG, a 49 MB clip) | 1.5 s; rows complete, the files in the Recycle Bin |
| The list | Files whose bytes are elsewhere on the drive are left out. A RAW whose JPEG is still here too (unit test: the test RAWs had other capture times) |
| A folder of hard links, where every deleted file has dozens of doubles | The list compares them all: 12.7 GB, 85 s, with progress and Stop |
