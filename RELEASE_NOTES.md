<!-- NO VERSION HEADING IN THIS FILE. release.yml pastes it verbatim into the
     release body; the GitHub release title is the version source. -->

## Made for a 4K monitor, and a freeze fixed

- **Photos in Focus are sharp on a big screen.** FoxCull prepared every photo at 1920
  pixels, so a 4K monitor stretched it to twice its size. When the window is on a large
  high-resolution screen it now prepares 3840 pixels. On a laptop nothing changes.
- **Edit, Merge and Reel open on Windows again.** Opening any of them froze the whole app.
  They now open at once, on the same screen as the library.
- **FoxCull reopens where you left it**: same screen, same size, maximised if it was.
- **Each screen keeps its own sizes.** The sidebar, filmstrip and grid tiles you set on the
  monitor no longer follow you to the laptop, and the other way round.
- **Filmstrip thumbnails no longer get stuck.** After a delete or a refresh, some tiles stayed
  on a plain "JPG" or "MP4" label until you scrolled away.
- **Details keeps your columns.** Which ones you show and how wide they are used to reset
  every time you left the view. Dates and resolutions are no longer cut off, and a wide
  window shows more columns.
- **Safer backups.** Your ratings and labels are written fully into the catalog file when you
  quit or switch to another program, so copying a drive no longer misses the latest ones.
- Smaller fixes: deleting a photo also removes all its cached thumbnails, small photos aren't
  enlarged any more, holding an arrow key no longer builds a preview for every photo you
  pass, the Settings gear doesn't shrink when an update is waiting, exporting asks in
  FoxCull's own window, and shortcuts are shown with Windows key names on Windows.

Sharper previews take more room: about 2 to 3 MB per photo you open on the big screen,
kept in the drive's `_FoxCull` folder with the rest of the cache.
