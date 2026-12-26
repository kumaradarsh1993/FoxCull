# Agent Handover: FoxCull

## 2026-12-26 — free tracks, moments, the right photo, safe files

Nightly .38 joins four branches. What changed and what was tested: `docs/changes/2026-12-25-free-tracks.md`,
`2026-12-25-skim-grab-export.md`, `2026-12-26-right-photo.md`, `2026-12-26-safe-files.md`. How it must stay:
`docs/design/edit-tracks.md`, `docs/design/safe-files.md`.
**One place writes the selection:** `setChoice` with `src/lib/place.ts`. **A job works on `library::drive()`,** never on the
drive that is open. **Files move only through `moves.rs`,** which keeps a journal on both drives.
**Edit's full test round is still open** (ten tasks, ten times, both screen sizes, on the joined build). Not tried: a real drive
pulled out, macOS.
**Next, each on its own branch:** `wip/music` (cut to music), `wip/keys` (cheat sheet, changeable keys, window bar),
`wip/people-fixes` (names given by hand are never lost: before anybody loads an index), `wip/raw-merge-fixes` (RAW, Merge, Reel,
casting, updater).

## 2026-12-25 (night) — the job centre

Nightly .37. How it works: `docs/design/activity.md`. What changed and what was tested: `docs/changes/2026-12-25-job-centre.md`.
**New long jobs must report often,** or they are said to stand still, and ask `progress.stopped()` between two files.
**New saves go through `saves.put(kind, …)`.** Not tried: a real card pulled out or filled up, macOS.
**Next:** Edit on free tracks (`docs/design/edit-tracks.md`, branch `wip/edit`), then skim, grab and export clips in the library.

## 2026-12-25 (evening) — People

Nightly .36. Design `docs/design/faces.md`, ledger `docs/changes/2026-12-25-people.md`, code `src-tauri/src/faces/`,
`people.svelte.ts`, `components/people/`. The model's licence is non-commercial: **never bundle, commit or mirror it.**
Checked with 46,689 files: the library opens in 3 s, a click on a person answers in 0.5 to 1 s. On a hidden Windows desktop
the job always sees "full screen" and waits: test it with `examples/faces_index.rs` (needs `WebView2Loader.dll` and
`scripts/faces-index-manifest.py`). Not tried: macOS, a real game.
**Next:** Edit as a light multi-track editor (his brief of 25-Dec), then reels inside it, then one place for all running jobs.

## 2026-12-25 (afternoon, 6) — what is on screen is what is saved

Nightly .35. Ledger `docs/changes/2026-12-25-marks-that-stay.md`, audit of every long job `docs/design/activity.md`.
**Every mark is saved through `save(...)`** (`saves.svelte.ts`), never with a bare `.catch(() => {})`. ffmpeg ends with FoxCull,
films have a hidden name until they are whole. Not tried: a card with its lock on, a full or pulled drive, macOS.
**Next:** People (merged on a branch, .36), video moments, then one place for all running jobs.

## 2026-12-25 (afternoon, 5) — quick leafing, crop and turn

Nightly .34. Ledger `docs/changes/2026-12-25-develop-engine.md`, contract `docs/design/develop.md`. Two RAWs are read at a
time, photos passed by are never started, and look thumbnails are made one set at a time. The crop is part of a photo's
settings (`frame.rs`, `frame.ts`, `CropBox.svelte`). The looks for videos are worked out (design document, section 7), not built.
**Next:** marks that can't be saved, People, video moments, then the job centre.

## 2026-12-25 (afternoon, 4) — moves on Windows keep their marks

Nightly .33, one fix. `drive_root` didn't know the `\\?\P:\` form that `canonicalize` returns, answered `C:\`, and a move or
copy wrote the marks to `<app data>\libraries\C\catalog.sqlite`. In .3 to .32, Windows only. Unit test
`a_drive_is_the_same_in_the_long_form`; checked in the app within a drive and across two.
**Lesson:** a test of a move must read the catalog afterwards, not only the folder.
**Next:** quick leafing with Develop open (.34), marks that can't be saved, People, video moments.

## 2026-12-25 (afternoon, 3) — a folded stack is one thing

Nightly .32. Ledger `docs/changes/2026-12-25-stacks.md`; rules in `src/lib/stacks.ts`, checked by
`scripts/check-stacks.mjs`. **Every action takes its files from `targets()`**, never from `active` or `selected`. An export
saves a RAW and its JPEG once (`twins`). Checked in the merged app: marks, undo, cut and paste, export.
**Next:** the Develop fix for quick leafing, crop and turn, status messages, then video moments and the reel mode.

## 2026-12-25 (afternoon, 2) — fast deletes, complete undo, the list for Google Photos

Nightly .31. Ledgers `docs/changes/2026-12-25-google-reject-list.md` and `-keep-your-place.md`; tables and file format in
`STORAGE.md`. Checked in the merged app: reject, delete, undo with stars back, and a list that leaves out every photo
still on the drive. **Next:** stacks as one thing (in work), then the tool that takes the list to Google Photos.

## 2026-12-25 (afternoon) — Develop: RAW conversion, Auto, 24 looks, photo export

Nightly .30. Engine contract in `docs/design/develop.md`, ledgers `docs/changes/2026-12-25-develop-engine.md` and
`-panel.md`. Checked in the merged app on eight files: Auto on all, export with "mark the RAWs", sizes, dates, colour
profile, and one unreadable high efficiency RAW kept back. **Next:** faster sliders at 4K, crop and rotate, the same looks
for video, a notice when a drive can't be written to.

## 2026-12-25 (midday) — nothing personal in a public repo

The docs were cleaned of an email address, names and home paths, and commits now use GitHub's
private address. `scripts/check-private.mjs` checks for the usual slips. **Older commits still
hold them**; whether to rewrite history is the owner's decision, so don't do it unasked.

## 2026-12-25 (morning) — films, copy and paste, an export queue (nightly.29)

Ledger: `docs/changes/2026-12-25-films-and-export-queue.md`.

- A film is a JSON file in the app's data folder, saved after every change. `edit_export` returns
  an id at once; the result comes as the event `export-ended`.
- **Never open another drive's catalog in place, not even read-only**: SQLite leaves `-wal` and
  `-shm` files there. Copy it to a temporary folder and open the copy.
- Next on `wip/edit`: photos as clips, films of 60 clips, both screen sizes.

## 2026-12-25 (morning) — several folders at once (nightly.28)

Ledger: `docs/changes/2026-12-25-several-folders.md`. `openDirs` beside `currentDir` in
`+page.svelte`: anything new that asks "is this file in view" must use `shownIn(openDirs, …)`,
never compare with `currentDir`.

## 2026-12-25 (morning) — cameras and Google copies (nightly.27)

Ledger: `docs/changes/2026-12-25-cameras-and-google-copies.md`. Filter, sort and group by camera;
Google Photos copies marked and matched to their originals.

- Checked on real files from the owner's drive with a scratch build of `cameras.rs`: Osmo Pocket 3
  (24 of 24), Mavic Mini, Galaxy S23, S23 Ultra, D5200. Note 10+ videos carry no camera name.
- Next from `wip/library`: several folders at once, then the list of deleted files for Google Photos.

## 2026-12-25 (night) — delete only what's counted (nightly.26); four branches in progress

Ledger: `docs/changes/2026-12-25-delete-only-here.md`. "Delete rejected" deleted the rejects
of the whole drive while counting those of the open folder. Every build before .26 has it.

- **An action must take its files from the same list as the number on its button.**
- In progress, not merged: `wip/develop` (RAW conversion, photo looks, Auto, photo export),
  `wip/edit` (copy and paste, saved films), `wip/library` (camera filter, Google copies,
  several folders, reject list), `wip/faces`. Worktrees on the owner's PC only.

## 2026-12-24 (morning) — where things stand (nightly.25)

Ledger for .25: `docs/changes/2026-12-24-missing-files-once.md`. The day's work is
nightlies .18 to .25, one ledger each, sections below.

- **Waiting on the owner:** their test of .25, then "ship it" for stable.
- **Not checked by anyone yet:** Osmo Pocket 3 footage in the new grid and Edit (the
  photos drive was unplugged), and all of it on macOS.
- **Next, if asked:** HDR exports still encode on the processor (`libx265`); NVENC works
  now, so `hevc_nvenc` is worth trying (P1 in `BACKLOG.md`).

## 2026-12-24 (early morning) — a stuck export, fixed (nightly.24)

Ledger: `docs/changes/2026-12-24-graphics-card-exports.md`. **Nightlies .21 to .23 have
this bug; don't promote or hand out any of them.**

- **Never use a bare `apad` (or any endless source) that something later cuts off.** With
  several clips and sounds, ffmpeg sat making silence forever while the picture waited:
  7 of 13 exports stuck, against 0 of 13 with `apad=whole_dur=`. It depends on timing, so
  one good export proves nothing: replay a new filter graph at full size ten times or more.
- `procs::quitting()`: a child killed by Quit is a cancel, not a failure. Before this,
  quitting during an export started the next encoder and left it running alone.
- NVENC's `-cq` and x264's `-crf` are different scales. The table in the ledger has the
  matching pairs.
- Edit's ffmpeg runs with `-v error`, and `ffmpeg_reason` turns what's left into the
  message people see.

## 2026-12-24 (night, last) — ffmpeg is pinned (nightly.23)

Ledger: `docs/changes/2026-12-24-ffmpeg-pin.md`.

- **Never go back to "latest" for the bundled ffmpeg.** A new build can ask for a newer
  NVIDIA driver than older cards can have, and the app then exports on the processor
  without a word. `scripts/check-ffmpeg.mjs` guards it; run it on any candidate.
- `EXPORT nvenc failed` in `foxcull.log` is the first thing to look for when an export
  is slow on a PC with an NVIDIA card.

## 2026-12-24 (night, later) — menus (nightly.22)

Ledger: `docs/changes/2026-12-24-menus.md`.

- **`ContextMenu.svelte` takes `sub`, `keys`, `header`, `stars` and `colour` rows.**
  A single-letter `keys` works while the menu is open. Give every icon a drawing in
  `icons.ts`; an unknown glyph shows as text.
- A menu is about the thing clicked. A setting for the whole app doesn't belong in it.
- Rows that depend on something still loading go last, so nothing moves under the
  pointer (`missingHere` in `folderMenuEntries`).

## 2026-12-24 (night) — Edit, from the ground up (nightly.21)

Ledger: `docs/changes/2026-12-24-edit-from-the-ground-up.md`. Design:
`docs/design/edit-from-the-ground-up.md`, which replaces everything older in this
file about EditStudio, V1/V2/V3 and the timeline.

- **Every change to an edit is a function in `lib/edit/model.ts`** and goes through
  `change()` in `EditStudio.svelte`. Drags call `preview()` and then `commit()`.
  After touching the model run `node scripts/check-edit-model.mjs` (CI does too).
- **The window and the export read the same two lists,** `pictures(edit)` and
  `sounds(edit)`. Anything new in the film goes into those, never into one side.
- `looks.ts` and `eq_folded` / `warmth_filter` / `splittone_filter` in `commands.rs`
  are one thing in two languages. Change both, then compare window and file.
- `EditExportRequest.sounds: None` means "each clip's own sound", which is what lets
  an untouched film be copied without re-encoding. Merge and Reel rely on it.
- **Test windows go behind the owner's** (`HWND_BOTTOM`, no focus). A full-screen
  test window on the screen they were using caught their mouse and looked like a bug.
- Not checked: Osmo Pocket 3 files (photos drive not connected), macOS.

## 2026-12-24 (later) — the photo grid and every scheme (nightly.20)

Ledger: `docs/changes/2026-12-24-photo-grid-and-themes.md`. There is no
nightly.19: its tag sits on `c3dd16b`, which only removed the old grids, so that
build was cancelled. Don't check that commit out expecting it to run.

- **One grid now, `PhotoGrid.svelte`, laid out by `grid-layout.ts`.** Change the
  layout there and run `node scripts/check-grid-layout.mjs` (CI does too).
- A tile is exactly its photo's shape. Whatever marks it goes in the gaps around
  it or in the two `.edge` rows on it, never in a band that takes height.
- **On a photo, use `--photo-*` colours, never `--star` or `--pick`:** those are
  text colours and go dark in the light schemes. On the surround, text follows
  `.viewport`'s own neutrals.
- Shapes come from the catalog first, then from headers (`media_shapes`).
- Next: Edit rethought from the ground up, a menu clean-up, the ffmpeg pin.
- Not checked: Osmo Pocket 3 files. The photos drive wasn't connected.

## 2026-12-24 — second pass: performance and old bugs (nightly.18)

Ledger: `docs/changes/2026-12-24-second-pass-performance.md` (17 findings with
their numbers). Stable waits for the owner's word.

- **RAW pictures come from `raw::read_preview`,** never from scanning the file.
  EXIF of a RAW goes through `media::read_exif`, which reads only its head.
- **Every cache file is built through `thumbs::build_file`** (built once,
  renamed when complete). Changing how Focus previews are made means raising
  `FOCUS_RENDER`.
- `scan_gen` cancels folder scans, `warm_gen` everything else. Don't merge them.
- A clip whose `videoWidth` is 0 at `loadedmetadata` has no decodable picture;
  the element reports no error.
- NVENC in the bundled ffmpeg needed NVIDIA driver 610 (since July, at least);
  the owner's GTX 1070 has 582.28, so exports there fell back to the CPU.
  Pinned to 8.1 in nightly.23.

## 2026-12-23 (later) — second screen and compare (nightly.17)

Ledger: `docs/changes/2026-12-23-second-screen.md`. S puts the active item on
the other monitor; C compares 2 to 4 selected shots.

- **CI is pinned to Rust 1.99.0.** With 1.100 the Windows build loses its
  ffmpeg (nightly.14 and .15 were stopped by the runtime check and never
  published). Try unpinning after a tauri-build update.
- The library decides, the viewer shows. Anything new the viewer needs goes in
  `ViewerShow` (`src/lib/second-screen.ts`). The viewer never writes settings.
- Drive a video through `player` in `+page.svelte`, never `loupeComp`: it is
  Focus's player, a compared clip's, or the one on the second screen.
- Test with two tabs: `/` and `/?window=viewer`. Don't run `npm run build`
  meanwhile; it makes the dev server reload both pages.
- **To try on the Mac:** Swap screens and F (full screen is animated there).
- Next in line: 1:1 zoom in Focus (BACKLOG), which a 4K screen makes more
  useful and compare would share.

## 2026-12-23 — the 4K monitor, window memory, a Windows freeze (nightly.16)

Ledger: `docs/changes/2026-12-23-4k-and-window-memory.md` (13 findings, each
with its fix). The owner's main screen is now a Dell 32-inch 4K (150 %) beside
the Alienware panel (100 %).

- **Every `#[tauri::command]` that builds a window must be `async`.** A
  synchronous one deadlocks WebView2 on Windows; Edit, Merge and Reel froze the
  app there from October until now, unseen because they were built on the Mac.
- **Check UI at 2560x1300 dpr 1.5 and 1920x950 dpr 1.** Ask
  `display.svelte.ts` for scale and size; never read `devicePixelRatio` once.
- Sidebar, strip and grid sizes are per screen (`settings.screenSizes`).
- `resetThumbs()` is for a DIFFERENT folder. A re-read keeps the queue.
- The catalog is checkpointed on exit and when the library loses focus, so
  `catalog.sqlite` on its own is complete.
- **The owner's PC still had the 5 August build (1.5.0-nightly.5) on
  2026-12-23**, so none of the October redesign had been seen there.
- Isolated test build: `TAURI_CONFIG='{"identifier":"com.foxcull.test"}' cargo
  build`, then run it with the dev server up. It keeps its own settings and
  catalog, away from the owner's.

## 2026-10-05 — the update check trusted GitHub's order (nightly.13)

The owner couldn't see nightly.10–.12, on GitHub or in the PC's update panel.
All three were published; GitHub simply listed them below nightly.3 (nightly.9
on top), on the web page and in the API. `updates.rs` took the first
pre-release in the list, so it offered nightly.9. Now `newest()` picks the
highest version and `PER_PAGE` is 100; a test replays that day's order.

- **`updates.rs` now differs from wispr-fox, md-reader and fox-mark** beyond
  the three constants. Port `newest()`, the two `update_status` lines and
  `PER_PAGE = 100` to those three (none of them is misled today, but each
  will be the first time GitHub lists its builds out of order).
  `md-reader/tools/check-updater-parity.py` will flag the drift until then.
- An install older than nightly.13 still has the old check. If GitHub keeps
  nightly.13 at the top of its list, old installs find it on their own; if
  not, download nightly.13's installer from the release page once.

## 2026-10-04 (late night) — redesign parts 2 and 3 (nightly.11, .12)

Ledgers: `docs/changes/2026-10-04-design-library.md`,
`docs/changes/2026-10-04-design-rest.md`. The audit's table in
`docs/UX-AUDIT-2026-10.md` says, per finding, what was done and in which
nightly, and what's left (materials, high contrast, Edit undo, colour names
in menus, regrouping Merge's side column).

- The library toolbar no longer carries Reject / Clear / Delete: Clear and
  the hold-to-delete live in the bottom bar (`.clearWrap`, `.delRejects`).
- Toolbar menus are exclusive: open one through `closeAllPopovers()` first.
- Sidebar sections are plain markup in `+page.svelte` (`.sbHead`,
  `.sbItem`); pinned folders are `settings.s.pinned`.
- Tile marks: `settings.s.tileBadges` → `data-badges` on `.app`; CSS rules
  next to `.cell.reject`.
