// Tiles that change place without a jump: a stack opens out of its cover and folds
// back into the row. Works on whatever tiles are on screen, in the grid and the
// filmstrip: each names its file in `data-path`.
import { tick } from "svelte";

const MS = 190;
const EASE = "cubic-bezier(0.2, 0.7, 0.3, 1)";

interface Tile {
  el: HTMLElement;
  /** "cell" in the grid, "scell" in the strip. */
  where: string;
  path: string;
  box: DOMRect;
}
function tiles(): Tile[] {
  return [...document.querySelectorAll<HTMLElement>(".cellpos > [data-path]")].map((c) => ({
    el: c.parentElement!,
    where: c.classList[0],
    path: c.dataset.path!,
    box: c.parentElement!.getBoundingClientRect(),
  }));
}

/** Call just before the change. `from`: the file a new tile comes out of. */
export function glide(from: (path: string) => string | undefined) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const was = new Map(tiles().map((t) => [`${t.where}|${t.path}`, t.box]));
  // Twice: the grid puts its scrolling right one tick after the new layout.
  void tick()
    .then(tick)
    .then(() => {
      for (const { el } of tiles()) for (const a of el.getAnimations()) a.cancel();
      const far = innerHeight + innerWidth;
      for (const { el, where, path, box } of tiles()) {
        const old = was.get(`${where}|${path}`);
        const start = old ?? was.get(`${where}|${from(path)}`);
        if (!start) continue;
        const dx = start.left - box.left;
        const dy = start.top - box.top;
        if ((!dx && !dy && old) || Math.abs(dx) + Math.abs(dy) > far) continue;
        el.animate(
          [
            { transform: `translate(${dx}px, ${dy}px)`, opacity: old ? 1 : 0.2 },
            { transform: "none", opacity: 1 },
          ],
          { duration: MS, easing: EASE },
        );
      }
    });
}
