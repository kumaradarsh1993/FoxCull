# Which camera took it, and which files are Google's copies

Part of the library work for a big clean-up. Filters, groups and the info panel now know
where a photo came from.

## Intent

A folder can hold two phones, a camera, a drone and files recovered from Google Photos.
Culling needs to look at one of them at a time, and to know which files are second-best
copies of something that is already there.

## What changed for the user

- **Filters → Camera**: every camera and phone in the open folder with its count, most used
  first. Several can be chosen. The pencil renames one ("Papa's phone"), everywhere.
- **Arrange**: sort by camera, group by camera.
- **Google copies**: a small cloud on files that came out of Google Photos (in a folder
  called `Takeout` or `Google Photos`, or with a Takeout note beside them). Hidden in
  minimal tiles.
- **Filters → Google copies**: all, only them, hide them, or only those with their original
  here, which are the safest to delete.
- **Info panel (I)**, also on the second screen: the camera, "Google Photos copy", the
  original with both sizes and the evidence, and "Show the original". If a filter hid it, the
  filters go off, and come back when you go back to the copy.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src-tauri/src/cameras.rs` | new | camera, model and capture time out of EXIF and MP4/MOV headers; Takeout note names |
| `src-tauri/src/library_db.rs` | new | table `cameras`; it, `durations` and `shapes` now follow moves |
| `src-tauri/src/library.rs` | new | commands `media_cameras`, `google_sidecars` |
| `src-tauri/src/catalog.rs` | logic | calls the above from its table, move and forget code |
| `src/lib/camera-names.ts` | new | friendly names for model codes; unknown ones stay as they are |
| `src/lib/google-copies.ts` | new | what is a Google copy, and which file is its original |
| `src/lib/origins.svelte.ts` | new | the one store behind filters, groups, badges and the info panel |
| `src/lib/components/OriginFilters.svelte` | new | the two filter sections |
| `src/routes/+page.svelte` | UI | filters, chips, sorting, groups, badge, `showOther` |
| `Loupe`, `DetailsView`, `ViewerWindow`, `second-screen.ts` | UI | info lines and the button |
| `scripts/check-library.mjs`, `check.yml` | test | names and copy rules, run in CI |

## Rules that must stay

- "The original is here" needs the same capture second and the same name or camera, or a
  time in the name that says the same. An edited version, another frame of a burst, a bare
  same name, and an "original" smaller than the copy are described as such and are never in
  the "original here" filter.
- Reading cameras never delays opening a folder (`docs/design/precache-policy.md`).

## Risks and compatibility

- The catalog gains the table `cameras`. Older versions ignore it.
- Some clips name no camera (OnePlus 3, Kodak): "Not recorded".
- Osmo Pocket 3, GoPro, D5200 clips, and Apple and Pixel clips are covered by made-up test
  files only.

## Verification

In the test app, on 2,835 copied files: camera counts, choosing several, renaming, 415
Google copies of which 240 with their original, "Show the original" and back with the filter
restored, at 1920x950 and 2560x1300, Graphite and Daylight, group and sort by camera.
Second window and `__sweep()` in the browser build at both sizes: nothing new (it reports
"?" over RAW on missing files). Unit tests, `cargo check`, `npm run check` 0/0.