- `__sweep` is clean at 1440×900; keep it that way (it also walks every
  Settings page now).

## 2026-10-04 (late night) — redesign part 1: foundations (nightly.10)

Ledger: `docs/changes/2026-10-04-design-foundations.md`. Audit and plan:
`docs/UX-AUDIT-2026-10.md` (artifact with live theme previews linked there).
Parts 2 (library, nightly.11) and 3 (Focus/Details/Merge/Reel, nightly.12)
follow; the owner reviews after all three.

- **Use the tokens:** `--fs-xs/sm/md/lg/xl` (11/12/13/15/20),
  `--fw-regular/medium/semibold`, `--radius-xs/sm/md/xl` (6/8/12/16),
  `--control-h*`, `--dur-*`. Don't write literal px font sizes or radii again.
- Themes live in `app.css` as `[data-theme]` blocks; accents as
  `[data-tone][data-accent]`; `+layout.svelte` stamps them (and resolves
  "system"). Adding a theme = a block there + a tile in `SettingsSheet`.
- Menu icons: `src/lib/icons.ts` maps the glyph names call sites already use
  to SVG. Add a glyph there when a menu needs a new icon.
- Mac windows use the Overlay title bar; keep the top bars' left padding
  (`:root[data-platform="mac"]` rules at the end of `app.css`) clear of the
  traffic lights, and mark new top bars `data-tauri-drag-region`.
- `UpdatePanel.svelte` is shared byte-for-byte with three other apps: no
  token sweep there.

## 2026-10-04 (end of day) — state of play, for whoever picks this up next

**Start here, then read the dated sections below it.** This one is written so a
session on another machine (or another agent) can carry on without this
Mac's local Claude memory, which doesn't travel.

### Releases

- Latest **stable: v1.5.0**. Promote v1.5.2 only on the owner's explicit
  "ship it".
- Nightlies cut on 2026-10-04, one concern each (the owner tests fixes apart
  from big UX changes):

| Tag | What | Ledger |
|---|---|---|
| `v1.5.2-nightly.3` | Fixes: job centre, drag moves across drives, missing items in bulk, Day groups, pick/reject tabs | `2026-10-04-job-centre-moves-missing-day.md` |
| `v1.5.2-nightly.4` | Edit and Merge as their own windows; merges pause/stop/outlive their window | `2026-10-04-edit-and-merge-windows.md` |
| `v1.5.2-nightly.5` | Segments (`[`/`]` pieces), Merge with segments, the Reel window | `2026-10-04-segments-and-reel.md` |
| `v1.5.2-nightly.6` | Fixes: Edit Play froze/looped at the first clip's end, snapping reach, Reel song drop on step 2 | `2026-10-04-edit-playback-snap.md` |
| `v1.5.2-nightly.7` | Settings as one sheet; Prepare in it | `2026-10-04-settings-sheet.md` |
| `v1.5.2-nightly.8` | Fix: filmstrip scrolling on a Mac | `2026-10-04-mac-strip-scroll.md` |
| `v1.5.2-nightly.9` | Edit window redesign (design review in the ledger) | `2026-10-04-edit-redesign.md` |

- Installed on the owner's Mac: nightly.9 (installed at their request).

### What the owner is testing, and what's open

`docs/TEST-PLAN-2026-10-04.md`: the checklist for everything above, plus the
decisions waiting on the owner and what has never been verified (all of it in
the real app; anything on Windows). When the owner reports back, act on that
list first.

### How the owner works (mirrors this Mac's local memory)

- **The owner** builds their own tools and isn't a programmer. Explain
  in plain language and give runnable commands. Requests come as long
  voice-note transcripts: read for intent ("theta memory" = "the memory": the
  handover docs and Claude's memory).
- **One concern per nightly**, tagged `v1.5.2-nightly.N`, with builds pushed
  to GitHub. Work on `main`.
- **Never replace the installed app while the owner may be testing.** Install
  a nightly only when asked (steps under "Second dev machine" in CLAUDE.md).
- **Commits:** author and email as in CLAUDE.md, set in the repo's git config on
  every machine. On the Mac, push through `gh`.
- **Keep the owner's files:** Merge never deletes its sources ("if you end up merging these
  files successfully - dont delete - i need them").
- **Corner cases and no silent failures:** the owner asks for every
  permutation to be thought through (formats, sizes, frame rates, drives),
  and for anything left out to be said out loud.

### Dev harness notes (macOS)

- `.claude/launch.json` starts `npm run dev` on 1460 for Claude's preview
  pane. `?window=edit|merge|reel` opens a tool window's view; a second tab
  stands in for a second window (inboxes go through localStorage).
- The mock probes `static/dev-sample.mp4` (40.000 s) as 40.005 s on purpose
  (it reproduces the Edit freeze of nightly.5). `static/dev-sample.mp4` and
  `static/dev-sprite.jpg` are gitignored: make any 40 s H.264 clip and an
  8×5 JPEG sprite of 160×90 tiles.
- Hot reload of `EditStudio` remounts it empty and the window then saves
  the empty timeline over the saved one. Re-seed
  `localStorage["foxcull-edit-timeline-v1"]` after editing that file.
- Real-media checks run as ignored cargo tests with `FOXCULL_FFMPEG` (etc.)
  pointing at Homebrew's ffmpeg: see `real_reel_export`,
  `real_range_strip`, `real_convert_merge`, `real_cross_drive_move`.

## 2026-10-04 (late) — Edit window redesign (nightly.9)

Ledger: `docs/changes/2026-10-04-edit-redesign.md` (has the design review).

- `EditStudio.svelte` has ONE stylesheet now; the old base + "2026 studio
  finish" override layers are gone. The export dialog's block is kept as it
  was; keep `.igDialog > * { flex-shrink: 0 }` or its table collapses.
- Clip thumbnails: poster first, then the clip's Focus filmstrip
  (`videoFilmstripCached` or `loadVideoFilmstrip`), queued one clip at a time
  and paused while playing.
- The track-name column is pinned by `translateX(tlScrollX)` inside the
  scrolling canvas; video tracks are 46 px (`TRACK_HEIGHT`, used by vertical
  drags) and audio 34 px. Keep the two in step if one changes.
- The timeline follows the playhead (only playhead moves trigger it).

## 2026-10-04 (late) — Mac filmstrip scrolling (nightly.8)

Ledger: `docs/changes/2026-10-04-mac-strip-scroll.md`. `VirtualStrip`'s wheel
handler now has a macOS branch (native sideways scrolling, vertical deltas
applied 1:1); the Windows branch (inverted `deltaX`, smoothed target) is
untouched. Don't merge the two: they exist because WebView2 and WebKit report
wheels differently.

## 2026-10-04 (night) — Settings sheet (nightly.7)

Ledger: `docs/changes/2026-10-04-settings-sheet.md`.

- **Settings = `SettingsSheet.svelte`**, opened by `openSettings(page?)` in
  `+page.svelte` (gear, ⌘,, Welcome's "Excluded folders"). Add a setting by
  adding a row to `ROWS` (section, card, label, desc, search keys) and its
  control to the `control` snippet; search picks it up by itself.
- Anything that touches the library (Trash, catalog check, Prepare, stacks)
  is a callback from the page; plain preferences write to the store.
- `ExcludePanel` and `ControllerPanel` are pages inside the sheet now (no
  modal of their own). Exclusions are re-applied in `closeSettings()` only
  if they changed. The About modal is gone: `UpdatePanel` is embedded as is.
- `cache_usage` (backend) sizes the active drive's `_FoxCull/thumbs`.

## 2026-10-04 (night) — Edit playback and snapping fixes (nightly.6)

Ledger: `docs/changes/2026-10-04-edit-playback-snap.md`.

- **Edit's program engine treats a video that has `ended` as the end of its
  segment.** Probed lengths are the container's and can run past the last
  frame; never call `play()` on an ended video (it restarts from 0). Source
  time maps through `clip.start`, not the program segment's start (a V2 clip
  can begin under a V1 clip).
- **The harness mock now probes the 40.000 s sample as 40.005 s** on purpose,
  to keep that case covered. Don't "fix" it.
- Snapping reach is in screen pixels (`SNAP_PX`), by either edge of a moving
  clip, with a guide line; the Snap chip toggles it and ⌥ skips it.
- Open question for the owner: overlapping clips show the upper row (V1);
  Premiere shows V2 over V1.

## 2026-10-04 (evening) — segments everywhere, the Reel window (nightly.5)

Ledger: `docs/changes/2026-10-04-segments-and-reel.md` (has the table of
decisions the spec left open). Spec: `docs/design/segments-and-reel-mode.md`.

- **Segment rules live in `src/lib/segments.ts`** (pure; `[`/`]` semantics,
  no overlaps). Loupe only calls them. Change the rules there, and re-run the
  node test the ledger describes.
- **Merge with segments:** the frontend sends `parts` (path + optional
  in/out) in play order. Lossless = each piece copied out as MPEG-TS then
  joined (`merge_items_copy`); don't go back to concat-demuxer inpoints or
  cut MP4 parts: both gave backwards timestamps on B-frame footage. Convert =
  exact `-ss`/`-t` per part.
- **Windows read segments with `video_ranges`**, which opens the clip's own
  drive catalog; `get_video_segments` only knows the active drive.
- **Reel:** layout rules in `src/lib/reel.ts` (pure, node-tested); beats in
  `src-tauri/src/beats.rs` (own FFT/flux/autocorrelation/DP, tests on click
  tracks). The export is an Edit export built by `reel_edit_request` and run
  by `run_edit_export` under job "reel-export" with its own flag. The Reel
  window keeps Tauri's native drop handler (for song paths), so nothing in it
  may rely on HTML5 drag and drop.
- `analyze_beats` adds the song file to the asset scope (the song can live
  anywhere); nothing else widens the scope.
- Not verified in the real app: the Reel window's native song drop, playback
  of the reel preview on real 4K clips, beats on real music.

## 2026-10-04 (later) — Edit and Merge windows (nightly.4)

Ledger: `docs/changes/2026-10-04-edit-and-merge-windows.md`. **Next, owner's
major item:** `docs/design/segments-and-reel-mode.md` (library in/out cleanup,
segments in Merge, the music-synced Reel window). Read both specs first.

- **Three windows, one app.** Every window loads `index.html`; `+layout.svelte`
  renders the library, `EditWindow` or `MergeWindow` by window label
  (`windowKind()`; `?window=edit` in the browser harness). The library page
  never mounts in a tool window.
- **Talk to a tool window through its inbox** (`api.openToolWindow(kind,
  payload)` → backend queue → window drains on load and on `tool-inbox`).
  Don't emit to a window that may not exist yet.
- **The merge belongs to the backend** (`MergeStatus`, job "merge"). The
  window only reads it; any number of windows can close and reopen. Pause is
  process suspension (`procs.rs`); keep `register`/`unregister` around every
  ffmpeg you spawn or Quit can't clean it up.
- **Edit/Merge validate with `validate_media_anywhere`**, not the active root:
  the library may have switched drives under them.
- Not verified in the real app; cross-window drag is the uncertain part (the
  parked drag, ⌘C/⌘V and E are the fallbacks).

## 2026-10-04 — job centre, cross-drive moves, missing items in bulk (nightly.3)

Ledger: `docs/changes/2026-10-04-job-centre-moves-missing-day.md`. A
fixes-only nightly at the owner's request; the **Edit rework is next**, spec in
`docs/design/edit-window-rework.md` (Edit and Merge as separate OS windows,
library-driven timeline, multi-pair in/out, corner-case table). Read that
before touching EditStudio.

- **The job centre is the one progress surface** (`activity.svelte.ts` +
  `ActivityBar.svelte`). Backend jobs emit `Activity` (now with `detail`,
  `unit: "bytes"`, `cancellable`); frontend jobs use `activity.start/update/
  finish/notify`. Mark housekeeping as quiet (by id prefix in `classify`, or
  `quiet: true`) or it lands in Recent on every folder open. A Stop button
  needs either a `cancel` callback or a backend `job_token(id)` +
  `cancel_job(id)`.
- **Moves can cross drives now.** `move_media_files` → `TransferPlan`,
  `transfer_files`, `transfer_catalog`. The destination's catalog is chosen by
  `drive_root(dest)`, never by `within(dest, root)`: on a Mac `/Volumes/X` IS
  under `/`, which is how a Mac→SSD move used to leave its marks in the Mac's
  catalog. The frontend mirrors that rule in `driveRootOf` (`rootForDir` can
  answer Home). Originals are deleted only after `sync_all` + a size check.
- **Merges have their own stop flag** (job "merge") and run in the background;
  only one at a time. Don't route them back through `export_gen`.
- **Merge speed is the disks.** Measured: FoxCull 6.4 GB in 15 s from the
  owner's exFAT SSD; LosslessCut's default (`+faststart`) 7.1 GB in 24 s. The
  log has `MERGE start` / `MERGE ok … secs= MBps=` now.
- **Prepare is no longer in the toolbar**; `prepareFolder()` sits behind folder
  right-click → "Build previews for this folder". Precache policy §7 has why.
- Day grouping uses `wallTime()` (camera file-name clock for videos, else the
  stored capture time) for sections and capture sort.
- Not verified: the move through the running app (functions are unit- and
  volume-tested), Windows, the real WKWebView drag image.

## 2026-09-30 — merge: honest checks and "Convert to match"

Ledger: `docs/changes/2026-09-30-merge-convert-to-match.md`. Triggered by Meta
Ray-Ban Display glasses clips: variable frame rate, and a different crop per
clip (1376×1824 … 1488×1984).

- **Compare `fps_class`, never the raw average.** VFR clips average 29.73 for
  a 30. A stream copy joins them fine (tested).
- **Mixed frame sizes can't be stream-copied**: the later clips decode with the
  first clip's parameter sets and go green. The only way in is "Convert to
  match".
- **Never re-encode a merge through one ffmpeg with N inputs into the `concat`
  filter.** ffmpeg 9 inserts frozen gaps at joins (3 min 16 s over 12 Meta
  clips). `merge_convert` encodes each clip on its own with the same encoder
  and settings (identical `hvcC`, which it checks) and joins the parts with the
  lossless `merge_copy`. Keep that shape.

## 2026-09-30 — Trash mode, compact sidebar, tree reload fix

Ledger: `docs/changes/2026-09-30-trash-mode-and-sidebar.md`. v1.5.1 shipped
stable before this (the merge window, after the owner merged real Seattle
footage: 37-, 4- and 8-clip merges of 44, 30 and 15 GB).

- **The Trash is a mode, not a folder with the library's chrome.** Everything
  keys off `inTrashFolder`: its own top bar, bottom bar, keys, menu and empty
  state, plus the pinned sidebar entry. The tree hides the Trash folder. If you
  add a toolbar action, decide whether it belongs in Trash mode too.
- **TreeNode re-lists on `treeGen`** and reveals `revealPath`. Bump `treeGen`
  whenever folders may have appeared or gone. Don't remount the tree (that
  collapsed everything).
- **macOS privacy prompts reset per build** (ad-hoc signing): after each update
  macOS asks again for Downloads/removable-volume access, and until the owner
  answers, scans stall silently. A stable signing identity would end it.


## 2026-09-29 — merge window redesigned to the owner's spec

Ledger: `docs/changes/2026-09-29-merge-window-redesign.md`. **The owner's rule:
never drop anything silently.** The window lists every selected item, flags each
mismatching attribute against the dominant format, and makes them remove items
themselves. Merge stays disabled until nothing is flagged. It never closes on a
backdrop click or Escape. Keep it that way. Shipped as `v1.5.1-nightly.1` for
the owner to try a real merge before stable.

## 2026-09-28 — lossless Merge videos, tile lengths, selection totals

Ledger: `docs/changes/2026-09-28-durations-selection-merge.md`.

- **Two video workflows, kept apart on purpose.** The Edit studio is the
  Instagram flow (crop, trim, grade, music, re-encode). **Merge videos** is the
  YouTube flow: Osmo clips joined losslessly in shooting order. Don't fold
  merge into the timeline; the owner explicitly doesn't want to open it for this.
- **Merge = concat demuxer + stream copy**, gated by a per-clip signature
  (`merge_probe`). Osmo folders mix 59.94/29.97/23.98 fps, 8/10-bit, landscape,
  vertical and square, so the check is essential. The older
  `concat_needs_reencode` in the Edit export only compares size + codec; if you
  touch it, reuse `parse_merge_streams`.
- **Video lengths** come from `video::mp4_duration` (MP4/MOV header, sub-ms)
  and are cached in the catalog's `durations` table.
- **Owner's question: upload to YouTube without a local copy?** Possible in
  principle (ffmpeg concat → fragmented MP4 → YouTube resumable upload), but it
  needs a Google Cloud project, OAuth consent (an unverified-app warning), and
  YouTube Data API quota (an upload costs 1,600 of the default 10,000 units a
  day). Not built. The dialog sends the output to any drive instead, so the
  Mac's 512 GB disk is never needed.
- Not verified: a full-size merge, Windows.


## 2026-09-27 (later) — layout audit; TV/Compact had never scaled

Ledger: `docs/changes/2026-09-27-layout-audit.md`. Method and matrix:
`docs/UX-AUDIT-2026-08.md` → September re-audit.

- **Interface size is webview page zoom now** (`+layout.svelte`,
  `core:webview:allow-set-webview-zoom`). The old transform targeted
  SvelteKit's `display: contents` wrapper and never did anything. Don't
  reintroduce `--ui-scale` arithmetic: under page zoom, `vw`, `vh`, rects and
  pointer coordinates are all already in the zoomed CSS pixels.
