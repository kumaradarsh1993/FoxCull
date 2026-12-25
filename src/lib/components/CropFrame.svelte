<script lang="ts">
  // The frame on a picture that is shown whole: bright inside, grey outside. Drag
  // it, or click where its middle should be; its corners (or Ctrl + scroll) make
  // it smaller. Lies over the picture and fills the same box. Export clips and
  // Edit use it; what it says is what `$lib/crop-frame.ts` turns into a crop.
  import { cropOf, MAX_ZOOM, middleOf, rectOf, share, type Crop, type Size } from "$lib/crop-frame";
  import { ZOOM } from "$lib/platform";

  let {
    picture,
    aspect,
    crop,
    onchange,
    onclick,
  }: {
    /** The picture's upright size, in any unit. */
    picture: Size;
    /** Width / height of the shape. */
    aspect: number;
    crop: Crop;
    /** `done`: the hand let go; one step to undo. */
    onchange: (c: Crop, done: boolean) => void;
    /** A click on the frame that didn't move it (play, for example). */
    onclick?: () => void;
  } = $props();

  let r = $derived(rectOf(crop, picture, aspect));
  let el = $state<HTMLDivElement | null>(null);
  let drag: { x: number; y: number; from: Crop; mid: { x: number; y: number }; corner: boolean; moved: boolean; jumped: boolean } | null = null;
  let moving = $state(false);

  const at = (e: PointerEvent | WheelEvent) => {
    const b = el!.getBoundingClientRect();
    return { x: (e.clientX - b.left) / b.width, y: (e.clientY - b.top) / b.height };
  };
  const inside = (p: { x: number; y: number }) => p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h;

  function down(e: PointerEvent, corner = false) {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    el!.focus({ preventScroll: true });
    el!.setPointerCapture(e.pointerId);
    let from = crop;
    const p = at(e);
    // Outside the frame: it comes to the pointer, and goes on from there.
    const jumped = !corner && !inside(p);
    if (jumped) onchange((from = cropOf({ ...p, zoom: crop.zoom }, picture, aspect)), false);
    drag = { ...p, from, mid: middleOf(from, picture, aspect), corner, moved: jumped, jumped };
    moving = true;
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const p = at(e);
    const [dx, dy] = [p.x - drag.x, p.y - drag.y];
    const b = el!.getBoundingClientRect();
    if (!drag.moved && Math.hypot(dx * b.width, dy * b.height) < 3) return;
    drag.moved = true;
    if (drag.corner) {
      // The corner follows the pointer; the middle stays.
      const half = Math.max(Math.abs(p.x - drag.mid.x) * picture.w, Math.abs(p.y - drag.mid.y) * picture.h * aspect);
      const full = share(1, picture, aspect).w * picture.w;
      const zoom = Math.max(1, Math.min(MAX_ZOOM, full / Math.max(1, half * 2)));
      onchange(cropOf({ ...drag.mid, zoom }, picture, aspect), false);
    } else onchange(cropOf({ x: drag.mid.x + dx, y: drag.mid.y + dy, zoom: drag.from.zoom }, picture, aspect), false);
  }
  function up() {
    if (!drag) return;
    const { moved } = drag;
    drag = null;
    moving = false;
    if (moved) onchange(crop, true);
    else onclick?.();
  }
  function wheel(e: WheelEvent) {
    if (!e.ctrlKey) return;
    e.preventDefault();
    const mid = middleOf(crop, picture, aspect);
    onchange(cropOf({ ...mid, zoom: Math.max(1, Math.min(MAX_ZOOM, crop.zoom * Math.exp(-e.deltaY / 400))) }, picture, aspect), true);
  }
  function key(e: KeyboardEvent) {
    const step = e.shiftKey ? 0.1 : 0.02;
    const d = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
    if (!d) return;
    e.preventDefault();
    e.stopPropagation();
    const mid = middleOf(crop, picture, aspect);
    onchange(cropOf({ x: mid.x + d[0], y: mid.y + d[1], zoom: mid.zoom }, picture, aspect), true);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="over"
  class:moving
  bind:this={el}
  role="group"
  aria-label="What is kept of the picture"
  tabindex="0"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onwheel={wheel}
  onkeydown={key}
  title={`Drag the frame, or click where it should be. Its corners or ${ZOOM} make it smaller`}
>
  <div class="frame" style="left:{r.x * 100}%;top:{r.y * 100}%;width:{r.w * 100}%;height:{r.h * 100}%">
    <i></i><i></i><b></b><b></b>
    {#each ["tl", "tr", "bl", "br"] as c (c)}<span class={c} role="presentation" onpointerdown={(e) => down(e, true)}></span>{/each}
  </div>
</div>

<style>
  .over {
    position: absolute;
    inset: 0;
    overflow: hidden;
    outline: none;
    cursor: pointer;
    touch-action: none;
  }
  .frame {
    position: absolute;
    outline: 2px solid #fff;
    outline-offset: -2px;
    box-shadow: 0 0 0 9999px rgba(20, 22, 25, 0.68);
    cursor: grab;
  }
  .moving, .moving .frame { cursor: grabbing; }
  .over:focus-visible .frame { outline-color: var(--accent); }
  /* Thirds, while it is being moved. */
  i, b { position: absolute; background: rgba(255, 255, 255, 0.4); opacity: 0; transition: opacity 120ms; }
  .moving :is(i, b) { opacity: 1; }
  i { top: 0; bottom: 0; left: 33.333%; width: 1px; }
  i + i { left: 66.666%; }
  b { left: 0; right: 0; top: 33.333%; height: 1px; }
  b + b { top: 66.666%; }
  span { position: absolute; width: 26px; height: 26px; }
  span::after { content: ""; position: absolute; width: 16px; height: 16px; border: 0 solid #fff; }
  .tl { left: 0; top: 0; cursor: nwse-resize; }
  .tl::after { left: 0; top: 0; border-width: 4px 0 0 4px; }
  .tr { right: 0; top: 0; cursor: nesw-resize; }
  .tr::after { right: 0; top: 0; border-width: 4px 4px 0 0; }
  .bl { left: 0; bottom: 0; cursor: nesw-resize; }
  .bl::after { left: 0; bottom: 0; border-width: 0 0 4px 4px; }
  .br { right: 0; bottom: 0; cursor: nwse-resize; }
  .br::after { right: 0; bottom: 0; border-width: 0 4px 4px 0; }
</style>
