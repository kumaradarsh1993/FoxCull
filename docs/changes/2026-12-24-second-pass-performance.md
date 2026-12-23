# Second pass: previews, big folders, idle cost, an empty folder

Nightly `v1.5.2-nightly.18`. Owner, 2026-12-24, after installing nightly.17:
"a second pass to the UI, to the rendering engine, to performance improvements …
figure out bugs and optimizations … try playing videos and all". Stable waits
until they have tested more.

## Intent

Measure the app on both of the owner's screens with real files, and fix what the
numbers show. Nothing new to learn; no setting added.

## Findings and what was done

| # | Finding, as measured | Fix |
|---|---|---|
| 1 | **A folder could come up empty.** A scan and the background warmer shared one cancel counter, so a warm-up, entering Focus, a timeline drag or each batch of "Build previews" cancelled a scan in progress, and the cancelled scan answered "no files" | Scans have their own counter (`scan_gen`), bumped only by a newer folder open; a cancelled scan answers with an error, never an empty list |
| 2 | Six 4K previews at once took 1,224 ms each: 118 ms of "fast" scaled decode (a full decode takes 68), 166 to shrink, 318 to save | Full vectorised decode for Focus previews, `fast_image_resize`, `jpeg-encoder`: 388 ms. 1920 previews 478 → 218, tiles about 30 % less |
| 3 | The old shrink skipped pixels: 33 dB against a careful shrink of the original, on the pictures focus is judged on | 43 dB, in files 16 % smaller. `FOCUS_RENDER` in the key gives each photo a fresh preview when next opened; the old file goes |
| 4 | The release build was `opt-level = "s"` with overrides for the image crates, but their hot loops are generic and compile into our crate, where the override doesn't reach | `opt-level = 3` for everything |
| 5 | Stepping onto a photo whose preview was being prefetched decoded it a second time; HEIC previews and posters were written straight to their final name, so they could be opened half-written | `thumbs::build_file`: one build per file, `.part` then rename |
| 6 | After letting go of a held arrow key, previews of photos already passed kept building for 11 s | Passed ones are dropped, nearest first, three at a time: 1.2 s |
| 7 | Stack grouping compared every file with every other: 527 ms for 4,000 files. Sorting by day rebuilt both dates and section names in every comparison | Prefix lookup in a set (5 ms); sort values worked out once per file |
| 8 | Two frame loops ran all day, one looking for a game controller, one watching for freezes | The pad is polled only while one is connected; the watch asks for one frame every 2 s |
| 9 | The first HDR frame put on the scrub canvas froze the picture for 0.4 to 1.2 s while the driver built its colour conversion | Done once, unseen, shortly after a paused clip opens |
| 10 | "Play segments" ran up to 250 ms past an out point, and the playhead moved in steps | Checked on every frame shown; the playhead glides between reports |
| 11 | A deleted video left its Focus poster in the cache | Added to `cache_files_for` |
| 12 | The `image` crate's defaults built an AV1 encoder and an OpenEXR reader nothing uses | Only the six formats `media::classify` knows. A from-scratch build went from 15 min to 3½ on the owner's PC |

| 13 | **3 of 24 real NEF files never got a picture, in the grid, in Focus or in an export.** The scan kept the longest stretch between two JPEG markers, and in those files that was chance bytes in the sensor data. Nothing was logged | `raw::read_preview` reads the file's own index and takes the picture it names. `largest_embedded_jpeg`, now only a fallback, wants a real JPEG header. Failures are logged (`THUMB-FAIL`, `PREVIEW-FAIL`) |
| 14 | Every RAW was read whole (25 MB) three times: for its date, its orientation and its picture | The first 512 KB, then only the picture needed: the 1620x1080 one for tiles. Tile decode 430 → 75 ms |
| 15 | A HEIC tile decoded all 48 tiles of the photo | The small picture phones store beside it, found through the file's index (`media::heif_thumbnail_item`); about a quarter of the time |
| 16 | MPEG-4 Part 2 clips (old phones) played sound over a still: no error, just a video 0 pixels wide | Treated as a clip that can't play, so the playable copy is offered; same in Edit and Merge |
| 17 | Making that copy enlarged small clips to 1920 | `min(1920, iw)` |

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src-tauri/src/thumbs.rs` | logic | `build_file`, `render`, `shrink`, `decode_jpeg`, `write_jpeg`, `FOCUS_RENDER`, `retired_paths`; a test for building once |
| `src-tauri/src/raw.rs` | logic | `read_preview`, `tagged_preview`; the walk reports whether it saw the whole index; two tests |
| `src-tauri/src/media.rs` | logic | `read_exif` (head only for RAW), `jpeg_size`, `heif_thumbnail_item`; a test |
| `src-tauri/src/video.rs` | logic | Posters and HEIC stills write where `build_file` says; `decode_still_thumb`; copies never enlarged |
| `src-tauri/src/commands.rs`, `lib.rs` | logic | `scan_gen`; clean-up lists the Focus poster and old previews |
| `src-tauri/Cargo.toml` | process | Two pure-Rust crates in, unused image formats out, built for speed |
| `src/lib/thumbnail-loader.ts` | logic | Lanes with their own limits; `prefetchLoupe(paths, edge)` replaces the whole wish list |
| `src/routes/+page.svelte` | logic | Stacks, sort, tallies, undo lookup; `captureMap` and `durations` are `$state.raw`; paint probe |
| `src/lib/gamepad.svelte.ts` | logic | Wakes on `gamepadconnected`, sleeps when the pad goes |
| `src/lib/components/Loupe.svelte`, `SecondScreenBar.svelte`, `ViewerWindow.svelte` | logic, UX | Findings 9 and 10; the new prefetch call |

## Behavior changes

- Each photo's Focus preview is made again the first time it is opened after the
  update; the old one is deleted as it is replaced.
- Marks, settings and files on disk are untouched.

## Risks / compat

- RAW formats other than NEF were not available to test. Anything the index
  doesn't answer goes through the old whole-file path.
- 4K HEVC still drops a few frames on a screen driven by the Intel chip (4 of
  180 at 50 fps, was 16; 0 of 212 at 60 fps).
- Closing FoxCull while it makes a playable copy leaves ffmpeg finishing the job
  (as before; BACKLOG).

## Verification actually run

Isolated optimised build with its own settings, copies of real files, both
screens (Dell 3840x2160 at 150 %, laptop 1920x1080 at 100 %):

- Idle, laptop: 14.7 → 0.8 % of one core.
- RAW folder from an empty cache: 24 of 24 pictures in 0.97 s. Index reader
  against a whole-file read: same picture, orientation and date for all 24.
- Focus on RAW: worst back-to-back step 552 ms; held arrow 119 fps, no long task.
- Folder scans with a background cancel every 3 ms: 0 of 12 came up empty.
- Stacks and sort order against the old code: 24,000 random name sets and 1,920
  orders, no difference.
- First scrub on an HDR clip: first picture after 75 ms (was 556 to 1,189).
- "Play segments" with outs at 2.2 and 5.0 s stopped at 2.197 and 5.005.
- The old-phone clip: offered, and its copy made at 640x480 in 21 s for 3:40.
- Rust tests run in CI; the RAW and HEIF ones also ran here in a separate crate.

Not tested: a game controller, macOS, RAW files from other cameras.
