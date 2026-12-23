# Exports use the graphics card again

Nightly `v1.5.2-nightly.23`. Found while testing Edit's exports on 2026-12-24.

## Intent

The installers bundled whatever ffmpeg was newest on the day they were built. Those
builds moved to NVENC 13.1, which needs NVIDIA driver 610 (the one of 20 July 2026
already did). GTX 900 and 1000 cards stop at 582, so on those every export fell back to
the processor. Nothing said so, in the app or in its log.

## What changed for the user

- On an NVIDIA card with driver 570 or newer, exports from Edit, Merge and Reel use the
  graphics card again.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `.github/workflows/release.yml` | process | Windows and Linux use one ffmpeg 8.1 build, by address and checksum. A "Check ffmpeg" step runs on all three platforms before the build |
| `scripts/check-ffmpeg.mjs` | process | New. Encoders, decoders and filters FoxCull uses; a short film made the way Edit makes one, with its frames counted; the NVIDIA driver NVENC insists on |
| `src-tauri/src/commands.rs` | logic | When the graphics card refuses an export, the reason goes in the log |

## Risks and compatibility

- ffmpeg goes from a December development build to the 8.1 release branch. The check
  covers every filter and encoder FoxCull names.
- The pinned build is October 2026's last. BtbN keeps a month's last build for two years
  and deletes the daily ones after two weeks, so never pin a daily one.
- macOS still takes the newest release from martin-riedl.de (it has no NVENC); it now
  has to pass the same check.

## Verification

- `check-ffmpeg.mjs` fails the ffmpeg in the installed app (December) and one from July,
  naming driver 610, as it should; everything else in it passes there.
- Both checksums equal the ones GitHub reports for the files.
- After the build: see the handover for the run on a GTX 1070.
