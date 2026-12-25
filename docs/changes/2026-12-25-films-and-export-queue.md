# Films that keep themselves, copy and paste into Edit, and exports that queue

Commit `f28505a`. The player, the timeline and the film model of 23 December stay as they
were; this is about getting clips in, keeping the work, and getting films out.

## Intent

Edit held one film, copying from the library did nothing there, and a second export
cancelled the first. You should be able to pick clips in the library, put them where you
want them, leave at any moment and find everything as it was.

## What changed for the user

- **Ways in.** `E` (or the Edit button, or the menu) puts the selected videos in a film.
  With a film open they join its end and you stay in the library: Undo, "New film instead"
  and "Add it again" are in the message. `Shift+E` starts a new film. A chip shows the open
  film's name and clip count, and files that are in it carry a small film mark.
- **Copy and paste.** `Ctrl+C` in the library or in Explorer, click a place on the
  timeline, `Ctrl+V`. Copy, cut, paste and duplicate also work inside Edit.
- **Films keep themselves.** No Save button. Edit opens with a list of films: rename,
  duplicate, delete (with Undo), or a copy of how one was earlier. The film kept by the
  previous version is brought over by itself.
- **Missing files** say "File not found" on the clip. "Find it" points at one and finds the
  others in the same folder; a file that comes back is picked up within seconds.
- **Back and forth.** `Ctrl+Tab` switches between the library and Edit. "Library" goes to
  the folder of the selected clip.
- **Screens.** Edit opens maximised over the library, or on the larger of two screens with
  the library on the other. Where you put it is remembered for each set of screens.
- **Exports take turns.** Each has its own Stop, they go on when Edit is closed, and
  quitting asks first. A film has its real name only once it is whole. A full drive, a
  folder that went away or a missing clip is said in plain words.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src-tauri/src/films.rs` | new | One small JSON file per film in the app's data folder, written whole, with the version before |
| `src-tauri/src/exports.rs` | new | The queue, the `.part` name, and why an export failed |
| `src-tauri/src/edit_screens.rs`, `window_state.rs` | new, logic | Where Edit and the library go |
| `src-tauri/src/clipboard.rs` | new | Files copied in Explorer |
| `src-tauri/src/commands.rs`, `procs.rs` | logic | `edit_export` returns at once with an id; Stop ends ffmpeg directly |
| `src-tauri/src/catalog.rs` | logic | Another drive's catalog is read from a temporary copy |
| `src/lib/edit/` | new, logic | `film-file`, `films`, `open-film`; copy, paste and duplicate in `model` |
| `src/lib/components/Edit*.svelte`, `edit/` | UI | List of films, export bar, chip, messages |
| `src/routes/+page.svelte` | UI | Keys, menu entries, chip and marks |

## Risks and compatibility

- `edit_export` no longer returns the finished file; it comes as the event `export-ended`.
  `cancel_edit_export` is gone (`export_stop`).
- The old film stays in local storage, so an older build still finds it.
- **Known fault:** a film does not follow a file that the library moves, because the move
  reports Windows' long form of the path. The clip shows "File not found", and "Find it"
  repairs it. The fix is written and comes with the next Edit commit.
- **Known fault, older than this:** a clip whose filmstrip is made for the first time shows
  an empty strip until the film is opened again. Fixed in the next commit too.
- Photos are left out of a film, with a message. They come next.

## Verification

- `npm run check` 0/0, `cargo check --all-targets` clean, `check-edit-model.mjs` 3000
  sessions; tests of the new Rust modules in a scratch crate (they can't link here).
- In the real app on one screen: `E` and `Shift+E`, paste at a cut from the library and
  from Explorer, copy, cut and duplicate in Edit, Undo, the list of films, a forced kill, the opening place, both directions of `Ctrl+Tab`, "Find it", the old film
  (both formats). Exports: two in a row, stopping each, full drive (a stand-in ffmpeg),
  folder gone, clip gone before and half way, Edit closed half way, quit half way.
- Not tried: the menu entries, two real screens (unit tests only), macOS, finding a moved file through a
  catalog, exports with NVENC (they ran on the processor).
