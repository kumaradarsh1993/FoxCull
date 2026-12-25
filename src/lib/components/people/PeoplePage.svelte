<script lang="ts">
  // The People page. Three parts: "Is this …?" (faces FoxCull isn't sure of, one
  // row a person), "New faces" (groups without a name), and everyone with a name.
  import { onMount } from "svelte";
  import { people, type PeopleTab } from "$lib/people.svelte";
  import { glyphSvg } from "$lib/icons";
  import AskRows from "./AskRows.svelte";
  import NewFaces from "./NewFaces.svelte";
  import Everyone from "./Everyone.svelte";

  let { onclose, onsettings, onshow }: { onclose: () => void; onsettings: () => void; onshow: (path: string) => void } = $props();

  let asks = $state<number | null>(null);
  let tab = $derived<PeopleTab>(people.page ?? "ask");
  let tabs = $derived<[PeopleTab, string, number | null][]>([
    ["ask", "Is this…?", asks],
    ["new", "New faces", people.groups.length],
    ["everyone", "Everyone", people.named.length],
  ]);

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    e.preventDefault();
    e.stopPropagation();
    if (tab === "everyone" && people.focus !== null) people.focus = null;
    else onclose();
  }
  // Before the page behind it hears a key: P, X and the digits mark photos there.
  onMount(() => {
    const guard = (e: KeyboardEvent) => {
      // A name being typed keeps its keys, Esc included.
      if (e.target instanceof HTMLInputElement) return;
      onkeydown(e);
      window.dispatchEvent(new CustomEvent("people-key", { detail: e }));
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", guard, true);
    return () => window.removeEventListener("keydown", guard, true);
  });
</script>

<div class="page" role="dialog" aria-modal="true" aria-label="People">
  <header>
    <h2>People</h2>
    <div class="tabs" role="tablist">
      {#each tabs as [id, label, n] (id)}
        <button role="tab" aria-selected={tab === id} class:on={tab === id} onclick={() => ((people.focus = null), (people.page = id))}>
          {label}{#if n}<em>{n.toLocaleString()}</em>{/if}
        </button>
      {/each}
    </div>
    <span class="gap"></span>
    <button class="quiet" onclick={onsettings}>Settings</button>
    <button class="ico" onclick={onclose} title="Close (Esc)" aria-label="Close">{@html glyphSvg("✕", 16)}</button>
  </header>
  <main>
    {#if tab === "ask"}
      <AskRows bind:left={asks} {onshow} />
    {:else if tab === "new"}
      <NewFaces {onshow} />
    {:else}
      <Everyone {onshow} {onclose} />
    {/if}
  </main>
</div>

<style>
  .page { position: fixed; inset: 0; z-index: 250; display: flex; flex-direction: column; background: var(--bg); color: var(--text); }
  header { display: flex; align-items: center; gap: 18px; height: 52px; padding: 0 14px 0 20px; border-bottom: 1px solid var(--border-soft); background: var(--bg-panel); }
  h2 { margin: 0; font-size: var(--fs-lg); font-weight: var(--fw-semibold); }
  .tabs { display: flex; gap: 2px; padding: 2px; border: 1px solid var(--border-soft); border-radius: 9px; background: color-mix(in srgb, var(--bg) 75%, transparent); }
  .tabs button { display: inline-flex; align-items: center; gap: 7px; padding: 5px 13px; border-radius: var(--radius-sm); font-size: var(--fs-md); color: var(--text-dim); }
  .tabs button:hover { color: var(--text); }
  .tabs button.on { background: var(--bg-elev); color: var(--text); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22), 0 0 0 1px var(--border-soft); }
  em { font-style: normal; font-size: var(--fs-xs); color: var(--text-faint); font-variant-numeric: tabular-nums; }
  .gap { flex: 1; }
  .quiet { padding: 5px 11px; border-radius: var(--radius-sm); font-size: var(--fs-md); color: var(--text-dim); }
  .ico { width: 32px; height: 32px; display: inline-flex; align-items: center; justify-content: center; border-radius: var(--radius-sm); color: var(--text-dim); }
  .quiet:hover, .ico:hover { background: var(--bg-hover); color: var(--text); }
  main { flex: 1; min-height: 0; display: flex; flex-direction: column; }
</style>
