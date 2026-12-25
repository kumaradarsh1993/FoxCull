# 2026-12-25: the Develop engine, and an export worth deleting the RAW for

**Asked for:** RAWs that don't look washed out, one-click improvement for a whole folder,
filters good enough to post, for photos and videos, and an export good enough that most RAWs
can go.

**What there is now** (engine and commands; the panel is the next step, against
`docs/design/develop.md`):

- FoxCull reads RAW sensor data itself, matched to the colours of the camera's own JPEG.
- 17 sliders, 24 looks, Auto for any number of photos, each saved in the catalog. The
  settings follow the file through moves, renames, copies, relinking and deletion.
- Tiles, Focus and Compare show a developed photo as developed.
- One photo export (`export_photos`) with size, quality, place, location, marks and "reject
  the originals". Every file is read back before it counts. The two older actions ("Make a
  JPEG beside the RAW" and "Export to a folder") now use it.

**What changes for existing actions:** a RAW exported as JPEG used to be the camera's JPEG
taken out of the file. It is now made from the sensor data, with the date, lens, exposure and
place written into it (the old one carried none of that) and any Develop settings applied.

**Decisions**

- *Match the camera, don't replace it.* The first version had its own idea of colour and the
  difference to the camera's JPEG read as a fault. Fitting to the JPEG in the same file gives
  every camera its own look without a table per camera.
- *Fit against the full-size JPEG.* The 1620 px one inside D5200 files is cropped by about
  3 px, enough to spoil the fit at edges.
- *Auto has targets, not a formula*: measured on a hundred photos with an edited version.
- *Looks are numbers in one table*, so photos and videos get the same thing.
- *The release build unwinds instead of aborting on a panic*: the RAW library panics on some
  damaged files, and one of those must not end an export of five hundred.

**Added later the same day**

- *A slider on the move gets half-size pictures* (`draft`), and the sharp one 0.14 s after it
  stops. On a 4K screen the full picture took too long to keep up with the hand.
- *Turn, straighten and crop*, in the panel's "Crop" group: a box on the photo with corners
  and sides to drag, six shapes, quarter turns, and a tilt of up to 15 degrees. It is part of
  the photo's settings, so tiles, the second screen and the export show the same frame.
  Shift+C opens it, Enter closes it. Copying settings leaves the crop out unless "Copy with
  crop" is used, because a crop belongs to its photo.

- **Fixed: leafing with the panel open could hang the picture for minutes** (in nightlies 30
  and 31). Holding an arrow key asked for every photo passed by, and each RAW is read with
  every core, so dozens were read at once: one took up to 137 s, and memory went with them.
  Now two are read at a time, photos passed by are never started, and one that is overtaken
  while it waits is dropped. A second cause showed up while proving it: a core that waited
  for its part of a photo picked up the next set of look thumbnails instead, and only came
  back when the leafing stopped (8-10 s). Those sets are now made one at a time.
- *Fixed:* a square crop could come out one pixel off square.
- *The looks on videos are prepared, not built in*: how a video's colours have to be brought to
  the table and back, for the export and for a WebGL preview, tested on five real clips
  (design document, section 7).

**Not done:** the Edit window still has its own older looks (mapping in the design
document); Nikon's "high efficiency" RAWs can't be read and use the camera's JPEG.
