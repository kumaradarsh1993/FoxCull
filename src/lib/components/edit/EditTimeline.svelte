<script lang="ts">
  // The film laid out: covers over it, the clips end to end, songs under it.
  // Clips close up by themselves, so moving one is choosing its cut and
  // trimming one can't leave a hole. Every drag works on the edit as it was
  // when the drag began and is one step for undo; Esc puts it back.
  import { tick, untrack } from "svelte";
  import type { BeatInfo, FilmstripInfo } from "$lib/types";
  import {
    dropIntoFilm,
    filmLength,
    lengthOf,
    liftToCover,
    moveClips,
    moveCover,
    moveSong,
    nearestCut,
    placeClips,
    placeCovers,
    placeSongs,
    trim,
    type Clip,
    type Edit,
    type Placed,
    type Song,
  } from "$lib/edit/model";

  export type DropPlace = { lane: "film"; index: number } | { lane: "cover"; t: number };

  let {
    edit,
    t,
    playing,
    sel,
    snap,
    strips,
    posters,
    waves,
    gone,
    differs,
    onseek,
    onselect,
    onpreview,
    oncommit,
    oncancel,
    onpeek,
    onmenu,
    onspot,
    ondropclips,
    isclipdrag,
    onaddsong,
  }: {
    edit: Edit;
    t: number;
    playing: boolean;
    sel: Set<string>;
    snap: boolean;
    strips: Record<string, FilmstripInfo | null>;
    posters: Record<string, string | null>;
    waves: Record<string, BeatInfo | null>;
    gone: Set<string>;
    /** How a clip differs from the rest, or null. */
    differs: (path: string) => string | null;
    onseek: (t: number) => void;
    onselect: (ids: Set<string>) => void;
    /** Show this edit, not yet a step. */
    onpreview: (e: Edit) => void;
    oncommit: () => void;
    oncancel: () => void;
    onpeek: (at: { clip: Clip; at: number } | null) => void;
    /** A right-click on a clip, or on the empty timeline (id null). */
    onmenu: (e: MouseEvent, id: string | null) => void;
    /** Where the timeline was clicked last: that is where a paste goes. */
    onspot: (at: { lane: "film" | "cover"; t: number }) => void;
    ondropclips: (e: DragEvent, at: DropPlace) => void;
    isclipdrag: (e: DragEvent) => boolean;
    onaddsong: () => void;
  } = $props();

  const HEAD = 46; // the names column
  const PAD = 28; // room after the last clip
  const RULER_H = 22;
  const COVER_H = 40;
  const SONG_H = 40;

  let view = $state<HTMLDivElement | null>(null);
  let viewW = $state(0);
  let viewH = $state(0);
  let scrollX = $state(0);

  let film = $derived(filmLength(edit));
  let clips = $derived(placeClips(edit));
  let covers = $derived(placeCovers(edit));
  let songs = $derived(placeSongs(edit));
  // The clips get whatever height is left: they are what you look at.
  let clipH = $derived(Math.max(46, Math.min(150, viewH - RULER_H - COVER_H - SONG_H - 22)));

  // ── zoom ────────────────────────────────────────────────────────────────
  // Until it is zoomed by hand the whole film fits, whatever its length.
  let own = $state<number | null>(null);
  let fit = $derived(Math.max(0.4, (Math.max(200, viewW) - HEAD - PAD) / Math.max(3, film)));
  /** Held still while something is dragged, or the film would shrink under
   *  the pointer. */
  let frozen = $state<number | null>(null);
  let MAX = $derived(Math.max(400, fit * 1.5));
  let scale = $derived(frozen ?? (own == null ? fit : Math.max(fit, Math.min(MAX, own))));
  let width = $derived(Math.max(viewW, HEAD + film * scale + PAD));

  async function zoomTo(next: number, atX: number) {
    if (!view) return;
    const at = (view.scrollLeft + atX - HEAD) / scale;
    own = next <= fit * 1.001 ? null : Math.min(MAX, next);
    await tick();
    view.scrollLeft = Math.max(0, HEAD + at * scale - atX);
  }
  /** The middle of a zoom from the buttons: the playhead when it's in view. */
  const anchor = () => {
    const x = HEAD + t * scale - scrollX;
    return x > HEAD && x < viewW ? x : viewW / 2;
  };
  export const zoomBy = (f: number) => void zoomTo(scale * f, anchor());
  export const zoomFit = () => {
    own = null;
    if (view) view.scrollLeft = 0;
  };
  /** What is in sight, to come back to. */
  export const sight = () => ({ zoom: own, scroll: view?.scrollLeft ?? 0 });
  export async function lookAt(v: { zoom: number | null; scroll: number }) {
    own = v.zoom;
    await tick();
    await tick(); // the playhead's own scrolling comes first
    if (view) view.scrollLeft = v.scroll;
  }
  /** 0 = the whole film, 1 = as close as it goes. */
  export const zoomLevel = () => Math.log(scale / fit) / Math.log(MAX / fit);
  export const setZoom = (v: number) => void zoomTo(fit * Math.pow(MAX / fit, v), anchor());

  function wheel(e: WheelEvent) {
    if (e.ctrlKey) {
      e.preventDefault();
      if (view) void zoomTo(scale * Math.exp(-e.deltaY / 300), e.clientX - view.getBoundingClientRect().left);
    } else if (view && !e.shiftKey && Math.abs(e.deltaY) > Math.abs(e.deltaX) && width > viewW + 1) {
      // A plain mouse wheel moves along the film: there is nothing above or below.
      e.preventDefault();
      view.scrollLeft += e.deltaY;
    }
  }

  // The view turns the page when the playhead runs off it.
  $effect(() => {
    const x = HEAD + t * untrack(() => scale);
    untrack(() => {
      if (!view || drag) return;
      if (x < view.scrollLeft + HEAD || x > view.scrollLeft + viewW - 12) view.scrollLeft = Math.max(0, x - HEAD - 60);
    });
  });

  // ── ruler ───────────────────────────────────────────────────────────────
  let step = $derived([0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600].find((s) => s * scale >= 70) ?? 1200);
  let marks = $derived.by(() => {
    const from = Math.max(0, Math.floor((scrollX - HEAD) / scale / step));
    const to = Math.ceil((scrollX + viewW) / scale / step);
    return Array.from({ length: Math.max(0, to - from + 1) }, (_, i) => (from + i) * step).filter((s) => s * scale < width - HEAD);
  });
  const clock = (s: number) => {
    const m = Math.floor(s / 60);
    const r = s - m * 60;
    return `${m}:${(step < 1 ? r.toFixed(1) : String(Math.floor(r + 1e-6))).padStart(step < 1 ? 4 : 2, "0")}`;
  };
  const len = (s: number) => (s < 9.95 ? `${s.toFixed(1)}s` : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`);

  const timeAt = (clientX: number) => (view ? (clientX - view.getBoundingClientRect().left + view.scrollLeft - HEAD) / scale : 0);

  function scrub(e: PointerEvent, lane: "film" | "cover" = "film") {
    if (e.button !== 0) {
      // The menu this opens has "Paste here".
      if (e.button === 2) onspot({ lane, t: Math.max(0, Math.min(film, timeAt(e.clientX))) });
      return;
    }
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const go = (x: number) => {
      const at = Math.max(0, Math.min(film, timeAt(x)));
      onseek(at);
      onspot({ lane, t: at });
    };
    go(e.clientX);
    const mv = (ev: PointerEvent) => go(ev.clientX);
    const end = () => {
      el.removeEventListener("pointermove", mv);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
    };
    el.addEventListener("pointermove", mv);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  }

  // ── snapping ────────────────────────────────────────────────────────────
  let guide = $state<number | null>(null);
  /** Things worth landing on: the playhead, every cut, covers, songs and the
   *  strong beats of the songs. */
  function targets(base: Edit, skip: string): number[] {
    const out = [t, 0];
    for (const p of placeClips(base)) if (p.item.id !== skip) out.push(p.start, p.end);
    for (const p of placeCovers(base)) if (p.item.id !== skip) out.push(p.start, p.end);
    for (const p of placeSongs(base)) {
      if (p.item.id === skip) continue;
      out.push(p.start, p.end);
      for (const b of waves[p.item.path]?.major ?? []) if (b >= p.item.inS && b <= p.item.outS) out.push(p.start + b - p.item.inS);
    }
    return out;
  }
  /** Shift `edges` by the least that lands one of them on a target. */
  function snapped(edges: number[], base: Edit, skip: string, free: boolean): number {
    guide = null;
    if (!snap || free) return 0;
    const reach = 9 / scale;
    let best = 0;
    let bestD = reach;
    for (const target of targets(base, skip))
      for (const e of edges) {
        const d = target - e;
        if (Math.abs(d) < bestD) {
          bestD = Math.abs(d);
          best = d;
          guide = target;
        }
      }
    return best;
  }

  // ── drags ───────────────────────────────────────────────────────────────
  type Kind = "clip" | "cover" | "song";
  type Drag = {
    kind: Kind;
    mode: "move" | "in" | "out";
    id: string;
    ids: Set<string>;
    base: Edit;
    x0: number;
    y0: number;
    /** Scroll position at the start, so the drag survives scrolling. */
    s0: number;
    dx: number;
    dy: number;
    live: boolean;
    /** Where it would land. */
    cut: number | null;
    over: number | null;
    /** While the front of a clip is trimmed, it and all after it stand still. */
    hold: number;
  };
  let drag = $state.raw<Drag | null>(null);
  let filmLane = $state<HTMLDivElement | null>(null);
  let coverLane = $state<HTMLDivElement | null>(null);

  const inLane = (el: HTMLElement | null, y: number, slack = 0) => {
    const r = el?.getBoundingClientRect();
    return !!r && y >= r.top - slack && y <= r.bottom + slack;
  };

  function down(e: PointerEvent, kind: Kind, id: string, mode: Drag["mode"]) {
    if (e.button === 2) {
      e.stopPropagation();
      onspot({ lane: "film", t: timeAt(e.clientX) });
    }
    if (e.button !== 0) return;
    e.stopPropagation();
    if (mode !== "move" && !sel.has(id)) onselect(new Set([id]));
    const together = kind === "clip" && mode === "move" && sel.has(id);
    drag = {
      kind,
      mode,
      id,
      ids: new Set(together ? edit.clips.filter((c) => sel.has(c.id)).map((c) => c.id) : [id]),
      base: edit,
      x0: e.clientX,
      y0: e.clientY,
      s0: view?.scrollLeft ?? 0,
      dx: 0,
      dy: 0,
      live: false,
      cut: null,
      over: null,
      hold: 0,
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    const dx = e.clientX - drag.x0 + (view?.scrollLeft ?? 0) - drag.s0;
    const dy = e.clientY - drag.y0;
    if (!drag.live && Math.hypot(dx, dy) < (drag.mode === "move" ? 5 : 1)) return;
    frozen = scale;
    const d: Drag = { ...drag, dx, dy, live: true, cut: null, over: null };
    if (d.mode === "move") carry(d, e);
    else pull(d, e.altKey);
    drag = d;
    // Near either side the timeline moves along.
    const r = view!.getBoundingClientRect();
    if (e.clientX > r.right - 30) view!.scrollLeft += 14;
    else if (e.clientX < r.left + HEAD + 12) view!.scrollLeft -= 14;
  }

  function carry(d: Drag, e: PointerEvent) {
    const base = d.base;
    if (d.kind === "clip") {
      const p = placeClips(base).find((x) => x.item.id === d.id)!;
      // Dragged up off the film it becomes a cover, unless it is all there is.
      if (inLane(coverLane, e.clientY, 6) && d.ids.size < base.clips.length) {
        const start = Math.max(0, p.start + d.dx / scale);
        d.over = Math.max(0, start + snapped([start, start + lengthOf(p.item)], base, d.id, e.altKey));
      } else {
        guide = null;
        const cut = nearestCut(base, timeAt(e.clientX));
        d.cut = moveClips(base, d.ids, cut) === base ? null : cut;
      }
    } else if (d.kind === "cover") {
      const p = placeCovers(base).find((x) => x.item.id === d.id)!;
      if (inLane(filmLane, e.clientY)) {
        guide = null;
        d.cut = nearestCut(base, timeAt(e.clientX));
        onpreview(base);
      } else {
        const start = p.start + d.dx / scale;
        onpreview(moveCover(base, d.id, start + snapped([start, p.end - p.start + start], base, d.id, e.altKey)));
      }
    } else {
      const p = placeSongs(base).find((x) => x.item.id === d.id)!;
      const start = p.start + d.dx / scale;
      onpreview(moveSong(base, d.id, start + snapped([start, p.end - p.start + start], base, d.id, e.altKey)));
    }
  }

  function pull(d: Drag, free: boolean) {
    const base = d.base;
    const p = [...placeClips(base), ...placeCovers(base), ...placeSongs(base)].find((x) => x.item.id === d.id)! as Placed<Clip | Song>;
    const edge = (d.mode === "in" ? p.start : p.end) + d.dx / scale;
    const at = edge + snapped([edge], base, d.id, free);
    const v = d.mode === "in" ? p.item.inS + (at - p.start) : p.item.inS + (at - p.start);
    const next = trim(base, d.id, d.mode as "in" | "out", v);
    onpreview(next);
    const now = [...next.clips, ...next.covers].find((c) => c.id === d.id);
    if (now) {
      if (d.kind === "clip" && d.mode === "in") d.hold = now.inS - (p.item as Clip).inS;
      onpeek({ clip: now, at: d.mode === "in" ? now.inS : Math.max(now.inS, now.outS - 0.04) });
    }
  }

  function stop() {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", cancel);
    drag = null;
    guide = null;
    frozen = null;
  }
  function up(e: PointerEvent) {
    const d = drag;
    stop();
    if (!d) return;
    if (!d.live) return click(e, d);
    if (d.mode !== "move") onpeek(null);
    if (d.kind === "clip" && d.mode === "move") {
      if (d.over != null) onpreview(liftToCover(d.base, d.ids, d.over));
      else if (d.cut != null) onpreview(moveClips(d.base, d.ids, d.cut));
    } else if (d.kind === "cover" && d.mode === "move" && d.cut != null) onpreview(dropIntoFilm(d.base, d.id, d.cut));
    if (!sel.has(d.id)) onselect(new Set([d.id]));
    oncommit();
  }
  function cancel() {
    if (!drag) return;
    const pulled = drag.live && drag.mode !== "move";
    stop();
    oncancel();
    if (pulled) onpeek(null);
  }
  /** Esc in the middle of a drag; false when there is none. */
  export function abort(): boolean {
    if (!drag?.live) return false;
    cancel();
    return true;
  }

  function click(e: PointerEvent, d: Drag) {
    if (d.mode !== "move") return;
    const order = [...edit.clips, ...edit.covers, ...edit.songs].map((c) => c.id);
    if (e.ctrlKey || e.metaKey) {
      const next = new Set(sel);
      if (!next.delete(d.id)) next.add(d.id);
      onselect(next);
      return;
    }
    if (e.shiftKey && sel.size) {
      const first = order.findIndex((id) => sel.has(id));
      const at = order.indexOf(d.id);
      onselect(new Set(order.slice(Math.min(first, at), Math.max(first, at) + 1)));
      return;
    }
    onselect(new Set([d.id]));
    // Show what was clicked, unless it's on screen already.
    const p = [...clips, ...covers].find((x) => x.item.id === d.id);
    if (p && !playing && (t < p.start - 1e-3 || t >= p.end - 1e-3)) onseek(p.start);
    onspot({ lane: "film", t: timeAt(e.clientX) });
  }

  // ── a drop from the library ─────────────────────────────────────────────
  let landing = $state.raw<DropPlace | null>(null);
  function over(e: DragEvent, lane: "film" | "cover") {
    if (!isclipdrag(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    const at = Math.max(0, timeAt(e.clientX));
    if (lane === "film" || !edit.clips.length) landing = { lane: "film", index: nearestCut(edit, at) };
    else landing = { lane: "cover", t: Math.min(film, Math.max(0, at + snapped([at], edit, "", e.altKey))) };
  }
  function drop(e: DragEvent) {
    const at = landing;
    landing = null;
    guide = null;
    if (!at || !isclipdrag(e)) return;
    e.preventDefault();
    e.stopPropagation();
    ondropclips(e, at);
  }
  const leave = () => {
    landing = null;
    guide = null;
  };

  let cutMark = $derived.by(() => {
    const i = drag?.live ? drag.cut : landing?.lane === "film" ? landing.index : null;
    if (i == null) return null;
    return i >= clips.length ? film : clips[i].start;
  });
  let ghost = $derived.by(() => {
    if (drag?.live && drag.over != null) return { t: drag.over, len: edit.clips.filter((c) => drag!.ids.has(c.id)).reduce((s, c) => s + lengthOf(c), 0) };
    return landing?.lane === "cover" ? { t: landing.t, len: 0 } : null;
  });

  // ── what a clip looks like ──────────────────────────────────────────────
  /** Where to draw it: the front being trimmed follows the pointer, and what
   *  comes after stays where it was until the drag ends. */
  function xOf(p: Placed<Clip>, i: number): number {
    if (drag?.live && drag.hold && i >= clips.findIndex((c) => c.item.id === drag!.id)) return (p.start + drag.hold) * scale;
    return p.start * scale;
  }
  /** Its own frames along it, only those in sight. */
  function tiles(c: Clip, x: number, w: number, h: number): { x: number; css: string; w: number }[] {
    const f = strips[c.path];
    if (!f?.count || !f.tile_w || !f.tile_h) return [];
    const tw = Math.max(18, (h * f.tile_w) / f.tile_h);
    const from = Math.max(0, Math.floor((scrollX - HEAD - x - 100) / tw));
    const to = Math.min(Math.ceil(w / tw), Math.ceil((scrollX + viewW - HEAD - x + 100) / tw));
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
  /** A song's loudness as a filled outline, `w` wide. */
  function outline(s: Song, w: number, h: number): string {
    const b = waves[s.path];
    if (!b?.wave.length) return "";
    const n = Math.max(2, Math.min(900, Math.round(w / 2)));
    const top: string[] = [];
    const low: string[] = [];
    for (let i = 0; i <= n; i++) {
      const a = Math.floor((s.inS + (lengthOf(s) * i) / n) * b.wave_rate);
      const z = Math.max(a + 1, Math.floor((s.inS + (lengthOf(s) * (i + 1)) / n) * b.wave_rate));
      let v = 0;
      for (let k = a; k < z && k < b.wave.length; k++) v = Math.max(v, b.wave[k]);
      const y = Math.max(0.6, v * (h / 2 - 2));
      const x = ((i / n) * w).toFixed(1);
      top.push(`${x},${(h / 2 - y).toFixed(1)}`);
      low.unshift(`${x},${(h / 2 + y).toFixed(1)}`);
    }
    return `M${top.join("L")}L${low.join("L")}Z`;
  }
  let empty = $derived(!edit.clips.length);
</script>

{#snippet body(c: Clip, x: number, w: number, h: number)}
  <span class="pics" style={!strips[c.path]?.count && posters[c.path] ? `background-image:url("${posters[c.path]}")` : ""} aria-hidden="true">
    {#each tiles(c, x, w, h) as p (p.x)}<i style="left:{p.x}px;width:{p.w}px;{p.css}"></i>{/each}
  </span>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="view"
  bind:this={view}
  bind:clientWidth={viewW}
  bind:clientHeight={viewH}
  onscroll={() => (scrollX = view!.scrollLeft)}
  onwheel={wheel}
  style="--head:{HEAD}px; --clip-h:{clipH}px; --cover-h:{COVER_H}px; --song-h:{SONG_H}px"
>
  <div class="canvas" style="width:{width}px" oncontextmenu={(e) => onmenu(e, null)}>
    <div class="ruler" onpointerdown={scrub} role="slider" tabindex="-1" aria-label="Move through the film" aria-valuemin={0} aria-valuemax={Math.round(film)} aria-valuenow={Math.round(t)}>
      {#each marks as m (m)}<span style="left:{HEAD + m * scale}px">{clock(m)}</span>{/each}
    </div>

    <!-- covers -->
    <div class="lane cover" class:hot={landing?.lane === "cover" || drag?.over != null} class:none={!covers.length} bind:this={coverLane} onpointerdown={(e) => scrub(e, "cover")} ondragover={(e) => over(e, "cover")} ondragleave={leave} ondrop={drop}>
      <span class="name" title="A clip up here covers the ones below. Their sound goes on.">Cover</span>
      {#if !covers.length && !ghost && !empty}<span class="invite">Drop a clip here to show it over the film, with the film's sound going on</span>{/if}
      {#each covers as p (p.item.id)}
        {@const w = Math.max(6, lengthOf(p.item) * scale)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="clip"
          class:on={sel.has(p.item.id)}
          class:past={p.start >= film}
          class:gone={gone.has(p.item.path)}
          class:lifted={drag?.live && drag.id === p.item.id && drag.cut != null}
          style="left:{HEAD + p.start * scale}px; width:{w}px"
          role="button"
          tabindex="-1"
          onpointerdown={(e) => down(e, "cover", p.item.id, "move")}
          oncontextmenu={(e) => onmenu(e, p.item.id)}
          title="{p.item.name}{gone.has(p.item.path) ? '\nFile not found. Plug its drive in, or right-click to find it.' : ''}"
        >
          {@render body(p.item, p.start * scale, w, COVER_H - 6)}
          <span class="edge l" onpointerdown={(e) => down(e, "cover", p.item.id, "in")}></span>
          {#if w > 70}<span class="tag">{len(lengthOf(p.item))}</span>{/if}
          <span class="edge r" onpointerdown={(e) => down(e, "cover", p.item.id, "out")}></span>
        </div>
      {/each}
      {#if ghost}<i class="ghost" style="left:{HEAD + ghost.t * scale}px; width:{Math.max(3, ghost.len * scale)}px"></i>{/if}
    </div>

    <!-- the film -->
    <div class="lane film" class:hot={landing?.lane === "film"} bind:this={filmLane} onpointerdown={scrub} ondragover={(e) => over(e, "film")} ondragleave={leave} ondrop={drop}>
      <span class="name">Film</span>
      {#each clips as p, i (p.item.id)}
        {@const w = Math.max(3, lengthOf(p.item) * scale)}
        {@const x = xOf(p, i)}
        {@const why = differs(p.item.path)}
        {@const carried = !!drag?.live && drag.kind === "clip" && drag.mode === "move" && drag.ids.has(p.item.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="clip"
          class:on={sel.has(p.item.id)}
          class:gone={gone.has(p.item.path)}
          class:carried
          class:still={!!drag?.live}
          style="left:{HEAD + x}px; width:{w}px;{carried ? `transform:translate(${drag!.dx}px,${drag!.dy}px)` : ''}"
          role="button"
          tabindex="-1"
          onpointerdown={(e) => down(e, "clip", p.item.id, "move")}
          oncontextmenu={(e) => onmenu(e, p.item.id)}
          title="{p.item.name}{gone.has(p.item.path) ? '\nFile not found. Plug its drive in, or right-click to find it.' : why ? `\nDiffers from the rest: ${why}` : ''}"
        >
          {@render body(p.item, x, w, clipH)}
          <span class="edge l" onpointerdown={(e) => down(e, "clip", p.item.id, "in")}></span>
          {#if gone.has(p.item.path)}<span class="lost">{w > 110 ? "File not found" : "?"}</span>{/if}
          {#if w > 46}
            <span class="tag">
              {len(lengthOf(p.item))}
              {#if p.item.volume < 0.001}<svg viewBox="0 0 24 24" aria-label="Its sound is off"><path d="M11 5 6.5 9H3v6h3.5L11 19zM16 9.5l5 5M21 9.5l-5 5" /></svg>{/if}
              {#if why}<b aria-label="Differs from the rest">≠</b>{/if}
            </span>
          {/if}
          {#if w > 120}<span class="file">{p.item.name}</span>{/if}
          <span class="edge r" onpointerdown={(e) => down(e, "clip", p.item.id, "out")}></span>
        </div>
      {/each}
      {#if cutMark != null}<i class="cut" style="left:{HEAD + cutMark * scale}px"></i>{/if}
    </div>

    <!-- songs -->
    <div class="lane song" onpointerdown={scrub}>
      <span class="name">Song</span>
      {#if !songs.length && !empty}
        <button class="add" onpointerdown={(e) => e.stopPropagation()} onclick={onaddsong}>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>Add a song
        </button>
      {/if}
      {#each songs as p (p.item.id)}
        {@const w = Math.max(6, lengthOf(p.item) * scale)}
        <!-- Past the end of the film nothing plays; it's drawn so it can be
             pulled back, but never makes the timeline longer. -->
        {@const seen = Math.min(w, Math.max(6, width - HEAD - p.start * scale - 4))}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="tune"
          class:on={sel.has(p.item.id)}
          class:gone={gone.has(p.item.path)}
          style="left:{HEAD + p.start * scale}px; width:{seen}px; --out:{Math.max(0, seen - (film - p.start) * scale)}px"
          role="button"
          tabindex="-1"
          onpointerdown={(e) => down(e, "song", p.item.id, "move")}
          oncontextmenu={(e) => onmenu(e, p.item.id)}
          title={p.item.name}
        >
          <svg class="wave" width={w} height={SONG_H - 6} aria-hidden="true"><path d={outline(p.item, w, SONG_H - 6)} /></svg>
          <span class="file">{p.item.name.replace(/\.[^.]+$/, "")}</span>
          <span class="edge l" onpointerdown={(e) => down(e, "song", p.item.id, "in")}></span>
          <span class="edge r" onpointerdown={(e) => down(e, "song", p.item.id, "out")}></span>
        </div>
      {/each}
    </div>

    {#if !empty}<div class="head" style="transform:translateX({HEAD + t * scale}px)" aria-hidden="true"><i></i></div>{/if}
    {#if guide != null}<div class="guide" style="left:{HEAD + guide * scale}px" aria-hidden="true"></div>{/if}
  </div>
</div>

<style>
  .view {
    position: relative;
    height: 100%;
    min-height: 0;
    overflow-x: auto;
    overflow-y: hidden;
    background: var(--bg);
  }
  /* clip: the last label on the ruler must not make it scroll. */
  .canvas { position: relative; min-height: 100%; overflow: clip; user-select: none; }
  .ruler {
    position: relative;
    height: 22px;
    color: var(--text-faint);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    cursor: ew-resize;
    touch-action: none;
  }
  .ruler span { position: absolute; top: 3px; padding-left: 5px; white-space: nowrap; pointer-events: none; }
  .ruler span::before { content: ""; position: absolute; left: 0; top: 2px; height: 14px; width: 1px; background: var(--border-strong); }

  .lane { position: relative; touch-action: none; }
  .lane.cover { height: var(--cover-h); }
  .lane.film { height: var(--clip-h); margin: 3px 0; background: color-mix(in srgb, var(--text) 4%, transparent); }
  .lane.song { height: var(--song-h); }
  .lane.hot { background: color-mix(in srgb, var(--accent) 14%, transparent); }
  .name {
    position: sticky;
    left: 0;
    z-index: 6;
    display: grid;
    place-items: center;
    width: var(--head);
    height: 100%;
    background: var(--bg);
    border-right: 1px solid var(--border-soft);
    color: var(--text-faint);
    font-size: var(--fs-xs);
  }
  .invite {
    position: absolute;
    left: calc(var(--head) + 10px);
    top: 50%;
    transform: translateY(-50%);
    max-width: calc(100% - var(--head) - 20px);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-faint);
    font-size: var(--fs-sm);
    pointer-events: none;
  }
  .add {
    position: absolute;
    left: calc(var(--head) + 6px);
    top: 7px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 27px;
    padding: 0 11px 0 8px;
    border-radius: var(--radius-sm);
    border: 1px dashed var(--border-strong);
    color: var(--text-dim);
    font-size: var(--fs-sm);
  }
  .add:hover { color: var(--text); border-color: var(--accent); background: var(--bg-hover); }
  .add svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; }

  .clip, .tune {
    position: absolute;
    top: 0;
    height: 100%;
    overflow: hidden;
    border-radius: 6px;
    background: var(--bg-elev);
    cursor: grab;
    touch-action: none;
  }
  /* A hairline between neighbours that touch. */
  .clip { box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.35); border-right: 2px solid var(--bg); transition: left 0.16s ease; }
  .clip.still { transition: none; }
  .lane.cover .clip, .tune { top: 3px; height: calc(100% - 6px); }
  .clip.on::after, .tune.on::after {
    content: "";
    position: absolute;
    inset: 0;
    border: 2px solid var(--select);
    border-radius: 6px;
    pointer-events: none;
  }
  .clip.carried { z-index: 9; opacity: 0.86; cursor: grabbing; box-shadow: var(--shadow); }
  .clip.lifted { opacity: 0.35; }
  .clip.past { opacity: 0.4; }
  .clip.gone, .tune.gone { outline: 1px dashed var(--reject); outline-offset: -2px; }
  .clip.gone .pics, .tune.gone .wave { opacity: 0.35; }
  .pics { position: absolute; inset: 0; background-size: auto 100%; background-repeat: repeat-x; }
  .pics i { position: absolute; top: 0; bottom: 0; background-repeat: no-repeat; }
  /* On pictures: always light on dark, whatever the scheme. */
  .tag, .clip .file {
    position: absolute;
    left: 9px;
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(0, 0, 0, 0.62);
    color: #fff;
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    pointer-events: none;
  }
  .tag { bottom: 5px; display: inline-flex; align-items: center; gap: 4px; }
  .lane.cover .tag { bottom: 50%; transform: translateY(50%); }
  .tag svg { width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; }
  .tag b { color: #ffd27a; font-weight: var(--fw-semibold); }
  .lost { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); padding: 2px 8px; border-radius: 4px; background: rgba(0, 0, 0, 0.7); color: #fff; font-size: var(--fs-sm); white-space: nowrap; pointer-events: none; }
  .clip .file { top: 5px; max-width: calc(100% - 18px); overflow: hidden; text-overflow: ellipsis; }
  .edge { position: absolute; top: 0; bottom: 0; width: 9px; z-index: 2; cursor: ew-resize; touch-action: none; }
  .edge.l { left: 0; }
  .edge.r { right: 0; }
  .edge::after { content: ""; position: absolute; top: 50%; left: 3px; width: 3px; height: 18px; max-height: 60%; transform: translateY(-50%); border-radius: 2px; background: #fff; box-shadow: 0 0 2px rgba(0, 0, 0, 0.7); opacity: 0; }
  .clip:hover .edge::after, .clip.on .edge::after, .tune:hover .edge::after, .tune.on .edge::after { opacity: 0.92; }

  .tune { background: color-mix(in srgb, var(--accent) 20%, var(--bg-elev)); color: var(--text); }
  .tune .wave { position: absolute; inset: 0 auto 0 0; }
  .tune .wave path { fill: color-mix(in srgb, var(--accent) 62%, transparent); }
  .tune .file { position: absolute; left: 10px; top: 3px; max-width: calc(100% - 20px); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-xs); text-shadow: 0 0 3px var(--bg-elev), 0 0 3px var(--bg-elev); pointer-events: none; }
  /* The part after the last clip isn't heard. */
  .tune::before { content: ""; position: absolute; z-index: 1; top: 0; bottom: 0; right: 0; width: var(--out); background: color-mix(in srgb, var(--bg) 72%, transparent); pointer-events: none; }

  .ghost { position: absolute; top: 3px; bottom: 3px; z-index: 7; border-radius: 6px; border: 2px solid var(--accent); background: color-mix(in srgb, var(--accent) 26%, transparent); pointer-events: none; }
  .cut { position: absolute; z-index: 10; top: -4px; bottom: -4px; width: 4px; margin-left: -3px; border-radius: 2px; background: var(--accent); pointer-events: none; }
  .head { position: absolute; z-index: 5; left: 0; top: 0; bottom: 0; width: 0; pointer-events: none; will-change: transform; }
  .head::before { content: ""; position: absolute; left: -1px; top: 8px; bottom: 0; width: 2px; background: var(--text); box-shadow: 0 0 0 1px color-mix(in srgb, var(--bg) 60%, transparent); }
  .head i { position: absolute; left: -6px; top: 3px; width: 12px; height: 13px; border-radius: 3px 3px 6px 6px; background: var(--text); }
  .guide { position: absolute; z-index: 8; top: 0; bottom: 0; width: 1px; background: var(--star); pointer-events: none; }
  @media (prefers-reduced-motion: reduce) { .clip { transition: none; } }
</style>
