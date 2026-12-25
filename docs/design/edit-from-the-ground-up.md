# Edit, from the ground up

**Status:** built for `v1.5.2-nightly.21` (2026-12-24). Replaces the studio of
2026-10-04; `edit-window-rework.md` stays the owner's spec for how clips arrive
(library is the picker, in/out ranges become segments, drag, copy and paste).

**Since 2026-12-25 the timeline is another one: free tracks, see `edit-tracks.md`.**
What this page says about the line of clips, covers and songs is history.

The owner asked for Edit to be rethought "bottoms up, fundamentally". The old
window looked fine. What was wrong was underneath: it showed one thing and
exported another.

## What was wrong

| In the window | In the exported file |
|---|---|
| Gaps between clips play as black | Gaps are gone |
| A song on a sound track makes no sound | It plays, but always from its first second, looped, wherever it was placed |
| Three sound tracks | Only the first song is used |
| One clip has no sound | The whole export is silent |
| The picture is shown whole with a crop frame over it; the finished frame only one clip at a time | The finished frame |
| V1 covers V2 (the reverse of every other editor) | Same, so V2 and V3 were nearly useless |
| An upright phone clip counts as landscape (its rotation flag wasn't read) | Letterboxed into a landscape frame next to other clips |

Also: no undo at all; deleting or trimming left holes to close by hand; one look
for clips from three cameras.

## The idea

**The picture in the window is the film.** One frame, in the shape being exported,
with the crop, the look and the sound, playing across every cut. There is no
"preview mode" because there is nothing else to preview.

**The film has no holes.** Clips sit end to end. Trim one, delete one, drop one in
the middle, and the rest close up or move along.

**Two things can lie over it:** a *cover* (a clip shown over the ones below while
their sound goes on) and *songs*. Both stay where they are put.

**Everything can be undone.**

## Model (`src/lib/edit/model.ts`, no Svelte, no Tauri)

```
Edit   { clips[], covers[], songs[], shape, clipSound }
Clip   { path, inS, outS, duration, cropX, cropY, zoom, look, volume }
Cover  = Clip + { anchor, at }     placed `at` seconds into the clip `anchor`
Song   { path, start, inS, outS, duration, volume, fadeOut }
```

- A clip's start is the sum of the lengths before it. It is never stored, so it
  can't disagree with the order.
- A cover belongs to the clip under it, so inserting a clip earlier doesn't pull
  the cover off its moment. If that clip goes, the cover is tied to whatever now
  plays at the same time.
- Every change is a function `Edit -> Edit`. Undo is a list of `Edit`s. A slider
  drag or a trim is one step.
- `pictures(edit)` and `sounds(edit)` are the film as two flat lists. The player
  and the export both read them, which is why they can't differ.

`scripts/check-edit-model.mjs` runs thousands of random edit sessions against
these rules in CI.

## Player (`src/lib/edit/player.ts`)

Four `<video>` elements and one `<audio>` per song. The clip on screen, the clip
under a cover (for its sound) and whatever comes next each hold one, so the next
clip is already loaded and parked on its first frame when the cut arrives. The
clip on the main line is the clock; covers and songs follow it.

## Export (`commands.rs`)

- `sounds[]` in the request: every piece of sound with its place, volume and fades,
  mixed at exact times. A silent clip is simply silent.
- Each picture segment is cut to a whole number of output frames counted from the
  start of the film, so sound can't drift from picture over many cuts.
- A look per clip.
- Rotation is read, so upright phone clips are upright.
- HDR is converted whenever the film is re-encoded, not only for Instagram.
- Nothing changed and the clips match: still a straight copy, no re-encoding.

## Layout

```
 name, undo · shape ............................ windows, panel, full screen, Export
 ┌──────────────── the film ────────────────┬──── Look · Clip · Sound ────┐
 └──────────────────────────────────────────┴─────────────────────────────┘
 time · tools ............. transport ............. snap, zoom
 cover lane
 clips, end to end                       (full window width)
 song lane
```

The timeline runs the full width of the window because length is what it needs;
the panel sits beside the picture because height is what it needs.

## Decisions taken while building

- **Three video tracks became one line and a cover lane.** The spec's "dropped on a
  track at a time, placed there" is the cover lane. Dropped on the line of clips it
  goes in at the nearest cut; dropped anywhere else, at the end.
- **"Mobile" is a size, not a shape** (it was 9:16 at 720). Sizes moved to Export.
  4:5, Instagram's tall post, took its place.
- **A saved timeline from before** is converted to what it would have exported.
  The old entry is left alone, so an older build still finds it.
- **Adding a song turns the clips' own sound off**, as before, but now visibly: the
  slider is in Sound, and both can play together.
- **Sharpening** isn't shown in the picture (too slow in a browser); its slider says so.
