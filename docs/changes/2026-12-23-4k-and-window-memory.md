# 4K monitor, window memory, and what the audit found

Nightly `v1.5.2-nightly.16` (tagged .14 first; that build failed, see below). Owner, 2026-12-23: a 32-inch 4K monitor (Dell
P3225QE, 3840x2160 at 150 %) now sits beside the Alienware's 1920x1080 panel.
"Broadly audit it for the visuals, the features, any bugs … any and all
optimizations … support for a 4K screen", with either screen used alone. The
two-screen mode is the next nightly.

## Intent

- Everything sharp and well laid out at 2560x1300 CSS px, dpr 1.5, and
  unchanged at 1920x950, dpr 1.
- Moving between the two screens needs no re-arranging.
- Fix what a broad audit of the running Windows app turned up.

## Findings and what was done

| # | Finding | Fix |
|---|---|---|
| 1 | Edit, Merge and Reel froze the whole app on Windows: `open_tool_window` was a synchronous command, and building a window inside one deadlocks WebView2. Reproduced on the unchanged code (`list_drives` got no answer in 4 s) | The command is `async`. Edit opens in 0.16 s |
| 2 | Focus previews were capped at 1920 px, about 2x stretched on the Dell | `display.loupeEdge`: 3840 when the window's long edge in device px exceeds 2208, else 1920 |
| 3 | Thumbnail tier read `devicePixelRatio` once, at load | `thumbTier(cssPx, display.dpr)`, reactive; new 640 tier |
| 4 | The window always opened at 1280x820 on the primary screen | `window_state.rs`: place, size, maximised; ignored if that screen is gone |
| 5 | Sidebar, strip and tile sizes were shared by both screens | `settings.screenSizes`, keyed by the screen's pixels |
| 6 | Strip tiles stuck on "JPG"/"MP4": re-reading a folder emptied the thumbnail queue and a dropped request was taken for a failed one | A re-read of the same folder keeps the queue; a dropped tile asks again (`loaderGeneration`) |
| 7 | Tauri exits without closing SQLite, so up to ~1 MB of recent marks stayed in `catalog.sqlite-wal`, and a copy of `catalog.sqlite` alone missed them | `checkpoint()` on exit, before `reopen`, and when the library loses focus |
| 8 | Details columns reset on every visit; Date and Resolution cut off | Saved in localStorage; wider columns; two fewer below 1200 px, all of them from 1700 px |
| 9 | The Settings gear shrank to 14 px at half opacity when an update was available (its `dot` class collided with the colour-label dot) | Class renamed `hasUpdate` |
| 10 | Deleting a photo left its 192 and 480 thumbnails behind | `cache_files_for` walks `thumbs::TIERS` |
| 11 | Small photos were enlarged and cached | Previews shrink, never grow |
| 12 | Holding an arrow key queued a preview build per photo passed | Two loads in flight, plus the newest |
| 13 | Export used the browser's `confirm()`; tooltips showed Mac keys on Windows; "Delete rejected" was cut off at 1280 px when a photo had many tags | In-app dialog; per-OS names; the tags give way |

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/lib/display.svelte.ts` (new) | architecture | Which screen the window is on, its scale, the preview size that needs |
| `src/lib/settings.svelte.ts` | logic | `screenSizes`, `useScreen`; playback settings follow across windows |
| `src/lib/thumbnail-loader.ts`, `Thumb.svelte` | logic | Edge-aware prefetch (4 decoded 4K previews, 6 at 1920); dropped requests retried |
| `src/lib/components/Loupe.svelte` | logic | Asks for `display.loupeEdge`; bounded loads; sharper preview swapped in when the window grows; `seekToFrac` / `onstate` for the second screen (unused here) |
| `src/lib/components/DetailsView.svelte`, `SettingsSheet.svelte`, `src/routes/+page.svelte` | UX | As above; Settings is taller on a tall screen; tiles up to 560 px on a big one |
| `src-tauri/src/window_state.rs` (new) | architecture | `window-state.json` in the data root, physical pixels |
| `src-tauri/src/second_screen.rs`, `src/lib/second-screen.ts` (new) | architecture | Groundwork for the next nightly. No UI reaches it in this one |
| `src-tauri/src/tool_windows.rs`, `lib.rs` | architecture | Async window creation, on the library's screen; window events; checkpoint on exit |
| `src-tauri/src/thumbs.rs`, `commands.rs`, `catalog.rs` | logic | Tiers, no enlarging, `.part` then rename, quality 88 for Focus previews |
| `src/lib/dev/*` | process | Fake backend's events work between tabs; the audit skips Focus's whole-stage Play button |

## Risks / compat

- 3840 previews are 2 to 3 MB each, about 39 MB decoded (4 kept warm).
  Existing 1920 previews stay valid and are still used on the laptop.
- `window-state.json` is new; a missing or older file is fine.
- The checkpoint on losing focus runs on its own thread and takes the catalog
  lock for its duration.

## Verification actually run

- Isolated debug build (`com.foxcull.test`, generated samples on a `subst`
  drive) on both real monitors: the freeze before and after; reopened maximised
  on the Dell after a restart; no `-wal` left after quitting; cache holds 192,
  320, 480 and 3840 files, no `.part` left.
- `npm run check` 0/0, `npm run build`, `cargo check`. `__sweep` empty at
  2560x1300 (daylight) and 1280x720 (graphite). One row left at 1920x950: two
  range numbers touch on Focus's scrub bar while a clip's length isn't known.
- Not run here: `cargo test` (CI only on this machine; new tests in
  `window_state`, `second_screen`, `thumbs`). Nothing in this nightly has been
  on a Mac.

## Why .14 and .15 were never published

GitHub's runners had moved from Rust 1.99.0 to 1.100.1. Cargo 1.100 keeps build
scripts' output elsewhere, and tauri-build 2.6.2 finds `target/release` by
counting folders up from it, so `ffmpeg.exe` was not copied beside
`foxcull.exe`. "Verify Windows runtime" caught it. Both workflows now pin
1.99.0; unpin when tauri-build handles the new layout. The app code is the same
in .14 and .16, and in .15 and .17.
