<script lang="ts">
  // In the library's top bar while a film is open: which one, how long it is
  // getting, and the way to it.
  import { openFilm } from "$lib/edit/open-film.svelte";
  import { isMac } from "$lib/platform";
  let { onerror }: { onerror: (e: unknown) => void } = $props();
</script>

{#if openFilm.now}
  {@const f = openFilm.now}
  <button class="chip" onclick={() => openFilm.go().catch(onerror)} title="“{f.name}” is open in Edit with {f.clips} clip{f.clips === 1 ? "" : "s"}. Go to it ({isMac ? "⌃" : "Ctrl+"}Tab)" aria-label="Go to the film {f.name}">
    <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2" /><path d="M3 15h18M8 15v4M13 15v4" /></svg>
    <span class="name">{f.name}</span>
    <span class="n">{f.clips}</span>
  </button>
{/if}

<style>
  .chip { display: flex; align-items: center; gap: 6px; flex: none; height: var(--control-h, 28px); padding: 0 6px 0 9px; border: 1px solid color-mix(in srgb, var(--accent) 45%, var(--border)); border-radius: var(--radius-sm); background: color-mix(in srgb, var(--accent) 10%, transparent); color: var(--accent); font-size: var(--fs-sm); }
  .chip:hover { background: color-mix(in srgb, var(--accent) 20%, transparent); }
  svg { width: 13px; height: 13px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .name { max-width: 150px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .n { min-width: 18px; padding: 1px 5px; border-radius: 999px; background: var(--accent); color: var(--accent-on); font-size: var(--fs-xs); font-weight: var(--fw-semibold); font-variant-numeric: tabular-nums; text-align: center; }
</style>
