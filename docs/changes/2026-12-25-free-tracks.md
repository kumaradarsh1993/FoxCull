# 2026-12-25 — Edit gets free tracks

**Intent:** the owner knows Premiere and wants its freedom. The timeline of 23 December
closed every gap by itself; now a clip can lie anywhere, on several picture and sound
tracks. Rules and reasons: `docs/design/edit-tracks.md`.

## What changed for the user

| Before | Now |
|---|---|
| One line of clips that closed up by itself, covers over it, songs under it | Picture and sound tracks, as many as you like. A clip goes where you put it, gaps are allowed, the higher track is what you see |
| Moving a clip moved the others | Nothing else moves. What you drop covers what lies there; with **Ctrl** the rest makes room |
| — | While you drag, the clip is drawn where it will land, and what it would cover is hatched red, with the seconds. With Ctrl you see where the rest goes |
| A clip's sound was part of it | Sound is a clip of its own, linked to its picture. **Alt+click** takes only one of the two, **Ctrl+L** unlinks. If they slip, a red number says by how much, and a click puts them right |
| A cut clip was cut | Pull its edge out again: the footage comes back, up to its end |
| Delete closed the gap | **Delete** leaves it, **Shift+Delete** closes it. Right-click a gap: close this one, or all |
| Songs from a file dialog | Also from Explorer: videos, photos and songs, dropped where they belong |
| Its own keys | Premiere's: V, C, S, Q, W, Ctrl+K, J K L, I, O, arrows, `\` |
| A loud song over wind could crackle | The sum is held under the limit, in the window and in the export alike |
| "Each cut can start up to a second early" | The sheet asks the file. More than half a second off, the film is cut exactly instead of copied; you can choose |
| A clip on an unplugged drive stayed as it was until you opened the film again | It says so within seconds, you can go on editing, and it comes back by itself |

