// What an edge catches on while something is dragged. Distances are pixels on
// the screen, so it feels the same however far the timeline is zoomed in. Pure:
// scripts/check-edit-snap.mjs. The rules: docs/design/edit-tracks.md, "Catching".
import { endOf, type Edit, type Kind } from "./model";

/** It catches from this far, */
export const CATCH_PX = 10;
/** and lets go this far away, */
export const HOLD_PX = 14;
/** and another target takes over when it is this much nearer. */
export const TAKEOVER_PX = 3;

export type Target = {
  t: number;
  /** Counted as this many pixels further away when two are near: what matters
   *  more wins a near tie. */
  behind: number;
  /** The track it is on, for the ends of clips and sounds. */
  on?: { kind: Kind; track: number };
};
/** What caught: which of the edges, on what moment. */
export type Caught = { edge: number; t: number };

/** Everything worth landing on: the ends of what isn't moving, the playhead, the
 *  start, the marks, the strong beats of the sounds. */
export function targetsOf(e: Edit, moving: Set<string>, playhead: number | null, beats: (path: string) => number[] | undefined): Target[] {
  const out: Target[] = [{ t: 0, behind: 1 }];
  if (playhead != null) out.push({ t: playhead, behind: 1 });
  for (const m of [e.markIn, e.markOut]) if (m != null) out.push({ t: m, behind: 2 });
  for (const kind of ["video", "audio"] as const)
    e[kind].forEach((t, track) => {
      for (const c of t.items) {
        if (moving.has(c.id)) continue;
        out.push({ t: c.start, behind: 2, on: { kind, track } }, { t: endOf(c), behind: 2, on: { kind, track } });
        if (kind === "audio") for (const b of beats(c.path) ?? []) if (b > c.inS && b < c.outS) out.push({ t: c.start + b - c.inS, behind: 3 });
      }
    });
  return out;
}

/** How far to shift so that one of `edges` lands on a target, and which. `held` =
 *  what had caught before this move of the mouse. `home` = the track the thing is
 *  over: its own ends come first there. */
export function snapTo(edges: number[], targets: Target[], scale: number, held: Caught | null, home?: { kind: Kind; track: number } | null): { d: number; caught: Caught | null } {
  const score = (px: number, g: Target) => px + (home && g.on && g.on.kind === home.kind && g.on.track === home.track ? 0 : g.behind);
  let best: { edge: number; t: number; score: number } | null = null;
  let kept: { edge: number; t: number; score: number } | null = null;
  for (const g of targets)
    for (let i = 0; i < edges.length; i++) {
      const px = Math.abs(g.t - edges[i]) * scale;
      if (px > HOLD_PX) continue;
      const s = score(px, g);
      if (held && held.edge === i && Math.abs(held.t - g.t) < 1e-6) {
        if (!kept || s < kept.score) kept = { edge: i, t: g.t, score: s };
      }
      if (px <= CATCH_PX && (!best || s < best.score)) best = { edge: i, t: g.t, score: s };
    }
  const win = kept && (!best || best.score > kept.score - TAKEOVER_PX) ? kept : best;
  return win ? { d: win.t - edges[win.edge], caught: { edge: win.edge, t: win.t } } : { d: 0, caught: null };
}
