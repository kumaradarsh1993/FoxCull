# Develop: how photos are developed, looked at and exported

**Status:** the engine, its commands and the export are built (2026-12-25). The panel
comes next and is written against section 2.

**Why it exists.** Thousands of old RAWs take up space that a good JPEG would not. Most
should become a JPEG and go; a few stay. So: select a folder, let Auto do a careful
person's first pass, step through and adjust, export the lot, reject the RAWs. The same
sliders and looks work on JPEGs, and the looks on videos.

**Why RAWs looked washed out.** They don't have to. A RAW holds plain sensor values; the
contrast and colour people know are added by the camera when it makes its JPEG, and every
camera stores such a JPEG inside the RAW. FoxCull has always shown that one. Software that
shows the bare sensor values instead looks flat. When FoxCull now reads the sensor data
itself, it fits its colours to the camera's own JPEG first, so an untouched RAW looks as it
did on the camera, with more detail and with the highlights the JPEG had cut off.

---

## 1. The parts

| File (`src-tauri/src/`) | What it does | Knows about |
|---|---|---|
| `color.rs` | colour maths (OkLab, curves, gamut) | nothing |
| `develop.rs` | `Develop` (the settings), `Picture`, `render`, noise, video tables | pixels only |
| `looks.rs` | the 24 looks, as numbers | nothing |
| `auto.rs` | picks the sliders for a photo | the engine |
| `raw_decode.rs` | sensor data to a `Picture`, colours matched to the camera's JPEG | files |
| `icc.rs` | reads phone and camera colour profiles (Display P3, Adobe RGB) | nothing |
| `frame.rs` (and `src/lib/frame.ts`) | quarter turns, straightening, crop | pixels only |
| `photo.rs` | opens any photo as a `Picture` | all of the above |
| `developed.rs` | which photos have settings, in memory, for the thumbnails | the catalog fills it |
| `develop_cmds.rs` | the commands in section 2 | the app |
| `photo_export.rs`, `exif_write.rs` | JPEG export and its EXIF | the app |

The order inside `render`: local light (highlights, shadows, clarity, dehaze) → one curve
per channel in linear light (exposure, white balance, the highlight shoulder) → one
33 x 33 x 33 table (contrast, whites, blacks, saturation, vibrance, the look) →
sharpening, vignette, grain, dithering. Every radius is a fraction of the picture, so a
1600 px preview and the 6000 px export show the same thing.

**The frame comes before all of it.** Turning, straightening and cropping make a new
`Picture`, and `render` gets that. So a vignette sits in the corners of the crop, Auto
measures only what is kept, and the preview, tiles, second screen and export can't differ.
The order is: quarter turns, then the photo is tilted around its middle inside a window as
large as itself, then the crop box, which lies straight in that window. A box that would
show an empty corner is made smaller around its own middle; the box that was drawn is what
is saved, so tilting back gives it back. A photo that is half cut away is read twice as
large, so a crop is as sharp as the whole. Tilting uses a cubic curve between pixels; turns
and plain crops are the very same pixels.

**A photo with no settings costs nothing extra**: `developed::of` looks in an empty map.

---

## 2. The commands (the contract for the UI)

Typed wrappers are in `src/lib/api.ts` (section "Develop and photo export"), types in
`src/lib/types.ts`, and the browser-only mock answers all of them
(`src/lib/dev/mock-develop.ts`). Paths are absolute, as everywhere. Every command that does
work runs off the main thread. Errors are strings that can be shown.

### Settings

```ts
interface Develop {            // every field optional; a missing one does nothing
  v?: number;                  // engine version, filled in by the backend
  look?: string | null;        // id from looksList
  amount?: number;             // of the look, 0..1, default 1
  exposure?: number;           // stops, -5..5
  contrast?, highlights?, shadows?, whites?, blacks?,
  temp?, tint?, vibrance?, saturation?, clarity?, dehaze?, vignette?: number;  // -100..100
  sharpen?, noise?, grain?: number;                                            // 0..100
  auto?: boolean;              // set by developAuto. For the screen only: it changes no pixel,
                               // doesn't count as a setting, and isn't part of the cache name.
                               // Send it back without it once a light or colour slider moves
  frame?: {                    // turned, straightened, cropped; left out for the whole photo
    turn?: number;             // quarter turns to the right, 0..3
    angle?: number;            // degrees to the right, -45..45
    crop?: [x, y, w, h];       // fractions of the turned photo
    ratio?: string;            // the shape the box is held to in the panel; changes no pixel
  };
}
```

