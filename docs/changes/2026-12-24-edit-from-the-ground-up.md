# Edit, from the ground up

Nightly `v1.5.2-nightly.21`. Owner, 2026-12-24: "the whole edit mode can you think
about it like bottoms up fundamentally right". Design and reasons:
`docs/design/edit-from-the-ground-up.md`.

## Intent

What the Edit window shows is what the export makes, for a film from several
cameras, and nothing done in it is final.

## What changed for the user

- **One picture, and it is the film:** the shape being exported, each clip's framing
  and look, and all the sound, playing across every cut. The separate preview mode
  and the crop frame are gone.
- **The film closes up by itself.** Trimming, removing or inserting never leaves a
  hole. Clips are dragged to a cut, and the front or end of one shows its exact frame
  while it is pulled.
- **Covers:** a clip shown over the film while the film's sound goes on. Drag a clip
  up, or drop one there.
- **Songs** are heard while editing, start where they are placed, can start from any
  second, fade out, and mix with the clips' own sound.
- **Undo and redo** for everything (Ctrl+Z, Ctrl+Y; Ctrl+A selects all clips).
- **A look for the whole film or for one clip.**
- **Drag the picture** to reframe it; Ctrl + scroll zooms it.
- **Export** says what was filmed next to what will be written, why it re-encodes or
  that it's an exact copy, and learns this computer's speed for its time estimate.
- An edit kept by an older version opens as the film it would have exported.

## Findings fixed on the way

| # | Finding | Fix |
|---|---|---|
| 1 | One clip without a sound track made the whole export silent. The Mavic Mini records none, so every phone + drone film was mute | Sound is mixed piece by piece (`sounds`), and a silent clip is simply silent |
| 2 | A song was silent in the window and always started from its first second in the file; the second and third were dropped | Same list of sounds for the window and the export |
| 3 | Gaps played black and vanished from the export | No gaps |
| 4 | The rotation flag wasn't read, so upright S23 Ultra clips counted as landscape | `stored_sideways` swaps the sides in every probe |
| 5 | Looks had more colour in the window than in the file: De-Log Boost 32 % more, Vivid 23 %, most others 5 to 7 % (CSS contrast also deepens colour, ffmpeg's doesn't) | `lookCss` works out the export's line and takes the extra back. Files look as they always did |
| 6 | 40 cuts failed with "the filename or extension is too long" | Long filter lists go to ffmpeg in a file |
| 7 | Picture and sound could drift apart over many cuts (each cut rounded to a frame on its own) | Every piece is a whole number of frames counted from the start |
| 8 | "Save frame (PNG)" wrote a JPEG | It says JPEG |

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/lib/edit/model.ts` | architecture | New: the film as data. Every change is `Edit -> Edit`; undo; saving; reading old timelines |
| `src/lib/edit/player.ts` | architecture | New: plays it with four `<video>` elements, the next clip loaded and parked before its cut |
| `src/lib/edit/export.ts` | logic | New: size, frame rate, reasons, time, name, and the request |
| `src/lib/edit/looks.ts` | logic | Moved out of the studio; finding 5 |
| `src/lib/components/edit/*` | UX | New: frame, timeline, panel, export sheet, look filter |
| `src/lib/components/EditStudio.svelte` | architecture | Rewritten, 4,536 lines to about 880: holds the edit and joins the parts |
| `src/lib/components/EditWindow.svelte` | UX | Undo keys, notices with a button, new save key |
| `src/lib/platform.ts` | logic | New: Ctrl or ⌘, Explorer or Finder |
| `src-tauri/src/commands.rs` | logic | `EditSound`, a look per clip, exact frames, filter file, rotation, `audio` in probes. `list_edit_sources` removed (unused since October) |
| `scripts/check-edit-model.mjs`, `check.yml` | process | 3,000 random editing sessions against the rules, in CI |

## Risks and compatibility

- The kept edit moved to `foxcull-edit-timeline-v2`. The old entry is only read, so
  going back to an older build finds the old timeline as it was.
- Merge and Reel use the same export command with the same results as before.
- Sharpening is still only visible in the export; its slider says so.
- **Not checked:** Osmo Pocket 3 files (the photos drive wasn't connected) and macOS.

## Verification

Run in the real app with the owner's S23 Ultra and Mavic Mini clips, on the laptop
screen and the 4K one, with real mouse and keyboard events.

- Playback over two cuts between three cameras: 8.8 s of film in 9.0 s, longest
  standstill 74 ms, no frames dropped on the laptop, 11 of 400 on the 4K screen.
- 19 editing checks on each screen: trim both ends, reorder, Esc in mid-drag, split,
  remove, cover, reframe, undo of each.
- 6 moments of a film with looks, crops, zoom, a cover and a song: window against
  file, same moment and framing. All 12 looks against one exported film: colour
  within 7 % (an untouched clip measures 3 %), brightness within about 2 %, which is
  ffmpeg's own rounding.
- Export estimate 25 s, took 27 s. Exact copy in 0.2 s. Stopping one leaves nothing.
- 40 cuts: 444 frames of 444, sound 0.0 ms off at the first, middle and last.
- Old timeline with a missing file, drops on the empty window, a cut and the cover
  line, photos and missing files named, paste, E from the library, close and reopen.
- Six window sizes from 2560x1300 to 760x520 and all six schemes: nothing overlaps,
  is cut off or leaves the window.
- `npm run check` 0/0; `cargo check --all-targets` clean; both rule checks pass.
