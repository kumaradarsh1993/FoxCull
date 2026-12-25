# Files and their marks travel together

How FoxCull moves, deletes, restores and finds files again without losing a star, and without giving one to the
wrong photo. Ten rules; the review of 26 December 2026 (part A) is what happens when one of them is missing.

## The rules

1. **One job, one drive.** A job takes the drive's root, its catalog (a connection of its own), its Trash and its
   volume number when it starts, and uses those to the end. Which folder is open meanwhile makes no difference.
   (`library::drive`)
2. **A volume has a number, not a letter.** The number is asked again before every batch: another card in the same
   slot stops the job. Marks kept on this computer for a locked card carry that number. (`drives.rs`)
3. **One key for a file:** its path from the drive's root, as the folders and the file are spelled on the disk. One
   function makes it. Marks under another spelling of the same file are moved over when nothing is in doubt, after a
   copy of the catalog was put beside it. (`drives.rs`, `respell.rs`)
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
| 1 | write the pairs down (`moving` table) | the same, in the catalog the files leave |
| 2 | rename | part files get their names |
| 3 | marks change key and the pairs are crossed out, in one transaction | marks go into the other drive's catalog |
| 4 | | the originals are deleted |
| 5 | | marks are forgotten here and the pairs crossed out, in one transaction |

If step 3 fails (drive full, catalog in use) the files go back to where they were and the job says why.

**After a crash or a pulled drive**, `finish` looks at each pair that is still open: the original is there → nothing
happened, the pair is crossed out; the original is gone and the file is at its new place with the same size and
time → step 3 (or 5) is done now; the other drive isn't connected → the pair waits. Nothing is ever deleted here. A
copy that got as far as step 2 or 3 stays beside the original, and the job centre says so.

## Older versions

Only new tables (`moving`, `about`); no column changes its meaning. An older FoxCull opens the catalog and doesn't
see them. Pairs left open by a crash are checked against the disk before anything is done, so whatever an older
version did in between is respected.
