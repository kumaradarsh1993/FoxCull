<script lang="ts">
  // The box on the photo while it is being cropped: drag its corners and sides, or
  // the box itself. The photo under it is drawn whole and level by the stage, which
  // also tilts it; what the box can cover is worked out in $lib/frame.ts.
  import { untrack } from "svelte";
  import { dragged, kept, shapeOf, type Box, type Grip } from "$lib/frame";
  import type { Frame } from "$lib/types";

  let { place, frame, shape, oncrop, onhold, onrelease, ondone }: {
    /** Where the level photo lies, in pixels of the stage. */
    place: { x: number; y: number; w: number; h: number };
    frame: Frame | null;
    shape: string;
    oncrop: (box: Box) => void;
    onhold: () => void;
    onrelease: () => void;
    ondone: () => void;
  } = $props();

  let ratio = $derived(place.w / place.h);
  let angle = $derived(frame?.angle ?? 0);
  let box = $derived(kept(frame, ratio));

  const GRIPS: { at: string; grip: Grip; cursor: string; corner?: boolean }[] = [
    { at: "top", grip: { x: 0, y: -1 }, cursor: "ns-resize" },
    { at: "bottom", grip: { x: 0, y: 1 }, cursor: "ns-resize" },
    { at: "left", grip: { x: -1, y: 0 }, cursor: "ew-resize" },
    { at: "right", grip: { x: 1, y: 0 }, cursor: "ew-resize" },
    { at: "top left", grip: { x: -1, y: -1 }, cursor: "nwse-resize", corner: true },
    { at: "top right", grip: { x: 1, y: -1 }, cursor: "nesw-resize", corner: true },
    { at: "bottom left", grip: { x: -1, y: 1 }, cursor: "nesw-resize", corner: true },
    { at: "bottom right", grip: { x: 1, y: 1 }, cursor: "nwse-resize", corner: true },
  ];

  let drag: { x: number; y: number; from: Box; grip: Grip } | null = null;
  function down(e: PointerEvent, grip: Grip) {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    drag = { x: e.clientX, y: e.clientY, from: box, grip };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    onhold();
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    e.stopPropagation();
    const [dx, dy] = [(e.clientX - drag.x) / place.w, (e.clientY - drag.y) / place.h];
    if (dx || dy) oncrop(dragged(drag.from, drag.grip, dx, dy, { ratio, angle, shape: shapeOf(shape, ratio) }));
  }
  function up(e: PointerEvent) {
    if (!drag) return;
    e.stopPropagation();
    drag = null;
    onrelease();
  }

  // More lines while the photo is being tilted, to hold a horizon against.
  let tilting = $state(false);
  let first = true;
  $effect(() => {
    void angle;
    if (untrack(() => first)) {
      first = false;
      return;
    }
    tilting = true;
    const t = setTimeout(() => (tilting = false), 900);
    return () => clearTimeout(t);
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="cropbox"
  class:tilting
  style="left:{place.x + box[0] * place.w}px;top:{place.y + box[1] * place.h}px;width:{box[2] * place.w}px;height:{box[3] * place.h}px"
  onpointerdown={(e) => down(e, { x: 0, y: 0 })}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  ondblclick={ondone}
>
  <i class="lines"></i>
  {#each GRIPS as g (g.at)}
    <b class={g.at} class:corner={g.corner} style="cursor:{g.cursor}" onpointerdown={(e) => down(e, g.grip)} onpointermove={move} onpointerup={up} onpointercancel={up}></b>
  {/each}
</div>

<style>
  .cropbox {
    position: absolute;
    cursor: move;
    touch-action: none;
    outline: 1px solid rgba(255, 255, 255, 0.9);
    /* Everything that will be cut off. */
    box-shadow: 0 0 0 9999px rgba(8, 9, 10, 0.62);
  }
  .lines {
    --n: 3;
    --c: rgba(255, 255, 255, 0.34);
    position: absolute;
    inset: 0;
    pointer-events: none;
    background:
      repeating-linear-gradient(to right, transparent 0 calc(100% / var(--n) - 1px), var(--c) calc(100% / var(--n) - 1px) calc(100% / var(--n))),
      repeating-linear-gradient(to bottom, transparent 0 calc(100% / var(--n) - 1px), var(--c) calc(100% / var(--n) - 1px) calc(100% / var(--n)));
  }
  .tilting .lines { --n: 12; }
  b { position: absolute; }
  .top, .bottom { left: 0; right: 0; height: 18px; }
  .left, .right { top: 0; bottom: 0; width: 18px; }
  .top { top: -9px; }
  .bottom { bottom: -9px; }
  .left { left: -9px; }
  .right { right: -9px; }
  /* A bar in the middle of each side, a bracket on each corner. */
  b::after { content: ""; position: absolute; background: #fff; }
  .top::after, .bottom::after { left: calc(50% - 12px); width: 24px; height: 3px; }
  .left::after, .right::after { top: calc(50% - 12px); height: 24px; width: 3px; }
  .top::after { top: 6px; }
  .bottom::after { bottom: 6px; }
  .left::after { left: 6px; }
  .right::after { right: 6px; }
  .corner { left: auto; right: auto; top: auto; bottom: auto; width: 30px; height: 30px; }
  .corner::after { left: auto; right: auto; top: auto; bottom: auto; width: 20px; height: 20px; background: none; border: 0 solid #fff; }
  .top.corner { top: -9px; }
  .bottom.corner { bottom: -9px; }
  .left.corner { left: -9px; }
  .right.corner { right: -9px; }
  .top.corner::after { top: 6px; border-top-width: 3px; }
  .bottom.corner::after { bottom: 6px; border-bottom-width: 3px; }
  .left.corner::after { left: 6px; border-left-width: 3px; }
  .right.corner::after { right: 6px; border-right-width: 3px; }
</style>
