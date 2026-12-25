# Skim, grab, export clips

## Intent

Hours of drone and pocket-camera footage, and little patience: run through a long
clip fast, take the good seconds in passing, give them stars, and get small files
for the phone or a reel. Nothing here cuts or deletes a source.

## What changed for the user

- **N skims**: 2×, pressed again 5×, 10×, then 2× again. Shift+N is one slower, Space or Esc stops
  on the picture you see. At the end it goes on with the next video at the same speed; one that
  can't be played is skipped, and a line says so. This replaces Glimpse (Ctrl+Space does the same).
  Settings: "Skim starts at".
- **M grabs 4 seconds** around what you see, playing or skimming. The part lights up on the strip.
  M inside a part makes it longer (by a second when it covers all of that already), Shift+M takes
  a second off its end, and its edges can be dragged. Settings: "M grabs", 1 to 15 seconds.
- **Every part has its own stars and reject.** After M, or a click on a part, a label shows "Part 2".
  While it is there, 1–5, `, X and U mean that part. It goes by itself after 6 seconds, or with Esc.
  Rejecting a part never touches its video. Rejected parts stay out of Export, Merge, Reel and Edit.
- **Export clips** (Ctrl+Shift+E with videos selected): the parts, or the whole video where there are
  none. *As filmed* at once and without loss, or *Vertical*, *4:5* and *Square* with a bright frame to
  drag per part. They go to `FoxCull Clips` on the same drive as `2026-10-12 DJI_0679 1.mp4`, never
  over an existing file, and show at once, stacked with their video. With photos and videos selected
  it asks which.
- **Moments** in the sidebar's Review list: only videos with grabbed parts, or parts from so many stars.
- **Delete rejected** deletes photos only. Rejected videos have a button of their own with their
  number and size.
- **Ctrl+Z takes back parts and moves.** A move goes back as one step, each file to the folder and the
  name it had, as a job with Stop. The other steps follow moved files.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/lib/skim.ts` | new | Which frames to show at 5× and 10×, and a clock that waits for the decoder |
| `src/lib/segments.ts` | rules | `grab`, `shorten`, `rateSeg`, `rejectSeg`, `kept` |
| `src/lib/components/Loupe.svelte`, `PartLabel.svelte` | look, keys | Skim, parts on the strip, the label |
| `src/lib/crop-frame.ts`, `components/CropFrame.svelte` | new | The frame to drag, for any window; takes Edit's `cropX`, `cropY`, `zoom` |
| `src/lib/clip-export.svelte.ts`, `components/ExportClips.svelte` | new | The export window |
| `src-tauri/src/clips.rs` | new | The export, names, and which clip belongs to which video |
| `src-tauri/src/catalog.rs` | table | `video_segments.more`: stars, reject and crop of a part |
| `src/lib/undo-follow.ts` | new | Undo steps follow moved files |
| `src/lib/moments.svelte.ts`, `components/MomentsFilter.svelte`, `DeleteRejected.svelte` | new | The filter, the two buttons |
| `src/lib/stacks.ts` | rules | A clip stacks with its video through `clip_of`; `ownFiles` |
| `src-tauri/src/commands.rs`, `src/routes/+page.svelte` | hooks | As little as possible |
| `scripts/check-moments.mjs` | checks | Runs in CI |

## Rules worth keeping

- **A decoder can't show every frame of 4K60 at 5×.** Above 2× only the frames that will be seen are
  decoded: a fixed number per group of pictures, evenly spread, and never one that no other frame needs.
- **A part stores the middle of its crop**, not Edit's 0–1 place in the room there is: that place means
  another spot as soon as the shape changes.
- **A new clip is added to the list, the folder isn't read again.** Reading it would start the video
  being watched from its beginning.
- **Undo waits for files on their way.** A mark written during a move lands on the old path.
- **A clip can finish after another drive was opened**: it is linked in the catalog of its own drive.
- `video_ranges` leaves out rejected parts; `MediaItem.ranges` has them all. New users take the first,
  or `kept()`.