Plus is brighter, warmer (`temp`), more magenta (`tint`), lighter corners (`vignette`).
Out-of-range values are brought back in. All zero and no look counts as no settings.
`developSet` writes exactly what it is given: copying settings to another photo should leave
that photo's own `frame` in place (`develop-session.svelte.ts` does, unless "Copy with crop"
was used).

| Wrapper | Command | Arguments | Returns |
|---|---|---|---|
| `developGet(paths)` | `develop_get` | `{ paths: string[] }` | `Record<path, Develop>`, only those that have settings. From memory: call it for a whole folder |
| `developSet(paths, develop)` | `develop_set` | `{ paths, develop: Develop \| null }` | nothing. Same settings for all of `paths` (that is "paste to selected"); `null` resets. Emits `develop-changed` |
| `developAuto(paths, job)` | `develop_auto` | `{ paths, job: string }` | `{ done, failed: {path, reason}[], cancelled }`. Three photos at a time, each saved when ready. Replaces the light and colour sliders; keeps `look`, `amount`, `vignette`, `grain`, `sharpen`, `noise`, `frame`. Videos are ignored |

Event **`develop-changed`** `{ paths: string[], develop: Develop | null }` goes to every
window after each save (once per photo during Auto). `developVersion(path)` in
`src/lib/develop.svelte.ts` counts them; tiles, Focus and Compare already use it and
refresh by themselves.

A job id (`job`) is any string the UI picks, one per running job. Progress arrives as the
usual `activity` events (`done`/`total` photos, `detail` = file name), and
`api.cancelJob(job)` stops it after the photos in hand; what is finished stays.

### Live preview

| Wrapper | Command | Arguments | Returns |
|---|---|---|---|
| `developOpen(path, edge, develop?, lane?)` | `develop_open` | `{ path, edge: number, develop?: Develop \| null, lane?: string }` | `{ width, height, fullEdge, raw, note }`, the sizes being the whole photo's. Reads the photo so that the first preview is instant; give the settings it will be shown with, because a cropped photo is read larger. Call it for the photo being opened, then for the next one, in a lane of its own. Fails with `"stale"` when a newer one in the same lane overtook it |
| `developPreview(path, develop, edge, lane?, draft?)` | `develop_preview` | `{ path, develop: Develop \| null, edge, lane?: string, draft?: boolean }` | bytes: width and height (u32, low byte first), then a JPEG. The wrapper gives `{ width, height, image: ImageBitmap }`: `ctx.drawImage(p.image, 0, 0)`, then `p.image.close()`. Or `null` when a newer request overtook this one |

- `edge` is the long side of what comes back (after the crop) in pixels, `0` for every pixel (the 100 % view). The picture can
  come back smaller: never larger than the photo, and from a RAW at most half the sensor's
  width unless `edge` is 0. Use one `edge` per photo while it is open: each is read separately.
- **Newest wins.** Send a request on every slider move without waiting; the older ones answer
  `"stale"` (`null` from the wrapper) at their next step. Each `lane` is separate: use
  `"main"` for the picture and another name for a before/after beside it.
- **`draft: true` while a slider is moving**: the same picture at about half the size (never
  under 1,000 px), from the photo that is already open. Stretch it over the sharp picture on
  screen and ask for the sharp one again when the settings have stood still for a moment
  (`DevelopStage.svelte`: 140 ms). One click should ask for the sharp one straight away.
- **Leafing.** Reading a RAW takes 0.35-0.7 s of every core, so at most two are read at a
  time, and one that is still waiting when a newer photo is asked for in its lane is dropped.
  The panel asks for a photo only when it has been in front for 0.22 s, or straight away when
  the last page was turned more than 0.35 s ago. The sets of look thumbnails are made one at
  a time, after the photo. Before this, every photo passed by was read to the end, and the
  last one of forty had to wait for all of them.
- `develop: null` is the photo as it came: the "before".
- `note` says in words why a RAW is shown from the camera's JPEG (its format can't be read).
  Highlights can't come back then. `raw: false` for a JPEG.

**Where the time goes** for one picture, photo already open, on a busy 12-thread laptop
(measured in the app, the answer and the decoding of its JPEG in the window):

| Size | Sharp | `draft` |
|---|---|---|
| 1600 px, light and colour only | 104 ms | 56 ms |
| 1600 px, with a look and shadows | 120 ms | 69 ms |
| 2400 px, light and colour only | 225 ms | 47 ms |
| 2400 px, with a look and shadows | 252 ms | 75 ms |

