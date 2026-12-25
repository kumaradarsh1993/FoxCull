<script lang="ts" generics="T">
  // The library's photo grid: virtualized, with or without sections, photos in
  // their own shape or as squares. Where things go is worked out in
  // `grid-layout.ts`; this draws the part in view and keeps your place.
  import type { Snippet } from "svelte";
  import { tick, untrack } from "svelte";
  import { api } from "$lib/api";
  import { setScrolling } from "$lib/thumbnail-loader";
  import { itemBeside, layoutGrid, lineAt, lineOf, type GridSection } from "$lib/grid-layout";
  import EventRail, { RAIL_W, type EventRun } from "./EventRail.svelte";

  let {
    items,
    keyOf,
    aspects,
    groups = null,
    size = 176,
    caption = 0,
    activeIndex = 0,
    eventRuns = [],
    selectedIn,
    onsection,
    cell,
  }: {
    items: T[];
    keyOf: (item: T) => string;
    /** Width over height per item; null = squares. */
    aspects: number[] | null;
    /** Headings, in the same order as `items`; null = one plain run. */
    groups?: GridSection[] | null;
    /** The size slider: a square's smallest side, or what sets the line height. */
    size?: number;
    /** Room under each photo for its file name. */
    caption?: number;
    activeIndex?: number;
    /** Contiguous stretches of `items` in one event, drawn as a left-gutter banner. */
    eventRuns?: EventRun[];
    /** How many of the `n` items from `start` are selected. */
    selectedIn: (start: number, n: number) => number;
    /** The heading's tick was pressed: select those items, or clear them. */
    onsection: (start: number, n: number, on: boolean) => void;
    cell: Snippet<[T, number]>;
  } = $props();

  const GAP = 6;
  /** Between lines: room for a stack's edge or line and the pick/reject tabs. */
  const LINE_GAP = 14;
  const PAD = 14;
  const OVERSCAN = 700;

  let viewport = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let vpWidth = $state(0);
  let vpHeight = $state(0);

  // Reserved for the whole grid while any event is in view: a gutter that came
  // and went as you scrolled would move every photo.
  let rail = $derived(eventRuns.length ? RAIL_W : 0);
  // A landscape photo at this line height covers about what it did inside a
  // square of `size`, with none of the empty bands above and below it.
  let row = $derived(aspects ? size * 0.86 : size);
  /** A long folder grouped by date gets a timeline in place of the scrollbar. */
  let timeline = $derived((groups?.filter((g) => g.tick).length ?? 0) > 2 && items.length > 60);
  let layout = $derived(
    layoutGrid({
      count: items.length,
      aspects,
      sections: groups,
      width: vpWidth - rail - PAD * 2 - (timeline ? 30 : 0),
      row,
      gap: GAP,
      lineGap: LINE_GAP,
      caption,
    }),
  );
  let totalH = $derived(layout.height + PAD * 2);

  // ── what is in view ────────────────────────────────────────────────────────
  let range = $derived.by(() => {
    const { lines } = layout;
    const a = lineAt(lines, scrollTop - PAD - OVERSCAN);
    let b = a;
    while (b < lines.length && lines[b].y < scrollTop + vpHeight + OVERSCAN) b++;
    return a < b ? { from: lines[a].from, to: lines[b - 1].to } : { from: 0, to: 0 };
  });
  let shownHeads = $derived(
    layout.heads.filter((h) => h.y + h.h > scrollTop - OVERSCAN && h.y < scrollTop + vpHeight + OVERSCAN),
  );

  // Cells are recycled: item `i` is drawn in slot `i % pool`, and the pool only
  // grows, so scrolling changes which photo a slot shows instead of destroying
  // and creating tiles.
  let pool = $state(0);
  $effect(() => {
    const need = range.to - range.from + 24;
    if (need > untrack(() => pool)) pool = need;
  });
  let slots = $derived.by(() => {
    const out: number[] = new Array(pool).fill(-1);
    if (pool) for (let i = range.from; i < range.to; i++) out[i % pool] = i;
    return out;
  });

  $effect(() => {
    const el = viewport;
    if (!el) return;
    const measure = () => {
      vpWidth = el.clientWidth;
      vpHeight = el.clientHeight;
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  });

  // ── keep your place ────────────────────────────────────────────────────────
  // Shapes arrive a moment after a new folder opens, the size slider moves, the
  // window is resized, a photo above is deleted: each lays the grid out again.
  // The photo you were looking at stays where it was on screen.
  let anchor: { key: string; index: number; off: number } | null = null;
  function remember() {
    if (scrollTop < 4 || !layout.lines.length) {
      anchor = null; // at the top stays at the top
      return;
    }
    const inView = (i: number) => layout.y[i] + layout.h[i] > scrollTop && layout.y[i] < scrollTop + vpHeight;
    const line = layout.lines[Math.min(layout.lines.length - 1, lineAt(layout.lines, scrollTop - PAD))];
    const index = activeIndex < items.length && inView(activeIndex) ? activeIndex : line.from;
    if (items[index]) anchor = { key: keyOf(items[index]), index, off: layout.y[index] - scrollTop };
  }
  let settling = false;
  $effect(() => {
    const l = layout;
    void tick().then(() =>
      untrack(() => {
        const el = viewport;
        if (!el || l !== layout) return;
        const a = anchor;
        let top = a ? el.scrollTop : 0;
        if (a) {
          let i = items[a.index] && keyOf(items[a.index]) === a.key ? a.index : items.findIndex((it) => keyOf(it) === a.key);
          if (i >= 0) top = l.y[i] - a.off;
        }
        if (Math.abs(top - el.scrollTop) > 1) {
          settling = true;
          el.scrollTop = top;
        }
        scrollTop = el.scrollTop;
      }),
    );
  });

  // Read scroll directly (never via rAF: WebView2 can pause an outstanding rAF
  // mid-gesture and strand the range), with a settle timer as a safety net.
  let lastTop = 0;
  let lastScrollAt = 0;
  let recentMove = 0;
  let settleTimer: ReturnType<typeof setTimeout> | undefined;
  let moving = $state(false);
  function onScroll() {
    const el = viewport;
    if (!el) return;
    const top = el.scrollTop;
    const now = performance.now();
    const delta = Math.abs(top - lastTop);
    recentMove = now - lastScrollAt < 120 ? recentMove + delta : delta;
    lastScrollAt = now;
    lastTop = top;
    scrollTop = top;
    if (settling) {
      settling = false; // we moved it, to keep the picture still
      return;
    }
    remember();
    moving = true;
    // Hold back image loading during a fast fling: those tiles are gone again
    // before their picture would arrive.
    if (delta > row * 1.5 || recentMove > row * 2.5) setScrolling(true);
    clearTimeout(settleTimer);
    settleTimer = setTimeout(() => {
      if (viewport && scrollTop !== viewport.scrollTop) scrollTop = viewport.scrollTop;
      setScrolling(false);
      recentMove = 0;
      moving = false;
      void api.logNote(`grid-scroll top=${Math.round(viewport?.scrollTop ?? 0)} cells=${range.to - range.from} pool=${pool}`);
    }, 160);
  }
  $effect(() => () => {
    clearTimeout(settleTimer);
    setScrolling(false); // never leave the loader paused if we unmount mid-fling
  });

  /** Bring an item into view. `center` puts it mid-window (back from Focus). */
  export function scrollToIndex(i: number, center = false) {
    const el = viewport;
    if (!el || i < 0 || i >= items.length) return;
    const y = layout.y[i] + PAD;
    const h = layout.h[i];
    if (center) {
      el.scrollTop = Math.max(0, y - (vpHeight - h) / 2);
    } else {
      // With its heading, when it is on a section's first line.
      const head = layout.heads.find((q) => q.y + q.h > layout.y[i] - 10 && q.y < layout.y[i]);
      const top = head ? head.y + PAD : y - 8;
      if (top < el.scrollTop) el.scrollTop = Math.max(0, top);
      else if (y + h + 8 > el.scrollTop + vpHeight) el.scrollTop = y + h + 8 - vpHeight;
    }
    scrollTop = el.scrollTop;
    remember();
  }

  // Up and down follow the column you started in, however the lines fall.
  let goal: { i: number; x: number } | null = null;
  export function above(i: number, dir: 1 | -1): number {
    const x = goal?.i === i ? goal.x : layout.x[i] + layout.w[i] / 2;
    const next = itemBeside(layout, i, dir, x);
    goal = { i: next, x };
    return next;
  }

  // ── event banners ──────────────────────────────────────────────────────────
  // A run that crosses a heading is drawn in pieces: the date line stays whole
  // and the event resumes under it.
  let rails = $derived.by(() => {
    const out: { key: string; name: string; top: number; height: number }[] = [];
    for (const run of eventRuns) {
      const a = lineOf(layout.lines, run.start);
      const b = lineOf(layout.lines, Math.min(run.end, items.length - 1));
      for (let k = a; k <= b && layout.lines[k]; k++) {
        const { y, h } = layout.lines[k];
        const last = out[out.length - 1];
        if (k > a && last && y - (last.top + last.height) < LINE_GAP + 2) last.height = y + h - last.top;
        else out.push({ key: `${run.name}:${run.start}:${k}`, name: run.name, top: y, height: h });
      }
    }
    return out.filter((r) => r.top + r.height > scrollTop - OVERSCAN && r.top < scrollTop + vpHeight + OVERSCAN);
  });

  // ── the timeline at the right edge ─────────────────────────────────────────
  // Press or drag to go to a date; it names the one you're passing.
  let maxScroll = $derived(Math.max(1, totalH - vpHeight));
  let ticks = $derived.by(() => {
    if (!timeline || !groups) return [];
    const out: { label: string; top: number }[] = [];
    let seen = "";
    for (const h of layout.heads) {
      const label = groups[h.section].tick;
      if (!label || label === seen) continue;
      const top = 18 + Math.min(1, h.y / maxScroll) * (vpHeight - 36);
      if (out.length && top - out[out.length - 1].top < 22) continue;
      seen = label;
      out.push({ label, top });
    }
    return out;
  });
  let hover = $state<number | null>(null);
  let dragging = $state(false);
  let headAt = $derived.by(() => {
    const y = hover != null ? hover * maxScroll : scrollTop + 60;
    const { heads } = layout;
    let lo = 0;
    let hi = heads.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (heads[mid].y <= y) lo = mid;
      else hi = mid - 1;
    }
    const at = heads[lo]?.section ?? 0;
    const g = groups?.[at];
    if (!g || g.level !== 2) return g?.label ?? "";
    // "Fri 26" says nothing without its month.
    let parent = at;
    while (parent > 0 && groups![parent].level === 2) parent--;
    return `${g.label}, ${groups![parent].label}`;
  });
  let markTop = $derived(18 + Math.min(1, hover ?? scrollTop / maxScroll) * (vpHeight - 36));
  const fracAt = (e: PointerEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientY - r.top - 18) / (r.height - 36)));
  };
  function onLineDown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    onLineMove(e);
  }
  function onLineMove(e: PointerEvent) {
    hover = fracAt(e);
    if (dragging && viewport) viewport.scrollTop = hover * maxScroll;
  }
