# 2026-12-25 — You stay on your photo while culling

**Intent:** a culling pass walked through on real folders: filter, step, reject,
review, delete, undo. Each place where the app lost the photo he was on, or did
something out of sight, is fixed here.

## What changed for the user

| Before | Now |
|---|---|
| Turning a filter on or off, sorting or grouping put you on another photo: the page kept the *number* and the list was another one | You stay on the photo. If the filter hides it, you're on the next one it shows |
| After deleting, you landed as many photos further on as there were rejects before you | You stay on the photo, or on the next one left |
| Deleting from the Rejected view left an empty screen with the filter still on | The filter goes off and you're back where the culling was |
| The rejects stayed on screen until the folder had been read again | They leave at once |
| Ctrl+Z changed a photo you weren't looking at | It goes to that photo |
| Ctrl+Z for a mark made in another folder said "Undid" and did nothing | It is undone, and the message names the folder. If the file is gone, it says so |
| With 20,000 files open, X took a tenth of a second | 14 ms |
| X on a folded stack marked the file on top only, and nothing showed that | It marks the whole stack (see `2026-12-25-stacks.md`) |

## Modules touched

| Where | Kind | What |
|---|---|---|
| `src/lib/place.ts` | new | `follow`: where a photo is in a changed list, or the next one left |
| `src/routes/+page.svelte` | logic | `spot` and an `$effect.pre` on the list; `openFolder`, `executeDelete`, `applySnaps` |
| `src/lib/tally.svelte.ts` | new | Counts in groups of 400, so a mark recounts one group |
| `src/lib/dev/mock-ipc.ts` | dev | Deleting and undoing it work in the browser |
| `scripts/check-library.mjs` | checks | Nine cases for `follow` |

## Rules worth keeping

- **A folder just opened stays at its top** until somebody moves. Capture times
  come in a moment later and sort it again; following the first photo would throw
  you into the middle.
- **Capture times never scroll the page.** Only a list that got longer or shorter
  does.
- **A photo asked for by name wins** (the original of a copy, the last one of the
  previous session).

## Limits

- The rules for the selection came a day later and replaced `spot`:
  `2026-12-26-right-photo.md`.
- Moving files to another folder is still not undone by Ctrl+Z.
