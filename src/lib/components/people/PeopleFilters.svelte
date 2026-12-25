<script lang="ts">
  // Filters → who is in the photo. The names are the sidebar's; here they're a
  // list to tick, for when the sidebar is hidden.
  import { glyphSvg } from "$lib/icons";
  import { people, type PeopleHow, type PeopleKnown } from "$lib/people.svelte";

  let { onturnon }: { onturnon: () => void } = $props();

  const KNOWN: [PeopleKnown, string, string][] = [
    ["all", "All", "Every photo"],
    ["known", "I know", "At least one person with a name"],
    ["unknown", "Nobody", "Nobody with a name in it"],
  ];
  const HOW: [PeopleHow, string, string][] = [
    ["any", "Any", "Photos with any of them"],
    ["together", "Together", "Photos with all of them"],
    ["only", "Only", "Them and nobody else"],
    ["without", "Without", "Photos without them"],
  ];
</script>

<div class="fm-row col">
  <span class="fm-lbl">People</span>
  {#if !people.on}
    <button class="tagrow" onclick={onturnon}><span class="nm">Find the people in your photos…</span></button>
  {:else}
    <div class="seg three">
      {#each KNOWN as [v, label, tip] (v)}
        <button class="chip" class:on={people.known === v} aria-pressed={people.known === v} title={tip} onclick={() => (people.known = v)}>{label}</button>
      {/each}
    </div>
    {#if people.list.length}
      <div class="fm-tags" role="group" aria-label="People">
        {#each people.list as p (p.id)}
          {@const on = people.picked.has(p.id)}
          <button class="tagrow" class:on aria-pressed={on} onclick={() => people.pick(p.id, true)}>
            <span class="tick" aria-hidden="true">{#if on}{@html glyphSvg("✓", 13)}{/if}</span>
            <span class="nm">{p.name ?? "No name yet"}</span><span class="cnt">{p.count.toLocaleString()}</span>
          </button>
        {/each}
      </div>
    {/if}
    {#if people.picked.size}
      <div class="seg four">
        {#each HOW as [v, label, tip] (v)}
          <button class="chip" class:on={people.how === v} aria-pressed={people.how === v} title={tip} onclick={() => (people.how = v)}>{label}</button>
        {/each}
      </div>
    {/if}
    {#if people.active && people.waiting}
      <span class="note">{people.waiting.toLocaleString()} files here haven't been looked at yet, so they're not shown</span>
    {/if}
  {/if}
</div>

<style>
  /* The menu's rows as the page draws them (see OriginFilters). */
  .fm-row { display: flex; flex-direction: column; align-items: stretch; gap: 5px; }
  .fm-lbl { font-size: var(--fs-sm); color: var(--text-dim); }
  .fm-tags { display: flex; flex-direction: column; gap: 2px; max-height: 190px; overflow-y: auto; }
  .tagrow {
    display: flex; align-items: center; gap: 8px; width: 100%; min-width: 0; text-align: left;
    padding: 6px 9px; border-radius: var(--radius-sm); font-size: var(--fs-md); color: var(--text);
  }
  .tagrow:hover { background: var(--bg-hover); }
  .tagrow.on { background: color-mix(in srgb, var(--accent) 16%, transparent); }
  .tick { flex: 0 0 14px; display: inline-flex; color: var(--accent); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cnt { color: var(--text-faint); font-variant-numeric: tabular-nums; }
  .seg { display: grid; gap: 2px; padding: 2px; border: 1px solid var(--border-soft); border-radius: 9px; background: color-mix(in srgb, var(--bg) 75%, transparent); }
  .three { grid-template-columns: repeat(3, 1fr); }
  .four { grid-template-columns: repeat(4, 1fr); }
  .chip { padding: 4px 6px; border-radius: var(--radius-sm); font-size: var(--fs-sm); color: var(--text-dim); }
  .chip:hover { color: var(--text); }
  .chip.on { background: var(--bg-elev); color: var(--text); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22), 0 0 0 1px var(--border-soft); }
  .note { font-size: var(--fs-xs); color: var(--text-faint); }
</style>
