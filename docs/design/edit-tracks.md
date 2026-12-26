# Edit: free tracks

**Status:** being built, from 2026-12-25. Replaces the timeline of
`edit-from-the-ground-up.md` (one line that closed up by itself, covers, songs).
The rest of that page still holds: the picture in the window is the film, every
change is a function `Edit -> Edit`, undo is a list, player and export read the
same two lists.

Why: the owner knows Premiere and wants its freedom. Several picture and sound
tracks, a clip anywhere, gaps allowed, a higher track covers a lower one, picture
and sound linked. A rule that Premiere has is taken over; where it has none that a
beginner would survive, the rule below was chosen and says so.

## The film

```
Edit   { video: Track<Clip>[]   V1 first (the lowest), V2 lies over it, …
         audio: Track<Sound>[]  A1 first; all of them are heard together
         shape, markIn?, markOut? }
Track  { id, items (by start, never overlapping), off?, gain? (sound: 0..1) }
Clip   { id, path, name, start, inS, outS, duration, link?, cropX, cropY, zoom, look, still?, drift? }
Sound  { id, path, name, start, inS, outS, duration, link?, volume, fadeIn, fadeOut, apart? }
```

- **Times** are seconds, kept to the millionth, so "touches" is exact. A drag
  moves by whole frames of the film, unless it caught on something.
- **Linked:** things with the same `link` belong together: a clip and the sound it
  was filmed with. Clicking, moving, trimming, cutting and deleting one does it to
  all of them. After a cut, what still overlaps stays together, so each half has
  its own sound.
- **Slipped:** a sound whose place no longer fits its picture shows by how much
  (red, in seconds). `apart` = the distance they had when they were linked by
  hand; that counts as right.
- **What you see** at a moment is the highest clip there on a track that isn't
  off. Nothing there = black. **What you hear** is every sound there.
- **The film ends with its last picture.** Sound after that is drawn dimmed and not
  exported (a song is nearly always longer than the film). It can be played: put
  the playhead there.
- **The film starts with its first picture**, for the same reason: pulling in the
  start of a single clip leaves an empty stretch before it, and that must not
  become black at the front (Premiere exports it). Play starts there, the export
  too. A mark (I) before it says that the black is meant.
- Nothing is shorter than 0.04 s. What an overwrite leaves of a clip below that
  goes.

`pictures(edit)`: the film from 0 to its end, one stretch after another without
holes; a gap is a stretch with no clip. `voices(edit)`: every sound with its place
and volume. Player, export, snapshot and the plan of the export read only these.

## What every action does

"Its sound" = the sounds linked to it. **Room** for a sound: its own track, else
the next one that is free there, else a new track. Sounds are all heard together,
so changing track never changes the film; that is why a sound looks for room
instead of covering another one, unless you drop a sound itself.

