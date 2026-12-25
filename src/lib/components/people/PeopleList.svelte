<script lang="ts">
  // Sidebar → People: who is in the open folders. A click shows only their
  // photos; Ctrl+click adds another person.
  import { glyphSvg } from "$lib/icons";
  import { facesDoing, people, type PeopleHow } from "$lib/people.svelte";
  import type { Person } from "$lib/faces";
  import FaceDot from "./FaceDot.svelte";

  let { oncontext }: { oncontext: (e: MouseEvent, p: Person) => void } = $props();

  const FEW = 7;
  let all = $state(false);
  let shown = $derived.by(() => {
    if (all) return people.list;
    const top = people.list.slice(0, FEW);
    // Somebody picked further down stays in sight.
    return [...top, ...people.list.slice(FEW).filter((p) => people.picked.has(p.id))];
  });
  let doing = $derived(people.status ? facesDoing(people.status) : "");
  let hows = $derived<[PeopleHow, string, string][]>(
    people.picked.size > 1
      ? [
          ["any", "Any", "Photos with any of them"],
          ["together", "Together", "Photos with all of them"],
          ["only", "Only", "All of them and nobody else"],
          ["without", "Without", "Photos without any of them"],
        ]
      : [
          ["any", "With", "Photos with them"],
          ["only", "Alone", "Them and nobody else"],
          ["without", "Without", "Photos without them"],
        ],
  );
  let how = $derived(people.picked.size === 1 && people.how === "together" ? "any" : people.how);
</script>

{#if people.on}
  <div class="head">
    <span>People</span>
    <button onclick={() => (people.page = "ask")} title="Confirm faces, name new ones, merge people">Review…</button>
  </div>
  {#each shown as p (p.id)}
    <button
      class="row"
      class:on={people.picked.has(p.id)}
      aria-pressed={people.picked.has(p.id)}
      onclick={(e) => people.pick(p.id, e.ctrlKey || e.metaKey)}
      oncontextmenu={(e) => oncontext(e, p)}
      title={`Show only photos with ${p.name ?? "them"}. Ctrl+click adds another person`}
    >
      <FaceDot face={p.cover} size={22} />
      <span class="nm">{p.name ?? "No name yet"}</span><em>{p.count.toLocaleString()}</em>
    </button>
  {/each}
  {#if people.picked.size}
    <div class="seg" role="radiogroup" aria-label="Which photos">
      {#each hows as [v, label, tip] (v)}
        <button class:on={how === v} role="radio" aria-checked={how === v} title={tip} onclick={() => (people.how = v)}>{label}</button>
      {/each}
    </div>
  {/if}
  {#if people.list.length > FEW}
    <button class="more" onclick={() => (all = !all)}>{all ? "Show fewer" : `Show all ${people.list.length}`}</button>
  {:else if !people.list.length}
    <p class="note">{people.waiting ? "Not looked at yet" : "Nobody with a name here"}</p>
  {/if}
  {#if doing}
    <p class="note" title={people.waiting ? `${people.waiting.toLocaleString()} files here haven't been looked at yet` : undefined}>
      {#if people.status?.phase === "error"}{@html glyphSvg("⊘", 12)}{/if}{doing}
    </p>
  {/if}
{/if}

<style>
  .head { display: flex; align-items: center; margin: 14px 8px 4px; font-size: var(--fs-xs); font-weight: var(--fw-semibold); color: var(--text-faint); letter-spacing: 0.02em; }
  .head button { margin-left: auto; padding: 1px 6px; border-radius: var(--radius-sm); font-size: var(--fs-xs); color: var(--text-dim); }
  .head button:hover { background: var(--bg-hover); color: var(--text); }
  .row {
    display: flex; align-items: center; gap: 8px; width: 100%; min-height: 30px; padding: 0 8px 0 5px;
    border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-md); text-align: left;
  }
  .row:hover { background: color-mix(in srgb, var(--bg-hover) 70%, transparent); color: var(--text); }
  .row.on { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--text); }
  .nm { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  em { margin-left: auto; font-style: normal; font-size: var(--fs-xs); color: var(--text-faint); font-variant-numeric: tabular-nums; }
  .seg { display: flex; gap: 2px; margin: 4px 6px; padding: 2px; border: 1px solid var(--border-soft); border-radius: 9px; background: color-mix(in srgb, var(--bg) 75%, transparent); }
  .seg button { flex: 1; min-width: 0; padding: 3px 4px; border-radius: var(--radius-sm); font-size: var(--fs-xs); color: var(--text-dim); white-space: nowrap; }
  .seg button:hover { color: var(--text); }
  .seg button.on { background: var(--bg-elev); color: var(--text); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22), 0 0 0 1px var(--border-soft); }
  .more { padding: 4px 8px; font-size: var(--fs-sm); color: var(--text-faint); }
  .more:hover { color: var(--text); }
  .note { display: flex; align-items: center; gap: 5px; margin: 2px 8px 0; font-size: var(--fs-xs); color: var(--text-faint); }
</style>
