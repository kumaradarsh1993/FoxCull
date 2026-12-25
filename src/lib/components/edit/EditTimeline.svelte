<script module lang="ts">
  /** Where something from outside would land. */
  export type DropPlace = { t: number; track: number; kind: Kind; aside: boolean };
  /** How loud a file is along the way: `top` is the loudest it gets. */
  export type Outline = { wave: ArrayLike<number>; rate: number; top: number; beats?: number[] };
  /** What a right-click was on. */
  export type MenuOn = { id: string } | { gap: Gap; kind: Kind; track: number } | { track: number; kind: Kind } | null;
  export type GapPick = Gap & { kind: Kind; track: number };
</script>

<script lang="ts">
  // The film laid out on its tracks. Whatever is dragged is shown where it will
  // land, by the same function that puts it there; what it would cover is
  // hatched; nothing else moves until the mouse is let go. The zoom changes only
  // when asked. Rules: docs/design/edit-tracks.md.
  import { tick, untrack } from "svelte";
  import type { FilmstripInfo } from "$lib/types";
  import {
    clipById,
    covered,
    edgeMates,
    endOf,
    everything,
    extent,
    filmLength,
    filmStart,
    finishMove,
    gapAt,
    lengthOf,
    moving,
    onFrame,
    putDown,
    slip,
    steady,
    trim,
    withLinked,
    type Clip,
    type Edit,
    type Edge,
    type Gap,
    type Kind,
    type Moving,
    type Put,
    type Sound,
    type Stop,
  } from "$lib/edit/model";
  import { snapTo, targetsOf, type Caught, type Target } from "$lib/edit/snap";

  let {
    edit,
    t,
    playing,
    sel,
    gap = null,
    snap,
    tool,
    fps,
    strips,
    posters,
    waves,
    gone,
    slipped,
    differs,
    incoming = null,
    onseek,
    onselect,
    onpreview,
    onchange,
    oncancel,
    onpeek,
    onmenu,
    onspot,
    oncut,
    onstep,
    ontrack,
    onincoming,
    ondropped,
    isclipdrag,
    onfree,
  }: {
    edit: Edit;
    t: number;
    playing: boolean;
    sel: Set<string>;
    /** The gap that is selected. */
    gap?: GapPick | null;
    snap: boolean;
    tool: "select" | "razor";
    /** Frames a second of the film: what is dragged moves by whole ones. */
    fps: number;
    strips: Record<string, FilmstripInfo | null>;
    posters: Record<string, string | null>;
    waves: Record<string, Outline | null>;
    gone: Set<string>;
    /** Sounds out of step with their picture (and those pictures), by how much. */
    slipped: Map<string, { by: number; sound: string }>;
    /** How a clip differs from the rest, or null. */
    differs: (path: string) => string | null;
    /** What a drag from outside carries, as things to put down at 0 on track 0. */
    incoming?: ((t: number, track: number, kind: Kind) => Put[]) | null;
    onseek: (t: number) => void;
    onselect: (ids: Set<string>, gap?: GapPick | null) => void;
    /** Show this edit, not yet a step. */
    onpreview: (e: Edit) => void;
    /** Done: a step for undo. */
    onchange: (e: Edit) => void;
    /** Back to how it was. */
    oncancel: () => void;
    onpeek: (at: { clip: Clip; at: number } | null) => void;
    onmenu: (e: MouseEvent, on: MenuOn, t: number) => void;
    /** The track clicked last: that is where a paste goes. */
    onspot: (kind: Kind, track: number) => void;
    /** The razor clicked here: one thing with its own, `all` of the tracks, or it `alone`. */
    oncut: (id: string, t: number, how: "one" | "all" | "alone") => void;
    /** The red number was clicked. */
    onstep: (sound: string) => void;
    ontrack: (id: string, off: boolean) => void;
    /** A drag from outside came over the timeline (or left): find out what it is. */
    onincoming: (e: DragEvent | null) => void;
    ondropped: (e: DragEvent, at: DropPlace) => void;
    isclipdrag: (e: DragEvent) => boolean;
    /** The mouse let go of something. */
    onfree: () => void;
  } = $props();

  const HEAD = 58; // the names column
  const RULER = 24;
  const NEW = 20; // where a drop makes a new track
  const SEP = 5;
  const EDGE = 10; // how much of a clip's end pulls it
  const SIDE = 48; // this near a side the timeline moves along
  const STRAIGHT = 6; // a hand going straight up or down wavers this much

  let view = $state<HTMLDivElement | null>(null);
  let viewW = $state(0);
  let viewH = $state(0);
  let scrollX = $state(0);
  let scrollY = $state(0);

  let film = $derived(filmLength(edit));
  let reach = $derived(extent(edit));
  let empty = $derived(!reach);

  // ── zoom ────────────────────────────────────────────────────────────────
  // Pixels a second. It is set by the owner, and when clips come into a film
  // that was showing whole; never by an edit.
  let scale = $state(12);
  let whole = $state(true);
  /** Where "\" goes back to. */
  let before: { scale: number; left: number } | null = null;
  const fitting = (s: number) => Math.max(0.05, (Math.max(240, viewW) - HEAD) * 0.92) / Math.max(4, s);
  let fit = $derived(fitting(reach || 60));
  let MAX = $derived(Math.max(480, fit * 1.5));
  let MIN = $derived(Math.min(fit, 480) * 0.35);
  let width = $derived(Math.max(viewW, HEAD + reach * scale + (whole ? 40 : viewW * 0.5), scrollX + viewW));

  function showWhole() {
    whole = true;
    scale = fitting(reach || 60);
    if (view) view.scrollLeft = 0;
  }
  // The window got wider or narrower while the whole film showed.
  $effect(() => {
    void viewW;
    untrack(() => whole && viewW && showWhole());
  });
  /** Clips came in from outside: a film that was showing whole still does. */
  export async function grew() {
    await tick();
    if (whole) showWhole();
  }
  async function zoomTo(next: number, atX: number) {
    if (!view) return;
    const at = (view.scrollLeft + atX - HEAD) / scale;
    whole = false;
    scale = Math.max(MIN, Math.min(MAX, next));
    await tick();
    view.scrollLeft = Math.max(0, HEAD + at * scale - atX);
  }
  /** The middle of a zoom from the buttons: the playhead when it's in view. */
  const anchor = () => {
    const x = HEAD + t * scale - scrollX;
    return x > HEAD && x < viewW ? x : (viewW + HEAD) / 2;
  };
  export const zoomBy = (f: number) => void zoomTo(scale * f, anchor());
  /** The whole film; again: back to where you were. */
  export async function zoomFit() {
    if (whole && before && Math.abs(scale - fit) < 1e-6) {
      const b = before;
      whole = false;
      scale = b.scale;
      await tick();
      if (view) view.scrollLeft = b.left;
      return;
    }
    before = { scale, left: view?.scrollLeft ?? 0 };
    showWhole();
  }
  /** What is in sight, to come back to. */
  export const sight = () => ({ zoom: whole ? null : scale, scroll: view?.scrollLeft ?? 0 });
  export async function lookAt(v: { zoom: number | null; scroll: number }) {
    if (v.zoom == null) return showWhole();
    whole = false;
    scale = v.zoom;
    scrollX = v.scroll;
    await tick();
    await tick(); // the playhead's own scrolling comes first
    if (view) view.scrollLeft = v.scroll;
  }
  /** Bring this moment into view, if it isn't. */
  export function reveal(from: number, to = from) {
    if (!view) return;
    const [a, b] = [HEAD + from * scale, HEAD + to * scale];
    if (a >= view.scrollLeft + HEAD && a <= view.scrollLeft + viewW - 40) return;
    view.scrollLeft = Math.max(0, Math.min(a - HEAD - 60, b - viewW + 60 > a - HEAD - 60 ? a - HEAD - 60 : b - viewW + 60));
  }

  function wheel(e: WheelEvent) {
    if (!view) return;
    const x = e.clientX - view.getBoundingClientRect().left;
    if (e.ctrlKey) {
      e.preventDefault();
      void zoomTo(scale * Math.exp(-e.deltaY / 300), Math.max(HEAD, x));
      return;
    }
    // A plain wheel goes along the film; over the names, or with Shift, up and down.
    if (e.shiftKey || x < HEAD) {
      if (!e.deltaY && !e.deltaX) return;
      e.preventDefault();
      view.scrollTop += e.deltaY || e.deltaX;
    } else if (Math.abs(e.deltaY) > Math.abs(e.deltaX) && width > viewW + 1) {
      e.preventDefault();
      view.scrollLeft += e.deltaY;
    }
  }

  // The view turns the page when the playhead runs off it.
  $effect(() => {
    const at = t;
    untrack(() => {
      if (!view || drag || box || scrubbing) return;
      const x = HEAD + at * scale;
      if (x < view.scrollLeft + HEAD || x > view.scrollLeft + viewW - 12) view.scrollLeft = Math.max(0, x - HEAD - 60);
    });
  });

  // ── the tracks, top to bottom ───────────────────────────────────────────
  let sizes = $derived.by(() => {
    const [nv, na] = [edit.video.length, edit.audio.length];
    const room = Math.max(120, viewH - RULER - 2 * NEW - SEP);
    const v = Math.max(42, Math.min(112, Math.floor((room * 0.62) / nv)));
    const a = Math.max(26, Math.min(68, Math.floor((room - v * nv) / na)));
    return { v, a };
  });
  type Row = { kind: Kind; track: number; y: number; h: number; fresh: boolean };
  let rows = $derived.by(() => {
    const out: Row[] = [];
    let y = RULER;
    const add = (kind: Kind, track: number, h: number, fresh = false) => (out.push({ kind, track, y, h, fresh }), (y += h));
    add("video", edit.video.length, NEW, true);
    for (let i = edit.video.length - 1; i >= 0; i--) add("video", i, sizes.v);
    y += SEP;
    edit.audio.forEach((_, i) => add("audio", i, sizes.a));
    add("audio", edit.audio.length, NEW, true);
    return out;
  });
  let tall = $derived(rows.at(-1)!.y + rows.at(-1)!.h);
  const rowOf = (kind: Kind, track: number) => rows.find((r) => r.kind === kind && r.track === track) ?? rows.find((r) => r.kind === kind && r.fresh)!;
  /** The track under a point, of this kind. It holds on to the one it had until
   *  the mouse is well into another. */
  function trackAt(clientY: number, kind: Kind | null, had: number | null): Row {
    const y = clientY - view!.getBoundingClientRect().top + view!.scrollTop;
    const mine = rows.filter((r) => !kind || r.kind === kind);
    if (kind && had != null) {
      const r = mine.find((x) => x.track === had);
      if (r && y > r.y - 5 && y < r.y + r.h + 5) return r;
    }
    return mine.find((r) => y >= r.y && y < r.y + r.h) ?? (y < mine[0].y ? mine[0] : y >= mine[mine.length - 1].y ? mine[mine.length - 1] : mine.reduce((a, b) => (Math.abs(y - a.y - a.h / 2) < Math.abs(y - b.y - b.h / 2) ? a : b)));
  }

  // ── ruler ───────────────────────────────────────────────────────────────
  let step = $derived([0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * scale >= 74) ?? 1200);
  let marks = $derived.by(() => {
    const from = Math.max(0, Math.floor((scrollX - HEAD) / scale / step));
    const to = Math.ceil((scrollX + viewW) / scale / step);
    return Array.from({ length: Math.max(0, to - from + 1) }, (_, i) => +((from + i) * step).toFixed(3)).filter((s) => s * scale < width - HEAD - 4);
  });
  const clock = (s: number) => {
    const m = Math.floor(s / 60 + 1e-9);
    const r = s - m * 60;
    return `${m}:${(step < 1 ? r.toFixed(1) : String(Math.floor(r + 1e-6))).padStart(step < 1 ? 4 : 2, "0")}`;
  };
  const len = (s: number) => (s < 9.95 ? `${s.toFixed(1)}s` : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`);
  /** "0:12.40" */
  const exact = (s: number) => {
    const c = Math.round(Math.abs(s) * 100);
    return `${Math.floor(c / 6000)}:${String(Math.floor((c % 6000) / 100)).padStart(2, "0")}.${String(c % 100).padStart(2, "0")}`;
  };
  const signed = (s: number) => `${s < 0 ? "−" : "+"}${Math.abs(s) < 60 ? `${Math.abs(s).toFixed(2)} s` : exact(s)}`;
  const timeAt = (clientX: number) => (view ? (clientX - view.getBoundingClientRect().left + view.scrollLeft - HEAD) / scale : 0);

  let scrubbing = $state(false);
  function scrub(e: PointerEvent) {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    scrubbing = true;
    const targets = targetsOf(edit, new Set(), null, beatsOf);
    let held: Caught | null = null;
    follow(e, (ev) => {
      let at = Math.max(0, Math.min(reach, timeAt(ev.clientX)));
      // Shift: it catches on the cuts.
      const c: ReturnType<typeof snapTo> = ev.shiftKey ? snapTo([at], targets, scale, held) : { d: 0, caught: null };
      held = c.caught;
      guide = c.caught?.t ?? null;
      at += c.d;
      onseek(c.caught ? at : Math.min(reach, onFrame(at, fps)));
    }, () => {
      scrubbing = false;
      guide = null;
    });
  }

  // ── following the mouse ─────────────────────────────────────────────────
  /** Every move until the button is let go. Near a side the timeline moves along,
   *  also while the hand holds still. */
  let stopFollowing: (() => void) | null = null;
  function follow(e: PointerEvent, go: (e: PointerEvent) => void, done: (e: PointerEvent | null) => void) {
    let last = e;
    let raf = 0;
    let at = performance.now();
    let far = false;
    const run = (now: number) => {
      const dt = Math.min(0.05, (now - at) / 1000);
      at = now;
      if (far && view && push(last.clientX, last.clientY, dt)) go(last);
      raf = requestAnimationFrame(run);
    };
    const mv = (ev: PointerEvent) => {
      // The button was let go where nobody told us: put it back, don't carry on.
      if (ev.pointerType === "mouse" && !(ev.buttons & 1)) return end(null);
      last = ev;
      far ||= Math.abs(ev.clientX - e.clientX) > 6 || Math.abs(ev.clientY - e.clientY) > 6;
      go(ev);
    };
    /** Ctrl, Alt or Shift went down or up without the mouse moving. */
    const key = (ev: KeyboardEvent) => {
      if (ev.key !== "Control" && ev.key !== "Alt" && ev.key !== "Shift" && ev.key !== "Meta") return;
      if (ev.key === "Alt") ev.preventDefault(); // it would go to the window's menu
      last = new PointerEvent("pointermove", { clientX: last.clientX, clientY: last.clientY, ctrlKey: ev.ctrlKey, altKey: ev.altKey, shiftKey: ev.shiftKey, metaKey: ev.metaKey });
      go(last);
    };
    again = () => go(last);
    const end = (ev: PointerEvent | null) => {
      cancelAnimationFrame(raf);
      window.removeEventListener("pointermove", mv);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", off);
      window.removeEventListener("blur", off);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("keyup", key, true);
      stopFollowing = null;
      again = null;
      done(ev);
      onfree();
    };
    const up = (ev: PointerEvent) => end(ev);
    const off = () => end(null);
    stopFollowing = off;
    window.addEventListener("pointermove", mv);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", off);
    window.addEventListener("blur", off);
    window.addEventListener("keydown", key, true);
    window.addEventListener("keyup", key, true);
    raf = requestAnimationFrame(run);
    go(e);
  }
  let again: (() => void) | null = null;
  // S in the middle of a drag.
  $effect(() => {
    void snap;
    untrack(() => again?.());
  });
  /** Scroll when the mouse is near a side. True if it did. */
  function push(x: number, y: number, dt: number): boolean {
    const r = view!.getBoundingClientRect();
    const speed = (near: number) => (near < SIDE ? 90 + 1500 * Math.pow(Math.min(1, (SIDE - near) / SIDE), 1.6) : 0) * dt;
    const right = speed(r.right - x);
    const left = speed(x - r.left - HEAD);
    const down = view!.scrollHeight > viewH + 1 ? speed(r.bottom - y) * 0.4 : 0;
    const up = view!.scrollTop > 0 ? speed(y - r.top - RULER) * 0.4 : 0;
    const [sx, sy] = [view!.scrollLeft, view!.scrollTop];
    if (right) {
      // There is always more to the right while something is carried there.
      if (view!.scrollLeft + viewW + right > width) roomTo = view!.scrollLeft + viewW + right;
      view!.scrollLeft += right;
    } else if (left) view!.scrollLeft -= left;
    if (down) view!.scrollTop += Math.max(1, down);
    else if (up) view!.scrollTop -= Math.max(1, up);
    scrollX = view!.scrollLeft;
    return view!.scrollLeft !== sx || view!.scrollTop !== sy;
  }
  let roomTo = $state(0);
  let canvasW = $derived(Math.max(width, roomTo));

  // ── drags ───────────────────────────────────────────────────────────────
  type Drag = {
    mode: "move" | "slip" | Edge;
    kind: Kind;
    id: string;
    ids: Set<string>;
    base: Edit;
    /** Where it was pressed: time, track. */
    at: number;
    track: number;
    x: number;
    y: number;
    /** It has moved far enough to mean it. */
    live: boolean;
    targets: Target[];
    caught: Caught | null;
    /** Ids for what is cut off, the same at every move. */
    steadyIds: Map<string, string>;
    /** Track it is over now. */
    over: number;
    toggled: boolean;
  };
  let drag = $state.raw<Drag | null>(null);
  /** What a move would do. */
  let plan = $state.raw<{ m: Moving; next: Edit; hits: ReturnType<typeof covered> } | null>(null);
  let guide = $state<number | null>(null);
  let said = $state.raw<{ x: number; y: number; lines: string[]; stop?: boolean } | null>(null);
  const beatsOf = (path: string) => waves[path]?.beats;

  function down(e: PointerEvent, kind: Kind, id: string, mode: "move" | Edge) {
    e.stopPropagation();
    const row = trackAt(e.clientY, null, null);
    onspot(kind, row.track);
    if (e.button !== 0) return;
    if (tool === "razor") {
      const at = razorAt(e.clientX);
      oncut(id, at, e.shiftKey ? "all" : e.altKey ? "alone" : "one");
      return;
    }
    const mine = e.altKey ? new Set([id]) : withLinked(edit, [id]);
    const toggles = e.shiftKey || e.ctrlKey || e.metaKey;
    // Picked up the moment it's pressed, so the hand sees what it holds.
    if (mode === "move" ? !toggles && (!sel.has(id) || e.altKey) : !sel.has(id)) onselect(mine);
    const picked = mode === "move" && sel.has(id) && !e.altKey ? new Set(sel) : mine;
    const slips = mode === "move" && e.altKey;
    const moves = mode === "move" ? (slips ? withLinked(edit, [id]) : picked) : new Set(edgeMates(edit, id, mode, false).map((f) => f.item.id));
    drag = {
      mode: slips ? "slip" : mode,
      kind,
      id,
      ids: moves,
      base: edit,
      at: timeAt(e.clientX),
      track: everything(edit).find((f) => f.item.id === id)!.track,
      x: e.clientX,
      y: e.clientY,
      live: false,
      targets: targetsOf(edit, moves, t, beatsOf),
      caught: null,
      steadyIds: new Map(),
      over: 0,
      toggled: toggles,
    };
    drag.over = drag.track;
    follow(e, move, up);
  }

  /** Whole frames, unless it catches on something. */
  function shiftBy(d: Drag, by: number, edges: number[], home: { kind: Kind; track: number }): number {
    const moved = edges.map((x) => x + by);
    const c = snap ? snapTo(moved, d.targets, scale, d.caught, home) : { d: 0, caught: null };
    d.caught = c.caught;
    if (c.caught) return by + c.d;
    // Straight up or down to another track: the time stays what it was.
    return d.mode === "move" && d.over !== d.track && Math.abs(by) * scale < STRAIGHT ? 0 : onFrame(by, fps);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    if (!drag.live && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < (drag.mode === "move" ? 5 : 2)) return;
    const d: Drag = { ...drag, live: true };
    if (!drag.live && d.mode === "move" && !sel.has(d.id)) {
      // Ctrl was down for making room, not for picking another one.
      d.ids = withLinked(d.base, [d.id]);
      d.targets = targetsOf(d.base, d.ids, t, beatsOf);
      onselect(d.ids);
    }
    const by = timeAt(e.clientX) - d.at;
    if (d.mode === "move") carry(d, e, by);
    else if (d.mode === "slip") {
      const r = slip(d.base, d.ids, -onFrame(by, fps));
      onpreview(r.edit);
      const c = clipById(r.edit, [...d.ids].find((id) => clipById(r.edit, id)) ?? "");
      if (c) onpeek({ clip: c, at: c.inS });
      say(e, [`${signed(r.by)} in the footage`, r.stop ? "End of the footage" : ""], !!r.stop);
    } else pull(d, d.mode, e, by);
    drag = d;
  }
  const say = (e: PointerEvent, lines: string[], stop = false) => (said = { x: e.clientX, y: e.clientY, lines: lines.filter(Boolean), stop });

  function carry(d: Drag, e: PointerEvent, by: number) {
    const me = everything(d.base).find((f) => f.item.id === d.id)!;
    d.over = trackAt(e.clientY, d.kind, d.over).track;
    const all = everything(d.base).filter((f) => d.ids.has(f.item.id)).map((f) => f.item);
    // Both ends of what is held catch, and both ends of all that moves.
    const edges = [me.item.start, endOf(me.item), Math.min(...all.map((c) => c.start)), Math.max(...all.map(endOf))];
    const dt = shiftBy(d, by, edges, { kind: d.kind, track: d.over });
    const aside = e.ctrlKey || e.metaKey;
    const m = moving(d.base, d.ids, { dt, tracks: d.over - d.track, held: d.id, aside })!;
    const next = steady(d.steadyIds, () => finishMove(m));
    plan = { m, next, hits: aside ? [] : covered(m.rest, m.puts) };
    guide = d.caught?.t ?? null;
    const put = m.puts.find((p) => p.item.id === d.id)!;
    const name = `${d.kind === "video" ? "V" : "A"}${put.track + 1}`;
    say(e, [`${exact(put.item.start)}  ${signed(m.dt)}`, m.tracks ? `to ${name}${put.track >= d.base[d.kind].length ? ", a new track" : ""}` : "", hitsSaid(plan.hits, d.base) || (aside ? "The rest makes room" : "")]);
  }
  /** "Covers 2.1 s of DJI_0012.MP4". */
  function hitsSaid(hits: ReturnType<typeof covered>, base: Edit): string {
    const seen = hits.filter((h) => h.kind === "video");
    const list = seen.length ? seen : hits;
    if (!list.length) return "";
    const s = list.reduce((sum, h) => sum + h.b - h.a, 0);
    const ids = new Set(list.map((h) => h.id));
    const names = new Set(everything(base).filter((f) => ids.has(f.item.id)).map((f) => f.item.name));
    return `Covers ${s.toFixed(1)} s of ${names.size === 1 ? [...names][0] : `${ids.size} clips`}`;
  }

  const STOPS: Record<Stop, string> = { footage: "End of the footage", clip: "The next clip is in the way", start: "The film starts here", short: "It can't get shorter" };
  function pull(d: Drag, edge: Edge, e: PointerEvent, by: number) {
    const me = everything(d.base).find((f) => f.item.id === d.id)!;
    const from = edge === "in" ? me.item.start : endOf(me.item);
    const want = shiftBy(d, by, [from], { kind: d.kind, track: d.track });
    const o = { alone: e.altKey, aside: e.ctrlKey || e.metaKey };
    const r = steady(d.steadyIds, () => trim(d.base, d.id, edge, want, o));
    onpreview(r.edit);
    guide = d.caught && !r.stop ? d.caught.t : null;
    const now = everything(r.edit).find((f) => f.item.id === d.id);
    if (now?.kind === "video") onpeek({ clip: now.item, at: edge === "in" ? now.item.inS : Math.max(now.item.inS, now.item.outS - 1 / fps) });
    if (now) say(e, [`${exact(lengthOf(now.item))}  ${signed(edge === "in" ? -r.by : r.by)}`, r.stop ? (r.stop === "clip" && edge === "in" ? "The clip before is in the way" : STOPS[r.stop]) : o.aside ? "The rest moves along" : o.alone ? `Only the ${d.kind === "video" ? "picture" : "sound"}` : ""], !!r.stop);
  }

  function up(e: PointerEvent | null) {
    const d = drag;
    const p = plan;
    drag = null;
    plan = null;
    guide = null;
    said = null;
    roomTo = 0;
    if (!d) return;
    if (!d.live) return e ? click(e, d) : undefined;
    if (d.mode !== "move") onpeek(null);
    if (!e) return oncancel();
    if (d.mode === "move") return p ? onchange(p.next) : undefined;
    onchange(edit);
  }
  /** Something is held: the film must not change under it. */
  export const busy = () => !!drag;
  /** Esc in the middle of a drag; false when there is none. */
  export function abort(): boolean {
    if (!drag?.live && !box) return false;
    if (box) onselect(box.had);
    box = null;
    stopFollowing?.();
    return true;
  }
  function click(_e: PointerEvent, d: Drag) {
    if (d.mode === "in" || d.mode === "out") return;
    const mine = withLinked(edit, [d.id]);
    if (d.toggled) {
      const next = new Set(sel);
      const on = sel.has(d.id);
      for (const id of mine) on ? next.delete(id) : next.add(id);
      onselect(next);
    } else if (d.mode === "slip") onselect(new Set([d.id]));
    else onselect(mine);
  }

  // ── the empty timeline: the playhead, a gap, a box ──────────────────────
  let box = $state.raw<{ t0: number; y0: number; t1: number; y1: number; had: Set<string>; live: boolean } | null>(null);
  function lane(e: PointerEvent, kind: Kind, track: number, fresh: boolean) {
    if (!fresh) onspot(kind, track);
    if (e.button !== 0) return;
    const yAt = (ev: PointerEvent) => ev.clientY - view!.getBoundingClientRect().top + view!.scrollTop;
    const start = { t: timeAt(e.clientX), y: yAt(e) };
    const adds = e.shiftKey || e.ctrlKey || e.metaKey;
    box = { t0: start.t, y0: start.y, t1: start.t, y1: start.y, had: sel, live: false };
    follow(e, (ev) => {
      if (!box) return;
      const live = box.live || Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) > 5;
      box = { ...box, t1: timeAt(ev.clientX), y1: yAt(ev), live };
      if (!live) return;
      const [a, b] = [Math.min(box.t0, box.t1), Math.max(box.t0, box.t1)];
      const [top, bottom] = [Math.min(box.y0, box.y1), Math.max(box.y0, box.y1)];
      const hit = rows.filter((r) => !r.fresh && r.y < bottom && r.y + r.h > top);
      const ids = hit.flatMap((r) => (edit[r.kind][r.track].items as (Clip | Sound)[]).filter((c) => c.start < b && endOf(c) > a).map((c) => c.id));
      onselect(new Set([...(adds ? box.had : []), ...withLinked(edit, ids)]));
    }, (ev) => {
      const b = box;
      box = null;
      if (!ev || b?.live) return;
      const at = Math.max(0, start.t);
      const g = fresh ? null : gapAt(edit, kind, track, at);
      if (!adds) onselect(new Set(), g && { ...g, kind, track });
      onseek(Math.min(reach, onFrame(at, fps)));
    });
  }
  function menuAt(e: MouseEvent, kind: Kind, track: number) {
    const at = Math.max(0, timeAt(e.clientX));
    const g = gapAt(edit, kind, track, at);
    if (g) onselect(new Set(), { ...g, kind, track });
    onmenu(e, g ? { gap: g, kind, track } : { kind, track }, at);
  }

  // ── the razor ───────────────────────────────────────────────────────────
  let blade = $state<number | null>(null);
  /** Where it would cut: a whole frame, or exactly at the playhead. */
  function razorAt(clientX: number): number {
    const at = timeAt(clientX);
    return snap && Math.abs(at - t) * scale < 8 ? t : onFrame(at, fps);
  }
  $effect(() => {
    if (tool !== "razor") blade = null;
  });

  // ── a drop from the library or from Explorer ────────────────────────────
  let landing = $state.raw<{ at: DropPlace; next: Edit | null; ids: Set<string>; hits: ReturnType<typeof covered> } | null>(null);
  let landed: { targets: Target[]; caught: Caught | null; ids: Map<string, string>; had: number | null; when: number } | null = null;
  function over(e: DragEvent) {
    if (!view || !isclipdrag(e)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    if (!landed) {
      landed = { targets: targetsOf(edit, new Set(), t, beatsOf), caught: null, ids: new Map(), had: null, when: performance.now() };
      onincoming(e);
    }
    const now = performance.now();
    push(e.clientX, e.clientY, Math.min(0.06, (now - landed.when) / 1000));
    landed.when = now;
    const first = incoming?.(0, 0, "video")[0];
    const kind: Kind = first?.kind ?? "video";
    const row = trackAt(e.clientY, kind, landed.had);
    landed.had = row.track;
    let at = Math.max(0, timeAt(e.clientX));
    const puts = incoming?.(at, row.track, kind) ?? null;
    const ends = puts?.length ? [at, Math.max(...puts.map((p) => endOf(p.item)))] : [at];
    const c = snap ? snapTo(ends, landed.targets, scale, landed.caught, { kind, track: row.track }) : { d: 0, caught: null };
    landed.caught = c.caught;
    guide = c.caught?.t ?? null;
    at = Math.max(0, c.caught ? at + c.d : onFrame(at, fps));
    const aside = e.ctrlKey;
    const place = { t: at, track: row.track, kind, aside };
    if (!puts?.length) return void (landing = { at: place, next: null, ids: new Set(), hits: [] });
    const real = incoming!(at, row.track, kind);
    landing = { at: place, next: steady(landed.ids, () => putDown(edit, real, aside)), ids: new Set(real.map((p) => p.item.id)), hits: aside ? [] : covered(edit, real) };
    said = { x: e.clientX, y: e.clientY, lines: [exact(at), hitsSaid(landing.hits, edit) || (aside ? "The rest makes room" : "")].filter(Boolean) };
  }
  function left(e?: DragEvent) {
    // Going from one track to the next isn't leaving.
    if (e?.relatedTarget && view?.contains(e.relatedTarget as Node)) return;
    if (landed) onincoming(null);
    landing = null;
    landed = null;
    guide = null;
    said = null;
    roomTo = 0;
  }
  function drop(e: DragEvent) {
    const at = landing?.at;
    if (!at || !isclipdrag(e)) return left();
    e.preventDefault();
    e.stopPropagation();
    ondropped(e, at);
    landing = null;
    landed = null;
    guide = null;
    said = null;
    roomTo = 0;
  }

  // ── what is drawn ───────────────────────────────────────────────────────
  // While something is carried: with Ctrl the film as it would be, else the film
  // as it is, with what is carried drawn where it would land.
  let held = $derived(plan ? new Set(plan.m.puts.map((p) => p.item.id)) : (landing?.ids ?? new Set<string>()));
  let after = $derived(plan?.next ?? landing?.next ?? null);
  let makesRoom = $derived(!!after && (plan?.m.aside || landing?.at.aside));
  let base = $derived(makesRoom && after ? after : edit);
  let ends = $derived(filmLength(after ?? edit));
  let begins = $derived(filmStart(after ?? edit));
  let hits = $derived(plan?.hits ?? landing?.hits ?? []);
  const itemsOn = <K extends Kind>(kind: K, track: number) => {
    const items = (base[kind][track]?.items ?? []) as (Clip | Sound)[];
    return makesRoom ? items.filter((c) => !held.has(c.id)) : items;
  };
  const ghostsOn = (kind: Kind, track: number) => ((after?.[kind][track]?.items ?? []) as (Clip | Sound)[]).filter((c) => held.has(c.id));
  /** Where what is carried begins. */
  let lands = $derived(plan ? Math.min(...plan.m.puts.map((p) => p.item.start)) : (landing?.at.t ?? 0));
  const inSight = (c: Clip | Sound) => c.start * scale < scrollX + viewW - HEAD + 200 && endOf(c) * scale > scrollX - 200;
  let target = $derived(drag?.live && drag.mode === "move" ? { kind: drag.kind, track: drag.over } : landing ? { kind: landing.at.kind, track: landing.at.track } : null);

  /** Its own frames along it, only those in sight. */
  function tiles(c: Clip, w: number, h: number): { x: number; css: string; w: number }[] {
    const f = strips[c.path];
    if (!f?.count || !f.tile_w || !f.tile_h) return [];
    const x = c.start * scale;
    const tw = Math.max(18, (h * f.tile_w) / f.tile_h);
    const from = Math.max(0, Math.floor((scrollX - HEAD - x - 160) / tw));
    const to = Math.min(Math.ceil(w / tw), Math.ceil((scrollX + viewW - HEAD - x + 160) / tw));
    const out = [];
    for (let k = from; k < to; k++) {
      const at = Math.min(c.outS, c.inS + ((k + 0.5) * tw) / scale);
      const i = Math.min(f.count - 1, Math.max(0, Math.floor((at / (f.duration || 1)) * f.count)));
      const z = h / f.tile_h;
      out.push({
        x: k * tw,
        w: tw + 0.5,
        css: `background-image:url("${f.src}");background-size:${f.cols * f.tile_w * z}px ${f.rows * f.tile_h * z}px;background-position:${-(i % f.cols) * f.tile_w * z}px ${-Math.floor(i / f.cols) * f.tile_h * z}px`,
      });
    }
    return out;
  }
  /** Its loudness as a filled outline, only what is in sight. Drawn once for each
   *  piece of 400 px: in a drag of twenty clips it is asked for at every move. */
  const drawn = new Map<string, string>();
  function outline(s: Sound, w: number, h: number): string {
    const b = waves[s.path];
    if (!b?.wave.length) return "";
    const from = scrollX - HEAD - s.start * scale;
    const x0 = Math.max(0, Math.floor((from - 160) / 400) * 400);
    const x1 = Math.min(w, Math.ceil((from + viewW + 160) / 400) * 400);
    if (x1 <= x0) return "";
    const key = [s.path, s.inS, s.volume, scale, w, h, x0, x1].join();
    const had = drawn.get(key);
    if (had != null) return had;
    const top: string[] = [];
    const low: string[] = [];
    const mid = h / 2;
    for (let x = x0; x <= x1; x += 2) {
      const a = Math.floor((s.inS + x / scale) * b.rate);
      const z = Math.max(a + 1, Math.floor((s.inS + (x + 2) / scale) * b.rate));
      let v = 0;
      for (let k = Math.max(0, a); k < z && k < b.wave.length; k++) if (b.wave[k] > v) v = b.wave[k];
      // Quiet things still show: ears work that way too.
      const y = Math.max(0.5, Math.pow(v / b.top, 0.7) * s.volume * (mid - 2));
      top.push(`${x},${(mid - y).toFixed(1)}`);
      low.unshift(`${x},${(mid + y).toFixed(1)}`);
    }
    const d = `M${top.join("L")}L${low.join("L")}Z`;
    if (drawn.size > 500) drawn.clear();
    drawn.set(key, d);
    return d;
  }
  /** On a whole pixel of the screen: what is moved as a picture would blur. */
  const sharp = (x: number) => Math.round(x * devicePixelRatio) / devicePixelRatio;
  const stem = (n: string) => n.replace(/\.[^.]+$/, "");
</script>

{#snippet piece(kind: Kind, c: Clip | Sound, h: number, ghost: boolean)}
  {@const w = Math.max(3, lengthOf(c) * scale)}
  {@const lost = gone.has(c.path)}
  {@const why = kind === "video" ? differs(c.path) : null}
  {@const off = slipped.get(c.id)}
  {@const edge = Math.min(EDGE, w / 3)}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div
    class="piece {kind}"
    class:on={ghost || (sel.has(c.id) && !landing)}
    class:ghost
    class:left={!ghost && !makesRoom && held.has(c.id)}
    class:gone={lost}
    class:short={h < 30}
    data-id={c.id}
    style="{ghost ? `left:0; transform:translateX(${sharp(HEAD + c.start * scale)}px)` : `left:${HEAD + c.start * scale}px`}; width:{w}px; --edge:{edge}px{kind === 'audio' ? `; --out:${Math.max(0, (endOf(c) - ends) * scale)}px; --early:${Math.max(0, (begins - c.start) * scale)}px` : ''}"
    role="button"
    tabindex="-1"
    onpointerdown={(e) => down(e, kind, c.id, "move")}
    onpointermove={(e) => tool === "razor" && (blade = razorAt(e.clientX))}
    onpointerleave={() => (blade = null)}
    oncontextmenu={(e) => onmenu(e, { id: c.id }, Math.max(0, timeAt(e.clientX)))}
    ondblclick={() => onseek(c.start)}
    title={drag ? undefined : `${c.name}${lost ? "\nNot connected. Plug its drive in, or right-click to find it." : why ? `\nDiffers from most of the film: ${why}` : ""}`}
  >
    {#if kind === "video"}
      <span class="pics" style={!strips[c.path]?.count && posters[c.path] ? `background-image:url("${posters[c.path]}")` : ""} aria-hidden="true">
        {#each tiles(c as Clip, w, h - 2) as p (p.x)}<i style="left:{p.x}px;width:{p.w}px;{p.css}"></i>{/each}
      </span>
    {:else}
      <svg class="wave" width={w} height={h - 2} aria-hidden="true"><path d={outline(c as Sound, w, h - 2)} /></svg>
    {/if}
    {#if lost}<span class="lost">{w > 100 ? "Not connected" : "?"}</span>{/if}
    <!-- A clip's own sound says nothing its picture doesn't say already. -->
    {#if kind === "video" && w > 46 && h > 26 && !ghost}
      <span class="tag">{len(lengthOf(c))}{#if why}<b aria-label="Differs from most of the film">≠</b>{/if}</span>
    {/if}
    {#if w > 90 && (kind === "video" ? h > 40 : !c.link)}<span class="file">{stem(c.name)}</span>{/if}
    <span class="edge l" role="presentation" onpointerdown={(e) => down(e, kind, c.id, "in")}></span>
    <span class="edge r" role="presentation" onpointerdown={(e) => down(e, kind, c.id, "out")}></span>
    {#if off && !ghost}
      <button class="slip" onpointerdown={(e) => e.stopPropagation()} onclick={(e) => { e.stopPropagation(); onstep(off.sound); }} title="Picture and sound are {Math.abs(off.by).toFixed(2)} s apart. Click to put them back in step.">{off.by > 0 ? "+" : "−"}{Math.abs(off.by).toFixed(2)}</button>
    {/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="view {tool}"
  class:busy={!!drag?.live}
  data-mode={drag?.live ? drag.mode : ""}
  bind:this={view}
  bind:clientWidth={viewW}
  bind:clientHeight={viewH}
  onscroll={() => ((scrollX = view!.scrollLeft), (scrollY = view!.scrollTop))}
  onwheel={wheel}
  ondragover={over}
  ondragleave={left}
  ondrop={drop}
  style="--head:{HEAD}px"
>
  <div class="canvas" style="width:{canvasW}px; height:{Math.max(tall, viewH)}px">
    <div class="ruler" onpointerdown={scrub} role="slider" tabindex="-1" aria-label="Move through the film" aria-valuemin={0} aria-valuemax={Math.round(film)} aria-valuenow={Math.round(t)}>
      {#if edit.markIn != null || edit.markOut != null}
        {@const a = edit.markIn ?? 0}
        {@const b = edit.markOut ?? film}
        <i class="part" style="left:{HEAD + a * scale}px; width:{Math.max(2, (b - a) * scale)}px"></i>
      {/if}
      {#each marks as m (m)}<span style="left:{HEAD + m * scale}px">{clock(m)}</span>{/each}
      <i class="corner"></i>
      {#if !empty && t * scale >= scrollX - 4}<i class="knob" style="transform:translateX({HEAD + t * scale}px)"></i>{/if}
    </div>

    {#each rows as r (`${r.kind}${r.fresh ? "+" : r.track}`)}
      {@const track = r.fresh ? null : edit[r.kind][r.track]}
      <div
        class="lane {r.kind}"
        class:fresh={r.fresh}
        class:hot={target?.kind === r.kind && target.track === r.track}
        class:off={track?.off}
        style="top:{r.y}px; height:{r.h}px"
        data-track="{r.kind === 'video' ? 'V' : 'A'}{r.track + 1}"
        onpointerdown={(e) => lane(e, r.kind, r.track, r.fresh)}
        oncontextmenu={(e) => menuAt(e, r.kind, r.track)}
      >
        {#if r.fresh}
          {#if target?.kind === r.kind}<span class="invite" style="left:{scrollX + HEAD + 10}px">New track</span>{/if}
        {:else}
          {#if gap && gap.kind === r.kind && gap.track === r.track}<i class="gap" style="left:{HEAD + gap.a * scale}px; width:{(gap.b - gap.a) * scale}px"></i>{/if}
          {#each itemsOn(r.kind, r.track) as c (c.id)}
            {#if inSight(c)}{@render piece(r.kind, c, r.h, false)}{/if}
          {/each}
          {#each hits as h (`${h.id}${h.a}`)}
            {#if h.kind === r.kind && h.track === r.track}<i class="hit" style="left:{HEAD + h.a * scale}px; width:{Math.max(2, (h.b - h.a) * scale)}px"></i>{/if}
          {/each}
        {/if}
        {#if after}
          {#each ghostsOn(r.kind, r.track) as c (c.id)}
            {#if inSight(c)}{@render piece(r.kind, c, r.h, true)}{/if}
          {/each}
        {/if}
      </div>
      <!-- The names stay put; they're no part of the track. -->
      <div class="name" class:fresh={r.fresh} style="top:{r.y}px; height:{r.h}px; left:{scrollX}px" oncontextmenu={(e) => { if (!r.fresh) onmenu(e, { kind: r.kind, track: r.track }, -1); }}>
        {#if track}
          <span>{r.kind === "video" ? "V" : "A"}{r.track + 1}</span>
          <button onclick={() => ontrack(track.id, !track.off)} aria-pressed={!!track.off} title={r.kind === "video" ? (track.off ? "Show this track again" : "Hide this track") : track.off ? "Hear this track again" : "Silence this track"} aria-label={r.kind === "video" ? "Hide this track" : "Silence this track"}>
            {#if r.kind === "video"}
              <svg viewBox="0 0 24 24">{#if track.off}<path d="M4 4l16 16M9.9 5.2A10 10 0 0 1 21 12a13 13 0 0 1-2.6 3.3M6.3 7.2A13 13 0 0 0 3 12c1.8 3.7 5 6 9 6 1.2 0 2.3-.2 3.3-.6" />{:else}<path d="M3 12c1.8-3.7 5-6 9-6s7.2 2.3 9 6c-1.8 3.7-5 6-9 6s-7.2-2.3-9-6z" /><circle cx="12" cy="12" r="2.6" />{/if}</svg>
            {:else}
              <svg viewBox="0 0 24 24"><path d="M11 5 6.5 9H3v6h3.5L11 19z" />{#if track.off}<path d="m16 9.5 5 5M21 9.5l-5 5" />{:else}<path d="M15 9.5a4 4 0 0 1 0 5M17.8 7a8 8 0 0 1 0 10" />{/if}</svg>
            {/if}
          </button>
        {/if}
      </div>
    {/each}

    {#if edit.markIn != null}<i class="shade" style="left:{HEAD}px; width:{edit.markIn * scale}px"></i>{/if}
    {#if edit.markOut != null}<i class="shade" style="left:{HEAD + edit.markOut * scale}px; right:0"></i>{/if}
    {#if !empty}<div class="head" style="transform:translateX({HEAD + t * scale}px)" aria-hidden="true"></div>{/if}
    {#if blade != null}<div class="blade" style="left:{HEAD + blade * scale}px" aria-hidden="true"></div>{/if}
    {#if guide != null}<div class="guide" style="left:{HEAD + guide * scale}px" aria-hidden="true"></div>{/if}
    {#if makesRoom && (plan || landing)}
      <div class="room" style="left:{HEAD + lands * scale}px" aria-hidden="true"></div>
    {/if}
    {#if landing && !landing.next}
      {@const r = rowOf(landing.at.kind, landing.at.track)}
      <!-- From Explorer nobody knows how long it is until it's dropped. -->
      <i class="somewhere" style="left:{HEAD + landing.at.t * scale}px; top:{r.y}px; height:{r.h}px"></i>
    {/if}
    {#if box?.live}
      <i class="box" style="left:{HEAD + Math.min(box.t0, box.t1) * scale}px; width:{Math.abs(box.t1 - box.t0) * scale}px; top:{Math.min(box.y0, box.y1)}px; height:{Math.abs(box.y1 - box.y0)}px"></i>
    {/if}
  </div>
</div>
{#if said?.lines.length}
  <div class="said" class:stop={said.stop} class:flip={said.x > innerWidth - 260} style="left:{said.x}px; top:{said.y}px" role="status">{#each said.lines as l, i (i)}<span>{l}</span>{/each}</div>
{/if}

<style>
  .view {
    position: relative;
    height: 100%;
    min-height: 0;
    /* Always there, or the tracks would change height when it comes and goes. */
    overflow-x: scroll;
    overflow-y: auto;
    background: var(--bg);
    touch-action: none;
  }
  .canvas { position: relative; overflow: clip; user-select: none; }
  .ruler {
    position: sticky;
    top: 0;
    z-index: 12;
    height: 24px;
    background: var(--bg);
    border-bottom: 1px solid var(--border-soft);
    color: var(--text-faint);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    cursor: ew-resize;
  }
  .ruler span { position: absolute; top: 4px; padding-left: 5px; white-space: nowrap; pointer-events: none; }
  .ruler span::before { content: ""; position: absolute; left: 0; top: 2px; height: 14px; width: 1px; background: var(--border-strong); }
  .corner { position: sticky; left: 0; display: block; z-index: 2; width: var(--head); height: 100%; background: var(--bg); border-right: 1px solid var(--border-soft); }
  .knob { position: absolute; left: -6px; top: 5px; width: 13px; height: 14px; border-radius: 3px 3px 7px 7px; background: var(--text); pointer-events: none; }
  .part { position: absolute; bottom: 0; height: 5px; border-radius: 2px; background: var(--star); pointer-events: none; }
  .shade { position: absolute; z-index: 6; top: 24px; bottom: 0; background: color-mix(in srgb, var(--bg) 55%, transparent); pointer-events: none; }

  .lane { position: absolute; left: 0; right: 0; }
  .lane::before { content: ""; position: absolute; inset: 1px 0; background: color-mix(in srgb, var(--text) 3.5%, transparent); }
  .lane.fresh::before { background: none; }
  .lane.hot::before { background: color-mix(in srgb, var(--accent) 13%, transparent); }
  .lane.off .piece { opacity: 0.35; }
  .name {
    position: absolute;
    z-index: 10;
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: var(--head);
    padding: 0 3px 0 11px;
    background: var(--bg);
    border-right: 1px solid var(--border-soft);
    color: var(--text-dim);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }
  .name:not(.fresh) { box-shadow: inset 0 1px 0 var(--border-soft); }
  .name button { display: grid; place-items: center; width: 25px; height: 25px; border-radius: var(--radius-sm); color: var(--text-faint); }
  .name button:hover { color: var(--text); background: var(--bg-hover); }
  .name button[aria-pressed="true"] { color: var(--star); }
  .name svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .invite { position: absolute; top: 50%; transform: translateY(-50%); color: var(--accent); font-size: var(--fs-xs); pointer-events: none; }

  .piece {
    position: absolute;
    top: 1px;
    bottom: 1px;
    overflow: hidden;
    border-radius: 5px;
    background: var(--bg-elev);
    cursor: grab;
    /* A hairline between neighbours that touch. */
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.35), inset -2px 0 0 var(--bg);
  }
  .piece.on::after { content: ""; position: absolute; inset: 0; border: 2px solid var(--select); border-radius: 5px; pointer-events: none; }
  .piece.left { opacity: 0.3; }
  /* Moved by the graphics card, not drawn anew at every step. */
  .piece.ghost { z-index: 4; box-shadow: 0 3px 14px rgba(0, 0, 0, 0.4); pointer-events: none; will-change: transform; }
  .piece.gone { outline: 1px dashed var(--reject); outline-offset: -2px; }
  .piece.gone .pics, .piece.gone .wave { opacity: 0.35; }
  .razor .piece { cursor: crosshair; }
  .view[data-mode="move"], .view[data-mode="move"] * { cursor: grabbing !important; }
  .view[data-mode="in"], .view[data-mode="in"] *, .view[data-mode="out"], .view[data-mode="out"] * { cursor: ew-resize !important; }
  .view[data-mode="slip"], .view[data-mode="slip"] * { cursor: ew-resize !important; }
  .pics { position: absolute; inset: 0; background-size: auto 100%; background-repeat: repeat-x; }
  .pics i { position: absolute; top: 0; bottom: 0; background-repeat: no-repeat; }

  .piece.audio { background: color-mix(in srgb, var(--accent) 20%, var(--bg-elev)); }
  .wave { position: absolute; left: 0; top: 0; }
  .wave path { fill: color-mix(in srgb, var(--accent) 62%, transparent); }
  /* Before the first picture and after the last it isn't in the film. */
  .piece.audio::before { content: ""; position: absolute; z-index: 1; inset: 0; pointer-events: none; background: linear-gradient(90deg, color-mix(in srgb, var(--bg) 70%, transparent) var(--early), transparent 0 calc(100% - var(--out)), color-mix(in srgb, var(--bg) 70%, transparent) 0); }

  /* On pictures: always light on dark, whatever the scheme. */
  .tag, .file {
    position: absolute;
    left: 7px;
    z-index: 2;
    max-width: calc(100% - 14px);
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.62);
    color: #fff;
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
  .tag { bottom: 4px; }
  .file { top: 4px; }
  .audio .file { top: 3px; }
  .tag b { margin-left: 4px; color: #ffd27a; font-weight: var(--fw-semibold); }
  .lost { position: absolute; z-index: 2; left: 50%; top: 50%; transform: translate(-50%, -50%); padding: 2px 8px; border-radius: 4px; background: rgba(0, 0, 0, 0.7); color: #fff; font-size: var(--fs-sm); white-space: nowrap; pointer-events: none; }
  .slip { position: absolute; z-index: 5; right: calc(var(--edge) + 3px); top: 4px; height: 18px; padding: 0 6px; border-radius: 4px; background: var(--reject); color: var(--bg); font-size: var(--fs-xs); font-weight: var(--fw-semibold); font-variant-numeric: tabular-nums; cursor: pointer; }

  .edge { position: absolute; z-index: 3; top: 0; bottom: 0; width: var(--edge); cursor: ew-resize; }
  .edge.l { left: 0; }
  .edge.r { right: 0; }
  .edge::after { content: ""; position: absolute; top: 50%; left: 50%; width: 3px; height: 20px; max-height: 60%; transform: translate(-50%, -50%); border-radius: 2px; background: #fff; box-shadow: 0 0 2px rgba(0, 0, 0, 0.7); opacity: 0; }
  .piece:hover .edge::after { opacity: 0.55; }
  .edge:hover::after { opacity: 1 !important; width: 4px; }
  .razor .edge { display: none; }
  .busy .edge::after { opacity: 0 !important; }

  /* What a drop would cut away: over the lower part, so that what is carried
     still shows above it. */
  .hit {
    position: absolute;
    z-index: 5;
    top: 56%;
    bottom: 1px;
    border-radius: 0 0 4px 4px;
    border: 1px solid var(--reject);
    background: repeating-linear-gradient(-45deg, color-mix(in srgb, var(--reject) 78%, transparent) 0 5px, rgba(0, 0, 0, 0.5) 5px 10px);
    pointer-events: none;
  }
  .gap { position: absolute; top: 1px; bottom: 1px; border: 1px dashed var(--select); border-radius: 4px; background: color-mix(in srgb, var(--select) 12%, transparent); pointer-events: none; }
  .somewhere { position: absolute; z-index: 7; width: 90px; border-left: 3px solid var(--accent); background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 34%, transparent), transparent); pointer-events: none; }
  .box { position: absolute; z-index: 9; border: 1px solid var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); pointer-events: none; }
  .head { position: absolute; z-index: 8; left: 0; top: 0; bottom: 0; width: 0; pointer-events: none; will-change: transform; }
  .head::before { content: ""; position: absolute; left: -1px; top: 12px; bottom: 0; width: 2px; background: var(--text); box-shadow: 0 0 0 1px color-mix(in srgb, var(--bg) 60%, transparent); }
  .guide, .blade, .room { position: absolute; z-index: 9; top: 24px; bottom: 0; width: 1px; pointer-events: none; }
  .guide { background: var(--star); box-shadow: 0 0 0 0.5px var(--star); }
  .blade { background: var(--text); }
  .room { width: 3px; margin-left: -2px; border-radius: 2px; background: var(--accent); }
  .said {
    position: fixed;
    z-index: 90;
    transform: translate(14px, -100%) translateY(-12px);
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 5px 9px;
    border-radius: 6px;
    background: rgba(18, 20, 24, 0.92);
    color: #f4f5f7;
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
    white-space: pre;
    pointer-events: none;
  }
  .said.flip { transform: translate(calc(-100% - 14px), -100%) translateY(-12px); }
  .said span + span { color: #c9ccd3; }
  .said.stop span:last-child { color: #ffb4a8; }
</style>
