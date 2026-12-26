# Where FoxCull Stores Things

FoxCull does not import, copy, or modify originals during browsing/culling. It
reads media where it already lives and stores app-generated data separately.

## Per-Drive Library

On writable drives, FoxCull creates one library folder at the drive root:

```text
<drive root>/
  _FoxCull/
    catalog.sqlite
    thumbs/
    recycle/
```

- `catalog.sqlite` stores ratings, labels, flags, tags, events, trims, capture
  dates, and related-file metadata. Every user-facing row is keyed by the file's
  path **relative to the drive root**, which is what makes a drive's marks
  portable between machines — and what the integrity scan exists to protect when
  files are moved outside FoxCull:
  - `events` / `event_members` — named virtual collections spanning folders,
    plus the member chosen as each event's cover.
  - `missing` — rel-paths whose file was absent at the last scan. A *flag*, never
    a delete: the marks stay put so the entry can be relinked. Only the explicit
    "Forget" action removes them.
  - `cameras`: which camera took each file and when, read once from its header.
    A cache: it can be dropped and is read again.
  - `video_segments`: the parts marked in a video. `more` is JSON with what a part
    has besides its in and out: stars, reject, and the middle and zoom of its crop.
  - `clips`: which video a clip in `FoxCull Clips` was exported from, and from
    where to where. It only ties the two together in the library.
  - `removed`: every file deleted through FoxCull, for the list described below.
  - `apart`: files taken out of their stack for good. A moved file stays out.
  - `trash_marks`: the stars, labels, tags, events and cuts of files that are in
    the Trash, so that a restored file comes back as it was.
- `thumbs/` stores generated thumbnails, Focus previews, video posters, and
  Live Scrub assets.
- `recycle/` held the in-app Trash in old builds. It is now the visible folder
  `FoxCull Trash` at the drive's root.

The app hides `_FoxCull` from its folder tree and media grids. Current builds do
not adopt old pre-stable library folders; after one-time migration, `_FoxCull`
is the single source of truth.

## Read-Only Drives

If a drive root is not writable, FoxCull stores the library under app data:

- Windows: `%APPDATA%\com.foxcull.app\libraries\<drive-id>\`
- macOS: `~/Library/Application Support/com.foxcull.app/libraries/<drive-id>/`
- Linux: `~/.config/com.foxcull.app/libraries/<drive-id>/`

Ratings and culling still work there. Delete sweeps are disabled when the media
drive itself cannot be written.

The system drive usually lands here (`C:\` and a Mac's `/` are not writable by a
normal user). **External drives on macOS must not**: until 2026-09-27 the
frontend matched every path to the `/` entry first, so an SD card or SSD under
`/Volumes` got the Mac's app-data `root` library instead of its own `_FoxCull`
folder. Fixed by picking the most specific drive (`rootForDir` in `+page.svelte`).
Anything already cached under `libraries/root/` from that period is safe to
delete: it holds cache, and ratings only if you marked files while it was wrong.

## Portable Mode

The Windows portable build keeps app settings and default data beside the EXE
when a folder named `foxcull-data` sits next to `foxcull.exe`.

Older portable data folder names are not adopted by current builds.

## Pre-building And Cache Behavior

FoxCull uses cache in a few layers:

- Folder open automatically warms grid thumbnails (images only).
- Focus view prefetch keeps nearby full previews warm around the active item.
- Prepare this folder (Settings → Speed & storage, or the folder's
  right-click menu; the old toolbar Prepare button) explicitly builds full-size Focus previews, RAW previews and video
  posters for that folder.
- Live Scrub builds a small hover strip on demand the first time you linger on
  a video tile; the Focus view builds a denser filmstrip for its seek bar.
- The Reel window's beat board builds a frame strip per marked segment it
  shows (`r<hash>/` folders beside the other strips), removed with the clip.
  Both are extracted by keyframe seeks (a few seconds per clip, cancellable),
  never a full decode of the footage.

Scrub assets are deliberately tiny relative to the footage: the hover strip is
roughly 40–120 KB per clip and the Focus filmstrip roughly 0.3–1.2 MB — under
0.05% of a typical 4K clip's size. All cache entries (thumbs, posters, strips,
H.264 proxies) are removed when their source file is deleted or moved through
FoxCull.

The cache is safe to delete; FoxCull will regenerate it. Deleting cache only
costs time on the next browse/prepare pass.

Do not delete `catalog.sqlite` unless you intentionally want to lose that drive's
ratings, flags, tags, trims, and related-file state.

## Trash

With **In-app Trash**, rejected files are moved into:

```text
<drive>/FoxCull Trash/
```

Restore from the in-app Trash panel: a file goes back to its folder with its
stars, labels, tags, events and cuts. A restored file is no longer rejected,
unless Ctrl+Z undid the delete, which puts everything back as it was.
Emptying/purging Trash permanently deletes those files.

## The list of deleted files, for Google Photos

FoxCull notes every file it deletes in the table `removed` of that drive's
catalog. Settings → Files & catalog → "Save the list for Google Photos…" writes
it out, so that the same photos can be taken out of Google Photos later without
wiping it. FoxCull itself never talks to Google.

- **When.** A file is noted as it goes to the Trash; its bytes are read from
  there right after, in the background, and the rest at the next start if the
  app is closed. Nothing is purged before it has been read. Files sent to the
  Windows Recycle Bin are read before they go.
- **What is left out.** Files restored from the Trash, and files whose photo is
  still on the drive: the same bytes under any name, or the same shot (capture
  time to the second and camera, with the same name or the same millisecond).
  Someone who deletes Google's copy because the original is there keeps the
  photo, so it must not go from Google Photos either. A RAW and its JPEG count
  as one photo here: as long as one of them is kept, neither is listed. The whole
  drive is looked through for
  this at the moment of saving, folders excluded from scans too.
- **Format.** `{version: 1, made, drive, items: [...]}`, one item per file:

| Field | Meaning |
|---|---|
| `name`, `path` | file name, and where it was, from the drive's root |
| `sha1`, `sha1_hex` | SHA-1 of the bytes in standard base64 (Google's way) and in hex |
| `size` | bytes |
| `taken`, `taken_ms` | the clock on the wall when it was taken, readable and in milliseconds as if it were UTC. A photo carries that clock itself. A clip carries UTC, shown here in this computer's time zone, and some phones write the moment a recording ended |
| `width`, `height` | as shown, turned upright. For a RAW file, its built-in preview |
| `camera` | maker and model as recorded |

What a file doesn't say is `null`.
