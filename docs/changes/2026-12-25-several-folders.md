# Several folders at once

Part of the library work for a big clean-up.

## Intent

A year of photos sits in one folder per device. Looking at two of them together (a phone
and Google's copies of it) meant opening the year, with everything else in it.

## What changed for the user

- **Ctrl+click** a folder in the sidebar to show it together with what's open, or to leave it
  out again. **Shift+click** takes every folder from the last one clicked to this one. The
  same choices are in a folder's right-click menu.
- They are one list: counts, filters, groups, events, undo, moves, exports, the keyboard and
  the second screen work on all of it. "Delete rejected" covers exactly the folders shown.
- A button in the toolbar says "3 folders" and lists them, to leave one out or keep only one.
- "Include subfolders" applies to all. A folder and its parent together show each file once.
- The photo you were on stays selected when a folder is added. The folders are open again
  after a restart, and after a visit to the Trash.
- Groups by folder say the parent too when two folders have the same name
  ("2022 / S23 Ultra").

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src-tauri/src/folders.rs` | new | which folders to walk, the one catalog query that covers them, missing files |
| `src-tauri/src/commands.rs` | logic | `list_folder_media` takes `also`, more folders of the same drive |
| `src/lib/folder-set.ts` | new | what a click leaves open; tested in `scripts/check-library.mjs` |
| `src/routes/+page.svelte` | logic, UI | `openDirs` beside `currentDir`, `pickFolder`, `openFolders`, the toolbar button |
| `src/lib/components/TreeNode.svelte` | UI | several rows can be the open one |
| `src/lib/settings.svelte.ts` | logic | `lastDirs` |

## Limits

- Folders of two drives can't be open together: each drive has its own catalog. A short
  message says so.
- Pasting needs one open folder, or the "Move here" of a folder's own menu.

## Verification

In the test app: 1,300 + 395 files shown as 1,695, a parent and its child counted once,
Shift+click ranges, moves inside and out of the open folders, delete and undo, a reject in a
folder that isn't open staying put, Trash and back, restart. With 20,000 files in four
folders the list was read in 0.12 to 0.26 s, and opening four together took no longer than
opening their parent. 1920x950 and 2560x1300, Graphite and Paper. Unit tests,
`npm run check` 0/0.
