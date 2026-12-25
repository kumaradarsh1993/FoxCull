// In/out segments of one clip, as marked in Focus with [ and ] (owner's spec,
// docs/design/segments-and-reel-mode.md §A). Pure functions over a plain
// state, so the rules are the same wherever they're used and can be tested.
//
// The rules, as the owner described them:
//   [  no segment open    → starts one (its in), at the playhead
//   [  again (still open) → moves that in to the playhead
//   ]  with one open      → closes it (its out)
//   ]  again              → moves that out (later: extends; earlier, inside
//                           the segment: shortens)
//   then [ starts the second segment, ] closes it, and so on.
// Segments never overlap: an out that would run into the next segment stops
// at its start, and the note says so. A [ inside an existing segment moves
// THAT segment's in (refining it) rather than starting an overlapping one.

//
// M grabs: a few seconds around what is on screen, in passing (`grab`). A
// segment can have stars, a reject and the place of its crop. None of that ever
// cuts or deletes anything.

import type { VideoSegment } from "$lib/types";

export type Seg = VideoSegment;

export interface MarkState {
  /** Closed segments: sorted, never overlapping. */
  segments: Seg[];
  /** An in point waiting for its out. */
  open: number | null;
  /** The segment the keys last touched ("] again moves that out"). */
  last: number | null;
}

/** All that is marked in a clip: what an undo puts back. */
export interface Cuts {
  segments: Seg[];
  open: number | null;
}

/** One change to a clip's parts, for Ctrl+Z. */
export interface CutStep {
  path: string;
  label: string;
  before: Cuts;
  after: Cuts;
  /** Steps of one movement (a marker nudged frame by frame) share this. */
  run?: string;
}

export type MarkResult = { state: MarkState; note: string | null; changed: boolean };

/** Shortest segment: a tenth of a second (a few frames at any rate). */
export const MIN_LEN = 0.1;

export const emptyMarks = (): MarkState => ({ segments: [], open: null, last: null });

export function fmtT(s: number): string {
  if (!Number.isFinite(s) || s < 0) s = 0;
  const m = Math.floor(s / 60);
  const sec = s - m * 60;
  return `${m}:${sec.toFixed(1).padStart(4, "0")}`;
}

/** Sorted, valid, overlaps merged (for anything loaded from storage). */
export function normalize(segs: Seg[], dur = Infinity): Seg[] {
  const clean = segs
    .filter((s) => Number.isFinite(s.in_s) && Number.isFinite(s.out_s))
    .map((s) => ({ ...s, in_s: Math.max(0, s.in_s), out_s: Math.min(dur, s.out_s) }))
    .filter((s) => s.out_s - s.in_s >= MIN_LEN / 2)
    .sort((a, b) => a.in_s - b.in_s);
  const out: Seg[] = [];
  for (const s of clean) {
    const prev = out[out.length - 1];
    if (prev && s.in_s < prev.out_s) {
      prev.out_s = Math.max(prev.out_s, s.out_s);
      if ((s.stars ?? 0) > (prev.stars ?? 0)) prev.stars = s.stars;
      if (!s.reject) delete prev.reject;
    } else out.push({ ...s });
  }
  return out;
}

/** The segment strictly containing `t` (not on its edges), or -1. */
export function segAt(segs: Seg[], t: number): number {
  return segs.findIndex((s) => t > s.in_s && t < s.out_s);
}

function withSegs(st: MarkState, segments: Seg[], last: number | null, open = st.open): MarkState {
  return { segments, open, last };
}

const same = (st: MarkState, note: string | null): MarkResult => ({ state: st, note, changed: false });

