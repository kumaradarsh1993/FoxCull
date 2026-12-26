# Files and their marks travel together

How FoxCull moves, deletes, restores and finds files again without losing a star, and without giving one to the
wrong photo. Ten rules; the review of 26 December 2026 (part A) is what happens when one of them is missing.

## The rules

1. **One job, one drive.** A job takes the drive's root, its catalog (a connection of its own), its Trash and its
   volume number when it starts, and uses those to the end. Which folder is open meanwhile makes no difference.
   (`library::drive`) A star or a tag is saved while no other drive can be opened, and only for a file on the open one.
   (`commands::marking`)
2. **A volume has a number, not a letter.** The number is asked again before every batch: another card in the same
   slot stops the job. Marks kept on this computer for a locked card carry that number. Some volumes have none
   (network drives, some card readers): then everything works as before. Unknown is never "another card", and two
   unknown ones are never the same card: what is kept is matched by the files on it. (`drives.rs`)
3. **One key for a file:** its path from the drive's root, as the folders and the file are spelled on the disk. One
   function makes it. Marks under another spelling of the same file are moved over when nothing is in doubt, after a
   copy of the catalog was put beside it. Where both spellings have marks they are joined: all tags and events, cuts
   from whichever has them, and for stars, colour and pick or reject the later change where both say something. What
   gave way is in the copy, and the log has the count. (`drives.rs`, `respell.rs`)
4. **Nothing is replaced.** A file gets its place with a rename that fails when the name is taken, then the next free
   name is tried. A name the catalog holds marks for (of a file that is missing) is taken too. (`place.rs`)
5. **The marks go first, then the original.** In batches of at most 25 files or two seconds of copying.
   (`moves.rs`, below)
6. **What is under way is written down** before it begins, and finished when the drive is opened again.
7. **One lock** for the moment in which files and their marks change place: moving, deleting, restoring, emptying and
   listing the Trash, relinking. It is held for a batch, never while bytes are copied.
8. **An empty record replaces nothing, and an error is not an empty record.** What couldn't be read isn't written;
   what couldn't be written isn't forgotten.
9. **A mark follows a file only when it is certain.** Same name, same size and same time where these are known, and
   one single candidate. Without them a whole folder has to agree, and a reject never goes along on a name alone.
   Whatever is left keeps its "?". (`relink.rs`)
10. **Nothing is deleted to tidy up.** Folders go when they are empty; an old catalog is kept beside the new one.

## One batch

| Step | Same drive (also into the Trash and back) | To another drive |
|---|---|---|
| before | | copy to hidden part files, flushed and checked |
| 1 | write the pairs down | write them down on both drives, with the marks themselves |
| 2 | rename | part files get their names |
| 3 | marks change key and the pairs are crossed out, in one transaction | marks go into the other drive's catalog and its pairs are crossed out; here they are noted as "across" |
| 4 | | the originals are deleted |
| 5 | | marks are forgotten here and the pairs crossed out, in one transaction |

If step 3 fails (drive full, catalog in use) the files go back to where they were and the job says why. Quitting waits
for the batch at hand, whichever answer was given; bytes still being copied are dropped and the original stays.

## After a crash, or a pulled drive

The table `moving` is in the catalog of the drive the files leave, and for a move to another drive also in that one's:
either can be opened alone, on another computer too. Each side does only what it can see for itself, and deletes no
file.

| Opened | What it finds | What it does |
|---|---|---|
| one drive | the original is there | crosses the pair out: nothing happened (a copy beside it is reported) |
| one drive | original gone, the file at its new place, same size and time | step 3, now |
| the drive it left, alone | the original gone, marks noted as across | takes the marks out of sight, keeps them in the pair until the other drive is seen |
| the drive it left, alone | the original gone, marks not noted as across | nothing; the pair waits |
| the drive it went to, alone | the file is there, same size and time | gives it the marks from the pair |
| the drive it went to, alone | the file isn't there | crosses the pair out |
| both | the file is there without marks | gives it the marks, forgets them here |

## Older versions

Only new tables (`moving`, `about`); no column changes its meaning. An older FoxCull opens the catalog and doesn't
see them. Pairs left open by a crash are checked against the disk before anything is done, so whatever an older
version did in between is respected.
