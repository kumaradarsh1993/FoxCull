<script lang="ts">
  // The photo as the engine draws it, live, at exactly the screen's own pixels. It
  // lies over the Focus view while the Develop panel is open (and over the second
  // screen's picture), and knows nothing about sliders: it is told which photo and
  // which settings, and shows that as soon as it can.
  //
  // Never blank, never the wrong photo: the last picture stays until something of
  // the next one can be shown. The next and previous photo are made ready while you
  // look at this one, so turning the page is one paint.
  import { untrack } from "svelte";
  import { api } from "$lib/api";
  import { display } from "$lib/display.svelte";
  import { framedLong, framedRatio, sameFrame, tidyFrame, type Box } from "$lib/frame";
  import { loadThumb } from "$lib/thumbnail-loader";
  import { same } from "$lib/develop-session.svelte";
  import type { Develop, DevelopOpened, DevelopPreview, MediaItem } from "$lib/types";
  import CropBox from "./CropBox.svelte";

  type Near = { item: MediaItem; develop: Develop | null };
  let {
    item,
    develop,
    before = false,
    near = [],
    lane = "main",
    zoomable = true,
    tile = 320,
    cropping = false,
    shape = "free",
    oncrop = () => {},
    onhold = () => {},
    onrelease = () => {},
    ondone = () => {},
    onopened = () => {},
    onfail = () => {},
    onpainted = () => {},
  }: {
    item: MediaItem;
    /** What to show; null is the photo as it came. */
    develop: Develop | null;
    /** `develop` is null because "before" is being held: say so. */
    before?: boolean;
    /** The photos likely to come next, most likely first. */
    near?: Near[];
    lane?: string;
    zoomable?: boolean;
    /** Size of the small pictures already on screen: they stand in at once. */
    tile?: number;
    /** Show the whole photo with the crop box on it. */
    cropping?: boolean;
    /** What shape the box is held to (an id from `RATIOS`). */
    shape?: string;
    oncrop?: (box: Box) => void;
    onhold?: () => void;
    onrelease?: () => void;
    /** Finished with the crop (a double click in the box). */
    ondone?: () => void;
    onopened?: (path: string, info: DevelopOpened) => void;
    onfail?: (path: string, reason: string) => void;
    onpainted?: (path: string) => void;
  } = $props();

  let box = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let bw = $state(0);
  let bh = $state(0);
  /** The size once it stands still. */
  let settled = $state("");
  let left = 0; // where the box starts on the screen, for landing on whole pixels
  let top = 0;
  /** What is on the canvas. */
  let on = $state.raw<{ path: string; w: number; h: number; edge: number } | null>(null);
  /** The tile's picture of a photo that isn't ready yet. */
  let stand = $state.raw<{ path: string; src: string } | null>(null);
  let opened = $state.raw<{ path: string; info: DevelopOpened } | null>(null);
  /** Every pixel, 1:1; where its middle sits is `pan` (screen pixels off centre). */
  let zoomed = $state(false);
  let pan = $state({ x: 0, y: 0 });

  /** What to ask the engine for. While the box is on the photo that is all of it,
   *  level: the tilt is done on screen, so it follows the hand at once. */
  let asked = $derived<Develop | null>(cropping && develop?.frame ? { ...develop, frame: tidyFrame({ turn: develop.frame.turn }) } : develop);
  let angle = $derived(cropping ? (develop?.frame?.angle ?? 0) : 0);

  /** Width over height as shown, learnt from tiles; and of whole photos, from
   *  opening them. */
  const seen = new Map<string, number>();
  const whole = new Map<string, number>();
  function ratioOf(path: string, d: Develop | null): number {
    const w = whole.get(path);
    return w ? framedRatio(w, d?.frame) : (seen.get(path) ?? 1.5);
  }
  const ready = new Map<string, { edge: number; develop: Develop | null; pic: DevelopPreview }>();
  function drop(path: string) {
    ready.get(path)?.pic.image.close();
    ready.delete(path);
  }

  // ── size ──────────────────────────────────────────────────────────────────

  $effect(() => {
    const el = box;
    if (!el) return;
    const measure = () => {
      const r = el.getBoundingClientRect();
      [left, top] = [r.left, r.top];
      bw = r.width;
      bh = r.height;
    };
    measure();
    let t: ReturnType<typeof setTimeout> | undefined;
    // The picture stretches along at once; a sharp one follows when it stands still.
    const ro = new ResizeObserver(() => {
      measure();
      clearTimeout(t);
      t = setTimeout(() => (settled = `${bw}x${bh}`), 220);
    });
    ro.observe(el);
    settled = `${bw}x${bh}`;
    return () => {
      ro.disconnect();
      clearTimeout(t);
    };
  });

  const fit = (ratio: number) => (bw / bh > ratio ? { w: bh * ratio, h: bh } : { w: bw, h: bw / ratio });
  /** The size to ask for, kept once chosen: every other size means reading the photo
   *  again, and a tile's shape is only roughly the photo's. */
  const edges = new Map<string, { at: string; ratio: number; edge: number }>();
  function edgeFor(path: string, d: Develop | null): number {
    const ratio = ratioOf(path, d);
    const had = edges.get(path);
    if (had && had.at === settled && Math.abs(had.ratio / ratio - 1) < 0.02) return had.edge;
    const f = fit(ratio);
    const edge = Math.max(320, Math.round(Math.max(f.w, f.h) * display.dpr));
    edges.set(path, { at: settled, ratio, edge });
    return edge;
  }

  /** Where the canvas goes, in CSS pixels. */
  let place = $derived.by(() => {
    if (!on || !bw || !bh) return null;
    const dpr = display.dpr;
    // Room around the box for its handles, and for the corners of a tilted photo.
    const room = cropping ? 1 - Math.min(0.2, 64 / Math.min(bw, bh)) : 1;
    let { w, h } = fit(on.w / on.h);
    [w, h] = [w * room, h * room];
    // Made for this size: one picture pixel on one screen pixel.
    if (Math.abs(w * dpr - on.w) < 3 && Math.abs(h * dpr - on.h) < 3) [w, h] = [on.w / dpr, on.h / dpr];
    let [x, y] = [(bw - w) / 2, (bh - h) / 2];
    if (zoomed && opened?.path === on.path) {
      const long = fullLong() / dpr;
      const r = on.w / on.h;
      [w, h] = r >= 1 ? [long, long / r] : [long * r, long];
      [x, y] = [(bw - w) / 2 + pan.x, (bh - h) / 2 + pan.y];
    }
    const snap = (v: number, from: number) => Math.round((from + v) * dpr) / dpr - from;
    return { x: snap(x, left), y: snap(y, top), w, h };
  });

  /** Long side of what is shown, at every pixel. */
  const fullLong = () => (opened ? opened.info.fullEdge * framedLong(opened.info.width / opened.info.height, asked?.frame) : 0);

  // ── drawing ───────────────────────────────────────────────────────────────

  /** The one place a picture reaches the screen. It is used up by it. */
  function draw(c: HTMLCanvasElement, pic: DevelopPreview) {
    if (c.width !== pic.width || c.height !== pic.height) {
      c.width = pic.width;
      c.height = pic.height;
    }
    c.getContext("2d", { alpha: false })!.drawImage(pic.image, 0, 0);
    pic.image.close();
  }
  /** A picture of about half the size, where the sharp one was: `on`, and with it
   *  the place on screen, stays as it is and the browser stretches it. False when
   *  what is on screen has another shape. */
  function sketch(path: string, pic: DevelopPreview): boolean {
    const c = canvas;
    if (!c || on?.path !== path || Math.abs(on.w / on.h / (pic.width / pic.height) - 1) > 0.02) return false;
    draw(c, pic);
    onpainted(path);
    return true;
  }
  function paint(path: string, edge: number, pic: DevelopPreview) {
    const c = canvas;
    if (!c) return pic.image.close();
    draw(c, pic);
    seen.set(path, pic.width / pic.height);
    if (on?.path !== path || on.w !== pic.width || on.h !== pic.height || on.edge !== edge) on = { path, w: pic.width, h: pic.height, edge };
    if (stand?.path === path) stand = null;
    onpainted(path);
  }

  // One picture at a time is asked for, and always the newest settings next: asking
  // on every step of a drag would cancel each before it was done, and nothing would
  // move until the hand stood still.
  type Ask = { path: string; edge: number; develop: Develop | null; draft?: boolean };
  let want: Ask | null = null;
  let busy = false;
  let lastSlide = 0; // when a slider last asked for a picture
  // While the settings keep changing, half the size will do: it comes twice as fast,
  // and the sharp one follows as soon as they stand still.
  const REST = 140;
  let rest: ReturnType<typeof setTimeout> | undefined;
  /** Pictures on their way to the screen, in the order they were asked for. */
  let arriving: Promise<void> = Promise.resolve();
  async function pump() {
    if (busy) return arriving;
    busy = true;
    while (want) {
      const r = want;
      want = null;
      // The next one is asked for while this one is still being unpacked.
      await new Promise<void>((answered) => {
        const pic = api.developPreview(r.path, r.develop, r.edge, lane, !!r.draft, answered);
        pic.catch(() => {}); // it is looked at below, when its turn comes
        arriving = arriving.then(() => arrive(r, pic));
      });
    }
    busy = false;
    return arriving;
  }
  async function arrive(r: Ask, coming: Promise<DevelopPreview | null>) {
    try {
      const pic = await coming;
      if (!alive) return pic?.image.close();
      if (pic && r.path === item.path && (r.edge === 0) === zoomed) {
        // A new crop has another shape: nothing on screen it could lie on.
        if (!r.draft || !sketch(r.path, pic)) paint(r.path, r.edge, pic);
      } else pic?.image.close();
    } catch (e) {
      if (alive && r.path === item.path) onfail(r.path, String(e));
    }
  }

  // ── another photo ─────────────────────────────────────────────────────────

  let visit = 0;
  let alive = true;
  $effect(() => () => {
    alive = false;
    visit++;
    want = null;
    clearTimeout(rest);
    for (const p of [...ready.keys()]) drop(p);
  });
  let lastTurn = 0;
  const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

  $effect(() => {
    const path = item.path;
    if (!bw || !bh || !settled) return;
    untrack(() => void turnTo(path));
  });

  async function decoded(src: string): Promise<HTMLImageElement | null> {
    const im = new Image();
    im.src = src;
    await im.decode().catch(() => {});
    return im.naturalHeight ? im : null;
  }
  /** Still another photo's picture after a blink (a slow drive): show nothing then.
   *  He marks what he sees, so never the wrong photo under a name. */
  let wrong = $derived((stand ? stand.path : on?.path) !== item.path);
  let blank = $state(false);
  $effect(() => {
    if (!wrong) {
      blank = false;
      return;
    }
    const t = setTimeout(() => (blank = true), 250);
    return () => clearTimeout(t);
  });

  /** The tile's picture, which also tells the photo's shape. */
  async function small(path: string): Promise<string | null> {
    const src = await loadThumb(path, tile);
    const im = src ? await decoded(src) : null;
    if (!im) return null;
    if (!seen.has(path)) seen.set(path, im.naturalWidth / im.naturalHeight);
    return im.src;
  }

  async function turnTo(path: string) {
    const mine = ++visit;
    clearTimeout(rest);
    const now = performance.now();
    const quick = now - lastTurn < 350;
    lastTurn = now;
    const same_ = on?.path === path;
    if (!same_) {
      zoomed = false;
      pan = { x: 0, y: 0 };
    }
    const edge = edgeFor(path, asked);
    const have = ready.get(path);
    const drawn = !!have && have.edge === edge && same(have.develop, asked);
    if (drawn) {
      ready.delete(path);
      paint(path, edge, have.pic);
    }
    else if (!same_) {
      const waiting = () => mine === visit && on?.path !== path;
      const tile_ = small(path).then((src) => {
        if (src && waiting() && stand?.path !== path) stand = { path, src };
      });
      // Nothing changed on it yet: the camera's own large picture is quicker to
      // show than the engine's, and looks the same.
      if (!asked && !quick)
        void api
          .loupeSrc(path, display.loupeEdge)
          .then((f) => decoded(api.fileSrc(f)))
          .then((im) => {
            if (im && waiting()) stand = { path, src: im.src };
          })
          .catch(() => {});
      // Leafing, or holding an arrow key: don't start reading photos nobody stops
      // at. The one they do stop at would have to wait for them.
      if (quick) await pause(220);
      if (!seen.has(path) && !whole.has(path)) await Promise.race([tile_, pause(400)]);
      if (mine !== visit) return;
    }
    try {
      const info = await api.developOpen(path, edgeFor(path, asked), asked, lane);
      if (mine !== visit) return;
      whole.set(path, info.width / info.height);
      opened = { path, info };
      onopened(path, info);
    } catch (e) {
      if (mine === visit) onfail(path, String(e));
      return;
    }
    if (!drawn || !same(have.develop, asked)) {
      want = last = { path, edge: zoomed ? 0 : edgeFor(path, asked), develop: asked };
      await pump();
    } else last = { path, edge, develop: asked };
    if (alive) void prepare(mine);
  }

  $effect(() => {
    if (!cropping) return;
    zoomed = false;
    pan = { x: 0, y: 0 };
  });

  // The settings changed, or the zoom.
  let last: { path: string; edge: number; develop: Develop | null } | null = null; // the sharp picture asked for last
  $effect(() => {
    const [d, z] = [asked, zoomed];
    untrack(() => {
      if (opened?.path !== item.path) return; // the visit asks for the first one
      const now = performance.now();
      const sharp = { path: item.path, edge: z ? 0 : edgeFor(item.path, d), develop: d };
      // Dragging the crop box changes nothing about the picture under it.
      if (last?.path === sharp.path && last.edge === sharp.edge && same(last.develop, d)) return;
      const cut = !sameFrame(last?.develop?.frame, d?.frame);
      last = sharp;
      // One click gets the sharp picture straight away. (At 100 % a smaller one
      // would hide what is being looked at.)
      // After a crop the photo may have to be read again, larger: what is open
      // already shows it meanwhile.
      const moving = !z && !!on && (cut || (Math.max(on.w, on.h) > 1200 && now - lastSlide < 300));
      lastSlide = now;
      want = { ...sharp, draft: moving };
      clearTimeout(rest);
      if (moving)
        rest = setTimeout(() => {
          want = sharp;
          void pump();
        }, cut ? 0 : REST);
      void pump();
    });
  });

  /** Get the photos beside this one ready, when nothing else is going on. */
  async function prepare(mine: number) {
    const keep = new Set([item.path, ...near.map((n) => n.item.path)]);
    for (const p of [...ready.keys()]) if (!keep.has(p)) drop(p);
    for (const n of near) {
      do {
        await pause(20);
        if (mine !== visit) return;
      } while (busy || performance.now() - lastSlide < 400);
      const path = n.item.path;
      try {
        if (!seen.has(path) && !whole.has(path)) await small(path);
        if (mine !== visit) return;
        const edge = edgeFor(path, n.develop);
        const have = ready.get(path);
        if (have && have.edge === edge && same(have.develop, n.develop)) continue;
        const pic = await api.developPreview(path, n.develop, edge, `${lane}-near`);
        if (!alive) return pic?.image.close();
        if (pic && near.some((x) => x.item.path === path)) {
          drop(path);
          ready.set(path, { edge, develop: n.develop, pic });
        } else pic?.image.close();
      } catch {
        /* it says so itself when it's its turn */
      }
      if (mine !== visit) return;
    }
  }

  // ── 100 % ─────────────────────────────────────────────────────────────────

  let drag: { x: number; y: number; px: number; py: number; moved: boolean } | null = null;
  let panning = $state(false);

  /** To every pixel and back; at a point of the window, or the middle. */
  export function zoom(at?: { x: number; y: number }) {
    if (!zoomable || cropping || !place || opened?.path !== item.path) return;
    if (zoomed) {
      zoomed = false;
      pan = { x: 0, y: 0 };
      return;
    }
    const scale = fullLong() / display.dpr / Math.max(place.w, place.h);
    if (scale <= 1.02) return; // it is at 100 % already
    const dx = at ? at.x - left - bw / 2 : 0;
    const dy = at ? at.y - top - bh / 2 : 0;
    zoomed = true;
    pan = bounded(dx - dx * scale, dy - dy * scale, place.w * scale, place.h * scale);
  }
  function bounded(x: number, y: number, w: number, h: number) {
    const mx = Math.max(0, (w - bw) / 2);
    const my = Math.max(0, (h - bh) / 2);
    return { x: Math.min(mx, Math.max(-mx, x)), y: Math.min(my, Math.max(-my, y)) };
  }
  function down(e: PointerEvent) {
    if (e.button !== 0 || !zoomable || cropping) return;
    drag = { x: e.clientX, y: e.clientY, px: pan.x, py: pan.y, moved: false };
    box!.setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const [dx, dy] = [e.clientX - drag.x, e.clientY - drag.y];
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    if (!zoomed || !place) return;
    panning = true;
    pan = bounded(drag.px + dx, drag.py + dy, place.w, place.h);
  }
  function up(e: PointerEvent) {
    const click = drag && !drag.moved;
    drag = null;
    panning = false;
    if (click) zoom({ x: e.clientX, y: e.clientY });
  }
  let sharpening = $derived(zoomed && on?.edge !== 0);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="dstage" class:zoomable={zoomable && !cropping} class:zoomed class:panning bind:this={box} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={() => ((drag = null), (panning = false))}>
  <canvas
    bind:this={canvas}
    data-path={on?.path}
    class:away={!on || blank || (stand !== null && stand.path !== on.path)}
    style={place ? `width:${place.w}px;height:${place.h}px;transform:translate(${place.x}px,${place.y}px)${angle ? ` rotate(${angle}deg)` : ""}` : ""}
  ></canvas>
  {#if stand && !blank}<img src={stand.src} alt="" draggable="false" />{/if}
  {#if cropping && place && on?.path === item.path && !stand}
    <CropBox {place} frame={develop?.frame ?? null} {shape} {oncrop} {onhold} {onrelease} {ondone} />
  {/if}
  {#if before}<span class="pill">Before</span>{:else if zoomed}<span class="pill">{sharpening ? "Reading every pixel…" : "100 %"}</span>{/if}
</div>

<style>
  .dstage { position: absolute; inset: 0; overflow: hidden; background: inherit; }
  .zoomable { cursor: zoom-in; }
  .zoomed { cursor: grab; }
  .panning { cursor: grabbing; }
  canvas { position: absolute; left: 0; top: 0; }
  .away { visibility: hidden; }
  img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; }
  .pill {
    position: absolute;
    left: 14px;
    top: 14px;
    padding: 4px 11px;
    border-radius: 999px;
    background: var(--photo-chip, rgba(12, 13, 14, 0.72));
    color: var(--photo-text, #fff);
    font-size: var(--fs-sm);
    pointer-events: none;
  }
</style>