/** `[` at time `t`. */
export function markIn(st: MarkState, t: number, dur: number): MarkResult {
  t = Math.max(0, Math.min(t, dur > 0 ? dur - MIN_LEN : t));
  const inside = segAt(st.segments, t);
  if (st.open != null) {
    if (inside >= 0) return same(st, `That's inside segment ${inside + 1}. Close this one first with ], or drag segment ${inside + 1}'s markers.`);
    return { state: { ...st, open: t }, note: `In moved to ${fmtT(t)}`, changed: true };
  }
  if (inside >= 0) {
    const segs = st.segments.map((s) => ({ ...s }));
    if (segs[inside].out_s - t < MIN_LEN) return same(st, null);
    segs[inside].in_s = t;
    return { state: withSegs(st, segs, inside), note: `Segment ${inside + 1} now starts at ${fmtT(t)}`, changed: true };
  }
  return { state: { ...st, open: t, last: null }, note: `In at ${fmtT(t)}: press ] where this part ends`, changed: true };
}

/** `]` at time `t`. */
export function markOut(st: MarkState, t: number, dur: number): MarkResult {
  t = Math.max(0, dur > 0 ? Math.min(t, dur) : t);
  const segs = st.segments.map((s) => ({ ...s }));
  if (st.open != null) {
    const a = st.open;
    if (t < a + MIN_LEN) return same(st, `The out point has to come after the in (${fmtT(a)})`);
    const next = segs.find((s) => s.in_s >= a);
    let out = t;
    let note = `Segment from ${fmtT(a)} to ${fmtT(out)}`;
    if (next && next.in_s < out) {
      out = next.in_s;
      note = `Stopped at ${fmtT(out)}, where the next segment starts (segments can't overlap)`;
    }
    if (out - a < MIN_LEN) return same(st, "Too short: that's right up against the next segment");
    segs.push({ in_s: a, out_s: out });
    segs.sort((x, y) => x.in_s - y.in_s);
    const idx = segs.findIndex((s) => s.in_s === a);
    return { state: { segments: segs, open: null, last: idx }, note, changed: true };
  }
  const inside = segAt(segs, t);
  if (inside >= 0) {
    if (t - segs[inside].in_s < MIN_LEN) return same(st, null);
    segs[inside].out_s = t;
    return { state: withSegs(st, segs, inside), note: `Segment ${inside + 1} now ends at ${fmtT(t)}`, changed: true };
  }
  // After the playhead's segment: "] again" extends the last segment that
  // ends before here (nothing can start in between, or t would be inside it).
  let prev = -1;
  for (let i = 0; i < segs.length; i++) if (segs[i].out_s <= t) prev = i;
  if (prev >= 0) {
    if (segs[prev].out_s === t) return same(st, null);
    segs[prev].out_s = t;
    return { state: withSegs(st, segs, prev), note: `Segment ${prev + 1} now ends at ${fmtT(t)}`, changed: true };
  }
  // Before every segment, nothing open: a segment from the start.
  const end = segs.length ? Math.min(t, segs[0].in_s) : t;
  if (end < MIN_LEN) return same(st, "Press [ first to mark where the part starts");
  segs.unshift({ in_s: 0, out_s: end });
  return {
    state: { segments: segs, open: null, last: 0 },
    note: `Segment from the start to ${fmtT(end)} (press [ to choose a later start)`,
    changed: true,
  };
}

/** Drag a marker. Clamped between its neighbours and to a minimum length. */
export function moveEdge(st: MarkState, i: number, edge: "in" | "out", t: number, dur: number): MarkState {
  const segs = st.segments.map((s) => ({ ...s }));
  const s = segs[i];
  if (!s) return st;
  if (edge === "in") {
    const lo = i > 0 ? segs[i - 1].out_s : 0;
    s.in_s = Math.max(lo, Math.min(t, s.out_s - MIN_LEN));
  } else {
    const hi = i < segs.length - 1 ? segs[i + 1].in_s : dur > 0 ? dur : Infinity;
    s.out_s = Math.min(hi, Math.max(t, s.in_s + MIN_LEN));
  }
  return withSegs(st, segs, i);
}

/** Drag the open in marker: anywhere not inside a segment. */
export function moveOpen(st: MarkState, t: number, dur: number): MarkState {
  if (st.open == null) return st;
  t = Math.max(0, Math.min(t, dur > 0 ? dur - MIN_LEN : t));
  if (segAt(st.segments, t) >= 0) return st;
  return { ...st, open: t };
}

