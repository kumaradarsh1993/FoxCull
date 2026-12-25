<!-- NO VERSION HEADING IN THIS FILE. release.yml pastes it verbatim into the
     release body; the GitHub release title is the version source. -->

## Go through RAWs as fast as you like, and crop them

**Fixed: photos that took minutes to appear.** With the Develop panel open, going through RAWs quickly made FoxCull read every
photo you passed, all at once. Now it skips the ones you passed. The camera's own preview shows at once, and the finished
picture follows about one and a half seconds after you stop. This was in nightlies 30 to 33.

**Crop, turn and straighten,** in the Develop panel. Press Shift+C, drag the box or pick a shape (4:5, square, 9:16, 16:9),
tilt by up to 15 degrees, and press Enter. Tiles, the second screen and exported photos all show the crop. The original file
isn't changed, and Whole photo takes the crop off.

Copying settings to other photos leaves the crop out, because a crop belongs to its photo. Use Copy with crop if you do want it.

**Sliders follow your hand on a 4K screen.** While you drag you see a lighter picture, and the sharp one follows when you stop.

## New since nightly 30

- **Moved photos keep their stars** on Windows. Nightlies 3 to 32 left them behind.
- **Stacks:** a RAW and its JPEG, a burst, or a photo and its crops act as one when folded. O opens or folds one, Shift+O all of
  them, Shift+X keeps one and rejects the rest.
- **Deleting takes seconds,** and undo brings stars, tags and events back.
- **A list of deleted files** for cleaning up Google Photos, in Settings → Files & catalog.

**Known limit:** at 100 % zoom, sliders on a RAW move in steps, about three pictures a second.
