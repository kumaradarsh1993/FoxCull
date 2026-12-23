# Exports that got stuck, and graphics card exports at the right size

Nightly `v1.5.2-nightly.24`. Found while testing nightly.23's exports on a GTX 1070.

## Intent

**An Edit export could stop partway and never finish.** Only since nightly.21, when Edit
got a real sound mix: the mix ended in endless silence that the next filter cut off, and
ffmpeg could spend forever making that silence while the picture waited. It needs several
clips with sound and the right timing, which is why nightly.21's own tests missed it.

Also: Edit gave the graphics card (NVENC) and the processor (x264) the same quality number,
which isn't the same quality; and a failed export said "Conversion failed!".

## What changed for the user

- Exports finish. **Update from .21, .22 or .23.**
- On an NVIDIA card, exports look as good as on the processor at the same setting, in files
  about the same size. They had been up to twice as big.
- When an export fails, the message names the cause, and no empty file is left behind.
- Quitting during an export stops it. It used to start over on the processor, with FoxCull
  already gone, and leave a half-written file.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src-tauri/src/commands.rs` | logic | `build_sound_filter`: silence of an exact length. `quality_args`: NVENC gets 22, 25, 28 and 31 for Best, High, Standard and Small (was 16, 18, 20, 24). `ffmpeg_reason` picks the line that names the cause, and Edit's ffmpeg prints errors only. A failed export's file is removed. Tests for both functions |
| `src-tauri/src/procs.rs` | logic | `quitting()`: a child stopped by Quit counts as cancelled, and one started after it is stopped at once |
| `scripts/check-ffmpeg.mjs`, `docs/changes/2026-12-24-ffmpeg-pin.md` | docs | The driver problem dates from July at the latest, not from December |

## Verification

**The stuck export.** The exact command of a nine-second film (three clips, a cover, a song),
run by itself at full size:

| | Stuck |
|---|---|
| As it was, NVENC / processor | 5 of 8 / 1 of 5; with an ffmpeg of July 2 of 5 |
| Without sound / without the added silence | 0 of 8 / 0 of 8 |
| As it was against the fix, taking turns, NVENC | 7 of 13 against 0 of 13 |

Then in the real app: ten exports in a row, all finished, 9.3 to 10.1 s. Quit at 30 % of an
eleventh: nothing left running and no file. With an ffmpeg that needs a newer driver: the
message names the driver, no file is left, and on "Graphics card if it can" the export falls
back to the processor and the log says why.

**Quality** (VMAF, 100 is identical, and Mbit/s; three real clips at 1080p):

| | Drone | Indoors | Night |
|---|---|---|---|
| x264 16 / NVENC 22 | 96.8, 23.6 / 97.2, 13.3 | 99.2, 20.0 / 99.4, 16.8 | 99.4, 53.1 / 99.5, 48.2 |
| x264 18 / NVENC 25 | 95.7, 15.5 / 95.8, 8.4 | 97.9, 14.4 / 98.1, 11.1 | 99.2, 39.6 / 99.4, 32.6 |
| x264 20 / NVENC 28 | 94.0, 9.8 / 93.8, 5.4 | 96.0, 10.3 / 95.5, 7.2 | 99.0, 29.2 / 99.3, 22.2 |
| x264 23 / NVENC 31 | 90.5, 5.0 / 90.4, 3.4 | 92.1, 6.0 / 91.7, 4.6 | 97.3, 18.2 / 98.2, 14.5 |

**Size and time** of the same nine-second film (under the export's own bitrate limit):

| | Processor | Card now | Card in .23 |
|---|---|---|---|
| High | 20.6 MB, 13.7 s | 22.8 MB, 8.8 s | 29.3 MB, 9.7 s |
| Standard | 15.0 MB, 14.0 s | 15.3 MB, 8.9 s | 29.3 MB, 9.3 s |
