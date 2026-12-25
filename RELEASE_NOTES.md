<!-- NO VERSION HEADING IN THIS FILE. release.yml pastes it verbatim into the
     release body; the GitHub release title is the version source. -->

## Fixed: a moved photo lost its stars

On Windows, moving or copying a photo to another folder inside FoxCull left its stars, colours, tags and pick or reject mark
behind. The file arrived, but it looked unrated. This affected 1.5.2-nightly.3 to nightly.32. Marks now travel with
the photo, within a drive and to another drive. macOS wasn't affected.

If you moved photos with one of those versions and they lost their marks, the marks may still be on your PC, in
`%APPDATA%\com.foxcull.app\libraries\C`. Keep that folder.

**Known problem:** with Develop open, going through RAWs very quickly can make the next photo slow to appear. A
fix is being tested.

## New since nightly 30

- **Stacks:** a RAW and its JPEG, a burst, or a photo and its crops act as one when folded. O opens or folds one, Shift+O all of
  them, Shift+X keeps one and rejects the rest.
- **Deleting takes seconds,** and undo brings stars, tags and events back.
- **A list of deleted files** for cleaning up Google Photos, in Settings → Files & catalog.
