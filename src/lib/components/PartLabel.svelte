<script lang="ts">
  // The part of a video that was just grabbed (or clicked): which one, how long,
  // its stars and whether it's rejected. As long as this is on the picture, 1-5
  // and X mean this part; without it they mean the video.
  import { fmtT, type Seg } from "$lib/segments";

  let {
    n,
    seg,
    hover = $bindable(false),
    onstars,
    onreject,
    onclose,
  }: {
    /** 1 = the first part of the clip. */
    n: number;
    seg: Seg;
    hover?: boolean;
    onstars: (stars: number) => void;
    onreject: () => void;
    onclose: () => void;
  } = $props();

  let over = $state(0);
  let stars = $derived(seg.stars ?? 0);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="part" class:reject={seg.reject} onpointerenter={() => (hover = true)} onpointerleave={() => ((hover = false), (over = 0))}>
  <b>Part {n}</b>
  <span class="when">{fmtT(seg.in_s)} – {fmtT(seg.out_s)} · {Number((seg.out_s - seg.in_s).toFixed(1))} s</span>
  <span class="stars" onpointerleave={() => (over = 0)}>
    {#each [1, 2, 3, 4, 5] as k (k)}
      <button class:on={k <= (over || stars)} onpointerenter={() => (over = k)} onclick={() => onstars(k)} aria-label={`${k} star${k === 1 ? "" : "s"} for this part`} title={`${k} star${k === 1 ? "" : "s"} for this part (${k})`}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3.6l2.6 5.3 5.8.85-4.2 4.1 1 5.8L12 16.9l-5.2 2.75 1-5.8-4.2-4.1 5.8-.85z" /></svg>
      </button>
    {/each}
  </span>
  <button class="x" class:on={seg.reject} onclick={onreject} title={seg.reject ? "Keep this part after all (X)" : "Reject this part (X). The video stays"} aria-label="Reject this part">
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 7l10 10M17 7 7 17" /></svg>
  </button>
  <button class="done" onclick={onclose} title="1–5 and X mean the video again (Esc)">Done</button>
</div>

<style>
  .part {
    position: absolute;
    left: 50%;
    bottom: 74px;
    transform: translateX(-50%);
    z-index: 7;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 6px 5px 14px;
    border-radius: 999px;
    background: rgba(10, 12, 16, 0.84);
    color: #fff;
    font-size: var(--fs-md);
    white-space: nowrap;
    box-shadow: 0 6px 22px rgba(0, 0, 0, 0.42);
    animation: come var(--dur-fast, 120ms) ease-out;
  }
  @keyframes come { from { opacity: 0; transform: translate(-50%, 6px); } }
  @media (prefers-reduced-motion: reduce) { .part { animation: none; } }
  .when {
    color: rgba(255, 255, 255, 0.72);
    font-variant-numeric: tabular-nums;
  }
  .part.reject .when { text-decoration: line-through; }
  .stars { display: flex; }
  button {
    display: grid;
    place-items: center;
    min-width: 28px;
    height: 30px;
    padding: 0;
    border: none;
    border-radius: 999px;
    background: none;
    color: rgba(255, 255, 255, 0.4);
  }
  button:hover { color: #fff; }
  .stars button { min-width: 26px; }
  .stars button.on { color: var(--star, #f5c451); }
  svg { width: 17px; height: 17px; fill: currentColor; }
  .x svg { fill: none; stroke: currentColor; stroke-width: 2.4; stroke-linecap: round; }
  .x.on { background: var(--reject); color: #fff; }
  .done {
    padding: 0 12px;
    background: rgba(255, 255, 255, 0.12);
    color: rgba(255, 255, 255, 0.86);
    font-size: var(--fs-sm);
  }
  .done:hover { background: rgba(255, 255, 255, 0.24); }
</style>