The engine itself needs 25-30 ms at 1600 px on an idle machine. Measured one by one on a fully
loaded one: an empty call 4 ms, handing over 1.15 MB 38 ms, decoding a 1600 px picture in the
window 31 ms; the rest is making the JPEG (4:4:4 colour at quality 93, a draft 4:2:0 at 88).
Pictures travel as JPEGs because raw pixels cross the bridge at only about 50 MB a second:
5.8 MB took 119 ms before anything was developed.

**Kept in memory:** the last 4 photos opened, of which at most one at `edge` 0 (24 MP: 145 MB;
a 1600 px one: 10 MB), and for each up to three pictures made from it: half
the size for a drag, and with its noise removed. A changed file is
read again.

### Looks

| Wrapper | Command | Arguments | Returns |
|---|---|---|---|
| `looksList()` | `looks_list` | none | `{ id, name, group, note }[]` in the order to show them; groups are contiguous |
| `lookStrip(path, edge, develop?, lane?)` | `look_strip` | `{ path, edge, develop?: Develop \| null, lane?: string }` | bytes: count, width, height (u32), then that many RGBA pictures in `looksList` order, each at full strength on top of `develop`. The wrapper gives an array of `{ width, height, data }`. Newest wins here too (`"stale"`) |
| `lookLut(develop)` | `look_lut` | `{ develop }` | 143,748 bytes: a 33 x 33 x 33 RGBA table, red fastest, then green, then blue |
| `lookCube(develop)` | `look_cube` | `{ develop }` | the same as the text of a `.cube` file, for ffmpeg's `lut3d` |

The tables carry what depends on colour alone: exposure, white balance, contrast, whites,
blacks, saturation, vibrance and the look. Highlights, shadows, clarity, dehaze, vignette,
sharpening, noise and grain need the picture around a pixel and are not in them.

### Export

| Wrapper | Command | Arguments | Returns |
|---|---|---|---|
| `exportPhotos(paths, options, job)` | `export_photos` | `{ paths, options, job }` | `{ made: {from, to}[], copied, fromPreview: {path, reason}[], rejected: path[], failed: {path, reason}[], skipped, cancelled, bytes, originalBytes }` |
| `exportPhotosEstimate(paths, options)` | `export_photos_estimate` | `{ paths, options }` | `{ photos, bytes, originalBytes }`. Really makes up to three of the photos in memory, so it takes 1-6 s: ask when the options have stood still for a moment |

```ts
interface PhotoExportOptions {          // all optional
  place?: "beside" | "subfolder" | "folder";   // default "beside"
  folder?: string | null;      // the subfolder's name, or the folder's full path
  maxEdge?: number | null;     // long side at most; null (default) = full size
  quality?: "high" | "standard" | "small";     // default "high"
  sharpen?: boolean;           // default true; only acts when the photo gets smaller
  keepLocation?: boolean;      // default true
  copyMarks?: boolean;         // default true: rating, colour, flag, tags, events
  rejectOriginals?: boolean;   // default false
}
```

- High = JPEG 95 with full colour (4:4:4), Standard = 88, Small = 80 (both 4:2:0).
- The settings saved for each photo are applied. There is no way to pass others: save first.
- A JPEG (or PNG, WebP, GIF) without settings, at full size, is **copied untouched**. HEIC,
  TIFF and BMP become JPEGs.
- **Nothing is ever overwritten**: `name.jpg`, then `name (2).jpg`.
- Each file is written as `.part`, renamed when complete, and only counts (and only then is a
  RAW marked rejected) after the finished JPEG was decoded and its size checked.
- `rejectOriginals` clears the flag on the new file, so a RAW that was already rejected
  doesn't take its JPEG with it.
- An export and Auto for many keep the drive, catalog and settings they began with, whatever
  is opened meanwhile. `rejectOriginals` marks only RAWs whose own data was read.
- `keepLocation: false` leaves out everything after the main picture but an HDR gain map
  (`exif_write::without_location`; decided in `docs/changes/2026-12-26-right-photo.md`).
- `fromPreview` lists RAWs exported from the camera's JPEG because their own data couldn't be
  read. **Tell the user before those RAWs are deleted.**
- EXIF: date with time zone, camera, lens, exposure, GPS, description, author, copyright.
  Orientation is 1 and the pixels are upright. Older Nikons keep lens and time zone in their
  private notes; both are written out as ordinary tags. The private notes, and the preview of
  the unedited photo, are left out. The file's modified time is the moment the photo was taken.
- Colours are sRGB, said both in the EXIF and by a small profile in the file.

