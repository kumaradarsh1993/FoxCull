# 2026-12-26: Files and their marks travel together

**Intent:** the review of 26 December, part A: 22 ways in which moving, deleting, restoring or finding a file again
could lose its stars, give them to another photo, or replace a file. The rules are in
[docs/design/safe-files.md](../design/safe-files.md); this is what changed and what proves it.

## What changed for the user

| Before | Now |
|---|---|
| A crash or a pulled drive in the middle of a move left files at the new place and their stars at the old one | The next time the drive is opened FoxCull finishes it by itself, also when only one of the two drives is there |
| Opening another folder or drive during a long move could put the marks into the wrong drive's catalog | A job stays with the drive it began on |
| Another card in the same slot was taken for the first one | It is recognised. A job that was running stops and says so |
| A file could be replaced if its name was taken at the wrong moment | Never. It gets the next free name |
| A file could get the stars of a missing photo that had the same name | It gets the next free name, and the missing photo keeps its stars |
| Looking for moved files could give stars to a different photo of the same name | Only when name, size and time fit and there is one candidate. Otherwise the "?" stays |
| A folder renamed from `trip` to `Trip` lost its marks until the next check | They show at once; a copy of the catalog is kept first |
| While another program held the catalog, every star or pick stopped the window for up to five seconds | It waits beside it |
| A mark for a photo on another drive than the open one was saved where nobody looks for it | It is refused, and the bar about unsaved marks says so |
| A file that FoxCull itself was reading (player, thumbnail) couldn't be deleted for a moment, and moving it on the same drive copied it instead, for minutes with a long video | It waits up to three seconds for such a file, and never copies on the same drive |
| Saving a mark while files were moving could fail at once with "database is locked" | One waits for the other |
| Files cut on one drive couldn't be pasted into a folder on another ("file is outside the active library"), and undoing a move between drives asked for the other drive to be opened | Both work, whichever drive is open |
| "Files couldn't be restored" | It says why, for example that another program has the file open |
| Opening a drive and reconnecting a folder ran on the thread that draws the window, so a slow drive could hold it up | They run beside it |

## Modules touched

| Where | Kind | What |
|---|---|---|
| `src-tauri/src/moves.rs`, `moves_tests.rs` | new | The lock, the journal, one batch, finishing after a crash |
| `src-tauri/src/place.rs` | new | A rename that never replaces; what Windows and macOS keep beside a file |
| `src-tauri/src/drives.rs` | new | The drive of a path, a volume's number, a file's key |
| `src-tauri/src/relink.rs` | new | Which missing file is which, and giving it its marks |
| `src-tauri/src/respell.rs` | new | Marks under another spelling of the same name |
| `src-tauri/src/trash_can.rs` | new | The Trash folder and its rows; taking over the old folder and the old catalog |
| `src-tauri/src/commands.rs` | logic | Move, delete, restore, purge, scan and relink use the above. About 350 lines fewer |
| `src-tauri/src/catalog.rs`, `library_db.rs`, `away.rs`, `library.rs` | logic | Errors are passed on; an empty record replaces nothing; `Drive` |
| `src-tauri/src/procs.rs`, `removed.rs`, `jobs.rs`, `faces/cmds.rs` | small | Quitting waits for the batch at hand |
| `src/routes/+page.svelte`, `api.ts`, `types.ts` | small | The reason why a restore failed |

New tables: `moving`, `about`. Older versions ignore both.

## Rules worth keeping

- **`moves::rename_batch` and `carry_batch` are the only places where a file and its marks change place.** A new
  command that moves files calls one of them.
- **`moves::files()` can't be taken twice** by one thread: a function that holds it calls nothing that takes it.
- **A job calls `library::drive` once** (a move: `drive_of_files`), at its start. `State<Catalog>` is for the page, not for jobs.
- **`commands::marking` is how a command saves marks**: it makes the keys and saves while no other drive can be
  opened. Such a command is `(async)`: opening a drive can take seconds, and the window's thread mustn't wait for it.
- **`std::fs::rename` replaces on both systems.** `place::rename_new` doesn't.
- **An `Err` for a whole batch means that nothing was moved.** What goes wrong with one file is that file's error.
- **Every connection to a catalog is opened in `Catalog::open_conn`**, where changes are set to wait for their turn at
  the start (`TransactionBehavior::Immediate`). One that begins by reading is refused at once when another connection
  has written meanwhile, whatever the timeout.
- `serde(default)` on every new field of `MediaMeta`: it is stored in the Trash and in the journal.

## Together with the right photo and Moments

- `move_media_files` sorts videos before their clips, and a batch gets the pairs of the batches before it, so that a
  clip still knows its video after a move to another drive, whatever batch the two were in.
- `procs::kill_all_and_clean` waits for the batch at hand first (`moves::last_one`) and then clears half-made files.
  It is called twice while closing; the lock is kept from the first call on, so the second doesn't wait again.

## What isn't proven in the app

- A full drive, and FAT and macOS (other streams, tags, renaming without replacing): unit tests only; those for macOS
  run in CI.
- A real network drive: only the paths (`drives::root_of`) are tested. Marks of files that an earlier version put on
  one are in the catalog of `C:` and stay there.
- Two real cards: tested with two folders that take turns on one letter, and with made-up volume numbers.

## Seen, not changed

`exports.rs` `finish()` ends in `std::fs::rename`: a file that gets the name of a film while the film is being made
is replaced. (`photo_export.rs` picks its name right before the rename.)
