# Deleting rejects stays in the folder being viewed

Nightly `v1.5.2-nightly.26`. Found while reviewing the culling flow.

## Intent

"Delete rejected" counted the rejects of the open folder and then deleted every reject
on the drive. The button now deletes what it counts.

## What changed for the user

- Holding "Delete rejected" removes the rejects of the folder you're in (with its
  subfolders when "Include subfolders" is on). Rejects in other folders stay.
- They still go to FoxCull's Trash or the Recycle Bin, as set in Settings.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/routes/+page.svelte` | logic | `executeDelete` takes the rejects from `items`, by the same rule as the count |
| `src/lib/api.ts` | logic | `listRejected` removed: a whole-drive list has no business behind this button |

## Risks and compatibility

- Clearing a whole drive's rejects at once now means opening its top folder with
  subfolders included, where the count shows them all.

## Verification

In the browser build with a stand-in backend: the button's count, and the files it asked
to delete, by number and folder. `npm run check` 0/0.