---

## 3. What is cached on disk

Developed tiles and Focus previews: `<hash>-<settings>.jpg` beside the plain `<hash>.jpg`, so
an old edit can never be shown and undoing one is instant. `docs/design/precache-policy.md`
has the rules. Settings are in the catalog, table `develops(rel, json, updated)`, and follow
the file through moves, renames, copies, relinking and deletion like its trims do.

---

## 4. RAW files

Read by `rawler` (the library behind dnglab): NEF, DNG, CR2, CR3, ARW, RAF, RW2, ORF, PEF,
SRW by its own account; tried here on Nikon D3200, D5200, D5300, DNGs from a Galaxy S23 Ultra
and an Osmo Pocket 3, and HDR and panorama DNGs made by Lightroom. What it can't read, such as
Nikon's "high efficiency" NEFs (Z8, Z6 III), falls back to the camera's JPEG with a note.

It can also read a file wrongly without noticing: one kind of S23 DNG (12-bit, compressed
without loss) comes out as noise. So every picture is compared with the camera's own, and one
that is far off (`STRANGE` in `raw_decode.rs`) is thrown away in favour of the camera's JPEG,
with a note. Google Photos hands some phone DNGs back as plain JPEGs under their old name;
those are opened as the JPEGs they are.

Demosaicing is our own (Menon's method with the two directions blended), as is the estimate
for blown highlights. Then the camera match: a matrix, one tone curve and a small table of
corrections, fitted to the full-size JPEG in the same file. Measured over 21 NEFs (D5200,
D5300, D3200): mean colour difference (ΔE2000) 1.5 at 400 px and 2.0 at 800 px; the worst
single photo 2.8 and 3.5. What remains is the camera's local lightening of shadows (Active
D-Lighting), which one curve can't copy.

---

## 5. Auto

It renders a small copy, measures it, moves the sliders and looks again, five times. The
targets come from a hundred photos with a hand-edited version beside them:

| Middle of 100 photos | From the camera | Auto | Edited by hand |
|---|---|---|---|
| Darkest 1 % (0..1) | 0.074 | 0.045 | 0.038 |
| Middle tone | 0.419 | 0.444 | 0.440 |
| Lightest 1 % | 0.869 | 0.887 | 0.887 |
| Strength of colour | 0.037 | 0.046 | 0.045 |

Night stays night, candle light and sunsets stay warm, mist stays light, silhouettes stay
silhouettes. Lit faces are never pushed towards white.

---

## 6. The looks

| Group | Looks (id) |
|---|---|
| Natural | Clean (`clean`), Vivid (`vivid`), Airy (`airy`), Golden hour (`golden`), Earthy (`earth`) |
| Film | Portrait film (`portrait-film`), Slide film (`slide-film`), Soft chrome (`soft-chrome`), Lush film (`lush-film`), Faded film (`faded-film`), Old print (`old-print`) |
| Cinema | Teal and orange (`teal-orange`), Cold steel (`steel`), Moody forest (`moody-green`), Neon night (`neon`), Blue dusk (`blue-dusk`), Desert (`desert`) |
| Social | Peach glow (`peach`), Coffee shop (`cafe`), Pop (`pop`), Pastel (`pastel`) |
| Black & white | Classic (`mono`), Dramatic (`mono-bold`), Warm matte (`mono-soft`) |

**To add one:** copy an entry of `LOOKS` in `looks.rs`, give it a new `id` (it is stored in
catalogs: never rename or reuse one) and keep its group together. The tests check that tones
stay smooth, that skin keeps its hue (18° at most, 26° for Neon night) and its strength of
colour (half to one and a half times), and that ids are unique. Then look at it on people, sky, greens and night before keeping it: call
`look_strip` on four such photos and compare with its neighbours in the group. Two looks that
can't be told apart at tile size are one look too many.

**The Edit window's older looks** (`src/lib/edit/looks.ts`, mirrored in `commands.rs`) are
unchanged. When it moves over to these tables: Warm Portrait → `portrait-film`, Soft Skin →
`peach`, Golden Hour → `golden`, Vivid → `vivid`, Orange & Teal and Teal & Orange →
`teal-orange`, Mono → `mono`, Noir → `mono-bold`, The Batman → `steel`, Moody Film →
`moody-green`, Osmo Clean → `clean`. De-Log Boost is a correction, not a look: it has no
counterpart.

---

## 7. The looks on videos