/** "Remove in point": the segment starts where the previous one ends (or at
 *  the beginning). */
export function removeIn(st: MarkState, i: number): MarkState {
  const segs = st.segments.map((s) => ({ ...s }));
  if (!segs[i]) return st;
  segs[i].in_s = i > 0 ? segs[i - 1].out_s : 0;
  return withSegs(st, segs, i);
}

/** "Remove out point": the segment opens again (its in waits for a new ]),
 *  or, if another in is already open, it runs to the next segment / the end. */
export function removeOut(st: MarkState, i: number, dur: number): MarkState {
  const segs = st.segments.map((s) => ({ ...s }));
  const s = segs[i];
  if (!s) return st;
  if (st.open == null) {
    segs.splice(i, 1);
    return { segments: segs, open: s.in_s, last: null };
  }
  s.out_s = i < segs.length - 1 ? segs[i + 1].in_s : dur;
  return withSegs(st, segs, i);
}

export function removeSeg(st: MarkState, i: number): MarkState {
  const segs = st.segments.filter((_, k) => k !== i);
  return { segments: segs, open: st.open, last: null };
}

export function totalLen(segs: Seg[]): number {
  return segs.reduce((a, s) => a + Math.max(0, s.out_s - s.in_s), 0);
}

/** Snap a time to the clip's frame grid (frame-accurate markers). */
export function snapFrame(t: number, fps: number): number {
  if (!(fps > 0)) return t;
  return Math.round(t * fps) / fps;
}

// ── grabbing in passing ───────────────────────────────────────────────────

/** From seeing something to the key being down. At 10x that is three seconds
 *  of film, so the middle of a grab goes back by this much times the speed. */
export const REACTION_S = 0.35;

const part = (i: number) => `Part ${i + 1}`;
const secs = (n: number) => `${Number(n.toFixed(1))} s`;

/** M at time `t`: `len` seconds around it. In a segment, or touching one, that
 *  one gets longer instead, by a second at its end when it covers all of that
 *  already; it stops at its neighbours, and a reject on it goes (it was wanted
 *  after all). `last` in the answer is the segment meant. */
export function grab(st: MarkState, t: number, len: number, dur: number, fps = 0): MarkResult {
  const end = dur > 0 ? dur : Infinity;
  t = Math.max(0, Math.min(t, end));
  const a = Math.max(0, snapFrame(t - len / 2, fps));
  const b = Math.min(end, snapFrame(t + len / 2, fps));
  const segs = st.segments.map((s) => ({ ...s }));
  let hit = segs.findIndex((s) => t >= s.in_s && t <= s.out_s);
  if (hit < 0) {
    const gap = (s: Seg) => Math.max(s.in_s - t, t - s.out_s);
    segs.forEach((s, i) => {
      if (s.in_s <= b && s.out_s >= a && (hit < 0 || gap(s) < gap(segs[hit]))) hit = i;
    });
  }
  // An in that waits for its out can't lie in a finished segment.
  const openLeft = (s: Seg) => (st.open != null && st.open > s.in_s && st.open < s.out_s ? null : st.open);
  if (hit < 0) {
    if (b - a < MIN_LEN) return same(st, "This video is too short to grab a part of it");
    const seg: Seg = { in_s: a, out_s: b };
    segs.push(seg);
    segs.sort((x, y) => x.in_s - y.in_s);
    const at = segs.indexOf(seg);
    return { state: { segments: segs, open: openLeft(seg), last: at }, note: `Grabbed ${secs(b - a)}: ${fmtT(a)} to ${fmtT(b)}`, changed: true };
  }
  const s = segs[hit];
  const was = { ...s };
  const most = hit < segs.length - 1 ? segs[hit + 1].in_s : end;
  s.in_s = Math.max(Math.min(s.in_s, a), hit > 0 ? segs[hit - 1].out_s : 0);
  s.out_s = Math.min(Math.max(s.out_s, b), most);
  delete s.reject;
  const longer = () => s.out_s - s.in_s - (was.out_s - was.in_s) > 0.001;
  if (!longer() && was.reject) return { state: { segments: segs, open: st.open, last: hit }, note: `${part(hit)} is kept again`, changed: true };
  if (!longer()) s.out_s = Math.min(s.out_s + 1, most);
  if (!longer()) return { state: { ...st, last: hit }, note: `${part(hit)} can't get longer: ${most === end ? "the video ends there" : "the next part begins there"}`, changed: false };
  return { state: { segments: segs, open: openLeft(s), last: hit }, note: `${part(hit)} is ${secs(s.out_s - s.in_s)} now`, changed: true };
}

