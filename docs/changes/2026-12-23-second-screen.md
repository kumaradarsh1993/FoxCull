# Second screen and compare

Nightly `v1.5.2-nightly.17` (tagged .15 first; that build failed, see the 4K ledger). Owner, 2026-12-23: "a special mode … where one
monitor has the photo or video playing and the second monitor serves as the
second screen which has the film strip and all … make it a dedicated mode …
an extra window thingy which I can move separate". The laptop alone, the
monitor alone and both together must each work.

## Decisions taken

| Question | Decision |
|---|---|
| Two libraries, or one library and a viewer? | One library that decides, one viewer that shows. The viewer is a window of the same app (label `viewer`) and holds no state of its own |
| Which screen gets the picture? | The one it was on last, else the biggest. The library moves off it if needed and returns when the mode ends |
| Where are a video's controls? | On the library's side (`SecondScreenBar`), so the pointer stays on one screen. Focus's own transport still works on the viewer |
| Focus while the mode is on | The viewer is Focus. The library stays in Grid or Details; Enter or a double-click plays the clip over there. One decoder, one sound |
| Keys | The viewer forwards them to the library, so there is one set of shortcuts. S = second screen, C = compare |
| "2x2" | Read as comparing up to four shots at once. `bestGrid` picks the rows and columns that show them largest |
| One screen connected | An ordinary window, 60 % of the screen |

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src-tauri/src/second_screen.rs` (landed in nightly.16) | architecture | Opens, swaps, fills and closes; puts the library back; ends the mode when a screen is unplugged |
| `src/lib/second-screen.ts` (landed in nightly.16) | architecture | The messages between the two windows, typed; `bestGrid` |
| `src/lib/components/ViewerWindow.svelte` (new) | UX | Hosts `Loupe` or `CompareGrid`; name, position and marks shown for 2 s; Swap / Window / Close on mouse move; at most one item every 90 ms while an arrow key is held |
| `src/lib/components/CompareGrid.svelte` (new) | UX | 2 to 4 shots, one active; only the active video plays |
| `src/lib/components/SecondScreenBar.svelte` (new) | UX | The strip above the bottom bar |
| `src/routes/+page.svelte` | logic / UX | Button, S and C, `player` (one object for the keyboard and the controller, wherever the video is), menus, shortcuts guide |
| `src/routes/+layout.svelte` | architecture | The `viewer` window |
| `CLAUDE.md` | process | The repo is public, not private |

## Behaviour changes

- S and C had no meaning before.
- Shift+arrows extend the selection while the second screen is on (in Focus
  they still seek 5 s; comma and full stop seek in both).

## Risks / compat

- **Not tried on a Mac.** There full screen is animated and has its own Space,
  so Swap in particular may need a pause between leaving and entering it.
- With three screens, unplugging the viewer's leaves it to Windows to move it;
  the mode only ends by itself when one screen is left.
- The library asks where the viewer is every 2 s while the mode is on.

## Verification actually run

- On the two real monitors, in an isolated build with generated samples: open
  (first picture after 1.2 s in a debug build), a 3840 px preview on the Dell,
  swap both ways, window and back, close by key and by the window's X, quit with
  it open, library already on the big screen, 4K clip playing with 0 of 62
  frames dropped, scrubbing from the strip, compare 2x2.
- In the browser harness: play, scrub, keys and marks from either window,
  compare with photos, RAW and clips; `__sweep` empty at 2560x1300 (paper) and
  1280x720 with this tree; `npm run check` 0/0, `npm run build`.
- Not tested: physically unplugging a monitor, casting while the mode is on, a
  game controller, real RAW files.
