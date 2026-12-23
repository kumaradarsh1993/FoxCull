<!-- NO VERSION HEADING IN THIS FILE. release.yml pastes it verbatim into the
     release body; the GitHub release title is the version source. -->

## Faster and sharper, with a few old bugs gone

Nothing new to learn here. This build is the result of measuring FoxCull with real photos and
videos on both a laptop screen and a 4K monitor.

**Bugs fixed**

- **Some RAW photos never showed a picture.** In a test set it was 3 out of 24. They all do now,
  and exporting them to JPEG works too.
- **A full folder could open as "No photos or videos in this folder"** if something else was
  running in the background, such as "Build previews".
- **Very old phone videos played their sound over a frozen picture.** FoxCull now offers to make
  a playable copy, and small clips are no longer enlarged on the way.
- **"Play segments" stops exactly at each out point.** It could run up to a quarter of a second
  over.
- Dragging the timeline of an HDR clip no longer sticks for a moment the first time.

**Faster**

- **RAW folders:** FoxCull was reading each 25 MB file three times. It now reads about 1 MB, which
  matters most on an external drive or a card.
- **Moving through photos in Focus** is about three times quicker on a 4K screen when you go
  faster than the previews are made. Letting go of the arrow key stops the leftover work at once.
- **Big folders:** opening and grouping thousands of photos takes a fraction of the time.
- **HEIC photos** appear in the grid sooner.
- **Idle means idle.** FoxCull no longer uses the processor when you aren't touching it.

**Sharper:** the large previews in Focus are closer to the original photo, and slightly smaller on
disk. Each one is remade the first time you open that photo again.