/** Shift+M: a second off the end of segment `i`. */
export function shorten(st: MarkState, i: number, by = 1): MarkResult {
  const s = st.segments[i];
  if (!s) return same(st, "Grab a part first, with M");
  const len = s.out_s - s.in_s;
  if (len <= 1.001) return same(st, `${part(i)} is only ${secs(len)} long. Right-click it to remove it`);
  const segs = st.segments.map((x) => ({ ...x }));
  segs[i].out_s = Math.max(s.in_s + 1, s.out_s - by);
  return { state: withSegs(st, segs, i), note: `${part(i)} is ${secs(segs[i].out_s - s.in_s)} now`, changed: true };
}

/** Stars on segment `i`; the same number again takes them off. */
export function rateSeg(st: MarkState, i: number, stars: number): MarkResult {
  const segs = st.segments.map((s) => ({ ...s }));
  const s = segs[i];
  if (!s || stars === (s.stars ?? 0) && !stars) return same(st, null);
  s.stars = s.stars === stars ? 0 : stars;
  if (!s.stars) delete s.stars;
  return { state: withSegs(st, segs, i), note: `${part(i)}: ${s.stars ? "★".repeat(s.stars) : "no stars"}`, changed: true };
}

/** Reject segment `i`, or take that back. Its video is never touched by it. */
export function rejectSeg(st: MarkState, i: number, on?: boolean): MarkResult {
  const segs = st.segments.map((s) => ({ ...s }));
  const s = segs[i];
  if (!s || on === !!s.reject) return same(st, null);
  if (s.reject) delete s.reject;
  else s.reject = true;
  return { state: withSegs(st, segs, i), note: s.reject ? `${part(i)} rejected. The video stays` : `${part(i)} is kept again`, changed: true };
}

/** The segments worth using: rejected ones are left out. An empty answer doesn't
 *  say why: `toUse` does. */
export const kept = (segs: readonly Seg[] | undefined): Seg[] => (segs ?? []).filter((s) => !s.reject);

/** What of a clip goes into a film, a merge or an export. null = nothing is
 *  marked, so the whole clip; none = every part is rejected, so nothing of it.
 *  `only`: that part, rejected or not, because it was chosen by itself. */
export function toUse(segs: readonly Seg[] | undefined, only: Seg | null = null): Seg[] | null {
  if (!segs?.length) return null;
  return segs.filter((s) => !s.reject || (!!only && Math.abs(only.in_s - s.in_s) < 0.001));
}
export const allRejected = (segs: readonly Seg[] | undefined): boolean => toUse(segs)?.length === 0;

/** Parts as they were at some time, with the frames their crops have now. A
 *  frame is placed in the export window and is no step of its own, so a step
 *  back must not take it away. */
export function withFrames(segs: readonly Seg[], now: readonly Seg[]): Seg[] {
  return segs.map((s) => {
    const shared = (o: Seg) => Math.min(o.out_s, s.out_s) - Math.max(o.in_s, s.in_s);
    const same = now.reduce<Seg | null>((best, o) => (shared(o) > (best ? shared(best) : 0) ? o : best), null);
    return same?.frame ? { ...s, frame: { ...same.frame } } : { ...s };
  });
}