| Action | Rule |
|---|---|
| **Put down** (drop, paste, a drag let go) | Overwrites: what lies there on *that* track is cut away. A clip covered whole goes, with its sound; one covered in part keeps the rest; one covered in the middle becomes two. The covered clip's sound is cut away over the same time if the new clip brings sound of its own. If it brings none (drone, photo), the old sound goes on under it |
| **with Ctrl** | The rest moves aside: a clip lying across the place is cut there, and everything that starts later, on every track, moves on by the length that comes in. On the other tracks nothing is cut |
| **Several at once** | One after another, in the order they were filmed. A clip with marked parts brings those, in a row. They aren't selected afterwards: the next thing is to drag one of them, and that would take all along. A single one is |
| **Above V-last, below A-last** | A new track. Below V1 a picture can't go |
| **Which sound track** | The one with the picture's number (V2, A2) if there is room |
| **Drag a clip** | Everything selected moves by the same time; the kind you hold also changes track, all by the same number. Linked sounds come along (room). Never before 0. The place it left stays empty |
| **Drag with Ctrl** | On the same track: the place it left closes, and the others make room where it goes (Premiere needs Ctrl+Alt for that). From another track: that one keeps its gap |
| **Pull an edge** | Trims; the edge of its sound at the same time comes along. Stops at the end of the footage, at the next clip on its track, at 0, at 0.04 s, whichever of the linked ones meets it first |
| **with Alt** | Only this one: the picture or the sound alone |
| **with Ctrl** | The rest moves along, so no gap and nothing in the way |
| **Drag inside with Alt** | Slip: other footage, same place, same length, sound too. Stops at the ends of the footage |
| **Razor (C), click** | Cuts that clip and its sound there. Shift: everything there. Alt: only that one |
| **Ctrl+K** | Cuts at the playhead: what is selected there, else the picture you see. Ctrl+Shift+K: everything there |
| **Q, W** | Cuts away from the clip's start to the playhead (Q) or from the playhead to its end (W) and closes up. The same clip as Ctrl+K |
| **Delete** | Goes, leaves a gap |
| **Shift+Delete, close a gap** | See "Closing up" |
| **Alt+click** | Takes only this one, not what is linked |
| **Ctrl+L** | Unlinks if any selected are linked. Else links each picture with the sound of the same file nearest to it; one picture and one sound are linked whatever their files |
| **The red number** | Click: the sound goes back in step (room) |
| **Paste** | At the playhead, on the track clicked last (V1 at first); the playhead goes to its end, so the next paste follows. Ctrl+Shift+V: the rest moves aside |
| **E in the library** | Behind the last picture, on its track. On V1 they could land under what lies above: not seen, but heard |
| **I, O** | Marks the film's start and end for the export; edges catch on them. Alt+X takes them away |

### Closing up

`Shift+Delete`, Q, W and "Close this gap" take time out of the film.

1. The track where it happened closes. Always, by exactly that much.
2. Linked sounds go with their pictures (room).
3. The other tracks come along, each as a whole, if nothing is in the way there.
   One where something is in the way stays as it is, and a note says which.
   (Premiere refuses the whole thing then, or cuts into the other tracks.)
4. A song that began earlier stays where it is. It is never cut.

In a gap between sounds only that track closes, and only what isn't linked moves.

"Close all gaps" on a track does it for each. The export's "Close the gaps" takes
out the black: times with no picture on any track.

The I and O marks go with the footage they are round. Closing up everything between
them takes them away.

**A file that is some frames shorter than it said:** its last clip keeps its length and
the last frame stands, if another picture follows right behind. Shortening it would
leave a flash of black, and moving the rest would put other tracks out of step.

**Clips and songs dropped together** land by one rule, `land()`, which also draws the
preview: with Ctrl the clips make the room, not the songs.

## Catching (snapping), `src/lib/edit/snap.ts`

- **10 px on the screen, however far it is zoomed in.** What catches: both ends of
  the clip held, and both ends of everything that moves. On what: ends of clips
  and sounds on any track (not those moving), the playhead, 0, the marks, and the
  strong beats of songs.
- **Two targets near:** the nearest wins, with handicaps so that what matters more
  wins a near tie: an end on the same track 0 px, the playhead 1, other tracks and
  marks 2, a beat 3.
- **It holds on:** once caught, it lets go at 14 px, and another target takes over
  only if it is 3 px nearer. So a hand that trembles between two doesn't make it
  flicker.
- S turns it off and on, also in the middle of a drag. A line shows what caught.

## By hand

- Edges are 10 px wide inside the clip, never more than a third of it. The cursor
  says what a press will do.
- What is dragged is drawn where it will land, on that track, at that time; where
  it came from stays, faint. Nothing else moves until you let go, except with
  Ctrl, when the others show how they make room.
- What it would cut away is hatched red, exactly as long as it is, and the hint by
  the pointer says how much of which clip.
- Straight up or down to another track, the time stays what it was: a hand wavers
  by up to 6 px, and that isn't a move.
