<script lang="ts">
  // The library's end of the second screen: a slim strip above the bottom bar
  // while the picture is on the other monitor. A video's controls live here,
  // so the pointer never has to travel to the big screen to scrub.
  import type { PlayerState, ViewerInfo } from "$lib/second-screen";
  import type { MediaItem } from "$lib/types";

  let {
    info,
    active,
    player,
    selectedCount,
    comparing,
    ontoggle,
    onseek,
    oncompare,
    onswap,
    onfullscreen,
    onclose,
  }: {
    info: ViewerInfo;
    active: MediaItem | null;
    player: PlayerState | null;
    selectedCount: number;
    comparing: boolean;
    ontoggle: () => void;
    onseek: (frac: number, final: boolean) => void;
    oncompare: () => void;
    onswap: () => void;
    onfullscreen: () => void;
    onclose: () => void;
  } = $props();

  let video = $derived(active?.kind === "video" && !active.missing);
  let live = $derived(video && player?.path === active?.path ? player : null);

  let trackEl = $state<HTMLDivElement | null>(null);
  /** Where the hand is while dragging; the clip's own position lags a little. */
  let drag = $state<number | null>(null);
  let sentAt = 0;
  let pos = $derived(drag ?? (live && live.dur > 0 ? live.cur / live.dur : 0));

  // The position arrives four times a second: glide between, as in Focus.
  let gliding = $derived(!!live && !live.paused && drag == null);

  function frac(e: PointerEvent) {
    const r = trackEl!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  }
  function down(e: PointerEvent) {
    if (!live?.dur || e.button !== 0) return;
    trackEl?.setPointerCapture(e.pointerId);
    drag = frac(e);
    onseek(drag, false);
  }
  function move(e: PointerEvent) {
    if (drag == null) return;
    drag = frac(e);
    const now = performance.now();
    if (now - sentAt < 30) return; // the decoder keeps up with ~30 a second
    sentAt = now;
    onseek(drag, false);
  }
  function up(e: PointerEvent) {
    if (drag == null) return;
    onseek(frac(e), true);
    drag = null;
  }

  function fmt(s: number) {
    const t = Math.max(0, Math.floor(s || 0));
    return `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`;
  }
</script>

<div class="ssbar" role="group" aria-label="Second screen">
  <span class="who" title={`The picture is on the ${info.width} × ${info.height} screen`}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="2.5" y="5" width="12" height="9" rx="1.5" /><path d="M8.5 14v3M5.5 17h6" /><rect x="16.5" y="9" width="5" height="8" rx="1" /></svg>
    <span class="lbl">Second screen</span>
  </span>

  {#if video}
    <button class="play" onclick={ontoggle} disabled={!live?.dur} title={live && !live.paused ? "Pause (Space)" : "Play (Space)"} aria-label={live && !live.paused ? "Pause" : "Play"}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d={live && !live.paused ? "M8 5v14M16 5v14" : "M8 5.2v13.6L19 12z"} class:solid={!live || live.paused} /></svg>
    </button>
    <span class="time"><b>{fmt(live ? pos * live.dur : 0)}</b> / {fmt(live?.dur ?? 0)}</span>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="track" class:off={!live?.dur} bind:this={trackEl} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} title="Drag to scrub on the second screen">
      <div class="rail"></div>
      {#if live && live.dur > 0}
        {#each live.segments as s, i (i)}
          <div class="seg" style="left:{(s.in_s / live.dur) * 100}%; width:{Math.max(0.4, ((s.out_s - s.in_s) / live.dur) * 100)}%"></div>
        {/each}
        {#if live.open != null}<div class="openIn" style="left:{(live.open / live.dur) * 100}%"></div>{/if}
      {/if}
      <div class="done" class:glide={gliding} style="width:{pos * 100}%"></div>
      <div class="knob" class:glide={gliding} style="left:{pos * 100}%"></div>
    </div>
  {:else}
    <span class="hint">
      {comparing ? "Comparing: ← → moves between them, marks go to the outlined one" : "The other screen shows whatever you select here"}
    </span>
    <span class="grow"></span>
  {/if}

  <button class="b" class:on={comparing} onclick={oncompare} disabled={!comparing && (selectedCount < 2 || selectedCount > 4)} title="Show 2 to 4 selected shots side by side (C)">
    {comparing ? "Stop comparing" : "Compare"}
  </button>
  {#if info.screens > 1}
    <button class="b" onclick={onswap} title="The picture and the library change places">Swap screens</button>
  {/if}
  <button class="b wide" onclick={onfullscreen} title="Full screen on or off over there (F)">{info.fullscreen ? "Window" : "Full screen"}</button>
  <button class="b" onclick={onclose} title="Close the second screen (S)">Close</button>
</div>

<style>
  .ssbar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 44px;
    padding: 6px 11px;
    border-top: 1px solid var(--border-soft);
    background: color-mix(in srgb, var(--accent) 7%, var(--bg-panel));
    color: var(--text-dim);
    font-size: var(--fs-md);
  }
  .who {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex: none;
    color: var(--text);
    font-weight: var(--fw-semibold);
  }
  .who svg {
    width: 19px;
    height: 19px;
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.7;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .hint {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-faint);
  }
  .grow {
    flex: 1;
  }
  .play {
    flex: none;
    display: grid;
    place-items: center;
    width: var(--control-h-sm);
    height: var(--control-h-sm);
    border: 1px solid var(--border);
    border-radius: 50%;
    background: var(--bg-elev);
    color: var(--text);
  }
  .play:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .play:disabled {
    opacity: 0.5;
  }
  .play svg {
    width: 15px;
    height: 15px;
    fill: none;
    stroke: currentColor;
    stroke-width: 3;
    stroke-linecap: round;
  }
  .play .solid {
    fill: currentColor;
    stroke: none;
  }
  .time {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .time b {
    color: var(--text);
    font-weight: var(--fw-semibold);
  }
  .track {
    position: relative;
    flex: 1;
    min-width: 90px;
    height: 26px;
    cursor: pointer;
    touch-action: none;
  }
  .track.off {
    pointer-events: none;
    opacity: 0.5;
  }
  .rail,
  .done,
  .seg {
    position: absolute;
    top: 50%;
    height: 6px;
    transform: translateY(-50%);
    border-radius: 999px;
  }
  .rail {
    inset-inline: 0;
    background: color-mix(in srgb, var(--text-faint) 32%, transparent);
  }
  .glide { transition: left 260ms linear, width 260ms linear; }
  @media (prefers-reduced-motion: reduce) { .glide { transition: none; } }
  .done {
    left: 0;
    background: var(--accent);
  }
  .seg {
    height: 14px;
    border-radius: var(--radius-xs);
    background: color-mix(in srgb, var(--star) 34%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--star) 70%, transparent);
  }
  .openIn {
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 2px;
    background: var(--star);
  }
  .knob {
    position: absolute;
    top: 50%;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    background: var(--text);
    transform: translate(-50%, -50%);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.4);
  }
  .b {
    flex: none;
    min-height: var(--control-h-sm);
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elev);
    color: var(--text);
    font-size: var(--fs-md);
    white-space: nowrap;
  }
  .b:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .b:disabled {
    opacity: 0.45;
  }
  .b.on {
    border-color: var(--accent);
    color: var(--accent);
  }
  @media (max-width: 1150px) {
    .lbl,
    .wide {
      display: none;
    }
  }
</style>