- **Floating panels use `use:keepInView`** (`src/lib/keep-in-view.ts`). Add it
  to any new menu instead of hand-tuning an anchor per breakpoint.
- **Scrolling flex columns must not shrink their rows** (`flex-shrink: 0` on
  children). This one bug caused the Settings overlap, the Edit source-list
  overlap and more.
- **Edit studio width is shared** (`panelW` in `EditStudio.svelte`): the work
  pane keeps ≥460px, and narrow studios show one side panel.
- **Browser QA harness:** `npm run dev` in a plain browser → fake backend →
  `await __sweep()`. Use it before shipping UI.
- Not verified on Windows (WebView2 page zoom, TV/Compact grid).


## 2026-09-27 — welcome screen, Excluded folders, and the whole-drive scan

Shipped as stable **`v1.5.0`** (owner: "update the main"), replacing the unsigned
`v1.4.0` as Latest. Done on the owner's **Mac** (first session there since the signing fix). Ledger:
`docs/changes/2026-09-27-welcome-screen-and-scan-excludes.md`.

- **One folder-skip rule, `skip_dir(parent, name)` in `commands.rs`,** now used by
  every walk: tree, scan, relink, edit sources, and badges (`count_media` used to
  skip almost nothing). Rules are **anchored to a location**: OS names only
  directly under a drive root / the Mac boot volume, `Library` only in a home
  folder, machine-owned names (`node_modules`, `AppData`, game libraries,
  `.app` bundles) anywhere. Don't flatten this back into one name list: that
  hid a user's `/Volumes/SSD/Library` and photos of windows.
- **Settings → Excluded folders** (`ExcludePanel.svelte`): five built-in groups
  (on by default) plus user paths and `*` name patterns, stored as
  `settings.scanExcludes` and pushed to the backend with `set_scan_excludes`
  before anything lists. The group lists are duplicated in the panel for
  display; keep them in step with the Rust matchers.
- **A system drive root is never reopened at launch** (`is_system_root`); the new
  `Welcome.svelte` offers it back.
- **Mac bug fixed in passing:** `rootForDir` took the first matching drive and `/`
  matches everything, so every external drive used the Mac's app-data `root`
  library. It now takes the most specific drive. The owner's stray
  `libraries/root` (234 MB, 0 decisions) is safe to delete.
- Measured on the Mac: whole-drive walk 9.3 s / 89,726 files with defaults vs
  37.2 s / 133,965 with every group off. The remainder is his coursework image
  datasets under `~/Documents/CU`, which is what custom excludes are for.
- **Release notes were stale for nightly.6 and .7** (both shipped the nightly.5
  text). `RELEASE_NOTES.md` is refreshed and covers everything since nightly.5.
- Not verified on Windows this session.


## 2026-08-27 — one update module, shared across all four Fox desktop apps

`docs/UPDATES.md` is the contract; **the same `src-tauri/src/updates.rs` and the
same `UpdatePanel.svelte` now ship in wispr-fox, FoxCull, Fox MD and Fox Mark**,
differing only in three constants. Fix a bug in one, copy it to the other three.

What it buys: two channels visible at once, and on Windows an Install button
that downloads, runs the NSIS installer **silently** (`/S /R`) and relaunches —
no wizard, no uninstall/reinstall. macOS and Linux download and open, which is as
far as an unsigned build can honestly go.

Three things that will silently break it, all documented in `docs/UPDATES.md`:
a nightly published as a **draft** is invisible to the API; a **renamed CI
artifact** degrades Install to "no installer for this platform" rather than
erroring; and a **string-compare** version check sorts `nightly.10` below
`nightly.9`. The last two are pinned by `md-reader/tools/updates-selftest`, which
slices the real `updates.rs` rather than restating it — 9/9 passing.

Local to this repo: FoxCull had **no** update path at all before this — the gear
now has a *Version* row opening an About & updates dialog, and `reqwest` +
`tokio` are new dependencies (rustls, so the Linux CI runner needs no OpenSSL
dev package).


## 2026-08-05: the visible Trash, and the settings trap that hid the event banner

Shipped as `v1.5.0-nightly.5`. Ledger:
`docs/changes/2026-08-05-visible-trash-and-event-rail-migration.md`.

**Two "you didn't build it" reports, and both were fair.**

**1. The event banner was invisible because of a decision, not a bug.** Reading
the owner's `foxcull-settings.json` explained it in one look: `groupBy: "event"`
(so he still got the old cover-art blocks) plus `sortBy: "name"` (so
`eventRailPossible` was false and the banner was suppressed, silently). The cause
was mine — he asked for the banner *instead of* the blocks and I kept both "for
when you want the album read". **Optionality nobody asked for pinned an upgrading
user to the old behaviour.** The grouping mode is now deleted outright, and a
stored `groupBy: "event"` migrates to `groupBy: "none"` **AND** `sortBy:
"capture"` — mapping only the grouping would have left him on a plain grid with
the feature still off, i.e. the same dead end one step later. When a sort makes
the banner impossible the Arrange row now says so with a one-click fix.

**2. The Trash rework had been held for the wrong reason.** I conflated "do not
delete his 19 GB" (right) with "do not change the mechanism" (wrong — he had
asked for it explicitly). Built now:
- `<drive>\FoxCull Trash`, visible at the drive root, **flat**, browsed as a
  normal folder — full grid, sizes, sorting, playback. `TrashPanel.svelte` is
  deleted; Restore / Delete permanently are right-click actions in the folder.
- Skipped when walking a *parent* so trashed files never leak into the library;
  opening it directly still lists it, because the walk starts at the opened dir.
- `_trash-index.json` beside the files mirrors `stored -> orig` and is rewritten
  on every dispose/restore/purge/adoption. **This is the structural fix for the
  orphan class**: a flat folder loses the positional provenance the mirrored tree
  encoded, so the sidecar carries it, and unlike the catalog it travels with the
  files.
- `migrate_recycle` relocates an existing `_FoxCull\recycle` on library
  activation: rename-only (same volume, so the 18 GB clip is instant), re-keys
  catalog rows to flat names, and adopts orphans using their old mirrored
  position as their origin. Nothing is deleted.

**NEEDS DEVICE QA, and this one matters:** the migration moves ~19 GB across E:
and P: on first launch per drive. It is rename-only and never deletes, but it has
not been exercised against those volumes.

**Still blocked on the owner:** the hard reset, and the CLI adapter for the
external agent (design in `docs/EVENTS-MOVES-AND-RELINK.md` §5). The orphaned
trash is no longer "blocked" — it becomes visible and restorable on migration, so
he can review it in the app and decide.

## 2026-08-04 (night): event banners, bulk clear, and a catalog CLONE bug

Shipped as `v1.5.0-nightly.4`. Ledger:
`docs/changes/2026-08-04-event-rail-bulk-clear-catalog-clone.md`.

**THE FIND: `set_library_root` was cloning another drive's catalog.** The owner
reported a confusing symptom — "1 file could not be found" on E: with no "?" tile
anywhere. Reading all four catalogs directly showed D: and E: both flagging
`Movies _ Final Exports_bak/Chaos Day 1 Drone shots.mp4`, a file that exists only
on **F:**. The first visit to a new drive copied whatever catalog was open; keys
are paths relative to the drive root, so every cloned row described a file that
had never been there. All three drives also carried an identical 7,254-row
capture cache. Fixed: only a drive's own legacy `fox-cull.catalog` is adopted.
**Existing clones are not retro-cleaned** — the pending hard reset clears them.
The lesson is the usual one for this repo: a confusing symptom was a real data
bug, and reading the actual rows beat theorising about the UI.

**Events were re-specified by the owner and are now a BANNER, not a grouping.**
The timeline stays the spine; an event paints as a continuous bar down the left
gutter of the rows it occupies. `EventRail.svelte` + an `eventRuns` prop on both
virtual grids. Key constraints, all deliberate:
- The 30 px gutter is reserved for the WHOLE grid whenever any event is in view,
  never per-row — a gutter appearing mid-scroll would reflow every tile.
- Self-disables under name/size/type ordering; a "continuous run" is only a
  meaningful claim along a time axis.
- A run crossing a section header splits into two bands: the separator wins.
- The old `Group ▸ Event` cover-band view is kept for the album read.

**Events now have a tag-like lifecycle** — removing the last member deletes the
event. Empty events used to linger in the Add-to menu forever.

**Grid layout math changed, so read this before blaming the rail:** cells now
offset by the gutter and column fitting uses `vpWidth - rail`. Verified on a
throwaway `/rail-check` route by reading computed DOM positions (run `[4..22]` →
top 0, height 578 = rows 0–3; run `[31..34]` → top 730, height 140 = row 5).
**A ~10 px horizontal overflow exists and is PRE-EXISTING** — `vpWidth` is
measured before the scrollbar appears and ResizeObserver does not re-fire for a
scrollbar-only change. Re-tested with `eventRuns: []` and it is identical. Do not
attribute it to the rail; fix it separately if it ever matters.

Also: bulk tag removal with intersection semantics (adding was bulk, removing was
not); Clear-metadata as one checklist dialog (stars/colours/flags/tags/events);
the missing-file count is now a clickable list that navigates to each entry's old
folder; the duplicate brand lockup in the sidebar header is gone.

**Still blocked on the owner** (unchanged): the ~19 GB of orphaned Trash, the
hard reset, the Trash rework, and the CLI adapter. Nothing deleted.

## 2026-08-04 (late): video still colour, paused overlay, and the workflow doc

Shipped as `v1.5.0-nightly.3`. Ledger:
`docs/changes/2026-08-04-video-poster-colour-play-overlay.md`.

**Video stills were washed out because the poster JPEG was mislabelled, not
mis-ranged.** ffmpeg's mjpeg encoder tags output `bt470bg` (BT.601) without
converting BT.709 coefficients; the webview honoured the label and decoded with
the wrong matrix. `make_poster` now passes `out_color_matrix=bt470bg` so swscale
genuinely converts. Proven by PSNR against an RGB ground-truth decode on real
footage: 38.36 → 41.19 dB. **The obvious theory (limited/full range) was tested
and falsified first** — `in_range=auto:out_range=pc` produced a byte-identical
file, because swscale already handles range on the yuv420p → yuvj420p hop. Do not
re-add it.

The symptom alone was diagnostic and worth remembering: colour correct after
play and *not* washed out again on pause means an HTML `<video poster>`, which is
shown only until the first frame and never returns. That located the bug in the
still, before any code was read.

**Not done, deliberately: HDR posters.** A PQ/HLG source extracted without
tone-mapping will still look flat, and worse than this was. Every clip reachable
on this machine is SDR `bt709`, so there was nothing to verify a chain against.
Reuse `TONEMAP_CHAIN` (with its existing zscale-missing fallback) when an HDR
clip is available.

**Cached posters keep the old colour** — the key is (path, mtime, size, edge) and
none changed. Only new/changed files regenerate.

**`docs/EVENTS-MOVES-AND-RELINK.md` is new and is now the reference** for Events,
in-app moves and the relink pass, including where they fail. Load-bearing
entries: move+rename in one pass is unrecoverable; cross-drive moves lose marks
(per-drive catalogs); *Forget* on a disconnected drive would delete marks for
files that are merely offline.

**TWO PROPOSALS AWAIT THE OWNER — do not build them unprompted, and do not
re-litigate them either; the reasoning is in §5 and §6 of that doc:**

1. **A CLI adapter on the same binary** (`foxcull.exe catalog --drive P: move …`)
   so the external agent reorganising his drive can report moves/tags. This is
   the *only* thing that can survive a move+rename. Direct SQLite access and a
   localhost API were both considered and rejected there.
2. **Trash rework** to a visible flat `<drive>\FoxCull Trash`, browsable in the
   grid (so clips can be played before deciding), with provenance mirrored into a
   `_trash-index.json` — the direct fix for the orphan class documented in the
   previous section. Held because it would move his ~19 GB of existing trash,
   which he wants to review first.

**Still blocked on him:** the ~19 GB of orphaned Trash from the previous section,
and the hard reset. Nothing has been deleted.

Face/pet recognition was raised and explicitly parked: the recommendation is to
build the adapter and let a separate program write labels in through `tag add`,
rather than bundling a model into a tool whose stated goal is to stay light.

## 2026-08-04 (evening): the main-thread hang, and ~19 GB of invisible Trash

Shipped as `v1.5.0-nightly.2`. Ledger:
`docs/changes/2026-08-04-main-thread-hang-filmstrip-explorer.md`.

