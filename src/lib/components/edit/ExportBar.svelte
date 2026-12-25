<script lang="ts">
  // The exports that are running and waiting, in the top bar of the Edit window:
  // on a film and on the list of films alike, because they go on without either.
  import type { ExportNow } from "$lib/types";
  import ContextMenu, { type MenuEntry } from "../ContextMenu.svelte";

  let { list, onstop }: { list: ExportNow[]; onstop: (id: number) => void } = $props();
  let running = $derived(list.find((x) => !x.waiting));
  let waiting = $derived(list.filter((x) => x.waiting));
  // Stop asks once, on the button itself.
  let armed = $state(0);
  let menu = $state<{ x: number; y: number; entries: MenuEntry[] } | null>(null);
  function stop(id: number) {
    if (armed === id) {
      armed = 0;
      return onstop(id);
    }
    armed = id;
    setTimeout(() => armed === id && (armed = 0), 4000);
  }
  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, entries: [{ header: "Next" }, ...waiting.map((x): MenuEntry => ({ label: `Don't export ${x.name}`, icon: "×", action: () => onstop(x.id) }))] };
  }
</script>

{#if list.length}
  <div class="exports" role="status" title={running ? `Exporting ${running.name}` : ""}>
    {#if running}
      <span class="bar"><i style="width:{running.pct}%"></i></span><em>{running.pct}%</em>
      <button class:armed={armed === running.id} onclick={() => stop(running.id)}>{armed === running.id ? "Really stop?" : "Stop"}</button>
    {/if}
    {#if waiting.length}<button class="more" onclick={openMenu} title={waiting.map((x) => x.name).join("\n")}>{waiting.length} waiting</button>{/if}
  </div>
{/if}
{#if menu}<ContextMenu x={menu.x} y={menu.y} entries={menu.entries} onclose={() => (menu = null)} />{/if}

<style>
  .exports { display: flex; align-items: center; gap: 8px; flex: none; }
  .bar { width: 110px; height: 5px; overflow: hidden; border-radius: 999px; background: var(--bg-active, var(--border)); }
  .bar i { display: block; height: 100%; border-radius: inherit; background: var(--accent); transition: width var(--dur-2, 0.2s) linear; }
  em { min-width: 34px; color: var(--text-dim); font-size: var(--fs-sm); font-style: normal; font-variant-numeric: tabular-nums; }
  button { height: 30px; padding: 0 12px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-elev); font-size: var(--fs-sm); white-space: nowrap; }
  button:hover { border-color: var(--border-strong); background: var(--bg-hover); }
  .armed { border-color: var(--reject); color: var(--reject); }
  .more { border-color: transparent; background: none; color: var(--text-dim); }
</style>