Films from before open as they were: the line on V1, covers on V2, songs on A2. The old file
is kept beside the new one.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/lib/edit/model.ts` | new shape | Tracks, links, overwriting, making room, closing up, slip, red numbers; films from before are converted |
| `src/lib/edit/snap.ts`, `keys.ts` | new | Catching on edges; every key in one table |
| `src/lib/edit/player.ts` | rewritten | Top picture only, every sound, one mixer |
| `static/limiter.js` | new | The export's limiter, for the window |
| `src/lib/edit/export.ts`, `film-file.ts`, `films.ts` | logic | Gaps, sounds and cuts in the export's plan; films in their new form |
| `src/lib/components/edit/EditTimeline.svelte` | rewritten | The timeline |
| `src/lib/components/Edit*.svelte`, `edit/` | UI | Studio, window, panel, export sheet |
| `src-tauri/src/film_drops.rs` | new | Real paths of files dropped from Explorer |
| `src-tauri/src/film_sound.rs`, `film_cuts.rs` | new | How loud a clip is along the way; where a copy would start |
| `src-tauri/src/film_photos.rs`, `commands.rs` | logic | Gaps, and several sounds, in the export |
| `src-tauri/src/films.rs` | logic | The older form is kept; a lost file is looked for only when its drive is there |
| `src-tauri/src/clipboard.rs`, `video.rs`, `tool_windows.rs`, `lib.rs` | small | What the above needs |
| `scripts/check-edit-*.mjs`, `check-limiter.mjs`, `check.yml` | tests | Random sessions, films, catching, the limiter |

New crates: `webview2-com` and `windows-core` (Windows only, for `film_drops.rs`). Both were in the
tree already, through `wry`.

## Found on the way, and fixed

- One gap made the whole exported film 2 % darker. ffmpeg's black says nothing about its
  colours, and `concat` then converts every clip to match it.
- An exported drone clip began 3.8 s before its cut: a Mavic writes a full frame every
  4.8 s, and a copy can only start at one.
- With a drive unplugged, the film was quietly switched to copies of its files on other
  drives.
- Dropping files from Explorer onto the timeline did nothing: WebView2 stops at the first
  listener that fails, and Tauri's own fails on any message that isn't text.

- From reading the whole change for what could lose work:
  - A clip that couldn't be read for a moment (its drive just gone) counted as filmed
    without sound, and its sound was taken out of the film for good.
  - What changed while a clip was held (a key, clips arriving from the library, a file
    found to have moved) was undone by letting go. It now waits for the mouse.
  - A film that starts with a gap: its song faded out at the end in the window and
    stopped dead in the export.
  - The copy left behind by a close was deleted even when it couldn't be filed.
- From an independent review (16 faults, all real, all fixed):
  - After a first save that failed, "All films" or a new film dropped everything. A name
    typed just before a close was lost.
  - Moving clips to a new film: if that failed they were in neither. One clip that
    couldn't come in kept the others out.
  - A failed export of a film with a gap blamed a file "that went away" without a name,
    and never tried the processor.
  - "Full quality" turned HDR films into normal colours without a word.
  - Fades differed between window and export: in short pieces, and when the export
    starts in the middle of one.
  - Closing gaps left the I and O marks where they were. A file some frames short left a
    flash of black. Removing a track took a sound that a clip on another track shared.
  - A photo or clip that couldn't be read stopped the player or the export for good. A
    clip of which only the sound was left stayed silent after its drive came back.
  - Songs dropped together with clips landed elsewhere than drawn. A paste named only
    what it covered on one track. The Undo under a message could take back a later change.

## Verification

State on 26 December, 12:30. **Not finished:** the numbers from the real app are from
builds before the fixes just above and before nightly 37 was merged in. The Rust side
hasn't been compiled since then. Everything in the app was at 1920x950; nothing yet at 2560x1300.

### The tasks, done with real mouse events in the real app

| # | Task | State |
|---|---|---|
| 1 | Trim one video and export it | 5 of 6 after the fixes; in the sixth the test read the film too early and the export was right. First tries: 0 of 3 |
| 2 | Join three videos from three cameras | 3 of 3 |
| 3 | Mark in and out, drag only that part | Not run (a later step) |
| 4 | Ten clips on track 3, the best down to track 1 | 2 of 2 |
| 5 | Cut the middle out, close the gap | 10 of 10 |
| 6 | Pull a cut clip back to its full length | 10 of 10 |
| 7 | Move a box of clips, catch exactly | 10 of 10 |
| 8 | Delete only the sound, undo | 10 of 10 |
| 9 | A song from Explorer, trimmed | 3 of 3 |
| 10 | Vertical, another position in each clip | Not run (a later step) |
| 11 | Close in the middle, carry on | 2 of 2 |
| 12 | Unplug the drive in the middle, carry on | 1 watched run since the fix, with a pretended drive. The 2 of 2 before it don't count: they hid the switched copies |

5 to 8 were run before later changes to the window and the model, so they are due again.

### Numbers

| What | Measured |
|---|---|
| Catching | From 9.5 to 10 px away; lets go after 13.5 to 14 px |
| A frame while dragging, 1 clip | 7.9 ms median, 13.6 ms at 95 % (development build) |
| The same, 20 clips | 7.5 ms median, 22.6 ms at 95 %; single frames up to 115 ms while other builds ran |
| The view, moving clips down from track 3 | Moved 0 px |
| Drive gone | Clips black after 2.0 s, said after 3.1 s, back 2.8 s after it returned |
| Trimmed clip exported | Osmo 7.36 s asked, 7.83 s got (a copy); phone 12.12 and 12.13 s; drone 9.52 and 9.52 s |
| Three cameras joined | 22.04 s asked, 22.03 s got |
| A gap in the export | Black and silent; the frames around it are the right ones; brightness before it unchanged (41.7) |
| Loud song over real wind, worked out offline | 17,128 cut-off samples without the limiter, none with it; window and export 0.14 dB apart on average, 0.41 at most |

### Checks without the app

`npm run check` 0 errors, 0 warnings. Random sessions 12 x 1000 (360,000 changes), 1500 films
kept and opened, 3000 sessions with a disk that fails (`check-film-keeper.mjs`), catching and
keys, limiter, saves: all pass. For 9 of the 16 faults above a check exists; the old behaviour
of 8 of them was put back in a copy, and the check failed each time. The other 7 are only read. The export's sound filter
against the window's sums, with the ffmpeg of this computer: no difference in 5 fades.
`films.rs` tests 6 of 6, in a crate of their own.

### Not proven

- `cargo check` and a build since nightly 37 came in.
- All the fixes above in the running app.
- 2560x1300 with real mouse events; every key; Ctrl+drag, razor, slip and menus by hand.
- 4K60 playing without dropped frames, and whether it needs a light copy.
- The loud song over wind in a file the app exported; photos exported from the app.
- An HDR film with a gap; NVENC with the ffmpeg the app ships.
- A real USB drive pulled out. A moved file followed by an open film.