**THE RULE THIS SESSION ESTABLISHED: a Tauri command that touches the filesystem
must be `async`.** A *synchronous* Tauri command runs on the main thread — the
same thread that pumps the native window's messages. `list_folder_media` was
sync, and clicking `D:\` (into `node_modules`, a cargo target dir and a Steam
library) hung the window for minutes. `list_edit_sources`, `move_media_files` and
`list_trash` had the same latent defect and were converted too. Before writing a
new command here, ask whether its worst case is bounded; if not, it is `async` +
`spawn_blocking`.

**The diagnostic that settled it in one command**, worth reusing:
`foxcull.exe Responding=False` while every `msedgewebview2.exe` child was
`Responding=True`. That asymmetry rules out the webview and the GPU and points
straight at the native message pump — the opposite of the 1.4.0 freeze, which was
a blocked *JS* main thread. Do not assume a new "freeze" is the old one.

**⚠️ UNRESOLVED, NEEDS THE OWNER'S DECISION: ~19 GB of his media is sitting in
per-drive recycle folders with no `trash` row**, so the Trash panel showed
nothing and he believed his Trash was empty *while asking to delete the
`_FoxCull` folders for a fresh start*. **Nothing has been deleted.** Audit:

| Drive | `_FoxCull` | trash rows | files in `recycle/` |
|---|---|---|---|
| D: | 24 MB | 0 | 0 — safe to delete |
| E: | **18,051 MB** | 0 | **1**: an 18 GB merged Dubai-trip MP4, untracked |
| F: | 127 MB | 0 | 0 — safe to delete |
| P: | **1,161 MB** | 14 | **22**: 14 tracked (Jan-2022) + 8 untracked DJI clips |

None of the originals are back on disk. `list_trash` now **adopts** orphans so
they are visible and restorable (the recycle layout mirrors the original
rel-path, so `stored == orig` reconstructs the restore target exactly). The
fresh start must not proceed on E: or P: until he has looked at them.

**Root cause of the orphaning is not yet established.** A catalog reset is the
leading theory (there is a `FoxCullLibraryResetBackup-*` folder on D:), i.e. the
`trash` rows were lost while the files stayed. If a code path can strand files
in `recycle/` without a row, it is still there — worth an audit of
`dispose_rejected`'s failure modes.

Also fixed: the filmstrip rewound to photo 1 and raced back every time it
appeared (smooth `scrollTo` from a freshly mounted strip's `scrollLeft = 0`);
and "Show in Explorer" opened `OneDrive\Documents` for any path containing a
space — Explorer splits its own command line, so the path must be quoted INSIDE
the `/select,` token via `raw_arg`. Both directions were verified by execution,
reading Explorer's real location back through `Shell.Application`.

## 2026-08-04: v1.4.0 promoted to stable; catalog integrity + Events landed

**v1.4.0 is stable.** The owner called it: nightly.8 resolved the fast-scroll
freeze in his real work, so the 1.4.0 line shipped as stable with no code change
over nightly.8 — the tagged commit carries only stable release notes and the
committed base version bump 1.0.1 → 1.4.0. Do not re-open the freeze
investigation without new evidence; the disproved theories are listed further
down this file.

**Two owner-requested features are in `main`, shipped as `v1.5.0-nightly.1` and
awaiting device QA.** Full ledger:
`docs/changes/2026-08-04-catalog-integrity-and-events.md`.

1. **Catalog integrity — moving files no longer destroys metadata.** The catalog
   keys everything by path-relative-to-drive, so a move made in Explorer used to
   orphan the marks silently. There is now a Lightroom-shaped answer:
   `catalog_scan` verifies every metadata-carrying entry, auto-relinks what it
   can, and **flags** the rest as `missing` instead of deleting anything. The
   relink is cohort-first (a folder that moved is recognised as one move when
   half its filenames appear together under one new directory), then falls back
   to a unique filename match. Unresolved entries render as "?" tiles carrying
   their full marks, with Locate file / Locate folder / Forget on right-click.
   `forget_missing` is the ONLY path in the app that deletes marks for a missing
   file — a scan never does. Drag-to-move onto the folder tree (which already
   moved metadata correctly) is now joined by "New subfolder…".
2. **Events.** A virtual collection peer to tags, stored in `events` /
   `event_members`, spanning folders. `Arrange ▸ Group ▸ Event` renders each
   event as an album-art band (cover, name, date range, count) that holds
   together across every subfolder in view; `Filters ▸ Event` isolates one.
   Blocks order by name or earliest capture, ascending or descending.

**Things a next agent should know before touching either:**

- **The scan's cost model is deliberate.** Pass 1 is an existence check over
  tracked rel-paths only; the library is walked ONLY if something is missing.
  Do not "optimise" this into an unconditional walk, and do not make the launch
  scan block the first paint — it runs after the folder is on screen.
- **`tracked_rels` excludes default-valued decision rows** and the
  `captures`/`dir_counts` caches on purpose. Merely opening a folder must never
  manufacture "missing photos" the owner then has to resolve.
- **A relink never adopts a file that already carries metadata.** Fixing one
  photo must not overwrite another's marks; that guard is in `catalog_scan`'s
  `owned` set.
- **Event block direction is baked into a rank, not applied at compare time.**
  The grouped sort compares section keys directly and never multiplies by
  `sortDir` (that is pre-existing behaviour for every grouping), so `eventRank`
  encodes ascending/descending itself. `NO_EVENT_KEY = "999999"` parks unassigned
  shots last under the numeric collator.
- **Events are outside the undo stack**, like tags' menu actions. That is a
  decision, not a gap — the stack's snapshot shape covers marks only.
- **Not yet natively verified:** relinking a genuinely moved folder, the "?"
  tiles, and the cover band's rendering. `cargo check`, `npm run check` and
  `npm run build` are all clean, and the browser-pane dev server confirmed the
  new Arrange/Filters controls render and enable/disable correctly, but IPC is
  inert there. Treat nightly.1 as device-QA pending.

## 2026-08-03: nightly.8 selector fix — stale focus ring, not two selections

Owner reported that after mouse-clicking a grid photo, the first arrow key moved
the selector but left the clicked photo highlighted. Native reproduction on
nightly.7 showed the exact split: `setActiveTo()` already collapsed `selected` to
the new active path, while the clicked `<button>` retained DOM focus. The first
keyboard event activated the global `:focus-visible` outline on that old button,
so an old focus ring and the new `.active` border appeared simultaneously.

The arrow-navigation branch now blurs focus only when the event target is a
media-cell button (`.cell`, `.scell`, or Details `.row`) before moving. Ordinary
controls keep their keyboard-focus behavior; Ctrl/Shift selection semantics are
unchanged. Native mouse-click → Right → Down verification on the real 6,825-item
library showed one selector moving each time. See the change ledger and
`v1.4.0-nightly.8` release.

## 2026-08-03: owner confirmation after nightly.7 + next cache-policy question

The owner has now done limited real-work testing of `v1.4.0-nightly.7` and says
the scroll-freeze issue **appears largely resolved**. Treat this as strong field
confirmation, not yet an exhaustive all-folders/all-codecs proof. Normal product
work can resume. If the symptom recurs, capture the exact folder/media mix and
logs before changing the scheduler; do not return to the disproved GPU,
compositor, cell-recycling or grid-decoder theories, and do not remove live
scrubbing again without new evidence.

The owner's next architecture question is photo-preview parity with Explorer /
Finder: why FoxCull needs a cache at all, and whether its current warming policy
is more work than a modern file browser needs. Important distinction for the next
agent:

- **Disk thumbnails are normal, not a FoxCull workaround.** Windows exposes a
  shared thumbnail cache, checks it before extraction, stores discrete size
  tiers, and supports cached/fast foreground lookup followed by lower-priority
  extraction. Apple's Quick Look Thumbnailing likewise exposes icon, cached
  low-quality and full thumbnail representations asynchronously.
- FoxCull photos use individual size-tier JPEG thumbnails, **not sprites**.
  Video sprites are fallback-only; the primary grid/Focus scrub path decodes
  live. Do not conflate photo thumbnails, video posters and fallback sprites.
- The legitimate audit target is **automatic eager warming**, especially
  `folder open -> warm_thumbnails(heavy=false)` for the first 600 images. A clean
  Explorer-like policy is cache-first and progressively visible-first: show a
  placeholder/cached lower tier immediately, request only current/near viewport
  work, cancel scrolled-past work, and extract misses at lower priority. FoxCull
  now has the scheduling/cancellation half; independently measure whether the
  600-image warm adds navigation value or merely reads/generates unseen files.
- Do not delete the persistent artifact cache as an aesthetic simplification.
  RAW decode, large originals on removable drives, repeat navigation, Focus
  tiers, cross-platform consistency, and automatic invalidation by
  `(path, mtime, size, tier)` are valid reasons to retain it. The open question is
  *when to populate it*, not whether derived thumbnails should ever exist.
- Audit backlog P2 (a localhost thumbnail server replacing Tauri asset-protocol
  fetches) is **not a pending freeze fix**. The corrected RCA and native result
  disproved that framing. Revisit it only if new measurement shows transport
  overhead after the frame-paced loader; do not assume it is needed.
- The current Prepare tooltip/activity copy in `+page.svelte` still says videos
  build "hover scrub strips." The Rust warmer stopped building sprites on
  2026-07-21 and now builds video posters only. Correct that stale copy when the
  Prepare/cache UX is next touched; do not infer behavior from the label.

Primary parity references: Microsoft
[`IThumbnailCache`](https://learn.microsoft.com/en-us/windows/win32/api/thumbcache/nn-thumbcache-ithumbnailcache)
and [Thumbnail Handlers](https://learn.microsoft.com/en-us/windows/win32/shell/thumbnail-providers)
documentation (shared cache, discrete tiers, cache-first + lower-priority
extraction), and Apple's
[`QLThumbnailGenerator`](https://developer.apple.com/documentation/quicklookthumbnailing/qlthumbnailgenerator)
documentation (asynchronous icon, cached low-quality and full representations).

## 2026-08-03: scroll freeze resolved in source — frame-paced loader

The consolidated debug chain is `docs/design/FREEZE-HANDOVER-2026-08-03.md`;
read §R first. The corrected owner symptoms proved a blocked JS main thread, not
a compositor/GPU stall. The surviving v1.2 hot-path delta was per-tile reactive
activity reporting; the later fling gate then batched up to 240 memo hits and its
recursive settle pump released them in one turn.

`thumbnail-loader.ts` now uses a keyed live queue (O(1) cancellation; all dropped
waiters settle), a compacted LIFO priority log, and a requestAnimationFrame pump
that releases at most 12 cached assignments per paint. Backend concurrency stays
6 total / 2 heavy. On-demand progress is indeterminate and writes the activity
store only on start/end. The existing fast-fling gate and 240-live cap remain;
grid + Focus live decode remain untouched.

**Native evidence on the real 6,825-item F: library:** an 800-step, three-row,
4-ms-cadence stress traversal produced no `PAINT-RESUME` gap; loader peak after
the traversal was 43 queued + 6 in flight and drained to zero; JS heap settled
92→47 MB; FoxCull WebView2 settled at ~332 MB private / ~3,270 handles; activity
cleared; tiles populated; Right-arrow immediately moved selection 312→313. The
dev-only stress hook was removed afterward. `npm run check` passed 0/0; remaining
gates and release status are recorded in the change ledger.

## 2026-08-02: v1.4.0-nightly.3 — audit safe-batch + full audit backlog

Two read-only audits (perf/architecture + correctness) ran under the owner's
"solve everything" mandate. Full ranked backlog with status:
`docs/design/AUDIT-2026-08-02.md`. Historical note: the audit originally treated
P2 asset-protocol cost and off-heap WebView2 memory as corroborating the freeze
RCA. Native nightly.7 evidence disproved that framing; localhost transport is a
separate measure-first optimization, not the missing freeze fix.

Landed here (contained, verified): trim now returns real ffmpeg errors + `-map
0:v -map 0:a?` (video.rs); unique concat temp name + restore_trash no-duplicate
(commands.rs); per-tile sprite probes gated behind Live Scrub (Thumb.svelte);
warm sends only 600 image paths + dead `relatedScore` removed (+page.svelte).
Ledger: `docs/changes/2026-08-02-audit-safe-batch.md`.

**Pending:** re-rank P2 behind measured need; independently audit the automatic
600-image photo warm as described at the top of this handover. Other backlog:
P1 O(N²) stack re-rooting on flat folders, C1 surface swallowed mark-write
errors, P3 virtualize the Edit source pane. See the audit doc.

## 2026-08-02: v1.4.0-nightly.2 — defer thumbnail fetches during a fast fling

The recycler (nightly.1) removed DOM churn but a fast scroll STILL froze 8.5 s with
the identical +16k WebView2 handle / +1.1 GB spike (GPU idle) — proving the cause
was never the DOM. Owner spotted the correlation with the "Loading thumbnails"
activity (its % even runs backwards under scroll). Root cause: a fast fling
rapidly repoints recycled tiles' `<img src>` — each an asset-protocol fetch +
decode, memo/cached URLs churning fastest — and that burst spikes handles and
stalls the compositor.

Fix (`thumbnail-loader.ts` + the three virtualizers): a `scrolling` flag gates the
loader — `pump()` no-ops and even memo hits are queued (not resolved) while a fast
fling is in flight; on the 160 ms settle it drains (cached hits resolve instantly).
Virtualizers set the flag on velocity (`delta > rowH*1.5` or fast `recentMove`),
clear it on settle, and clear it on unmount + `resetThumbs`. **No Thumb changes →
live-scrub untouched.** `npm run check` 0/0.

**Status: device-QA pending.** Expected: hard fling → no `raf` gap, WebView2
handles stay ~20k (not ~36k). Falsifier if it still spikes: the churn is from
something other than the poster `<img>` fetches — next suspect is the un-gated
per-tile `api.videoFilmstripCached`/`videoScrubstripCached` IPC probes in
`Thumb.svelte`'s main effect (fire per recycle), or the asset-protocol per-request
cost itself (→ serve thumbs via a localhost `tiny_http` server like `cast.rs`, or
data-URLs). Full reasoning + ranked options: `docs/design/FREEZE-INVESTIGATION-2026-08-02.md`.

## 2026-08-02: v1.4.0-nightly.1 — grid engine rebuilt on cell recycling (root fix)

nightly.9's data settled it: with the placeholder gate firing, a fast scroll STILL
stalled paint 7.5 s (`PAINT-RESUME gap=7544ms`, GPU idle) — the gate was the wrong
layer and its skeleton↔real swap was itself the "blank then reload" flicker the
owner saw. Owner (Aamir) called for a root fix at 2026-08 industry standard, no
refresh bloat, work on `main`, base bumped to **1.4.0**.

Researched + adversarially-checked plan: `docs/design/rendering-rework-2026-08.md`
(DOM-node recycling is the standard — AG Grid / TanStack Virtual / react-virtuoso;
`content-visibility` considered and deliberately not added — no change without
data). In-house recycler chosen over a library for no-deps + tight `Thumb`/live-
scrub integration.

**What changed:** all four virtual surfaces — `VirtualGrid`, `SectionedGrid`,
`VirtualStrip`, `DetailsView` — now RECYCLE cells instead of destroy/recreate. A
grow-only slot pool renders item `i` in slot `i % poolSize`, keyed by slot number,
so a re-window (small scroll or big jump alike) updates the existing Thumb's `item`
prop in place; only ~2·cols edge slots ever toggle (modulo arithmetic bounds the
churn regardless of jump distance). The nightly.8/.9 `isScrolling` placeholder gate
is **removed everywhere** (recycling makes it unnecessary and deletes the flicker).
Details also dropped its per-row CSS `transform` for `top`. Public APIs, `Thumb`,
the loader, folder-switch cancellation, disk cache, RAW/HEIC, and live-scrub are
all untouched. `npm run check` 0/0.

**Status: device-QA pending.** The mechanism is sound and logged (`grid-scroll …
pool=`), but "freeze gone" is only true once the owner confirms no `raf` gap on a
hard fling. Falsifier if it recurs: the burst wasn't the sole cause → look at the
Tauri asset-protocol fetch path / decode volume (next suspects named in the design
doc). Diagnostic aids remain: `scratchpad/foxmon.ps1` process monitor + the `raf=`
heartbeat. An earlier grid-only test build exists as tag `v1.3.0-recycler.1`.

## 2026-08-02: nightly.9 — freezes split into TWO measured causes, both fixed

A live session with the owner + a background process monitor
(`scratchpad/foxmon.ps1`: samples `foxcull`/`msedgewebview2` memory, handles,
threads and `nvidia-smi` every ~1.2 s) cross-referenced with the app's `raf=`
paint heartbeat produced two clean captures and settled the whole investigation.
**The GPU-process/TDR theory from nightly.7/.8 was wrong** — the GPU is idle
throughout. Full detail: `docs/changes/2026-08-02-freeze-two-modes.md`.

- **Mode A — fast-scroll compositor stall.** A fast scroll → `PAINT-RESUME
  gap=12474ms` (rAF/paint dead 12.5 s) while WebView2 **handles spike 26k→38k**
  and RAM +900 MB (backpressure behind a choked compositor), then drain — GPU at
  4–7 % the whole time, process responsive. Reproduced on photos AND videos.
  Usually drains in ~10 s; sometimes doesn't → relaunch needed (the "permanent
  freeze"). Fix: the nightly.8 placeholder idea with a **corrected trigger** —
  it now engages on a big single jump (`delta > rowH*1.5`) or fast cumulative
  motion, which is how real flings actually arrive (nightly.8 keyed on <90 ms
  event bursts and never fired — that's why it "did nothing"). Applied to
  VirtualGrid, SectionedGrid AND VirtualStrip (the filmstrip chokes too), and it
  logs `grid-gate ON …` so you can confirm it fires.
- **Mode B — idle / on-launch paint stall.** App frozen while completely idle:
  normal handles (~20k, no spike), flat RAM, idle GPU, `Responding=True` — the
  WebView2 **native-window-occlusion** misfire. Fix: `lib.rs` sets
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--disable-features=CalculateNativeWinOcclusion`
  before the webview is created. **Confirmed live** — booted unstuck with the
  flag.
- **Logging bug that kept blinding us.** `log::init` truncated every launch and
  swallowed open failures; with single-instance, a relaunch racing a stuck
  instance silently killed logging for that whole session. Now append-based,
  pid-stamped, per-pid fallback — no launch can lose its log again.

