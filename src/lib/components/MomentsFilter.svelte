<script lang="ts">
  // "Moments" in the sidebar's Review list: the videos parts were grabbed from,
  // and while it is on, from how many stars.
  import { moments } from "$lib/moments.svelte";
  import type { MediaItem } from "$lib/types";

  let { items }: { items: MediaItem[] } = $props();
  let n = $derived(moments.count(items));
</script>

{#if n || moments.min != null}
  <button class="item" class:on={moments.min != null} onclick={() => (moments.min = moments.min == null ? 0 : null)} title="Show only the videos with grabbed parts (M in a video)">
    <i></i><span class="name">Moments</span><em>{n}</em>
  </button>
  {#if moments.min != null}
    <div class="stars" role="radiogroup" aria-label="Parts from how many stars">
      {#each [0, 1, 2, 3, 4, 5] as k (k)}
        <button class:on={moments.min === k} role="radio" aria-checked={moments.min === k} onclick={() => (moments.min = k)} title={k ? `With a part of ${k} star${k === 1 ? "" : "s"} or more` : "With any part"}>{k ? `${k}★` : "Any"}</button>
      {/each}
    </div>
  {/if}
{/if}

<style>
  /* As the other rows of this list (+page.svelte, .sbItem). */
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    color: var(--text-dim);
    font-size: var(--fs-md);
    text-align: left;
  }
  .item:hover { background: color-mix(in srgb, var(--bg-hover) 70%, transparent); color: var(--text); }
  .item.on { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--text); }
  .item em { margin-left: auto; color: var(--text-faint); font-size: var(--fs-xs); font-style: normal; font-variant-numeric: tabular-nums; }
  .name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  i { flex: none; width: 13px; height: 7px; margin: 0 1px; border-radius: 2px; background: linear-gradient(to right, var(--text-faint) 0 25%, var(--accent) 25% 75%, var(--text-faint) 75%); }
  .stars { display: flex; gap: 2px; margin: 2px 8px 5px 28px; }
  .stars button { flex: 1; min-width: 0; height: 24px; padding: 0; border-radius: var(--radius-xs); color: var(--text-faint); font-size: var(--fs-xs); }
  .stars button:hover { background: var(--bg-hover); color: var(--text); }
  .stars button.on { background: color-mix(in srgb, var(--accent) 22%, transparent); color: var(--text); }
</style>
