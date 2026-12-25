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

## Verification

(being filled in)