Diagnostic aid left in place for the base machine: `scratchpad/foxmon.ps1` (not
in the repo; it's in the session scratchpad) and the app's `raf=`/`grid-gate`
log lines. Gates: `npm run check` 0/0, `cargo check` passed. **Mode A fix is
device-QA pending on nightly.9** (only reproduces on real WebView2); if it
recurs, the log now shows whether `grid-gate` fired plus the `raf=` gap, which
decides whether to escalate to true cell recycling.

## 2026-08-02: nightly.8 — fast-scroll freeze reframed as a GPU-process stall; churn gate + paint probe

The owner reported that the fast-scroll Grid freeze **persists in installed
nightly.7**, and — decisively — that he reproduces the *same* freeze in `v1.2.1`
stable (`e951f74`), which predates the entire visual refit and all three prior
grid fixes. That reframes the whole investigation: **it is not a regression, and
it is not in the JS/DOM layer.** Symptoms: a hard wheel-fling or a held ↓ blacks
out the viewport and wedges the window (even native cursor feedback dies, input
dead, permanent until relaunch); gentle scrolling is always fine.

Prior telemetry already isolated it: at freeze the JS heartbeat keeps firing,
heap is flat, the loader is idle, VirtualGrid reports the correct mounted range —
yet the screen is dead and the WebView2 **GPU** subprocess holds ~227 MB. That
profile is a **WebView2 compositor/GPU-process wedge downstream of a correct
DOM**, which is why nightly .5/.6/.7 (double-transform, rAF→direct scroll sync,
removing `will-change`) each looked reasonable and none landed it.

Leading mechanism (**inference, not yet measured** — labelled as such per this
project's cardinal rule): the rate of image-tile mount/unmount. `onScroll`
commits `scrollTop` unthrottled and `{#each … (i)}` is keyed by absolute index,
so a fling destroys+rebuilds all ~117 tiles per step — a torrent of GPU texture
alloc/free that plausibly tips the process into an unrecoverable context loss.

This nightly ships **both a fix and the probe that confirms the mechanism**, per
the owner's call:

- **Churn gate (the fix).** VirtualGrid and SectionedGrid now accumulate distance
  travelled within one continuous motion; once it exceeds ~3 rows (a fling or
  held key, never a gentle scan) they render image-free placeholder cells and
  swap the real tiles back on the existing 160 ms settle. No `<img>`, no decode,
  no texture during the fling. Scroll-position handling is untouched — the gate
  never depends on rAF for correctness (preserving the documented WebView2
  stale-rAF trap). Keys on *distance*, not event count, because Windows
  smooth-scroll emits several events per gentle notch.
- **Paint-liveness probe (the proof).** A new rAF loop in `+page.svelte` advances
  `rafFrames`; the 20 s MEM heartbeat prints `raf=N`. Two consecutive ticks with
  an unchanged `raf` = the compositor was dead while the renderer lived — the
  decisive separation the old `setInterval`-only heartbeat could not make.

Gates: `npm run check` 0/0; `cargo check` passed (no Rust changed). The freeze
only reproduces on real WebView2/GPU, so **device QA is the actual test**: fling
the 6,000-item folder on the Alienware; if it still freezes, the `raf=`
divergence in `foxcull.log` pins the remaining cause and the next lever is
WebView2 browser args or true cell recycling. Ledger:
`docs/changes/2026-08-02-fast-scroll-freeze.md`.

## 2026-08-02: nightly.7 removes fast-scroll GPU layer churn

The owner confirmed that installed nightly.6 worked under slow scrolling but
still visually froze as soon as the Grid was scrolled quickly. Nightly.6's new
settled-range telemetry disproved its own prior root-cause theory: after a fast
jump to `scrollTop=52900`, VirtualGrid reported the correct rows 286-298 with
117 mounted cells. Twenty-second JS heartbeats continued, heap stayed at 18-19
MB, all thumbnail counters were zero, and the FoxCull/WebView processes remained
responsive. There was no Crashpad report or Windows application error.

The presentation path was the remaining failure domain. VirtualGrid and
SectionedGrid positioned every mounted cell with a CSS transform and explicitly
set `will-change: transform`, forcing roughly 108-117 media tiles through
individual compositor layers that were replaced rapidly during fast scrolling.
The WebView2 GPU subprocess retained roughly 227 MB privately after the visual
freeze while the DOM continued updating correctly.

All virtual media surfaces now use ordinary absolute `left`/`top` coordinates:
VirtualGrid, SectionedGrid headers/cells, and both VirtualStrip orientations.
The per-cell `will-change` promotion is gone. Range calculation, keyed cell
identity, async thumbnail loading, native scrolling and overscan are unchanged.

## 2026-08-02: nightly.6 removes the remaining scroll freeze

The owner immediately reproduced the permanent Grid freeze in installed
nightly.5 by scrolling roughly two pages quickly. The sidebar's Loading
thumbnails activity also froze. The live `.5` log again showed a responsive
process, stable 18-19 MB JS heap and `pending=0 queue=0 inflight=0` after 180
memoized thumbnails. Nightly.5 removed compositor hazards but still left the
virtual Grid's correctness dependent on a queued `requestAnimationFrame`.

VirtualGrid and SectionedGrid now update their reactive scroll position directly
from every native scroll event. A 160 ms timer reads the DOM position again,
repairs any missed final compositor event and writes the settled visible range
to `foxcull.log`. The horizontal strip keeps smooth motion but delegates it to
native `scrollTo({ behavior: "smooth" })` rather than a JavaScript rAF loop.

There was also a separate activity-state bug: if fast scrolling canceled every
queued thumbnail before any completed, `jobDone === 0` prevented the already
visible Loading thumbnails job from being ended. The loader now ends every
drained batch, including all-canceled batches.

Before release, a temporary browser harness rendered the real VirtualGrid and
VirtualStrip components with 6,825 synthetic media cells. VirtualGrid passed a
120-step full descent and 12 complete bottom/top reversals. Every settled state
mounted the correct range (81 cells at top, 66 at the end); the temporary route
and local server were removed after the test.

## 2026-08-01: nightly.5 fixes the black/frozen virtual grid

The owner reproduced a release-blocking failure in installed nightly.4: after a
small Grid scroll, new cells stayed blank; returning upward left the viewport
black for at least five minutes. Loaded images also blinked at every scroll
increment in both Grid and the bottom filmstrip.

The live installed-app log ruled out backend saturation and memory pressure.
The heartbeat continued every 20 seconds at roughly 18-19 MB JS heap, while
thumbnail state stayed `pending=0 queue=0 inflight=0` and memoized URLs remained
available. The renderer was alive but neither requesting nor painting cells.

The visual pass had accidentally applied whole-app scale transforms twice:
once to the Svelte root in `app.css` and again to `.app` in `+page.svelte`.
Even Standard mode therefore put every virtual scroller inside two transformed
compositor layers. Nightly.2 then added `contain: layout paint style` to every
transformed Grid cell. That WebView2 compositor combination was removed. At
Standard scale there is now no transformed ancestor; Compact/TV use exactly one
root transform.

VirtualGrid and VirtualStrip now expose primitive visible indices rather than
allocating a fresh wrapper object for every retained cell on every scroll
frame. Thumb loading keys off a stable primitive media identity and no longer
restarts `src`/opacity for redundant parent updates. The virtual Grid, strip and
Details list load mounted cells immediately; IntersectionObserver deferral is
reserved for genuinely unvirtualized Edit-source and Trash lists. The global
image fade was removed so remounted cached cells paint immediately.

## 2026-08-01: nightly.4 restores the collapsed folder tree

The command-bar stacking fix in nightly.2 raised `.bar` to an isolated z=100
context so Arrange and Filters could not fall behind grid tiles. The existing
collapsed-tree restore button remained z=80 at the same top-left coordinates,
so it still existed in the DOM but was painted underneath the opaque bar.

The app root now exposes its `treeCollapsed` state as a class. The restore
button sits at z=160 with an opaque elevated surface, and the collapsed command
bar reserves 48 px for it instead of placing View controls underneath. A source
audit covered every hide/collapse state: folder tree, filmstrip, Edit Media,
Timeline and Look, production Preview, fullscreen, and related-item stacks.
Each now has a persistent visible control or its documented Escape/key route;
only the folder restore had a stacking collision.

## 2026-08-01: nightly.3 restores the established FoxCull identity

The owner clarified that the original orange fox above a film strip, flanked
by green and red status dots, is the intentional FoxCull logo. In the feedback
screenshot, the obsolete artifact was the separate square/screen mark inside
the app, not the native fox icon. Nightly.2 misread that distinction and
replaced both.

Nightly.3 restores the exact pre-design-pass `icon.png` from commit `65b1052`
as `src-tauri/icons/app-icon-source.png`, regenerates every Tauri platform size
from it, and derives `static/favicon.png` from that same master. Do not replace
this identity in future visual passes without explicit owner direction.

## 2026-08-01: nightly.2 interface-regression recovery

Owner feedback against `v1.3.0-nightly.1` identified several concrete polish
regressions. The follow-up nightly replaces the legacy native icon with a
single fox/aperture identity, makes the runtime window title product-first,
and replaces the improvised refresh glyph with the shared SVG icon language.

Arrange and Filters now establish an opaque, isolated stacking layer above the
virtual grid. Edit exposes a persistent Media restore tab when its picker is
collapsed and a persistent Back to edit control during production preview.
The command bar enters its two-row layout at 1400 px so tree width cannot hide
mode and settings controls on laptop displays.

The filmstrip wheel path now normalizes delta modes, corrects precision-wheel
horizontal direction, clamps a smoothed target and respects reduced motion for
automatic reveals. Thumbnail loading remains async and virtualized; expensive
video poster/hires work is additionally limited to two concurrent jobs so it
cannot occupy the entire loader while the user scrolls. Intersection lookahead
was reduced to one row and grid cells use layout/paint containment.

Automated verification on 2026-08-01: `npm run check` 0/0; `cargo check`
passed; production frontend build and release CI are recorded in the change
ledger. Native spot checks confirmed the new title/icon, overlay stacking and
Media recovery. The owner stopped extended UI automation to reclaim the PC, so
final mouse-wheel feel and Preview navigation are intentionally owner QA on the
nightly rather than a release blocker.

This file is intended to give Claude Code or any future coding agent enough
context to continue FoxCull without accidentally touching the original
Claude-built `fox-cull` project.

> **2026-07-10 rename:** the working folder and GitHub repo were renamed from
> `FoxCullCodex` to **`FoxCull`** (the "Codex" origin distinction is no longer
> useful now that this is the sole active product). The old `fox-cull` reference
> folder/repo was renamed to `fox-cull_archive` / `FoxCull-Archive`. GitHub
> auto-redirects the old URLs. Every `FoxCullCodex` mention below this point is a
> **historical record** of names in effect at the time — left as-is for
> accuracy; don't "fix" them.

## 2026-08-01: v1.2.1 stable published · visual-system nightly ready

The owner explicitly asked to promote the latest nightly before starting a
design-focused pass. `v1.2.1` was tagged from the exact
`v1.2.1-nightly.5` commit (`e951f74`), not from later work. GitHub Actions built
fresh stable-versioned Windows, macOS and Linux artifacts; all jobs passed,
including the Windows launch/runtime and portable-sidecar gates. The release is
published non-prerelease/latest.

The following commit line is the new visual nightly series (planned tag:
`v1.3.0-nightly.1`). The functionality model is intentionally unchanged.

- Rebuilt the four themes as Studio, Midnight, Amber and Daylight around one
  semantic, spectrally-neutral media design system.
- Refit Library, grid, Details, Focus/video, Edit, menus, settings, dialogs,
  Trash, controller setup, activity and first-run surfaces.
- Added a persisted `uiScale`: Compact 90%, Standard 100%, TV / large 122%.
- The toolbar compacts on laptops and becomes two rows in narrow windows or
  TV-large mode, so the right-side action/Settings cluster never clips.
- Added `docs/UX-AUDIT-2026-08.md`: product posture, workflow map, permutation
  coverage, every surface and the responsive contract.

Verification on 2026-08-01: visual QA at 1440×900, 1366×768 and 1024×768 plus
TV-large; `npm run check` 0/0; `npm run build` passed; `cargo check` passed;
`git diff --check` passed with normal Windows line-ending notices only. Real
Tauri chrome/settings were also inspected in a 1280×850 native dev window with
real drive roots and restored folder context. Media-heavy owner QA remains
appropriate on the Alienware and XPS.

## 2026-07-28: Windows Cast discovery fallback ready for XPS QA

The owner reported a deterministic split: the Alienware always listed the Sony
TV and soundbar in FoxCull, while the XPS listed neither. Both sat on the same
Wi-Fi, and Chrome/YouTube on the XPS listed both devices immediately. That
rules out receiver power, SSID/band steering, and basic XPS LAN visibility.

The app-specific fault line was FoxCull's single discovery route. `mdns-sd`
listened for multicast replies on UDP/5353. Windows Firewall can already allow
Chrome's signed executable while dropping the same inbound multicast for an
unsigned FoxCull executable, and the old code surfaced that only as a
misleading successful result containing zero devices.

- Discovery now runs the original UDP/5353 browser and a second RFC 6762
  legacy-unicast query in parallel.
- The fallback binds a temporary outbound UDP port on every active IPv4
  adapter, asks `224.0.0.251:5353` for `_googlecast._tcp.local.`, and accepts
  replies sent directly back to that temporary port. It needs no admin rights,
  installer firewall rule, or inbound exception.
- A live LAN probe against the owner's Sony receiver confirmed that it answers
  this exact query immediately from an ephemeral source port.
- The fallback safely parses compressed DNS PTR/SRV/TXT/A records and merges
  its results with the standard browser by Cast device id.
- `foxcull.log` now records both route counts, active interface addresses,
  socket failures, mDNS daemon errors, and mDNS packet metrics.

Local verification on 2026-07-28: `cargo check`, `npm run check` (0 errors,
0 warnings), and `npm run build` passed. Parser/query unit tests are included
for CI; the XPS behavior remains hardware QA for the next nightly.

## 2026-07-24: Sony TV QA passed · TV-authority controls queued for nightly.4

The owner tested `v1.2.1-nightly.3` on the actual Chromecast/Sony TV and
confirmed that live follow now works: next/previous, Grid photos, Focus changes,
and video playback all reach the TV. That closes the 2026-07-23 hardware-QA
blocker. The remaining feedback was specifically about transport ownership,
not connection/follow reliability.

- **TV is the playback authority while casting.** The local `<video>` is muted,
  prevented from autoplaying, and paused if it ever starts. This avoids doubled
  audio regardless of the Video Autoplay preference.
- **Direct controls, every library view.** Space toggles the TV and
  Shift+Left/Right seeks it ±5 seconds in Grid and Focus. DualSense play/pause
  and L2/R2 use the same direct receiver commands.
- **No two-press pause.** Toggle is resolved from Chromecast's reported
  `playerState`, not the laptop element's paused state. Commands arriving before
  a new `mediaSessionId` are queued in order and applied to the new clip.
- **Relative seek is receiver-time based.** MEDIA_STATUS now captures state,
  time, and duration. The actor projects elapsed playing time between status
  replies and clamps relative seeks to the clip duration.
- **Clear cast presence.** A glowing CASTING pill reports Live, Loading, Paused,
  or Connecting. Status refreshes once per second.
- **No filename title card.** LOAD omits the optional metadata/title object.

Local verification on 2026-07-24: `npm run check` (0 errors, 0 warnings),
`npm run build` (pass), and `cargo check` (pass). `cargo fmt --check` still
reports broad pre-existing drift across untouched Rust modules and is not a
project gate. Runtime/hardware behavior in this refinement remains to be tested
from the GitHub-built nightly.4; never hand off a local Windows-GNU build.

## 2026-07-23: cast deadlock fixed in code · L2/R2 made predictable · hardware QA pending

The two issues handed over from 2026-07-22 were traced and fixed locally. All
compile/build gates pass, but **Chromecast is not owner-verified yet**; do not
describe it as working on hardware until the Sony TV test says so.

- **Cast startup race confirmed.** `CastConn::connect()` completed TCP + TLS,
  created a status with `connected: false`, spawned the actor, and returned.
  `cast_start` normally won that race and handed false to the UI. Follow,
  transport, and the liveness poll were all gated by that false snapshot, so the
  initial queued LOAD worked while everything thereafter was permanently inert.
- **Fix:** a completed TLS handshake now establishes `connected: true`.
  Frontend polling runs from the intended session (`castDevice`) rather than
  depending on its own stale status, and writes every poll result back, so this
  failure mode self-heals if it ever recurs. Follow also keys off session intent.
  The cast button/menu shows Connecting/Casting from that same honest state.
- **Evidence:** `cast-ui:` lines now record discovery, LOAD/follow requests and
  supersession, play/pause/seek attempts, skipped transport with its reason,
  backend connection state, failures, and stop/session-end. These go through
  the existing `log_note` command into the normal `foxcull.log`.
- **Second cast race removed:** `cast_start` no longer assigns `playing_path`
  when it merely queues LOAD. Only the actor assigns it after the CASTV2 LOAD
  frame is actually written.
- **L2/R2 root cause:** trigger input fired at its first 35% analog threshold,
  producing a ~2.4-second initial seek, then ramped to 5 seconds and repeated
  every 120 ms after only 220 ms. A normal squeeze could therefore feel both
  inconsistent and wildly accelerated. Each pull is now one fixed 5-second
  skip; a deliberate hold begins after 500 ms and repeats every 250 ms.

Verification run 2026-07-23: `npm run check` (0 errors, 0 warnings),
`npm run build` (pass), `cargo check` (pass), and an owner-authorized local
`npm run tauri -- build` with `CARGO_BUILD_JOBS=2` (pass in 25m35s; NSIS
installer produced). **Correction on 2026-07-24:** that installer was not
usable. It failed at launch with `WebView2Loader.dll was not found`; the GNU
linker’s `.rsrc merge failure: multiple non-default manifests` warning was not
the direct error, but should never have been dismissed while runtime remained
untested. `scripts/verify-windows-runtime.ps1` now refuses **every**
Windows-GNU handoff (the DLL existed beside the raw exe but was omitted from
NSIS, so an adjacency check is insufficient), checks the FFmpeg sidecar, and
launch-smokes the executable; release.yml runs it on the supported
Windows-MSVC build and verifies the
portable ZIP contents. `cargo fmt -- --check` is not a project gate and reports
broad pre-existing formatting drift across untouched Rust files; nothing was
bulk-formatted. Hardware QA still required: initial cast, pause/play, L2/R2
seek, next/previous item from Grid and Focus, and a clip ending. Inspect the new
`cast-ui:` plus `cast:` log lines if any step fails.

## 2026-07-22 (later): controller remap shipped ✅ · **cast is broken** ❌

> **If you are touching cast, read
> [`docs/HANDOVER-2026-07-22-cast-broken.md`](docs/HANDOVER-2026-07-22-cast-broken.md) first.**
> It is the full diagnosis-in-progress from the session that broke it.

Two prereleases published from this work, both green in CI:
`v1.2.1-nightly.2` (`main`, everything) and `v1.2.1-nightly.1` (branch
`build/no-cast`, the same build **without** the cast changes — an A/B twin kept
deliberately for bisecting; don't delete the branch).

- **Controller: done, owner-confirmed working.** Layout rebuilt for TV culling —
  ✕ reject / △ pick / ○ clear / □ play-pause, touchpad = Enter into Focus,
  L1/R1 = video in/out, PS = fullscreen, Create/Share = filmstrip. The two
  analog sticks became eight bindable synthetic buttons (indices 100–107) so the
  five ratings and five colour labels each got a home. `padBindingsVersion`
  resets stored overrides once, because binding one action used to freeze the
  whole map. Controller panel gained a live button tester.
- **In/out points now persist — they never once did.** `api.ts` sent
  snake_case argument names to `set_trim`/`trim_video`; Tauri 2 looks args up as
  camelCase, so both calls failed deserialization on every invocation, silently
  behind a `.catch(() => {})`. Same fault disabled Focus's **Cut** button.
  **Neither is owner-verified yet — ask.**
- **Cast transport mirroring: shipped and completely non-functional.** Local
  play/pause/seek does not reach the TV, and cast-follow (changing the selected
  item) does not either — the latter being a *pre-existing* feature the v1.2.0
  notes claimed worked. Leading hypothesis is a race making `castStatus.connected`
  permanently `false`, which would disable follow, transport and the liveness
  poll while leaving the initial LOAD working. **Unconfirmed.** Full reasoning,
  the ruled-out alternatives, and the evidence-gathering steps are in the
  handover doc above.

## 2026-07-22: v1.2.0 STABLE — live-decode scrubbing; sprites retired

**If you are new, read `docs/PROJECT-LOG.md` first** — it is the plain-language
narrative of how this app got here and why. This section is the current state of
the world only.

The 1.2 line is the **WebCodecs scrub engine** ("Architecture C"), *not* libmpv.
libmpv was abandoned after two architectures failed on compositing — one is
OS-level impossible on Windows. Both are preserved on `archive/libmpv-A` and
`archive/libmpv-B` at the owner's explicit instruction; **do not delete them.**
Full reasoning: `docs/design/video-player-migration.md`.

### What is true now

- **Scrubbing decodes real frames on demand** through a persistent hardware
  `VideoDecoder` (`src/lib/scrub-engine.ts`), in Focus **and** on armed grid
  tiles. Confirmed from the owner's own log on Osmo footage: HEVC Main 10, 4K
  landscape and 1728x3072 portrait, 88–290 ms to index, zero fallbacks.
- **Video pre-caching is gone.** Prepare builds posters only. Sprite sheets
  survive as an on-demand fallback for codecs the decoder rejects, behind the
  **"Sprite fallback (pre-built)"** setting — formerly "Live Scrub", renamed
  because the old name described the feature it replaced.
- **Glimpse** (Ctrl+Space) runs at a constant multiple of realtime, 2×–10×,
  default 5×. It shipped first as a fixed-length sweep; the owner rejected that
  as unlearnable and was right.
- **Cast follows the active item reliably**, including relaunching the TV's
  receiver app after it idles out. `load_action()` in `cast.rs` is extracted
  purely so CI can test that decision.
- **Edit mode is bounded** by what's visible: ~519 MB on a 229-clip 4K folder,
  down from ~7,940 MB. The source pane is still **not virtualized** — the
  visibility gate bounds the fetch *rate*, not the ceiling.

### Traps this codebase has already fallen into

- **A `$state` flag that an effect both reads in its guard and writes in its
  body self-invalidates**, and the re-run fires the previous run's cleanup. This
  silently killed the grid decoder for two releases (`tilePending`). Loupe's
  equivalent flags are plain `let` deliberately — don't "tidy" them.
- **Never put a version heading in `RELEASE_NOTES.md`.** release.yml pastes it
  verbatim; it went stale twice, announcing nightly.5 and .6 as "nightly.4".
- **Per-item async work in a non-virtualized list** is how Edit mode reached
  8 GB. Check virtualization before adding any per-item fetch.
- **Do not assert inference as fact.** The recurring failure mode in this
  project is a plausible proxy signal believed without measurement. Measure
  first, then claim — and say plainly when something is unverified.

### Open items

`docs/ROADMAP.md` has the full list. Live ones: verify grid skimming on device
(fixed, unverified), verify cast against the Sony TV, run the XPS 13 and read
its `scrub-engine` log lines, the disk-usage/cleanup module, and real
virtualization of the Edit source pane.

## 2026-07-21 (3): v1.1.0 STABLE — sprite unification + fullscreen docks; libmpv unparked

Owner tested nightly.7, confirmed the arm-then-hover fix ("scrub seems to be
working fine"), and called the release: **promote to stable as `v1.1.0`**, not
nightly.8. This is the deliberate checkpoint for the WebView2-player era — the
libmpv transplant starts immediately after and becomes the 1.2 line.

Second batch of fixes folded in before the tag (detail:
`docs/changes/2026-07-21-sprite-unification-fullscreen-docks.md`):

- **One sprite, not two.** Grid tiles and the Focus timeline were building
  *different* sheets from the same clip. That doubled extraction per video and
  produced the "build restarts at 10% when I open the clip" report. Both now use
  the dense `f` sprite, through the **shared loader queue** so a second request
  joins the in-flight promise. Two separate causes had stacked: (1) the Thumb
  teardown cancelled the armed tile's build on unmount, (2) Loupe's direct
  `invoke` took a fresh backend cancel-token, and `new_sprite_token` **cancels
  any in-flight build for the same key** — worth remembering, it is a trap.
- **Fullscreen honours the dock.** `.app.fs` was hiding `.lstrip`/`.rstrip` and
  both splitters outright, so a side-docked strip vanished on `F` and the bottom
  one lost its resize grip. Only the tree splitter (`.treeSplit`) hides now.
- Portrait timeline preview capped by height; grid filename tooltip removed;
  `reveal` uses `explorer.exe /select` so the file is actually selected.

**Measured, do not re-litigate from intuition** (`precache-policy.md` §5.1):
sprite building is **CPU/process bound, not disk bound** — the same 6 frames
cost 5.04 s cache-warm vs 5.92 s cold, and 0.80 s of each frame's 0.99 s is
ffmpeg startup + container-index parse. hwaccel is worth ~5% on a single
keyframe. It parallelises (12 frames: 6.16 s @2, 4.40 s @4, 3.61 s @6), so
`SPRITE_PARALLEL` became `(cores/3).clamp(2,4)`. The old comment claiming the 2
protected a USB SSD's read queue was wrong and has been replaced with the data.

**Owner's design call for libmpv, recorded because it scopes the work:** with a
native player, Focus view should need **no sprite pre-caching at all** — he
drags the bar and expects real frames. Sprites stay ONLY for grid-view skimming,
where a decoder per tile is impossible. So the transplant must *remove* the
Focus filmstrip path, not sit beside it. He also accepted the honest caveat that
the risk is Windows compositing, not mpv's seek performance.

## 2026-07-21 (2): Scrub module audit, delete diagnosis, undo-restore (nightly.7)

Base-machine session, Opus. Owner installed nightly.6 and came back with one
compound report — skimming "still broken", a delete failing on his `E:\Bali
trip` folder of 4K60 HEVC clips with an unreadable error, undo not reaching the
Trash, no left filmstrip, Prepare stuck at folder scope. Handled as one audit of
the video-preview subsystem, not four point fixes. Module-level detail:
`docs/changes/2026-07-21-scrub-audit-delete-undo.md`.

**The three scrub bugs, and why they hid each other:**

1. *Arming never triggered a build.* nightly.6 made hover-scrub require the tile
   to be armed (clicked/selected) — but you arm by clicking, and the pointer is
   already inside the tile then, so the `pointerenter` handler that scheduled
   builds had fired **before** arming and never fired again. Result: builds for
   every tile swept past, none for the tile actually selected. Fixed by driving
   the build from an `$effect` on `(armed && hovering)` as *state*, so the two
   orderings are the same thing.
2. *Pointer→time mapped to the letterboxed picture*, not the cell — a 9:16 clip
   paints ~30% of a landscape cell, so the timeline was crammed into that sliver.
   Now mapped across the full cell.
3. *Leaving an armed tile cancelled its build*, so drifting off and back
   restarted a 10 s extraction from zero. Only unarmed tiles cancel now.

Also: with Live Scrub ON the Focus filmstrip builds on clip **open** (was: first
pointer contact with the seek bar, silently) with a progress chip. This
deliberately reverses a nightly.5 decision and is safe **only** because it stays
gated on the Live Scrub setting — ungate it and the nightly.3 "a minute of
ffmpeg per clip on an HDD" bug returns.

**Delete on `E:` was never an app lock.** `move_into_recycle` reported every
rename failure as "file is in use"; the actual errno was `PermissionDenied`.
Explorer refuses those same files with "You'll need to provide administrator
permission" — an ACL leftover from the Windows reinstall, since the files carry
the old install's SID. The backend now separates sharing violations from
permission denials, clears a read-only attribute and retries once, names the
file, and the frontend shows the real reasons in a modal instead of a truncated
chip. **The OS-level fix (take ownership of the folder once) is the owner's to
run; the app can only report it accurately.**

**Undo now reaches into the Trash.** The undo stack became a discriminated union
(`marks` | `delete`); a dispose into the in-app Trash pushes a `delete` entry
carrying the new `TrashOutcome.trashed` keys. Undoing one confirms first ("N
files will be moved back"), and delete entries are deliberately **not** redoable
— Ctrl+Y re-trashing files mid-history is exactly the misfire the owner flagged.

**New: `docs/design/precache-policy.md`** — owner-requested authoritative record
of every cached artifact, its key, its build triggers, the concurrency doctrine,
and an honest gaps list, in both prose and a machine-readable YAML block. It is
now in the doc map and must be updated in the same commit as any caching change.
Read it before touching thumbs/posters/sprites; it is the thing this session
wished existed.

Smaller: filmstrip can dock **left**; Prepare is a split button (folder /
selection / videos / photos); opt-in `scrubPrefetch` builds strips for the ±3
clips around the one open in Focus.

Gates: `npm run check` 0/0, `cargo check` clean. libmpv work stays parked on
`feat/libmpv-video` (M2 unresolved — see `docs/design/libmpv-transplant.md`).

## 2026-07-20 (3): Video-focus UX pass — minimal transport, sharp poster, fullscreen filmstrip (nightly.5, being pushed)

Base-machine session, Opus. Owner lifted the push hold ("push all these changes,
send out a build so I can test"). This folds the earlier batched local commits
(HEIC/delete/cast + Live Scrub fix) plus a video-focus UX pass into
**v1.1.0-nightly.5** and pushes + tags. Full module-level detail:
`docs/changes/2026-07-20-video-transport-poster.md`.

- **Minimal video transport**: the bar overlays the stage and collapses to a 3px
  progress hairline; hovering the bottom band reveals it, scrubbing/Clip-tools
  keep it open. Setting `minimalVideoBar` (default ON) + Settings toggle; Off =
  pinned bar.
- **Sharp Focus poster**: new 1280px `w…` poster cache (`video_poster_hires`);
  grid keeps the 480px `v…` poster, so grid memory is unchanged.
- **Play-mode (F) filmstrip**: hidden and hover-revealed at the bottom edge
  (`.fsStripSensor`), instead of pinned.
- **Architecture Q answered for the owner**: the Chromium/WebView2 approach is
  fine for photos; the ONE real ceiling is `<video>` scrub smoothness. A future
  libmpv native-surface transplant would fix it *and keep every edit feature*
  (in/out, segments, EditStudio, export are backend/state, not tied to the
  `<video>` element). Recommendation: targeted transplant later, not a rewrite.
- **In/out persistence**: confirmed already working in current code
  (`get_trim`/`set_trim` restore on reopen) — the owner's report was an older
  installed build.

## 2026-07-20: HEIC fix, delete-freeze fix, cast follow-mode (local, unpushed — owner is batching)

Base-machine session, post-nightly.4 live testing by the owner. Committed
LOCALLY only — the owner wants further fixes batched before anything goes
online. Full module-level detail: `docs/changes/2026-07-20-heic-delete-cast.md`
(the first entry of the now-mandatory per-push change ledger — see CLAUDE.md).
New: `docs/DECISIONS.md` (ADR log; HEIC decode strategy + cast quality).

- **HEIC decode fixed**: tiled phone HEICs failed in `decode_still` (`-vf` vs
  the auto-inserted tile-stitch complex filtergraph) → `-filter_complex`, and
  ffmpeg stderr is no longer swallowed. Verified against the owner's real
  Samsung HEICs with the shipped ffmpeg binary.
- **Delete can't freeze the app**: no more copy-fallback for in-use files,
  `dispose_rejected` is async (off the main thread), background sprite/warm
  work is cancelled before disposing, failures surface in the activity chip.
- **Cast follows browsing**: one session, the TV mirrors the active
  photo/video (debounced); HEIC/RAW cast their 1920px loupe JPEG (the Default
  Media Receiver can't decode them raw).
- **Live Scrub regression FIXED (owner-approved plan, second commit)**: Focus
  open is cached-only; the dense build fires only on Live Scrub ON + first
  timeline intent; `-hwaccel auto` on frame extraction; strip cap 100→48.
  RCA that drove it: `.rca-live-scrub.md` (repo root, untracked); ledger:
  `docs/changes/2026-07-20-live-scrub-fix.md`. Owner still owes the SSD-vs-HDD
  A/B and live verification on the next installed build.

## 2026-07-19 (later session): UX/UI audit + Look-panel overhaul (v1.1.0-nightly.4, on main)

Same remote Fable session, second pass at the user's request: an
independent-auditor sweep of every UI surface, then the overhaul. Full
findings ledger (fixed vs deferred, with reasoning):
[`docs/UX-AUDIT-2026-07-19.md`](docs/UX-AUDIT-2026-07-19.md). Highlights:

- **Light dismiss everywhere**: all toolbar popovers + the Details Columns
  menu close on outside click and Escape (they previously only closed by
  re-clicking their toggle). Escape now closes overlays/popovers before any
  other Escape behavior.
- **`?` shortcut guide**: every keyboard shortcut in one grouped overlay;
  tooltips on view chips / Pick / Reject / stars teach their keys; welcome
  and filtered-empty states are actionable (Clear filters button).
- **Honest ETAs**: `activity.svelte.ts` computes sliding-window rate ETAs
  (`etaSeconds`/`fmtEta`; shown only after ~2.5 s of stable data, never on
  indeterminate jobs) and the chip shows `n / m · ~4m 30s`. **Prepare now
  runs photos first, then videos, with per-phase measured rates + priors**
  (photo ~0.3 s, video ~4 s) — the fix for blended-rate estimates lying on
  mixed folders.
- Details rows gained the media context menu; ★ glyph consistency; global
  `:focus-visible` ring; safer context-menu glyphs.
- **Look panel overhauled** (Opus subagent, verified + committed by the
  session): root cause of "presets do nothing" was timid coefficients —
  warmth strengthened 0.4→0.5 (±25% R/B at full range) and split-tone deltas
  widened ~40% in BOTH the preview math and the export filters (parity is
  the invariant; cross-referencing comments added on both sides).
  12 presets in 5 collapsible groups: Vlog & Portrait (Warm Portrait, Soft
  Skin, Golden Hour) · Drone & Landscape (Vivid Landscape, Orange & Teal) ·
  B&W (Mono, Noir) · Cinematic (Teal & Orange, The Batman, Moody Film) ·
  Clean & Correction (Osmo Clean, De-Log Boost — for future D-Log footage).
  Group open-state persists per app session; active preset's group carries a
  dot; "Reset look" in the header. Brightness/contrast/saturation verified
  algebraically fine and untouched. Known limitation, by design: **sharpen
  has no live preview** (export-only unsharp; SVG feConvolveMatrix is the
  candidate if it ever bites — noted in BACKLOG P3).

Deferred with reasoning (see the audit doc): responsive toolbar collapse
below ~900 px, Focus-view photo zoom (both in BACKLOG as P2), Trash per-item
context menu, unified SVG icon set.

## 2026-07-19: Video preview rework + controller culling (v1.1.0-nightly.3, on main)

A remote Fable session did the user-requested deep pass on the video preview
system (the "Live Scrub sometimes hangs forever / Focus seek stutters"
complaints), plus the first cut of PS5-controller culling. Everything landed
directly on `main` per the user's instruction; nightly tag `v1.1.0-nightly.3`
(nightly.2 turned out to already exist on the remote, pointing at old commit
`3a0e471` — apparently tagged but never documented/released; left untouched).

**The core fix — sprite generation was full-decode.** `ensure_sprite` ran one
ffmpeg pass with an `fps=` filter, which decodes EVERY frame of the clip to
keep ~40: a 5-minute 4K60 HEVC Osmo clip meant ~18k frames of software HEVC
decode per hover strip (minutes on the XPS 13), uncancellable once started, so
sweeping the cursor across a row of clips stacked several of those up and
"hung" the disk. Now (`video.rs`):

- Each sampled frame is an independent **keyframe seek** (`-ss` before `-i` +
  `-skip_frame nokey`, one frame decoded per sample; 2 extractions in parallel,
  builds serialized process-wide). A strip costs seconds regardless of clip
  length. Unseekable containers fall back to a single-pass scan that is itself
  now `-hwaccel auto` + keyframes-only.
- Builds are **cancellable between frames** and report per-frame progress via
  the activity events (grid tiles show a tiny "scrub N%" tag). `commands.rs`
  keeps a token registry: hover-leave cancels that clip's build
  (`cancel_sprite`), folder switch cancels everything (`cancel_all_sprites`,
  called from `resetThumbs`), and a re-request supersedes the previous build.
- **Prepare** (heavy warm) now also pre-builds hover scrub strips for videos,
  so a prepared folder skims with zero on-hover work. Strip sizes are trivial
  (hover ~40–120 KB, filmstrip ~0.3–1.2 MB per clip; see STORAGE.md).
- Poster extraction uses `-skip_frame nokey` (1 decode instead of ~60), and
  the H.264 **proxy build decodes via `-hwaccel auto`** (NVDEC on the 1070).
- Tile sizes bumped: filmstrip 160→240 px wide (it now doubles as a
  full-canvas drag overlay), hover strip 128→160 px.

**Focus playback** (`Loupe.svelte`): cached poster paints the stage instantly
(`<video poster>`); the seek-bar filmstrip is no longer gated on the Live
Scrub toggle (one clip at a time is cheap now) and shows the cached hover
strip as a coarse layer while the dense one builds; switching clips cancels
the previous build. While DRAG-scrubbing, the sprite frame under the cursor
paints the whole stage (decode-free, Final Cut-style) with the real decoder
chasing via throttled `fastSeek`, and release lands a frame-accurate seek.
`seekBy` (keys `,`/`.`, controller triggers) is optimistic from the last
commanded position with a trailing accurate seek, so held-repeat shuttles
instead of stalling per keypress.

**Controller culling** (new `gamepad.svelte.ts`, `ControllerPanel.svelte`):
Gamepad-API polling with edge detection, hold-to-repeat nav and analog
trigger shuttle (L2/R2 scale by pressure). Defaults are DualSense-shaped:
d-pad navigates, ✕ Pick, ○ Reject, △ clear marks, □ play/pause, L1/R1
grid/Focus, Options fullscreen, Create shows a button-guide overlay. Every
action is remappable via press-to-bind in Settings → Controller (pairing
guide included); bindings persist in `padBindings`. The mouse's Back/Forward
extra buttons route through the same action map (`mouseBack`/`mouseForward`
settings; defaults preserve the old Focus⇄grid toggle). Fullscreen (F) now
KEEPS the bottom filmstrip — that's the couch/TV "play mode" the user
described (Filmstrip Off still gives a bare photo).

**Release plumbing**: `release.yml` prepends `RELEASE_NOTES.md` (repo root)
to the generated release body when present, so the notes on the release page
say what actually changed — keep that file fresh per tag. It also gained a
`workflow_dispatch` `tag` input that CREATES the tag at the dispatched commit
and releases it: remote agent sessions (like this one) can push branches but
their git proxy 403s tag pushes, so dispatch-with-input is the agent release
path (this nightly was cut that way).

Validation: `npm run check` 0/0, `npm run build`, `cargo check`,
`cargo test --lib` (6 passing) — all green in the session container (Linux;
webkit deps + a stubbed ffmpeg sidecar like CI).

**Where to continue** — P0s from the audit remain (portable cache keys,
cache GC/size visibility); candidate follow-ups from this session: NVENC
*encode* for proxies/exports (PERF-5 second half), a controller-driven rating
chord (hold a shoulder + d-pad?), and letting the Focus drag overlay upgrade
to decoded frames when the machine keeps up.

## 2026-07-18: Holistic audit (branch `claude/fox-cull-audit-kc8iwu`, PR #1)

A separate Claude Code session (running remotely, not this machine) did a
full-codebase audit — architecture, performance (perf focus: Alienware 15 R4 /
GTX 1070 and XPS 13), memory, code quality, security, and macOS compatibility.
**If you're picking this repo up fresh, read this section before touching
performance, caching, or the warm/Prepare pipeline — some of it just changed.**

Full writeup: [`docs/AUDIT-2026-07.md`](docs/AUDIT-2026-07.md). Prioritized
worklist: [`BACKLOG.md`](BACKLOG.md) (P0 = do next, P1 = high value soon,
P2 = scheduled incl. all Mac items, P3 = nice-to-have).

**Landed** (on the audit branch — merge or cherry-pick before continuing local
work, so the two lines of history don't diverge on the same files):

- CI now stamps the release tag's version into `Cargo.toml` too, not just
  `tauri.conf.json` — tagged builds previously showed the wrong version in the
  window title (it reads `CARGO_PKG_VERSION` at compile time).
- `warm_thumbnails` gained an opt-in `heavy` flag. **Prepare was silently a
  no-op on RAW/video folders** — the backend filtered its work down to plain
  JPEGs regardless of what Prepare asked for. Automatic folder-open warming is
  unchanged (still images-only, same bounded pool).
- Edit-mode source-pane probing throttled to 4 concurrent ffmpeg processes
  (was unbounded — up to 80 sources meant up to 80 forked processes on Edit
  open, a real stall on 4-core machines).
- `buildRelatedIndex` (the stacks grouping) no longer re-spreads arrays per
  entry while filling buckets — it rebuilds on every mark keystroke, so this
  was quadratic on large related-groups.
- `move_media_files`'s cross-volume fallback no longer leaves a duplicate file
  at the destination if removing the source fails partway through.
- All three folder walkers (`collect`, `collect_edit_sources`, `count_media`)
  skip dotfiles now — macOS's `._*` AppleDouble sidecars on shared exFAT/NTFS
  drives were showing up as broken media items.
- New `.github/workflows/check.yml`: svelte-check + frontend build +
  `cargo check`/`cargo test` on every push/PR. Nothing compiled the code
  before a release tag until now, and the Rust unit tests had never run
  anywhere (they can't run on this project's local Windows/GNU toolchain).
- `@types/node` added as a dev dependency — the long-standing svelte-check
  Node-types warning is gone; checks are 0 errors / 0 warnings for the first
  time.

**Not done — top of the backlog** (see `BACKLOG.md` for the rest):

- **P0**: preview-cache keys hash the *absolute* path, so the cache does NOT
  actually travel between machines sharing a drive (Alienware `E:\` vs XPS
  maybe `D:\` vs a future Mac `/Volumes/...`) despite that being the documented
  design intent — needs a switch to library-relative-path keys + a stable
  hash, plus GC (the cache currently never shrinks).
- **P0**: filmstrip/scrub-strip generation fully software-decodes clips to
  sample ~40-100 frames — add `-hwaccel auto` + keyframe-only sampling; this
  is the single biggest perf win identified, especially on the XPS 13.
- **P1**: try `hevc_nvenc` for Keep-HDR exports on the Alienware's GTX 1070
  (currently CPU-only `libx265 medium`, the slowest path in the app).
- **P2 (Mac)**: `window.confirm()` gating the JPEG export isn't reliable in
  WKWebView — can silently no-op on macOS; needs an in-app dialog instead.
- Everything else (search, catalog backup, cast hardening, monolith
  splitting, etc.) is scoped in the backlog with reasoning.

If you (the agent reading this) are about to touch caching, Prepare, the edit
probe path, or the folder walkers, check whether the audit branch has already
merged first — redoing this work independently will conflict.

## What landed in v1.1.0-nightly.1 (2026-07-12, one big live-audit batch)

Driven by a long user audit session; stable base remains v1.0.1 (v1.0.0 re-cut
after a transient publish failure — code-identical). Newest additions:

- **Cast to TV (Chromecast)**: `src-tauri/src/cast.rs` — mDNS discovery
  (`mdns-sd`), hand-rolled CASTV2 protobuf over `native-tls` (schannel on
  Windows; deliberately no rust_cast — it drags in aws-lc-rs/C), local
  Range-enabled `tiny_http` media server with a per-cast token allowlist.
  Videos stream untranscoded (4K60 HEVC decodes on the TV); photos are capped
  ~720–1080p by the Default Media Receiver (custom receiver = later work).
  UI: cast button + device popover in the top-right toolbar (`+page.svelte`).
- **RAW → JPEG bulk export**: `src-tauri/src/raw.rs` — extracts the camera's
  full-res embedded JPEG from TIFF-based RAW (NEF/CR2/ARW/DNG) via a full
  IFD/SubIFD walk (largest FFD8..FFD9 candidate wins; brute-scan fallback);
  verbatim write when upright, rotate+re-encode(q95)+ICC otherwise; output is
  `<stem>.JPG` beside the source so it auto-stacks with its RAW. Context-menu
  "Export JPEG from RAW" + `raw-export-progress` event → ActivityBar.
- **Scalable stacks**: besides the suffix whitelist, any stem that extends
  another file's stem across a `[_-. ]` boundary joins that file's stack
  (`buildRelatedIndex` re-rooting pass). Per-item RAW/JPG corner tags.
- **Undo/redo for culling marks**: snapshot-based stack (Ctrl+Z / Ctrl+Y /
  Ctrl+Shift+Z), toast + logfile trail; file operations deliberately excluded.
- **Filters overhaul**: rating operator ≥/≤/=, Lightroom-style multi-select
  labels + a proper "None" control, "N of M" shown-count, popover no longer
  clips. X/P now toggle on multi-selections like the toolbar buttons.
- **Look presets rebuilt** (EditStudio): The Batman / Noir B&W / Orange&Teal /
  Vivid drone / Osmo clean / Warm travel, each scaled by an Intensity slider
  (0–150%). New `splitTone` adjustment: SVG `feComponentTransfer` preview ↔
  ffmpeg `curves` export from the same control points; brightness/warmth
  recalibrated (CSS-vs-eq mismatch folded algebraically into `eq`).
- **Export dialog**: aligned 3-column Property/Source/Output grid; stacked
  time-cost bar with legend; Quality labeled by CRF (16/18/20/23) with a
  "High is right for Instagram" note; filename hint about stack-friendly
  naming. Toolbar: Frame button folded into Export ▾; "Render required" pill
  → dot on Export; capped gap (no more wrap).
- **Chrome polish**: taskbar FOX icon enlarged (content zoomed 1.24× inside
  the tile from `icons/icon.png`, corners re-masked; the icon set is
  regenerated from the new canonical source `assets/icon-fox-1024.png` — the
  original fox master PNG was never committed, which is why regenerating from
  `assets/icon.svg` (geometric motif, favicon/docs only) replaces the fox by
  mistake. `npx tauri icon assets/icon-fox-1024.png` is the correct command),
  standard panel glyph for sidebar collapse, gear icon + grouped settings
  popover (Stacks/Live Scrub live ONLY there now), aligned popover labels,
  icons on Reject/Clear/Delete, drive list re-enumerates on refresh ↻.

**Local toolchain note (this machine)**: `cargo check` works via
`D:\dev-tools` (gnu toolchain + winlibs mingw64 for `dlltool`/`gcc`,
`CARGO_TARGET_DIR=D:\dev-tools\rust\target-shared` because windres chokes on
the space in "Claude Code Projects"). See `D:\dev-tools\README.md`.
`cargo test` does NOT run locally: linking the cdylib overflows the 65k DLL
export-ordinal limit under GNU ld, and even rlib-only test exes die with
STATUS_ENTRYPOINT_NOT_FOUND. Checks are the local gate; tests are CI/MSVC-only.

## Current State: Stable FoxCull v1.0.0

- Current main product name: **FoxCull**.
- Working folder: `D:\Claude Code Projects\FoxCull`.
- GitHub repository: `https://github.com/kumaradarsh1993/FoxCull`.
- Stable tag: **`v1.0.0`** (commit `e00749e`, tagged + pushed 2026-07-10;
  CI publishing — see release page for final status).
- Dev port: **1460** (`.claude/launch.json` config name `foxcull`).
- The earlier `fox-cull` folder is now `fox-cull_archive` — legacy/reference
  only, frozen.
- User-facing "Codex" branding has been removed from the product. Current
  builds use `_FoxCull` and `foxcull-data` only; old pre-stable library folders
  are not adopted by the runtime.
- App icon: orange low-poly fox on slate (`src-tauri/icons/`, regenerated via
  `npx tauri icon` from a squared/transparent source PNG).
- Window title shows the exact running version (`FoxCull v1.0.0`, or the exact
  nightly string) — set in `src-tauri/src/lib.rs` from `CARGO_PKG_VERSION` at
  startup, so the user can always tell which build is installed.

### Changelog: v0.6.3 → v1.0.0 (2026-07-09 to 2026-07-10)

A single long session took the app from v0.6.3 through five nightlies to
v1.0.0 stable. Highlights, newest first:

- **v1.0.0** — Instagram-pipeline audit (see `docs/INSTAGRAM_EXPORT_PLAYBOOK.md`
  2026-07-10 addendum, sourced from Meta's official Reels ingest spec + Meta
  engineering blog posts, not just SEO blogs): Keep-HDR now tags output with
  the SOURCE's transfer function (HLG stays HLG for the Osmo Pocket 3, PQ/HDR10+
  stays PQ for the S23 Ultra — blanket-HLG previously decoded PQ footage with
  wrong gamma); Instagram exports capped at 25 Mbps VBR (Meta's ingest ceiling);
  export dialog reminds about the "Upload at highest quality" IG app toggle;
  new icon; versioned window title; repo/folder rename to `FoxCull`.
- **v0.7.0-nightly.5** — unified export dialog for every entry point (source
  facts left / editable target settings right, pre-filled by preset but always
  overridable — resolution, frame rate, quality); Instagram exports **retain
  source fps capped at 60** (was previously force-set to 30 — Meta's ingest
  spec accepts 23–60 fps and forcing 30 made 60fps drone/gimbal footage look
  worse); live export progress bar + two-step cancel (kills ffmpeg, deletes
  the partial file); library auto-refreshes after export/snapshot; fixed a
  Look-panel z-index inversion that let it cover the export menu/buttons;
  timeline zoom-out now fits the whole program instead of stopping at a fixed
  floor.
- **v0.7.0-nightly.4** — Edit module rebuilt as a real mini-NLE: single
  timeline playhead/program engine that plays the whole sequence including
  gaps (not just the clicked clip), razor cut (C), Delete key, Ctrl+click
  multi-select, drag clips between tracks with a no-overwrite rule, live
  trim-drag preview. Aspect is decided ONLY in the edit screen (removed from
  export dialogs). Crop-aware export math (a 1080p→9:16 crop correctly reads
  "upscaled — soft" instead of "downscaled"). Mixed-resolution/mixed-codec
  composites (e.g. S23 HEVC + Mavic H.264) conform to a shared canvas instead
  of producing a broken stream-copy. Contiguous stack-line rendering across
  grid tile gaps.
- **v0.7.0-nightly.1–3** — stack-line grid/filmstrip toggle, Lightroom-style
  folder tree, Focus view compaction, Look panel Presets/Adjust split with
  per-slider double-click reset, first Instagram export dialog (current →
  optimised spec comparison + time estimate), smart backend export (HDR
  tone-map default with Keep-HDR opt-in, soft-crop auto-sharpen), thumbnail
  derivative badges (IG/trim/crop/composite), Loupe→Edit in/out segment
  carryover.

See `docs/ROADMAP.md` for deferred ideas (auto-expose clip tools when marks
exist, merging the Edit top bar into the global bar, etc.) and
`docs/INSTAGRAM_EXPORT_PLAYBOOK.md` for the full Instagram export research,
including the 2026-07-10 audit table of corrected assumptions.

## Project Lineage

- Original reference app: `D:\Claude Code Projects\fox-cull`
- Current FoxCull app: `D:\Claude Code Projects\FoxCullCodex`
- GitHub repository: `https://github.com/kumaradarsh1993/FoxCullCodex`
- Visibility at creation time: private. A later request asked to make it public,
  but the tool policy blocked changing repository visibility because that would
  expose the full private code/history. The user may change visibility manually
  on GitHub if they decide the history is safe to publish.
- Default branch: `main`
- Codex-origin first commit: `b7a256f` / tag `v0.1.0`
- Codex releases documented here: `v0.1.0`, `v0.2.0`, `v0.3.0`, `v0.4.0`

The original `fox-cull` folder was treated as read-only reference material.
The fork was created by copying `fox-cull` into `FoxCullCodex` while excluding
generated/heavy folders such as `.git`, `node_modules`, `.svelte-kit`, `build`,
and Tauri/Rust `target` output.

## User Intent Dump

The user described FoxCull as a Claude-built Lightroom-style photo/video culling
app for Windows and macOS. They wanted Codex to create a separate fork, clearly
marked as Codex-origin work, and continue development there instead of editing
the original project.

The user's main product direction:

- Primary use case remains fast culling and organization of photos/videos.
- Secondary use case is a lightweight, Premiere-like editor inside the app.
- The editor should be optimized for real personal workflows, not a generic
  heavy editing suite.
- Typical source devices:
  - DJI Osmo Pocket 3, mostly 4K 60 fps, sometimes 4K 30, rarely 1080p.
  - DJI Mavic Mini, mostly 1080p 60 fps, sometimes 2K 30 fps.
  - Samsung S23 Ultra, usually Full HD 60 fps, sometimes Full HD 30 or 4K 60.
  - iPhone and other HEVC-capable devices may appear in trip footage.
- Important output use case: crop/trim landscape footage into portrait-friendly
  Instagram/Reels-ready clips.
- Output should be non-destructive and saved beside the original when possible.
- Re-encoding should be avoided when a stream-copy trim/concat can do the job.
- Re-encoding is acceptable when crop, resize, color tweaks, or audio/music
  changes require it.
- GPU acceleration is welcome on the user's Alienware 15R4 with NVIDIA GTX 1070.
- The user prefers local file workflows. Do not imply "upload" to cloud. Use
  local terms such as export, choose audio, reveal in folder.
- The user also wants Lightroom-style physical organization:
  - select files in a folder;
  - drag them to a folder in the left tree;
  - or use Cut/Paste to physically move them on disk;
  - preserve ratings/tags/flags/trims after the move.

The user asked for GitHub Actions to build native installers in the cloud so the
local machine does not have to run heavy Tauri builds.

## Version 0.1.0: Codex-Origin Fork And Edit Mode

Tag: `v0.1.0`

Major fork identity changes:

- `package.json` / `package-lock.json`: app name `foxcull-codex`
- Tauri product name: `FoxCull Codex`
- Tauri identifier: `com.foxcull.codex`
- Dev port: `1460`, HMR `1461`
- Rust package: `foxcull-codex`
- Rust library: `foxcull_codex_lib`
- Portable data folder: `foxcull-codex-data`
- Log file: `foxcull-codex.log`
- Settings/store files use Codex-specific names
- Per-drive library folder changed from `_FoxCull` to `_FoxCullCodex`
- UI branding changed to `FoxCull Codex`
- README and STORAGE notes updated for Codex fork separation

Edit mode implementation:

- New UI component: `src/lib/components/EditStudio.svelte`
- Integrated from main page: `src/routes/+page.svelte`
- Backend command: `edit_export` in `src-tauri/src/commands.rs`
- API/types added in:
  - `src/lib/api.ts`
  - `src/lib/types.ts`
- Tauri command registered in `src-tauri/src/lib.rs`

Edit mode capabilities:

- Add active video or selected videos into an edit timeline.
- Duplicate segments from the same clip.
- Reorder segments.
- Set in/out trim points.
- Use output presets:
  - Instagram/Reels 9:16, 1080x1920
  - Square 1:1, 1080x1080
  - Landscape 16:9, 1920x1080
  - Original stream-copy mode
- Drag/adjust crop position and zoom per segment.
- Basic look controls:
  - brightness
  - contrast
  - saturation
  - warmth
  - sharpen
- Optional local music/audio track selection.
- Export behavior:
  - stream-copy for simple original-resolution trim/concat when no pixel/audio
    changes are requested;
  - re-encode for crop, resize, color tweak, music, or filtered multi-clip output;
  - `auto` encoder tries NVIDIA NVENC first, then falls back to x264.

Release workflow:

- `.github/workflows/release.yml` was adapted for FoxCull Codex branding.
- GitHub Actions builds Windows, macOS Apple Silicon, and Linux.
- Windows portable zip is also packaged.

Validation run for v0.1:

- `cargo check` passed.
- `npm run check` passed with 0 errors and one existing Node type warning.
- `npm run build` passed.

## Version 0.2.0: Safe Organization And Path Guardrails

Tag: `v0.2.0`

User asked to fix earlier audit concerns around destructive backend operations
trusting frontend paths, plus add Lightroom-style physical organization.

Backend path-safety changes:

- Added canonicalization and validation helpers in `src-tauri/src/commands.rs`.
- Destructive/media operations now verify paths are:
  - absolute and canonicalizable;
  - inside the currently opened library/drive root;
  - outside `_FoxCullCodex` internal app folders;
  - real media files where a media operation is expected;
  - free of path traversal tricks such as absolute nested trash paths or `..`.
- Applied guardrails to:
  - trim/export source validation;
  - edit export source validation;
  - JPEG export source validation;
  - delete/dispose rejected files;
  - folder writability probe.

Safer in-app Trash validation:

- Trash restore/purge no longer trusts arbitrary UI-supplied paths.
- Restore and purge use catalog-tracked trash entries.
- Stored trash paths must remain inside `_FoxCullCodex/recycle`.
- Restore targets must remain inside the active drive/library.
- Malformed or stale trash rows are ignored/pruned instead of acted on.

Physical media organization:

- Backend command added: `move_media_files`
- Types/API added:
  - `MoveRecord`
  - `MoveOutcome`
  - `api.moveMediaFiles`
- UI features added:
  - drag media from Grid onto a folder in the left tree;
  - drag media from Details view onto a folder in the left tree;
  - keyboard `Ctrl/Cmd+X` then `Ctrl/Cmd+V` to move selected files into the
    currently open folder.
- Moves physically move files on disk and uniquify target names on collision.
- Cache cleanup runs for moved files so stale previews/posters/proxies do not
  linger.
- Catalog metadata follows moved files:
  - ratings
  - labels
  - flags
  - tags
  - video trims
  - cached capture dates
- Folder count cache is cleared after moves.

Validation run for v0.2:

- `cargo check` passed.
- `npm run check` passed with 0 errors and one existing Node type warning:
  `Cannot find type definition file for 'node'`.
- `npm run build` passed.

## Version 0.3.0: Editor Entry Flow And UI Repair

Tag: `v0.3.0`

User feedback that triggered this release:

- Clicking Edit after selecting a video opened an empty editor with no obvious
  way to add the video.
- The left folder tree must remain folder-only, but needed a collapse control.
- The top toolbar was cluttered, wrapped to a second line, and made Edit look
  like another view button instead of a dedicated mode.
- Type/status/rating/tag controls needed clearer information grouping.
- Visible Cut/Paste controls were unwanted; the user wanted keyboard move
  semantics and drag-to-folder organization.
- Reject should become Unreject when the active item or selection is already
  rejected.

UI/editor changes:

- Edit is now a dedicated Browse/Edit mode toggle on the top-right.
- Grid, Details, and Focus remain grouped under View.
- Sort and Group have explicit labels and shorter option names.
- Type, Status, Rating, Label, Tag, and Scope moved into one Filters popover;
  the Filters button shows a count when any of those filters is active.
- The left folder pane can collapse to a narrow rail and expand again without
  exposing files in the tree.
- Visible toolbar/context-menu Cut/Paste entries were removed. `Ctrl/Cmd+X`
  and `Ctrl/Cmd+V` still move selected files into the current folder, and
  drag-to-folder still works.
- Reject now toggles to Unreject when all active targets are rejected.
- The bottom active-item Reject button also shows Unreject for rejected media.

Edit workspace changes:

- `EditStudio.svelte` now receives the current media view as `sourceItems`.
- Opening Edit with selected videos preloads those videos into the edit
  timeline; if no selected video exists, the active video is used.
- The editor viewport is split into:
  - source video tray;
  - preview/transport/timeline work area;
  - segment/look/audio/export inspector.
- Current view videos appear in the source tray and can be clicked or dragged
  into the timeline.
- Timeline drop target is visible even when empty.
- Preview brightness/contrast/saturation now reflect the current look sliders.
- The source item double-click duplicate-add path was removed so clip adding has
  one predictable click/drag path.

Validation run for v0.3:

- `cargo check` passed.
- `npm run check` passed with 0 errors and one existing Node type warning:
  `Cannot find type definition file for 'node'`.
- `npm run build` passed.
- In-app browser smoke test passed for:
  - one-line toolbar;
  - Filters popover with Type/Status controls;
  - collapsed folder rail.

## Version 0.4.0: Distinct Identity And Edit Workflow Hardening

Tag: `v0.4.0`

User feedback that triggered this release:

- The Codex fork needed a clearly different desktop identity from the
  Claude-built original.
- The old icon was not visually useful; the user wanted a new noticeable app
  icon across all touchpoints.
- Edit mode still felt difficult to start because there was no visible way to
  bring videos into the editor.
- Edit mode needed a more dedicated workflow, not the full crowded culling
  toolbar competing with the editor.

Identity/theme changes:

- `assets/icon.svg` was replaced with a cyan/violet fox-skull/camera mark.
- `scripts/make-icon.mjs` now regenerates:
  - `assets/icon-1024.png`;
  - `static/favicon.png`;
  - `docs/images/foxcull-codex-icon.png`.
- `npm run tauri -- icon assets/icon-1024.png` regenerated all Tauri icon
  touchpoints: Windows ICO/store logos, macOS ICNS, Linux PNGs, and mobile
  generated icons.
- App theme tokens moved away from orange/brown into:
  - light cool neutral with teal accent;
  - dark graphite with cyan accent;
  - warm low-blue plum accent.
- The docs/presentation page theme and v0.4.0 download metadata were updated.

Edit workflow changes:

- Edit mode now receives all media from the open folder, not only the filtered
  Browse view, so active filters no longer hide usable source videos.
- The editor source panel has explicit `Choose videos`, `Add source`, and
  `Add selected` actions.
- Source rows now select/highlight first; adding is visible via the row Add
  button, double-click, drag-to-timeline, or the header Add button.
- The empty timeline/preview states now point toward adding video instead of
  looking like a dead panel.
- `api.pickVideos()` was added for multi-video selection inside Edit mode.
- Timeline duration lookup first tries WebView metadata, then falls back to the
  existing FFmpeg-backed filmstrip metadata for camera-native/HEVC clips.
- Preview playback uses cached H.264 proxies when available and can generate a
  proxy on preview decode failure.
- Multi-clip exports no longer ask the backend to preserve a single source audio
  track.
- Browse-mode sort/group/filter/culling actions are hidden while Edit mode is
  active; the top bar becomes a compact Quick Edit mode header plus the
  Browse/Edit toggle and Settings.

Validation run for v0.4:

- `npm run check` passed with 0 errors and the existing Node type warning:
  `Cannot find type definition file for 'node'`.
- `npm run build` passed.
- `cargo check` passed.
- `git diff --check` passed, reporting only normal CRLF line-ending warnings.
- Per latest user instruction, do not use localhost/browser rendering as release
  validation; push the tag, wait for GitHub Actions, and provide the release
  page after native artifacts are built.

## Version 0.5.2-nightly.3: Culling Subclips, Related Stacks, And Edit Polish

User goals in this round:

- Keep culling as the primary workflow, but add a clean way to extract multiple
  useful video subclips from long Osmo Pocket / DJI / phone footage without
  entering a heavy Premiere-style edit session.
- Show relationships between original files and derived files: RAW+JPEG pairs,
  motion-photo sidecars, burst groups, subclips, and crop/edit outputs.
- Add a Lightroom-style `I` overlay in Focus for important file/video metadata.
- Make Edit mode panels resizable/collapsible, fix the Look panel collapse,
  improve timeline zoom, and support cropped-output preview in fullscreen.
- Keep Live Scrub behind a toggle and reduce thumbnail/scrub aspect jumps.

Implemented in this nightly:

- Focus video subclips:
  - Users can mark multiple in/out ranges on the Focus video timeline.
  - Ranges are persisted in the per-drive catalog table `video_segments`.
  - Batch export creates separate stream-copy subclips beside the source video
    as `_sub01`, `_sub02`, etc., uniquifying names if needed.
  - Export refreshes the active folder so newly-created subclips appear in the
    Library/Focus workflow.
  - Partial export failures are surfaced in the Focus note instead of being
    hidden behind a generic success message.
- Related stack UI:
  - Library derives related groups for RAW+JPEG, `_subNN`, crop/edit suffixes,
    motion-photo style image/video pairs, and conservative burst-name runs.
  - Grid and filmstrip show subtle stack treatment, badges, role labels, and
    folded counts.
  - Context menus can expand/collapse a related group, and the top toolbar /
    settings can open or fold all related groups.
  - Focus view can show a compact related-family strip for the active item.
- Focus metadata overlay:
  - Press `I` in Library/Focus to toggle an overlay with filename, kind/format,
    size, video duration/resolution/FPS/codec/camera when probed, and modified
    date.
- RAW/JPEG export:
  - Library export now confirms RAW count vs photo count before exporting.
  - If exported into the active folder/subfolder, the current folder refreshes.
- Edit mode:
  - Source, Look/right inspector, and timeline panels have resize/collapse
    behavior that reclaims the underlying space.
  - Ctrl+mouse-wheel over the edit timeline zooms horizontally around the cursor.
  - Video and audio tracks are visually separated.
  - The `Preview` toggle shows cropped-output preview, and pressing `F` from
    Edit mode now enters that cropped preview before toggling app fullscreen.
  - The small-screen CSS no longer makes the Look panel impossible to reopen.
- Live Scrub:
  - Thumbnail scrub frames preserve the static thumbnail's visible aspect area,
    and cursor math ignores letterboxed padding.
  - Scrub sprite cache cleanup is included in per-file cache cleanup.

Validation run for v0.5.2-nightly.3:

- `npm run check` passed with 0 errors and the existing Node type warning.
- `npm run build` passed.
- `cargo check` passed after version bump to `0.5.2-nightly.3`.
- `git diff --check` passed, reporting only normal CRLF line-ending warnings.

Known caveats after v0.5.2-nightly.3:

- Burst grouping is heuristic and intentionally conservative.
- Related grouping is frontend-derived from filenames/kinds/timestamps; it does
  not yet store explicit parent-child relationships in the catalog.
- The quick editor is still intentionally lightweight. It supports timeline
  clips, crop presets, look presets, audio choice, snapshots, and export, but
  not crop keyframes or full Premiere/Final Cut feature depth.
- Mobile rotation/display-aspect edge cases should be tested on real S23/iPhone
  vertical clips before treating the export path as final.

## Version 0.5.2-nightly.4: Edit/Library Polish After User QA

Tag: `v0.5.2-nightly.4`

This pass addressed the user's screenshot-based QA notes after trying the edit
workspace and related stack UI:

- Edit mode:
  - Collapsing the Look/right panel or bottom timeline now leaves visible restore
    tabs over the preview, so the panels can be brought back.
  - The export Options menu is no longer clipped behind the video preview.
  - Frame capture shows a top-bar confirmation toast after saving.
  - The Source pane now renders media as compact cards with thumbnail, name,
    duration, resolution, FPS, codec, capture date/camera when probed, and size
    chips instead of cramped overlapping columns.
  - `[` and `]` shortcuts set the current clip's in/out points in Edit mode.
- Focus/video playback:
  - Videos default to paused; autoplay is now an explicit visible setting.
  - The Focus video controls expose Auto and Info buttons.
  - `[` and `]` shortcuts mark in/out points in Focus video trim mode.
  - Drag-seeking updates the playhead optimistically, uses `fastSeek` when the
    webview supports it, and throttles real seeks to animation frames.
  - The playhead target is larger and easier to grab.
- Library grouping and stacks:
  - Related groups choose a stable mother/original first, with RAW preferred for
    RAW+JPEG and the still image preferred for motion-photo pairs.
  - Collapsed related groups show the mother item as the representative.
  - Stack backgrounds, mother borders, collapsed counts, and role badges are more
    visible in grid/filmstrip views.
  - Section headers are stronger and show item counts.
  - Grid grouping supports an optional second grouping level, for example type
    then month.
- Details view:
  - Details mode now has resizable columns and a Columns menu.
  - Added richer media columns including resolution, FPS, duration, codec,
    camera, folder, and tags.
- Theme:
  - Removed the old plum/purple Warm theme.
  - Added a neutral graphite Lightroom-like theme and made it the default.
  - Dark mode also uses neutral graphite tones with a muted blue-gray accent.

Validation run for v0.5.2-nightly.4:

- `npm run check` passed with 0 errors and the existing Node type warning.
- `npm run build` passed.
- `cargo check` passed after the version bump to `0.5.2-nightly.4`.

## Version 0.5.2-nightly.5: Edit Regression Fixes And Playback Controls

Tag: `v0.5.2-nightly.5`

This pass addressed the user's follow-up screenshots and notes after
`v0.5.2-nightly.4`:

- Edit Source pane:
  - Removed duplicate duration/resolution/FPS/codec presentation.
  - Reworked each source item into a card hierarchy: thumbnail, filename,
    duration, technical subline, file/date chips, and culling-state chips from
    the Library metadata when available.
  - Source cards now surface Pick/Reject/rating/label/tags when the file is
    also present in the current library listing.
- Edit workspace:
  - Space now toggles play/pause in Edit mode without first clicking the video.
  - Shift+Left/Right seek the edit preview by five seconds.
  - Edit preview seeking is optimistic and animation-frame throttled, with
    `fastSeek` used where the WebView supports it.
  - Preview videos now request `preload="auto"`.
  - The edit grid no longer forces a 420px center column, reducing the issue
    where the right Look panel appeared to float over the video on constrained
    window widths.
  - Toolbar/menu stacking was tightened so the Options menu stays above preview
    and timeline content.
- Focus/video playback:
  - Dragging the timeline now pauses playback, throttles decoder seeks, updates
    the playhead immediately, final-seeks on release, and resumes playback if it
    was playing before the drag.
  - Focus videos now request `preload="auto"`.
  - The visible Auto toggle was removed from the Focus video strip; autoplay
    remains in the app settings menu.
  - In/out/export controls are tucked behind a `Clip tools` toggle with clearer
    labels: save current range vs save marked ranges.
  - The timeline playhead was simplified back to a clean vertical bar, and the
    information overlay was made more transparent.

Validation run for v0.5.2-nightly.5:

- `npm run check` passed with 0 errors and the existing Node type warning.
- `npm run build` passed.
- `cargo check` passed after the version bump to `0.5.2-nightly.5`.

## Release State

Published releases at handover time:

- `v0.1.0`: `https://github.com/kumaradarsh1993/FoxCullCodex/releases/tag/v0.1.0`
- `v0.2.0`: `https://github.com/kumaradarsh1993/FoxCullCodex/releases/tag/v0.2.0`
- `v0.3.0`: `https://github.com/kumaradarsh1993/FoxCullCodex/releases/tag/v0.3.0`
- `v0.4.0`: `https://github.com/kumaradarsh1993/FoxCullCodex/releases/tag/v0.4.0`
- `v0.5.2-nightly.3`: `https://github.com/kumaradarsh1993/FoxCullCodex/releases/tag/v0.5.2-nightly.3`

Important v0.4.0 assets:

- Windows installer:
  `FoxCull.Codex_0.4.0_x64-setup.exe`
- Windows portable:
  `foxcull-codex_0.4.0_x64_portable.zip`
- macOS Apple Silicon:
  `FoxCull.Codex_0.4.0_aarch64.dmg`
- Linux:
  `FoxCull.Codex_0.4.0_amd64.AppImage`
  and `FoxCull.Codex_0.4.0_amd64.deb`

Because the repository is private, release pages and assets are visible only to
accounts with access to the repository.

## Important Files

- `src-tauri/src/commands.rs`
  - Core Tauri commands.
  - Edit export implementation.
  - Path-safety helpers.
  - Physical file move command.
  - Trash validation.
- `src-tauri/src/catalog.rs`
  - SQLite catalog.
  - Added `move_media_entries` to move metadata rows after physical file moves.
- `src-tauri/src/lib.rs`
  - Tauri app setup and command registration.
- `src/lib/components/EditStudio.svelte`
  - Quick editor UI.
- `src/routes/+page.svelte`
  - Main app integration.
  - Edit mode entry point.
  - File organization keyboard/drag/drop wiring.
- `src/lib/components/TreeNode.svelte`
  - Folder tree drop targets.
- `src/lib/components/DetailsView.svelte`
  - Details-row drag support.
- `src/lib/api.ts`
  - Frontend Tauri API wrapper.
- `src/lib/types.ts`
  - Shared TypeScript types.
- `.github/workflows/release.yml`
  - Native release builds and portable packaging.

## Local Development Notes

- Do not run heavy local `npm run tauri build` unless the user explicitly asks.
  This machine is resource constrained; GitHub Actions should build installers.
- Local sanity checks that were safe and already used:
  - `npm run check`
  - `npm run build`
  - `cargo check` inside `src-tauri`
- The dev server uses port `1460`, but it is only a frontend/dev preview. The
  native app artifacts come from GitHub Releases.

## Known Caveats / Future Work

- The editor is a lightweight quick editor, not a full Premiere replacement.
  It has timeline segments, crop, color basics, audio choice, and export, but
  not advanced transitions, nested tracks, keyframed crop motion, or full
  multitrack audio mixing.
- The user's "moving portrait window following a drifting subject" idea is not
  implemented yet. A future version could add simple crop keyframes.
- Drag/drop and cut/paste organization passed compile/build checks, but should
  be manually exercised on disposable test media before using on an important
  folder.
- App binaries are not code-signed/notarized yet, so Windows SmartScreen and
  macOS Gatekeeper warnings are expected.
- Existing `svelte-check` warning remains: missing Node type definition file.

## User Preferences To Preserve

- Keep original `fox-cull` untouched unless the user explicitly asks.
- Keep Codex-origin work in `FoxCullCodex`.
- Prefer local, private, file-based workflows.
- Avoid wording like "upload" unless the feature genuinely uploads something.
- Keep exports non-destructive.
- Prefer stream-copy/lightweight ffmpeg routes when technically safe.
- Make release notes user-friendly, not commit-log style.
- Build native installers through GitHub Actions.