`look_cube` (for ffmpeg) and `look_lut` (for the preview) hold the same table. **It expects
what a photo is: sRGB colours at full range, red, green and blue.** A video isn't that yet, so
its colours have to be brought there first, and back afterwards.

### Export: before and after `lut3d`

```
scale=in_color_matrix=bt709:in_range=tv:out_range=pc,format=gbrp10le,
lut3d=file=look.cube:interp=tetrahedral,
scale=out_color_matrix=bt709:out_range=tv,format=yuv420p
```

with `-color_range tv -colorspace bt709 -color_primaries bt709 -color_trc bt709` on the output.

| Footage | What changes |
|---|---|
| Ordinary video, 8 or 10 bit (the drone, the Osmo, the phone's normal mode) | Nothing: the chain above. Ten bits stay ten bits through the look |
| Full-range video (Nikon's 10-bit files say `pc`) | `in_range=pc`. Said wrongly, blacks and whites are cut |
| HDR (`smpte2084` from the phone, `arib-std-b67` from others) | `TONEMAP_CHAIN` (commands.rs) first, ending in `format=yuv420p10le`, then the chain above |
| Untagged video (some older H.264) | Say `bt709` and `tv`: ffmpeg otherwise takes it for old standard-definition colour |
| Flat footage (D-Log M, N-Log) | Its own correction table first, then the look. **Nothing in the file says that it is flat**: the tags are the same as for ordinary video. So this has to be a choice per clip ("Flat footage"), not a guess. Nikon publishes N-Log's curve; DJI doesn't publish D-Log M's, only a `.cube` of its own |

Order in the Edit window's filter chain: HDR to ordinary, crop and scale, then the look, then
sharpening. The path of the `.cube` needs ffmpeg's escaping on Windows (`C\:/...`); writing it
into the export's own folder and running ffmpeg there avoids that.

A clip's own sliders go into the same table (`look_cube` takes a whole `Develop`), as long as
they are of the kind that depends on colour alone (section 2, "Looks").

### Preview: WebGL

A `<video>` as a texture, the table as a 3D texture, one triangle:

- **`crossorigin="anonymous"` on the `<video>`, set before `src`.** Without it the browser
  refuses to hand the picture over ("contains cross-origin data").
- `UNPACK_COLORSPACE_CONVERSION_WEBGL` = `NONE`. The browser has already turned the video into
  full-range red, green and blue.
- The table: `texImage3D(TEXTURE_3D, 0, RGBA8, 33, 33, 33, 0, RGBA, UNSIGNED_BYTE, bytes)`,
  `LINEAR`, `CLAMP_TO_EDGE`, looked up at `(colour * 32.0 + 0.5) / 33.0`.
- One frame costs about 1 ms (4K included, GTX 1070), so it can follow playback.
- The strength slider: ask for a new table (30 ms). `mix(colour, looked, amount)` in the shader
  is only close to the engine's `amount`, and only while the table holds nothing but the look.

### Tested (one frame each of five real clips, difference as mean ΔE2000)

| | Teal and orange | Golden hour + 4 sliders | Classic |
|---|---|---|---|
| Drone, 8 bit | 2.2 | 2.0 | 0.6 |
| Phone, 8 bit | 1.1 | 1.1 | 0.4 |
| Osmo, 10 bit | 1.2 | 1.2 | 0.3 |
| Nikon, 10 bit, full range | 1.4 | 1.2 | 0.3 |
| Phone, HDR (PQ) | 1.2 | 1.2 | 0.4 |

That is ffmpeg's finished H.264 file against the engine on the same frame. Nearly all of it is
the video's own compression and half-size colour: the drone clip without any look differs by
1.4, and the table against the engine on the same pixels by 0.3.

The WebGL preview against the engine: ordinary clips 0.9-2.0 (areas of the picture, since the
browser may show a neighbouring frame).

**HDR clips look different while playing.** The browser has its own way of showing HDR on an
ordinary screen: darker and greyer than the export (lightness 50 against 58, strength of
colour 2 against 6, ΔE 8.7). That was so before the looks too. To make the preview honest,
play such a clip from a proxy made with `TONEMAP_CHAIN`; `ensure_proxy` in video.rs doesn't use
it yet.

**Not tested:** HLG (no such clip was found), D-Log M and N-Log with their own tables.

---

## 8. Licences

`rawler` is LGPL-2.1. It is used unchanged from crates.io, and this repository is public, so
anyone can rebuild the app against another version of it, which is what the licence asks for.
It panics on some damaged files, so the release profile unwinds instead of aborting: a bad
photo is reported and the rest of the export goes on.