- Within 48 px of the sides the timeline scrolls, faster the nearer.
- The zoom changes only when you ask, and when clips come into a film that was
  showing whole. Never after a trim, a move or a delete.
- A press on nothing puts the playhead there; a drag from nothing draws a box.
- Esc puts a drag back, a picture being moved in its frame too. So does a button let
  go where the window never hears of it.
- **While something is held, the film doesn't change under it.** Letting go writes
  what came of the film as it was picked up. So keys wait (except S), and so does
  what arrives by itself: clips still being read, a file found to be silent, shorter
  or moved.
- A message only for what the screen doesn't show: parts marked in the library, what a
  paste covered, files left out. Not for a clip that appeared where it was dropped.

## Playing

The window plays `voices()` like the export, so a song fades out at the end of the film
in both. What sounds on after it (`afterwards()`) plays only with the playhead there.

Only the highest picture is decoded, and the next ones, loaded early and started
a moment before their cut. A sound that lies whole under its own picture is played
by that picture's element (exactly in step, nothing extra to load); any other has
an element of its own. The computer's clock is the clock, the elements follow; it
waits for a picture that isn't there yet.

**Loud on loud:** a song mastered to the brim over the wind in a microphone adds up
to more than there is. In the window and in the export the sum goes through the
same limiter (never over 0.97, 5 ms to turn down, 80 ms to come back), so it is
turned down for a moment instead of crackling. `static/limiter.js` and ffmpeg's
`alimiter`; `scripts/check-limiter.mjs` compares the two. A film with only one
sound isn't touched by the export at all.

## Export

`pictures()` and `voices()` as before. A gap is black and silent. When there are
any, the export sheet says how many and how long, with a button that closes them.
An exact copy is still made when every stretch is a clip with exactly its own
sound: one trimmed clip, or matching clips end to end, on whatever tracks.

Size and speed: what most of the film's seconds have.

**Where a copy starts:** only at a full frame. An Osmo writes one every half second,
a phone every second, a Mavic every 4.8. The sheet asks ffmpeg where each cut would
really start (`copy_starts`, about 0.3 s a cut) and says it. More than 0.5 s off, the
film is re-encoded so that it starts where it was cut; the owner can choose either
way. Before, the sheet promised "up to a second", and a drone clip began 3.8 s early.

**Fades** are decided once, in `voices()`: never longer than half of what is heard in
one go. An export that starts in the middle of a fade goes on from there. The window
(`gainOf`) and ffmpeg's `afade` (`silence`, `unity`) work with the same sums.

**HDR:** "Full quality" keeps it, also when the film has to be encoded again. It can't
when a photo, a clip without HDR, the other kind of HDR (PQ and HLG) or a look is in
the film: one file has one kind of colours, and the looks work in 8 bits. The sheet
then says so in one line before the export. Should this computer turn out not to be
able to, the finished film says it.

**A clip that is there but can't be read** (another program has it) stops only the
export, with its name and "Try again". FoxCull tries by itself three times, and again
when the window is looked at.

## Kept safe

`keeper.ts` alone decides whether the open film is safe on disk, and only from a save
that came back. "All films", another film and a new one go through `settle()`: if the
film can't be saved, it stays open. A window that closes leaves what isn't in its file
in local storage, and the next start files it. Every Undo under a message takes back
its own change or none.

## Films from before

| Before | Now |
|---|---|
| The line of clips | V1, end to end, their sounds on A1, linked. A clip without sound gets none |
| Covers | V2, where they were. Their sound on A3 if it was up; it can be brought back if not |
| Songs | A2 |
| Volume of all clips | The volume of A1 |

The film looks and sounds the same (checked with random films). Its old file is
kept beside the new one (`<id>.v3`), for good.

## Keys

One table, `src/lib/edit/keys.ts`: id, label, default. Everything that names a key
reads it from there. Premiere's wherever Premiere has one.
