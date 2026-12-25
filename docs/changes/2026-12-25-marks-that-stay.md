# 2026-12-25 — What is on screen is what is saved

**Intent:** from the audit in `docs/design/activity.md`: the cases where his work could be lost
without a word. The job centre comes after this.

## What changed for the user

| Before | Now |
|---|---|
| A star that couldn't be saved stayed on screen, unsaved, and nothing said so | It is tried again for a few seconds. Then the mark goes back to what is saved, and a line over the photos says how many files and why ("the catalog on drive E: is in use by another program"), with **Try again** and **Leave them**. The line stays until then |
| A drive that can't be written to opened an empty catalog: every star and edit looked gone | Its own marks show. A line says "can't be written to: you can look, but marks won't be saved", and marking is off |
| A move whose marks couldn't be taken along said "Moved" and nothing else | It says so, with the reason |
| A folder that couldn't be opened was an empty folder | The line says why, with **Try again** |
| Ctrl+Z during a delete took back the mark before it, and the delete went on | It takes back the delete: the file it is at is finished, the rest stays, what went comes back. No question, it is an undo |
| Photo exports, subclips and Auto that failed for some files ended as done | They end as failed, with how many and the first reason |
| A crash during a merge left half a film under its real name, and ffmpeg running | The film has a hidden name until it is whole; ffmpeg ends with FoxCull, however that ends; what was half written is removed at the next start |

Messages that changed: "Read-only location — rating works; the delete sweep is disabled here." is now one of
the lines above, by what is so.

## Modules touched

| Where | Kind | What |
|---|---|---|
| `src/lib/saves.svelte.ts` | new | The queue every mark goes through: one after another, tries again, takes back |
| `src/lib/components/StatusLine.svelte` | new | The one line over the photos |
| `src-tauri/src/away.rs` | new | Looking at a copy of a catalog that can't be written to; a failed save in plain words |
| `src-tauri/src/procs.rs` | logic | A job object for ffmpeg (Windows); a list of half-written files; `output()` for the small ffmpeg runs |
| `src-tauri/src/catalog.rs` | logic | `reopen_as(path, look)`; `reopen` is gone |
| `src-tauri/src/commands.rs` | logic | `LibraryInfo.marks`; a delete that can be stopped; merges and subclips write to a part file |
| `src-tauri/src/photo_export.rs`, `develop_cmds.rs` | texts | How a run with failures ends |
| `src/routes/+page.svelte` | logic | `save()` instead of `.catch(() => {})`; `noMarks()`; the running delete is a step to undo |
| `scripts/check-saves.mjs` | checks | The queue, against a catalog that fails when told to. Runs in CI |

## Rules worth keeping

- **A mark is saved through `save(...)`, never with a bare `api.set…().catch(() => {})`.** That is how they got lost.
- **`run` saves the paths it is given**, not the ones it was made with: a file marked anew since is no longer in
  the list, or "Try again" writes the old mark over the new one.
- **`settled()` before another drive's catalog is opened**: catalog keys are paths on the drive.
- **A copy, not the catalog itself**, on a drive that can't be written to: SQLite needs to write next to a
  catalog in use, and what a crash left in the `-wal` would be missing.
- **The catalog decides whether a drive takes marks, not the top of the drive.** Nobody may write to `C:\` itself,
  and its folders take everything; the line is for folders that really can't be written to.
- **`libraries/<drive>/catalog.sqlite` on this computer is never deleted.** An earlier FoxCull may have kept
  marks there, and a drive without a catalog that can't be written to has them there now. They go to the drive once
  it takes marks (`2026-12-25-job-centre.md`).
- `migrate_recycle` removed the old folder even when a file couldn't be moved out of it. It stays now.

## Tested in the real app (Windows, on copies, on its own desktop)

| Case | Result |
|---|---|
| Catalog locked for 3 s by another program, a photo marked 5 meanwhile | Saved once it is free; no message |
| Locked for longer, two photos marked | After 5.5 s both marks go back, the line says why; Try again saved both |
| A folder that can't be written to, with its own catalog | Its 3 stars show; 5 and X do nothing; the catalog and its `-wal` are the same to the byte |
| The same without a catalog of its own | Opens; marks are kept on this computer and the line says so; nothing is written there |
| Ctrl+Z 1.2 s into a delete of 6 large clips; at once; and with 8 of 76 gone | All files back, still rejected, stars kept |
| One unreadable photo among two exported | "1 of 2 photos couldn't be exported" |
| A merge stopped; FoxCull quit during one; FoxCull ended by force during one | No film, no part left (after the force: removed at the next start), no ffmpeg left |
| A merge of 1.4 GB to the end | Under its real name only when whole; plays to the end |
| Two photos moved within the drive and back | Marks went along both ways |
| A folder on `C:` | Takes marks, no line |

**How it was simulated:** the folder that can't be written to is a normal one with writing denied, reached through a
`subst` drive, not a card with its lock on. A drive that is pulled out or full wasn't tried with a real one.
macOS wasn't tried at all.
