# Missing files are reported once

Nightly `v1.5.2-nightly.24`. Found while testing the menus.

## Intent

The check at start-up put up a box whenever a file with marks wasn't where it used to
be. As long as one stayed missing, that was every start. A box is for news.

## What changed for the user

- Start-up tells about a missing file once. After that it stays under "Missing on this
  drive" in the sidebar. A newly missing file is news again.
- The box says what to do next, and no longer mentions "0 moved files".
- Asking for the check yourself always answers, as before.

## Modules touched

| File | Level | What changed |
|---|---|---|
| `src/routes/+page.svelte` | UX | `missingNews()` remembers, per drive, which missing files were already told about (`localStorage`, `foxcull-missing-told-v1`) |
| `docs/EVENTS-MOVES-AND-RELINK.md` | docs | The above, and today's names of the menu rows |

## Risks and compatibility

- Nothing about finding or reconnecting files changed. If the list can't be read, the
  box shows as before.

## Verification

In the real app with three missing files: the box at the first start, none at the
second and third, all three still listed in the sidebar. `npm run check` 0/0.
Also checked in the real app this time: the right-click menus in Focus (cut marks) and
in Merge, which nightly.22 had changed underneath without opening them.