</script>

<div class="wrap" class:timeline>
  <div class="vp" bind:this={viewport} onscroll={onScroll}>
    <div class="canvas" style="height:{totalH}px">
      {#each rails as r (r.key)}
        <EventRail name={r.name} top={r.top + PAD} height={r.height} width={rail + 6} />
      {/each}
      {#each shownHeads as h (h.key)}
        {@const g = groups?.[h.section]}
        {#if g}
          {@const chosen = selectedIn(h.start, h.n)}
          <div
            class="head {g.size ?? (g.level === 2 ? 'day' : 'title')}"
            class:all={chosen === h.n}
            style="left:{h.x + rail + PAD}px; top:{h.y + PAD}px; width:{h.w}px; height:{h.h}px"
          >
            <button
              class="tickAll"
              onclick={() => onsection(h.start, h.n, chosen !== h.n)}
              title={chosen === h.n ? `Clear the selection of ${g.label}` : `Select everything under ${g.label}`}
              aria-label={chosen === h.n ? `Clear the selection of ${g.label}` : `Select everything under ${g.label}`}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9.2" /><path d="m7.8 12.3 2.9 2.9 5.6-6" /></svg>
            </button>
            <strong>{g.label}</strong>
            <span class="note">{chosen && chosen < h.n ? `${chosen} of ${h.n} selected` : (g.note ?? g.count)}</span>
          </div>
        {/if}
      {/each}
      {#each slots as i, s (s)}
        {#if i >= 0 && items[i]}
          <div
            class="cellpos"
            style="left:{layout.x[i] + rail + PAD}px; top:{layout.y[i] + PAD}px; width:{layout.w[i]}px; height:{layout.h[i]}px"
          >
            {@render cell(items[i], i)}
          </div>
        {/if}
      {/each}
    </div>
  </div>
  {#if timeline}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="line"
      class:live={moving || hover != null}
      onpointerdown={onLineDown}
      onpointermove={onLineMove}
      onpointerup={() => (dragging = false)}
      onpointerleave={() => {
        if (!dragging) hover = null;
      }}
      onlostpointercapture={() => {
        dragging = false;
        hover = null;
      }}
    >
      {#each ticks as t (t.top)}<span class="yr" style="top:{t.top}px">{t.label}</span>{/each}
      <span class="here" style="top:{markTop}px"></span>
      <span class="bubble" style="top:{markTop}px">{headAt}</span>
    </div>
  {/if}
</div>

<style>
  .wrap { position: relative; width: 100%; height: 100%; }
  .vp { width: 100%; height: 100%; overflow-y: auto; overflow-x: hidden; }
  .timeline .vp { scrollbar-width: none; }
  .timeline .vp::-webkit-scrollbar { display: none; }
  .canvas { position: relative; width: 100%; }
  .cellpos {
    position: absolute;
    /* Coordinates are deliberate: per-tile transform promotion overwhelmed
       WebView2's compositor during fast Grid traversal. */
  }

  /* Headings: type and space, no bars or rules. The tick slides in when the
     pointer is on the heading, and stays while the whole section is selected. */
  .head {
    position: absolute;
    display: flex;
    align-items: flex-end;
    gap: 10px;
    padding-bottom: 10px;
    min-width: 0;
    white-space: nowrap;
    color: var(--text);
  }
  .head strong { flex: 0 0 auto; max-width: 100%; overflow: hidden; text-overflow: ellipsis; line-height: 1.25; }
  .head.title strong {
    font-family: var(--font-display);
    font-size: 23px;
    font-weight: 600;
    letter-spacing: -0.018em;
  }
  .head.day strong { font-size: 14px; font-weight: var(--fw-semibold); }
  .head .note { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.5; }
  .head.title .note { padding-bottom: 2px; }
  .tickAll {
    flex: 0 0 auto;
    width: 0;
    height: 22px;
    margin-right: -10px;
    padding: 0;
    overflow: hidden;
    opacity: 0;
    color: var(--text-faint);
    transition: width var(--dur-menu) var(--ease-out), margin var(--dur-menu) var(--ease-out), opacity var(--dur-fast) ease;
  }
  .head.title .tickAll { height: 27px; }
  .tickAll svg { display: block; width: 20px; height: 20px; margin: auto 0; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
  .head:hover .tickAll,
  .tickAll:focus-visible,
  .head.all .tickAll { width: 22px; margin-right: -2px; opacity: 1; }
  .tickAll:hover { color: var(--text); }
  .head.all .tickAll { color: var(--accent); }
  .head.all .tickAll circle { fill: var(--accent); }
  .head.all .tickAll path { stroke: var(--accent-on); stroke-width: 2.2; }

  /* The timeline. */
  .line { position: absolute; top: 0; right: 0; bottom: 0; width: 26px; cursor: pointer; touch-action: none; }
  .yr {
    position: absolute;
    right: 5px;
    transform: translateY(-50%);
    padding: 1px 6px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--bg-elev) 88%, transparent);
    color: var(--text-dim);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    white-space: nowrap;
    opacity: 0;
    pointer-events: none;
    transition: opacity 180ms ease;
  }
  .live .yr { opacity: 1; }
  .here {
    position: absolute;
    right: 4px;
    width: 4px;
    height: 34px;
    border-radius: 999px;
    transform: translateY(-50%);
    background: color-mix(in srgb, var(--text-faint) 55%, transparent);
    transition: width var(--dur-fast) ease, background var(--dur-fast) ease;
  }
  .live .here { width: 18px; height: 3px; background: var(--accent); }
  .bubble {
    position: absolute;
    right: 30px;
    transform: translateY(-50%);
    padding: 6px 12px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg-elev);
    box-shadow: var(--shadow-soft);
    color: var(--text);
    font-size: var(--fs-md);
    font-weight: var(--fw-medium);
    white-space: nowrap;
    opacity: 0;
    pointer-events: none;
    transition: opacity 180ms ease;
  }
  .live .bubble { opacity: 1; }
</style>
