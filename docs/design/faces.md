# People: finding faces on the computer itself

*December 2026. How FoxCull finds out who is in a photo or a video, why it uses the models it
uses, where everything is kept, and what the background work may and may not do.*

## What it has to do

- Photos **and** videos, tens of thousands of them, on an ordinary gaming laptop.
- Everything on the computer: no photo, face or name leaves it.
- Learn from names that exist already (Google Photos' export), instead of starting from nothing.
- **A wrong name is worse than a missing one.** Whatever isn't certain becomes a question,
  "Is this …?", never a name.
- Never in the way: not of FoxCull, not of a game, not of an export.
- Never write into a photo.

## The models, by measurement

Four recognition networks were run on the same 9,702 faces from 4,129 photos of a real family
library with Google's names beside them, split by day so that no occasion is on both sides,
with seven people left out on purpose to play strangers.

| Recognition network | Closest person is right (653 photos of one named person) | Named at 0.42 / lead 0.08 | Listed names found in group photos | Small faces, 16 / 24 px | One face on a GTX 1070 | Download |
|---|---|---|---|---|---|---|
| **InsightFace buffalo_l, R50** (used) | 650 | 640, 0 wrong | 95.9 % | 99 / 100 % | **3.6 ms** | **160 MB** |
| InsightFace antelopev2, R100 | 650 | 641, 0 wrong | 95.5 % | 98 / 100 % | 4.7 ms | 260 MB |
| LVFace-B (ByteDance, a vision transformer) | 649 | 625, 0 wrong | 94.8 % | 98 / 100 % | 9.2 ms | 456 MB |
| AuraFace (fal, free for commercial use) | speed only | | | | 4.7 ms | 261 MB |

"Named" uses the same bar for all of them, chosen for the R50; "names found in group photos" sets
each network's own bar so that 95 % of its names are on Google's list. **On this library the
bigger and newer networks are no better**: they differ by one photo in 653, which is noise. So
the smallest and fastest one is used. AuraFace is the one to go to if FoxCull
ever needs a licence that allows more; its accuracy was not measured.

Also measured with the R50:

- On 801 whole photos of the test days (3,062 faces) it gave 1,276 names. 1,109 are on Google's
  list, 165 are not but both other networks agree with them, 2 nobody confirms. It found 96.7 %
  of the people Google lists.
- The finished program on a photo archive, first 28,000 files: 3,739 photos that Google has names
  for and that never taught anything. 5,537 of 5,822 listed people were named (95.1 %), 139 more
  became questions, 52 are in photos without a face to be seen. 323 names are not on Google's
  list. Of 60 of those, looked at one by one: none clearly wrong, about 3 doubtful, about 6 too
  dark or blurred to say. Of 60 random names out of all: none clearly wrong, about 3 can't be told.
  (Looked at by the program's author, not by somebody who knows the people.)
- 60 videos of the same kind, chosen by chance: 115 of 129 listed people named (89 %), 11 of the
  other 14 became questions. 19 names are not on Google's list: none clearly wrong, about 3
  doubtful, about 3 too blurred to say.
- Four members of one family, who look alike: 1 of 422 faces closest to the wrong one.
- Pictures to learn from that are eight or more years older or younger: 115 of 115 right.
- Faces made smaller on purpose, share still named: 12 px 17 %, 16 px 65 %, 20 px 86 %, 24 px
  95 %, 32 px 98 %. No wrong name at any size.

| Detector | Faces of 24 px and more found, picture at 640 / 1280 px | Smaller ones |
|---|---|---|
| **SCRFD-10G** (used) | 96.8 / **98.6 %** | 9–57 / 97–99 % |
| SCRFD of raccoon_l | 95.5 / 98.1 % | |
| YuNet (OpenCV) | 91.5 / 96.2 % | |

Photos are searched at 1280 px, video frames at 640 px.

It runs on **ONNX Runtime**: through DirectML on Windows (any graphics card), Core ML on a Mac,
and the processor everywhere else. DirectML needs networks with fixed sizes, so the open sizes
are filled in when a network is opened (`engine.rs`).

## From a face to a name (`assign.rs`)

Every face becomes 512 numbers (`embedding`); two faces are as alike as their numbers point the
same way, from 0 to 1. A face is compared with each person's known faces: the mean of its five
closest, and the person's average, half and half.

| | |
|---|---|
| Named | 0.42 or more, **and** 0.08 more than the next person. A poor picture needs more. One name once per photo. |
| Asked | 0.28 or more; or 0.15 when Google lists that name for this very file. Also: Google names one person, the photo has one face, and they don't match. |
| Grouped | Strangers that are 0.50 alike (99.8 % of such pairs were one person). |
| Said | By the owner. Never changed by the program. |

An answer teaches: it becomes one of the person's known faces, a "no" is remembered for good,
and a few seconds after the last answer all names, questions and groups are worked out again.
Only good pictures teach (`TEACH_QUALITY`, `TEACH_SAID`): a "yes" to a smudge names that face and
teaches nothing.

**Google's export** (`takeout.rs`, `learn.rs`) says who is in a photo, not which face it is.
A photo with one name and one face is the start; the rest is worked out from those. Google's
names have mistakes too: of 1,630 photos with one name, 3 clearly show somebody else and 16
nobody that was taught.

## Videos (`look.rs`)

Frames are taken at the clip's key frames, about one a second (every two seconds in clips over
ten minutes, every four over half an hour), and faces are followed from frame to frame. One face is kept for each track: the best one, with the times it can be seen.
A video of an hour costs a handful of rows.

## Where it is kept

| What | Where | Why |
|---|---|---|
| Networks and runtime (191 MB to download on Windows) | the app's own data folder, `faces/` | the same for every drive |
| Faces, names, answers | **`_FoxCull/faces.sqlite` on the drive the photos are on** | it is about those files; it goes with the drive to another computer, like the catalog |
| Cut-out faces for the screen | `_FoxCull/thumbs/faces/` | part of the preview cache, made again when missing |

A database of its own, not tables in the catalog: it can be deleted with one button, it is large
(about 1 KB a face), and a mistake in it can't touch the ratings. It only exists once People was
turned on for the drive.

Files are known by their path from the drive's root, size and time, so the drive letter doesn't
matter. A file that disappears keeps its faces, hidden, in case it comes back. FoxCull's own
moves, renames, copies to another drive and "locate" take the faces along. A RAW and its JPEG
are looked at once.

**An index made elsewhere** can be taken over: Settings → People → "Use an index I have…", or
copy it to `<drive>/_FoxCull/faces.sqlite` while FoxCull is closed, then turn People on. Files
are not looked at again.

## The background work (`job.rs`, `presence.rs`, `cmds.rs`)

One thread, one job at a time: the folder open in FoxCull first, photos before videos.

- **Only when nobody is at the computer**, by default: it starts after two minutes without mouse
  or keyboard. Switched off, it works beside other programs, and pauses while FoxCull itself is
  being used.
- Always waits for: battery power, a program that fills the screen, a FoxCull export, and other
  programs that take half the graphics card or more for ten seconds (a game). Two screens, a
  browser and a film were measured at 13 to 29 %: they don't stop it.
- It asks the system for background priority, for the processor and the disk.
- Held for 45 seconds, it lets go of the graphics card's memory altogether.
- Every file is saved when it is done. Closing FoxCull, a crash or a power cut costs one file.
- An unplugged drive is let go of and looked for every few seconds.
- A file that can't be read is tried again later, a few times, and then left alone.
- The whole drive is walked for new files once a day (skipping Google exports: they hold second
  copies).

## Licences

| Part | Licence | |
|---|---|---|
| InsightFace buffalo_l (detector and recogniser) | **non-commercial research only** | never in the installer, this repository or a mirror; fetched from InsightFace's own release page after a click below that notice |
| ONNX Runtime | MIT | fetched from NuGet or GitHub |
| DirectML | Microsoft's redistributable terms | fetched from NuGet |

Every file is checked against a SHA-256 written in `models.rs`. Of buffalo_l's 289 MB only the
two files needed are fetched.

## Testing it

- `assign`, `geom`, `takeout`, `models`, `store`, `presence` and `source` have unit tests that
  need no window.
- `examples/faces_index.rs` runs the same job without the app, for a long first run or a
  measurement.
- In a plain browser (`npm run dev`) `src/lib/dev/mock-faces.ts` plays a made-up set of people.
