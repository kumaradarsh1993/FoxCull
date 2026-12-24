<script lang="ts">
  // What adding clips to the open film did, said in the library, where the owner
  // is still choosing, with what can be done about it.
  import { DO_LABEL } from "$lib/edit/films";
  import { openFilm } from "$lib/edit/open-film.svelte";
  let { onerror }: { onerror: (e: unknown) => void } = $props();
</script>

{#if openFilm.said}
  {@const s = openFilm.said}
  <div class="said" class:warn={s.warn} role="status" aria-live="polite">
    <span>{s.text}</span>
    {#each s.can as c (c)}<button onclick={() => openFilm.act(c)}>{DO_LABEL[c]}</button>{/each}
    {#if openFilm.now}<button onclick={() => openFilm.go().catch(onerror)}>Go to the film</button>{/if}
    <button class="x" onclick={() => openFilm.hush()} aria-label="Dismiss">×</button>
  </div>
{/if}

<style>
  .said { position: fixed; left: 50%; bottom: 74px; z-index: 301; display: flex; align-items: center; gap: 6px; max-width: min(860px, 92vw); padding: 7px 8px 7px 16px; transform: translateX(-50%); border: 1px solid var(--border-strong); border-radius: var(--radius-md); background: var(--bg-elev); box-shadow: var(--shadow); color: var(--text); font-size: var(--fs-md); }
  .said.warn { border-color: color-mix(in srgb, var(--warn, var(--accent)) 60%, var(--border)); }
  span { margin-right: 6px; line-height: 1.4; }
  button { flex: none; height: 26px; padding: 0 10px; border-radius: var(--radius-sm); color: var(--accent); font-size: var(--fs-sm); font-weight: var(--fw-semibold); white-space: nowrap; }
  button:hover { background: var(--bg-hover); }
  .x { width: 26px; padding: 0; color: var(--text-dim); font-size: var(--fs-lg); font-weight: 400; }
</style>
