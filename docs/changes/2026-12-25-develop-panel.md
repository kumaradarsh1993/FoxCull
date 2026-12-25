# 2026-12-25: the Develop panel, and one window to export photos

**Asked for:** select the whole lot, press Auto, go through them one by one like in
Lightroom, export them all, then mass reject the RAWs. Filters that look high class and are
easy to put on. Light and fast, never bulky.

## What changed for the user

- **E on a photo opens Develop** at the right of the photo (also a button in the toolbar).
  Auto, the 24 looks as thumbnails of this very photo, light, colour, and detail (folded).
  Resting on a look shows it on the photo, a click keeps it, a second click takes it off.
  On a video, E still puts it into the open film; in a mixed selection the active item decides.
- **Sliders:** the bar grows from the middle; a double click puts one back; the wheel and the
  up and down keys move the one under the pointer; the number can be typed. After a drag the
  left and right keys still go to the next photo.
- **Going through a batch:** the next and previous photo are made ready while you look at this
  one. Everything saves by itself. Copy and paste settings (Ctrl+Shift+C / V), "As previous"
  (Ctrl+Alt+V), A for Auto; each works on everything selected. Pick, reject and rating go on
  working. Hold \ or "Before" for the photo as it came; Z or a click for 100 %.
- **From the grid:** "Develop" in the bottom bar or the right-click menu: Auto for each, a
  look, paste, reset. Auto on many is a job with progress and Stop.
- **Undo** (Ctrl+Z) covers all of it, a whole batch in one step.
- A small mark on tiles that have settings.
- **Export photos** (Ctrl+Shift+E) is one window in place of "Export to a folder" and "Make
  JPEGs beside the RAWs": where, size, quality, an estimate of the space, keep the location,
  and "Mark the RAWs as rejected when their JPEGs are ready". The result names every RAW that
  must be kept because its JPEG came from the camera's preview. Nothing is ever deleted by it.
- **Second screen:** the picture there follows the sliders live.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/lib/develop-session.svelte.ts` | new | the open photo's settings, saving, undo steps, copy and paste, Auto, which photos have settings |
| `src/lib/photo-export.svelte.ts` | new | what an export asks, its progress and outcome |
| `components/develop/DevelopPanel.svelte` | new, UI | the panel |
| `components/develop/DevelopStage.svelte` | new, UI | the live picture, neighbours made ready, 100 % |
| `components/develop/DevSlider.svelte`, `LookGrid.svelte` | new, UI | their parts |
| `components/develop/DevelopMenu.svelte`, `ExportSheet.svelte` | new, UI | the grid's menu; the export window |
| `components/Loupe.svelte` | logic | `covered`: makes no preview while Develop draws; a photo developed anew keeps its picture until the new one is there |
| `components/ViewerWindow.svelte`, `second-screen.ts` | logic | `viewer-live` |
| `routes/+page.svelte` | logic, UI | the ties: keys, menus, undo entry, marks; the two old exports are gone |
| `dev/mock-develop.ts` | dev | works on the mock's own pictures, so shapes and thumbnails match |

## Decisions

- **One request in flight, the newest settings next.** The engine drops a request when a newer
  one comes. Sending one per mouse move would cancel each before it was done, and nothing
  would move until the hand stood still.
- **With the panel open the engine draws every photo**, also untouched ones, so the first move
  of a slider changes only what the slider says.
- **RAWs are marked rejected by the window, not by `export_photos`' own option**, which would
  mark every original: in a mixed lot the JPEGs would go too. Only RAWs with a checked JPEG
  made from their own data are marked.
- **Untouched JPEGs are left out** of a full-size export beside the originals: it would only
  make a second copy.
