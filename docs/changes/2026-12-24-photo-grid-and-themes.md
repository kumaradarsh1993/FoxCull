# The photo grid, date headings and every colour scheme

Nightly `v1.5.2-nightly.20`. Owner, 2026-12-24: check "the visual goodness" of the
other colour schemes; the date dividers are "too bland", "I like how Google Photos
does it"; "I also like how Google Photos breaks the monotonicity of the grid".

## Intent

Photos in their own shape, headings that read as headings, and marks that can be
read on any photo in any scheme.

## What changed for the user

- **The grid.** Photos fill even lines edge to edge in their own shape. Settings →
  Appearance → Photos in the grid → Squares brings the old look back.
- **Headings.** A large month (or folder, or type) with what's in it, a quiet day
  under it. Small days share a line, and so do small months. A tick beside a
  heading selects everything under it.
- **A timeline** on the right edge of a long folder grouped by date: drag to a
  date, or see which one is passing.
- **Marks on tiles.** One row at the top, one at the bottom. An open RAW+JPEG pair
  says RAW on one half and JPG on the other; it used to say RAW+JPEG, RAW and
  Original on each tile.
- Home and End go to the first and last item.

## Findings fixed on the way

| # | Finding | Fix |
|---|---|---|
| 1 | Newest first turned the photos round inside each day but left the days oldest first | Date sections follow the sort direction (`baseView`) |
| 2 | A stack stood where its first file sorted. A RAW pair landed in the middle of Photos, an old shot under today because its export was new, and that section came out twice | It stands where its representative belongs (`view`) |
| 3 | Marks on photos used the theme's text colours: dark gold stars and a dark green tick on dark photos in Daylight and Paper | Fixed colours on dark glass (`--photo-star`, `--photo-pick`, `--photo-reject`) |
| 4 | "Behind the pictures" set to Black with a light scheme, or Light with a dark one, left text that could not be read | `.viewport` takes neutrals that belong to the surround (`app.css`) |
| 5 | A tile and a filmstrip cell showing one photo share its request. When one let go, the picture was cancelled for the other, which stayed blank | Requests count who is waiting (`waiters`) |
| 6 | A new screen of tiles filled from the bottom right, lines below the window first | Newest batch first, top to bottom inside it |
| 7 | The largest tiles on a 4K screen were 640 px pictures drawn at up to 1,280 | Two more sizes, 960 and 1280 |
| 8 | A faint ring pattern behind the photos on the 4K screen (an 8-bit gradient) | Flat colour |
| 9 | Closing FoxCull while it made a playable copy left ffmpeg running and half a file | The job is registered with `procs`, so FoxCull asks before quitting, stops it and removes the half |

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/lib/grid-layout.ts` | architecture | New: where every photo and heading goes. Pure arithmetic |
| `src/lib/components/PhotoGrid.svelte` | architecture | New: draws it. Replaces `VirtualGrid` and `SectionedGrid`, both removed |
| `scripts/check-grid-layout.mjs` | process | New, run by CI: 4,000 random folders against the rules a layout must keep |
| `src-tauri/src/shapes.rs` | logic | New: a photo's or clip's size as displayed, from its header |
| `src-tauri/src/catalog.rs`, `commands.rs`, `lib.rs` | logic | Table `shapes`, command `media_shapes` |
| `src-tauri/src/media.rs`, `raw.rs` | logic | `heif_shape`, `preview_size` |
| `src-tauri/src/thumbs.rs`, `src/lib/display.svelte.ts` | logic | Tile sizes 960 and 1280 |
| `src-tauri/src/video.rs` | logic | Finding 9 |
| `src/lib/thumbnail-loader.ts` | logic | Findings 5 and 6 |
| `src/routes/+page.svelte` | logic, UX | Sections, shapes, tile marks, select a section, Home and End |
| `src/app.css` | UX | Findings 3 and 4 |
| `src/lib/components/SettingsSheet.svelte`, `settings.svelte.ts` | UX | "Photos in the grid" (`tileShape`) |
| `src/lib/components/Thumb.svelte`, `Loupe.svelte` | UX | A picture fills its tile; a segment too short for its number leaves it off |

## Risks / compat

- The catalog gains one table; older versions ignore it.
- A folder opens with standard shapes and settles once the real ones are read. The
  photo on screen stays put while that happens, and the next visit has them at once.
- A photo longer than 3.2:1 or taller than 1:2 keeps to that shape and shows whole,
  with a margin.

## Verification

Real app, optimised build, copies of the owner's own files (S23 Ultra HEIC, JPG,
DNG and MP4; Mavic Mini JPG and MP4; Nikon, older phones), on both screens.

- `check-grid-layout.mjs`: 4,000 random folders, no overlap, no distortion, every
  heading fits. `shapes.rs`: 151 of 151 real files give the size they display at.
- Behaviour on both screens: down 6 then up 6 returns to the same photo; the active
  photo is always whole on screen; the size slider keeps the photo you were on; a
  heading's tick selects its photos and clears them; the timeline lands where it's
  dropped; pictures fill their tiles within 0.1 %.
- All six schemes with the grid, a menu, Settings and Focus, and six pairings of
  scheme and surround.
- Layout sweep of every view, menu and dialog at 2560×1300 @1.5, 1920×950 and
  1280×720: empty. It first found five stars running into the length badge.
- Scrolling 3,000 photos on the 4K screen, old and new grid in turn: the same within
  the noise (110 to 116 fps slow, 60 to 94 fast).
- S23 and Mavic clips: 0 to 2 frames dropped on the laptop screen. On the 4K one 0 to
  3 of 180 once settled, more in the first seconds after the app starts, as before.
- Closing during a playable copy: it asks, ffmpeg stops, the half file goes.
- `npm run check` 0/0, `cargo check --all-targets` clean.

Not tested: macOS, and Osmo Pocket 3 files (their drive wasn't connected).
