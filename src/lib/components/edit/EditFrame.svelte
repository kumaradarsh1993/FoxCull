<script lang="ts">
  // The film, in the shape it will be exported in. Click plays, dragging moves
  // the picture inside the frame, a pinch (or Ctrl + scroll) zooms it. There is
  // no other preview: what isn't in here isn't in the file. Where no clip lies
  // it is black, as in the file.
  import { onMount, untrack } from "svelte";
  import { lookCss, needsSvg } from "$lib/edit/looks";
  import { Player } from "$lib/edit/player";
  import { clipsOf, driftAt, endOf, soundsOf, type Clip, type Edit } from "$lib/edit/model";
  import { ZOOM } from "$lib/platform";
  import LookFilter from "./LookFilter.svelte";

  let {
    edit,
    aspect,
    crops,
    urls,
    sizes,
    busy = null,
    gone = null,
    ontime,
    onplaying,
    onreframe,
    onlength,
    onunplayable,
  }: {
    edit: Edit;
    /** Width / height of the frame. */
    aspect: number;
    /** False = the picture is shown whole ("Original"). */
    crops: boolean;
    /** What to load for a file (its playable copy when it has one). */
    urls: Record<string, string | null>;
    /** Upright size of each file, until its element says so itself. */
    sizes: Record<string, { w: number; h: number }>;
    busy?: string | null;
    gone?: string | null;
    ontime: (t: number) => void;
    /** `rate`: 1 as filmed, 2 twice as fast, -1 backwards. */
    onplaying: (on: boolean, rate: number) => void;
    /** `done` = the drag ended (or a pinch step), one step for undo. */
    onreframe: (id: string, p: { cropX?: number; cropY?: number; zoom?: number }, done: boolean) => void;
    onlength: (path: string, seconds: number) => void;
    onunplayable: (path: string) => void;
  } = $props();

  const SLOTS = [0, 1, 2, 3];
  let els = $state<HTMLVideoElement[]>([]);
  let held = $state.raw<{ slot: number; id: string | null }>({ slot: -1, id: null });
  let natural = $state<Record<number, { w: number; h: number }>>({});
  let player: Player | null = null;
  let boxW = $state(0);
  let boxH = $state(0);

  const all = $derived(new Map<string, Clip>(clipsOf(edit).map((c) => [c.id, c])));
  /** Which clip each element holds: the one shown now, and the last each showed. */
  let holds = $state<Record<number, string>>({});
  let shown = $derived(held.id ? (all.get(held.id) ?? null) : null);
  /** Photos: the one on screen and those coming up, each its own picture. */
  let photos = $state.raw<string[]>([]);
  let now = $state(0);
  /** How far a slowly zooming photo is in: 1 = not at all. */
  let grown = $derived.by(() => {
    if (!shown?.still || !shown.drift) return 1;
    return driftAt(shown, shown.inS + Math.max(0, Math.min(now, endOf(shown)) - shown.start));
  });

  onMount(() => {
    const p = new Player(els, (path) => (path in urls ? urls[path] : ""), {
      time: (s) => {
        now = s;
        ontime(s);
      },
      playing: onplaying,
      show: (slot, clip) => {
        if (clip) holds[slot] = clip.id;
        held = { slot, id: clip?.id ?? null };
      },
      photos: (clips) => (photos = clips.map((c) => c.id)),
      size: (slot, w, h) => {
        if (w && h) natural[slot] = { w, h };
      },
      length: onlength,
      unplayable: onunplayable,
    });
    player = p;
    p.set(edit);
    return () => p.destroy();
  });
  $effect(() => {
    // Again when a file's address arrives, or becomes its playable copy's.
    const e = edit;
    for (const c of [...clipsOf(e), ...soundsOf(e)]) void urls[c.path];
    untrack(() => player?.set(e));
  });

  export const play = () => player?.play();
  export const pause = () => player?.pause();
  export const toggle = () => (player?.playing ? player.pause() : player?.play());
  /** J and L: backwards or forwards, faster with each press. */
  export const shuttle = (way: 1 | -1) => player?.shuttle(way);
  export const seek = (t: number) => player?.seek(t);
  /** How playing went, for looking at from outside. */
  export const stats = () => player?.stats;
  export const peek = (at: { clip: Clip; at: number } | null) => player?.look(at);

  // ── the frame, and the picture inside it ────────────────────────────────
  let frame = $derived.by(() => {
    const a = aspect > 0 ? aspect : 16 / 9;
    const w = Math.min(boxW, boxH * a);
    return { w: Math.round(w), h: Math.round(w / a), left: Math.round((boxW - w) / 2), top: Math.round((boxH - w / a) / 2) };
  });
  /** Where the whole picture lies, in the frame's pixels, and how far it can move. */
  function lay(clip: Clip, size: { w: number; h: number }) {
    const { w: fw, h: fh } = frame;
    if (!crops) {
      const s = Math.min(fw / size.w, fh / size.h);
      const w = size.w * s;
      const h = size.h * s;
      return { left: (fw - w) / 2, top: (fh - h) / 2, w, h, slackX: 0, slackY: 0 };
    }
    // The same sums as build_video_filter's crop.
    const cw = Math.min(size.w, size.h * aspect) / clip.zoom;
    const s = fw / cw;
    const w = size.w * s;
    const h = size.h * s;
    const slackX = Math.max(0, w - fw);
    const slackY = Math.max(0, h - fh);
    return { left: -slackX * clip.cropX, top: -slackY * clip.cropY, w, h, slackX, slackY };
  }
  const sizeOf = (slot: number, clip: Clip) => (clip.still ? null : natural[slot]) ?? sizes[clip.path] ?? { w: 16, h: 9 };
  /** The same as the export's: it grows about the point that stays put in the
   *  crop; uncropped, it stays inside its own edges. */
  function grow(clip: Clip, l: { left: number; top: number }) {
    if (grown <= 1 || clip.id !== shown?.id) return "";
    const by = `transform:scale(${grown});`;
    if (crops) return `${by}transform-origin:${clip.cropX * frame.w - l.left}px ${clip.cropY * frame.h - l.top}px;`;
    return `${by}clip-path:inset(${50 - 50 / grown}%);`;
  }

  // ── moving it ───────────────────────────────────────────────────────────
  let drag = $state.raw<{ x: number; y: number; cropX: number; cropY: number; slackX: number; slackY: number; id: string; moved: boolean } | null>(null);
  function down(e: PointerEvent) {
    if (e.button !== 0 || !shown) return;
    const l = lay(shown, sizeOf(held.slot, shown));
    drag = { x: e.clientX, y: e.clientY, cropX: shown.cropX, cropY: shown.cropY, slackX: l.slackX, slackY: l.slackY, id: shown.id, moved: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const dx = e.clientX - drag.x;
    const dy = e.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    if (!drag.moved) {
      if (!crops) return;
      drag = { ...drag, moved: true };
      player?.pause();
    }
    const at = (from: number, d: number, slack: number) => (slack > 0.5 ? Math.max(0, Math.min(1, from - d / slack)) : from);
    onreframe(drag.id, { cropX: at(drag.cropX, dx, drag.slackX), cropY: at(drag.cropY, dy, drag.slackY) }, false);
  }
  function up() {
    if (!drag) return;
    const d = drag;
    drag = null;
    if (d.moved) onreframe(d.id, {}, true);
    else toggle();
  }
  /** Esc while the picture is being moved: true if it was. */
  export function abort(): boolean {
    if (!drag?.moved) return false;
    drag = null;
    return true;
  }
  function wheel(e: WheelEvent) {
    if (!e.ctrlKey) return;
    e.preventDefault();
    if (!shown || !crops) return;
    onreframe(shown.id, { zoom: Math.max(1, Math.min(4, shown.zoom * Math.exp(-e.deltaY / 400))) }, true);
  }
  let moving = $derived(!!drag?.moved);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="stage viewport" bind:clientWidth={boxW} bind:clientHeight={boxH} onwheel={wheel}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="frame"
    class:crops
    class:moving
    style="left:{frame.left}px; top:{frame.top}px; width:{frame.w}px; height:{frame.h}px"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    title={crops ? `Drag to move the picture in the frame · ${ZOOM} to zoom · click to play` : "Click to play"}
  >
    {#each SLOTS as i (i)}
      {@const clip = all.get(holds[i]) ?? null}
      {@const l = clip ? lay(clip, sizeOf(i, clip)) : null}
      {#if clip && needsSvg(clip.look.adj)}<LookFilter id="film-look-{i}" adj={clip.look.adj} />{/if}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video
        bind:this={els[i]}
        class:up={held.slot === i}
        style={l && clip ? `left:${l.left}px;top:${l.top}px;width:${l.w}px;height:${l.h}px;filter:${lookCss(clip.look.adj, `film-look-${i}`) || "none"}` : ""}
      ></video>
    {/each}
    {#each photos as id (id)}
      {@const clip = all.get(id)}
      {#if clip && urls[clip.path]}
        {@const l = lay(clip, sizeOf(0, clip))}
        {#if needsSvg(clip.look.adj)}<LookFilter id="film-look-{id}" adj={clip.look.adj} />{/if}
        <img src={urls[clip.path]} alt="" decoding="sync" draggable="false" class:up={held.id === id} style="left:{l.left}px;top:{l.top}px;width:{l.w}px;height:{l.h}px;filter:{lookCss(clip.look.adj, `film-look-${id}`) || "none"};{grow(clip, l)}" />
      {/if}
    {/each}
    {#if moving}<div class="mask" aria-hidden="true"><i></i><i></i><b></b><b></b></div>{/if}
  </div>
  {#if gone || busy}
    <div class="word" role="status">{#if !gone}<span class="spin"></span>{/if}{gone ?? busy}</div>
  {/if}
</div>

<style>
  .stage {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 0;
    overflow: hidden;
    background: var(--viewport-bg);
  }
  .frame {
    position: absolute;
    overflow: hidden;
    background: #000;
    touch-action: none;
  }
  .frame.crops { cursor: grab; }
  /* While the picture is being moved, what the crop leaves out shows too. */
  .frame.moving { cursor: grabbing; overflow: visible; }
  video, img {
    position: absolute;
    display: block;
    object-fit: fill;
    visibility: hidden;
    pointer-events: none;
  }
  video.up, img.up { visibility: visible; }
  img { max-width: none; }
  .mask {
    position: absolute;
    inset: 0;
    box-shadow: 0 0 0 4000px color-mix(in srgb, var(--viewport-bg) 72%, transparent);
    outline: 1px solid rgba(255, 255, 255, 0.85);
  }
  .mask i, .mask b { position: absolute; background: rgba(255, 255, 255, 0.38); }
  .mask i { top: 0; bottom: 0; width: 1px; left: 33.333%; }
  .mask i + i { left: 66.666%; }
  .mask b { left: 0; right: 0; height: 1px; top: 33.333%; }
  .mask b + b { top: 66.666%; }
  .word {
    position: absolute;
    left: 50%;
    bottom: 16px;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 9px;
    max-width: calc(100% - 32px);
    padding: 8px 13px;
    border-radius: 999px;
    background: rgba(18, 20, 24, 0.86);
    color: #f4f5f7;
    font-size: var(--fs-sm);
  }
  .spin {
    flex: none;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-top-color: #fff;
    animation: turn 0.8s linear infinite;
  }
  @keyframes turn { to { transform: rotate(360deg); } }
</style>
