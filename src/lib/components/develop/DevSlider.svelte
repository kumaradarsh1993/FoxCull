<script lang="ts">
  // One slider of the Develop panel: name, track, number, on one line. The bar
  // grows from where the slider does nothing, so a glance down the panel shows
  // what was changed and which way.
  import type { SliderDef } from "$lib/develop-session.svelte";

  let {
    def,
    value,
    of = "",
    disabled = false,
    oninput,
    onhold = () => {},
    onrelease = () => {},
    zero = 0,
    origin = zero,
    format,
  }: {
    def: SliderDef;
    value: number;
    /** Which photo or photos it is about. When that changes under a finger that is
     *  still down (or while a number is typed), nothing goes to the next photo. */
    of?: string;
    disabled?: boolean;
    oninput: (v: number) => void;
    /** A drag began, and ended. */
    onhold?: () => void;
    onrelease?: () => void;
    /** Where it does nothing; a double click goes there. */
    zero?: number;
    /** Where the bar starts, if not there. */
    origin?: number;
    format?: (v: number) => string;
  } = $props();

  let track = $state<HTMLDivElement | null>(null);
  let row = $state<HTMLDivElement | null>(null);
  let field = $state<HTMLInputElement | null>(null);
  let typing = $state<string | null>(null);
  let dragging = $state(false);
  let over = false;
  /** What `of` was when the finger went down or the typing began. */
  let mine = "";

  const frac = (v: number) => (v - def.min) / (def.max - def.min);
  let at = $derived(frac(value) * 100);
  let from = $derived(frac(origin) * 100);
  let moved = $derived(Math.abs(value - zero) > 1e-4);
  let text = $derived(format ? format(value) : def.step < 1 ? (value > 0 ? "+" : "") + value.toFixed(2) : (value > 0 && def.min < 0 ? "+" : "") + Math.round(value));

  function toPointer(e: PointerEvent) {
    if (of !== mine) return up();
    const r = track!.getBoundingClientRect();
    let v = def.min + ((e.clientX - r.left) / r.width) * (def.max - def.min);
    // The middle is easy to hit again.
    if (Math.abs(v - zero) < (def.max - def.min) * 0.012) v = zero;
    oninput(v);
  }
  function down(e: PointerEvent) {
    if (disabled || e.button !== 0) return;
    // The keyboard stays with the photos: after a drag, the arrows go on to the
    // next one instead of moving this slider.
    e.preventDefault();
    (document.activeElement as HTMLElement | null)?.blur?.();
    dragging = true;
    mine = of;
    track!.setPointerCapture(e.pointerId);
    onhold();
    toPointer(e);
  }
  function up() {
    if (!dragging) return;
    dragging = false;
    onrelease();
  }
  const nudge = (n: number, big: boolean) => oninput(value + n * def.step * (big ? 10 : 1));

  /** Up and down work on the slider under the pointer, as well as on one reached
   *  with Tab; left and right only on that one, because they turn the page. */
  function key(e: KeyboardEvent) {
    if (disabled || typing !== null || e.ctrlKey || e.metaKey || e.altKey) return;
    const focused = document.activeElement === row;
    const n = { ArrowUp: 1, ArrowDown: -1, ...(focused ? { ArrowRight: 1, ArrowLeft: -1 } : {}) }[e.key];
    if (n && (over || focused)) nudge(n, e.shiftKey);
    else if (focused && (e.key === "Home" || e.key === "Delete" || e.key === "Backspace")) oninput(zero);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
  function wheel(e: WheelEvent) {
    if (disabled || e.ctrlKey) return;
    // Scrolling down the panel must not change whatever passes under the pointer.
    const box = row!.closest<HTMLElement>("[data-scrolls]");
    if (box && performance.now() - Number(box.dataset.scrolledAt ?? -1e9) < 500) return;
    e.preventDefault();
    nudge((e.deltaY || e.deltaX) < 0 ? 1 : -1, e.shiftKey);
  }
  $effect(() => {
    const el = row;
    if (!el) return;
    el.addEventListener("wheel", wheel, { passive: false });
    window.addEventListener("keydown", key, true);
    return () => {
      el.removeEventListener("wheel", wheel);
      window.removeEventListener("keydown", key, true);
    };
  });

  function type() {
    if (disabled) return;
    mine = of;
    typing = def.step < 1 ? value.toFixed(2) : String(Math.round(format ? value * 100 : value));
    requestAnimationFrame(() => field?.select());
  }
  function typed(keep: boolean) {
    if (typing === null) return;
    const v = Number(typing.replace(",", ".").replace(/[^\d.+-]/g, ""));
    typing = null;
    if (keep && Number.isFinite(v) && of === mine) oninput(format ? v / 100 : v);
  }
</script>

<div
  class="row"
  class:moved
  class:dragging
  class:disabled
  bind:this={row}
  role="slider"
  tabindex={disabled ? -1 : 0}
  aria-label={def.label}
  aria-valuemin={def.min}
  aria-valuemax={def.max}
  aria-valuenow={value}
  aria-valuetext={text}
  aria-disabled={disabled}
  title={def.hint}
  onpointerenter={() => (over = true)}
  onpointerleave={() => (over = false)}
>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <span class="name" ondblclick={() => !disabled && oninput(zero)}>{def.label}</span>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="track" bind:this={track} onpointerdown={down} onpointermove={(e) => dragging && toPointer(e)} onpointerup={up} onpointercancel={up} ondblclick={() => !disabled && oninput(zero)}>
    <span class="rail" style={def.ends ? `background:linear-gradient(90deg, ${def.ends[0]}, var(--rail) 50%, ${def.ends[1]})` : ""}></span>
    {#if from > 0 && from < 100}<span class="mid" style="left:{from}%"></span>{/if}
    {#if !def.ends}<span class="fill" style="left:{Math.min(at, from)}%;width:{Math.abs(at - from)}%"></span>{/if}
    <span class="thumb" style="left:{at}%"></span>
  </div>
  {#if typing !== null}
    <input
      class="num"
      bind:this={field}
      bind:value={typing}
      inputmode="decimal"
      aria-label={def.label}
      onblur={() => typed(true)}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") typed(true);
        else if (e.key === "Escape") typed(false);
      }}
    />
  {:else}
    <button class="num" {disabled} tabindex="-1" onclick={type} title="Type a number">{text}</button>
  {/if}
</div>

<style>
  .row {
    --rail: color-mix(in srgb, var(--text) 20%, transparent);
    display: grid;
    grid-template-columns: 82px 1fr 42px;
    align-items: center;
    height: 26px;
    border-radius: var(--radius-xs);
    outline-offset: 1px;
  }
  .name { font-size: var(--fs-sm); color: var(--text-dim); white-space: nowrap; user-select: none; }
  .moved .name { color: var(--text); }
  .track { position: relative; height: 26px; margin: 0 7px; cursor: pointer; touch-action: none; }
  .rail, .fill { position: absolute; top: 12px; height: 2px; border-radius: 2px; pointer-events: none; }
  .rail { left: -5px; right: -5px; background: var(--rail); }
  .fill { background: var(--accent); }
  .mid { position: absolute; top: 9px; width: 1px; height: 8px; background: var(--rail); pointer-events: none; }
  .thumb {
    position: absolute;
    top: 7px;
    width: 12px;
    height: 12px;
    margin-left: -6px;
    border-radius: 50%;
    border: 2px solid var(--bg-panel);
    background: var(--text-dim);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--text) 34%, transparent);
    pointer-events: none;
    transition: transform var(--dur-fast);
  }
  .moved .thumb, .track:hover .thumb { background: var(--text); }
  .dragging .thumb { background: var(--accent); transform: scale(1.18); }
  .num {
    justify-self: end;
    width: 42px;
    height: 20px;
    padding: 0 4px 0 0;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--text-faint);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    text-align: right;
    cursor: text;
  }
  .moved .num { color: var(--text); }
  button.num:hover { border-color: var(--border-strong); }
  input.num { border-color: var(--accent); background: var(--bg-elev); color: var(--text); outline: none; }
  .disabled { opacity: 0.4; }
  .disabled .track { cursor: default; }
</style>
