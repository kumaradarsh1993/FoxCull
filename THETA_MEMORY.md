# THETA MEMORY: FoxCull

The project from about 200 feet: turns, decisions, doubts. Append chapters; correct with a dated note; never rewrite.
The detailed story is `docs/PROJECT-LOG.md`, standing technical decisions are `docs/DECISIONS.md`, today's state is
`CLAUDE_CODE_HANDOVER.md`. **Read the two tables at the end before reopening a question.**

## 1. To July 2026: a culling tool first
- Built for one workflow: go through a shoot on an external drive quickly, keep the good ones, export a few clips.
- Every drive carries its own catalog, cache and Trash. Background work must never slow the foreground.
- Playback moved to a scrub engine inside the webview after two libmpv attempts failed for reasons Windows doesn't let us fix.

## 2. August 2026: speed, freezes, and marks that must not be lost
- "The app freezes" was four different faults over two weeks. Each fix was right and none was the last one.
- The catalog began to flag missing files instead of dropping them, and to follow moved files. Events became metadata, not
  folders. The Trash became a visible folder.
- Doubt left behind: thumbnails are keyed by full path, so another computer builds them again.

## 3. September and October 2026: a designed product, and more windows
- Merge, Reel and Edit left the library for windows of their own. Type, spacing and colours became one system.
- On Windows these windows froze for two months: a Tauri command that builds a window must be `async`. A Mac hides it.

## 4. 23 to 24-Dec-2026: a 4K screen, a second screen, and measuring
- The second screen is a viewer, not a second library. Edit was rebuilt as one line of clips.
- Exports had been using the processor for months because "latest" ffmpeg wanted a newer graphics driver. ffmpeg is pinned.
- A stuck export came from a sound filter with no end. It showed up only when the same export was run many times.

## 5. 25-Dec-2026: from culling to finishing
- The owner wants the whole path here: cull, develop, export, delete, with old RAWs turned into JPEGs and most RAWs let go.
- **RAWs looked washed out because we showed sensor data without the camera's colour.** The camera's rendering exists only in
  the JPEG inside the RAW, which is too compressed to be the final file (about quality 55, no date or camera details).
  Decision: decode the RAW ourselves, then match each photo's colour to its own embedded JPEG.
- Decision: Rust is the only place where a photo is developed. The preview and the export run the same code.
- Decision: a look is a colour table, so the same look works on photos and on video.
- Decision: his edits live in the catalog. The original is never written to.
- Reviewing the culling flow turned up the worst bug so far: "Delete rejected" counted one folder and deleted the drive's.
  **An action must take its files from the same list as the number on its button.**

## Questions the owner raised, and where each one stands (25-Dec-2026)

| Question | Answer so far | How sure | What would settle it |
|---|---|---|---|
| Why do RAWs look dull, and is there a copy with real colours? | See chapter 5 | High: about 400 files measured | |
| Is our RAW conversion as good as the camera's? | Average colour difference 1.5, worst 2.8 of 21 (about 2 is just visible) | High for one camera, unknown for others | Other cameras' files, and his eye |
| Is Auto as good as his own Lightroom edits? | Close in brightness and contrast on 100 of his pairs; his taste varies by photo | Medium | He goes through a real batch |
| Which filters are "high class" and not cheap? | 24 looks, checked on eight very different photos including skin | A matter of taste | His pick; drop what he never uses |
| Should Edit be its own window or a mode? | Its own window, on the larger screen, with the library beside it | Medium | A week of use on one and on two screens |
| Do films survive a crash? | Yes in a forced close | High for that case | Power loss, drive pulled out |
| Can copies from Google Photos be told apart? | By folder and by the export's own traces | Medium: files moved out of their folder can be missed | A count against the import list |
| Which face model is best today? | Being measured on his own named photos, not taken from a chart | Open | The benchmark's table |
| Can faces run for days around gaming? | Designed to pause and continue | **Untested** | One long run |
| Can Google Photos be cleaned from here? | Yes, by the file's fingerprint (158 of 160 matched) | High for finding, medium in bulk | Small batches first |
| Is there a stuck process, and how do I stop it? | One activity panel exists; it is getting a second look | Open | Failure tests: drive pulled, disk full, app closed |
| Does all this work on a Mac? | It builds and is signed | **Not tried by hand since October** | His MacBook |

## Assumptions that turned out wrong

| We believed | Actually |
|---|---|
| The JPEG inside a RAW is as good as the camera's own | Same colours, far more compression |
| The freeze has one cause | Four, over two weeks |
| "Latest" is the safe version of a tool | It dropped support for the graphics driver, silently |
| It passed once, so it works | A timing fault needs ten runs at full size |
| No error in the log means it worked | Wrongly named arguments failed silently for months |
| It works on a Mac, so it works | Window creation froze only on Windows |
| The count on a button describes what it does | It described the folder; the action took the drive |
| The repository is private | It is public: no personal details, stage files by name |
