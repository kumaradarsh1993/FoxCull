<script lang="ts">
  // Faces seen in several photos that belong to nobody with a name yet. A name
  // given once is for all of them; a name somebody has already joins the two.
  import { facesApi, type Person } from "$lib/faces";
  import { people } from "$lib/people.svelte";
  import FaceDot from "./FaceDot.svelte";
  import NameBox from "./NameBox.svelte";

  let { onshow }: { onshow: (path: string) => void } = $props();

  const STEP = 30;
  const EACH = 9;
  let many = $state(STEP);
  let hidden = $state.raw<ReadonlySet<number>>(new Set());
  let faces = $state.raw<Record<number, number[]>>({});
  let failed = $state("");
  let shown = $derived(people.groups.filter((g) => !hidden.has(g.id)).slice(0, many));

  $effect(() => {
    void people.version;
    const ids = shown.map((g) => g.id);
    let stale = false;
    facesApi.of(ids, EACH).then(
      (of) => !stale && (faces = Object.fromEntries(ids.map((id, i) => [id, of[i]]))),
      () => {},
    );
    return () => (stale = true);
  });

  async function act(g: Person, what: Promise<unknown>) {
    failed = "";
    hidden = new Set([...hidden, g.id]);
    try {
      await what;
    } catch (e) {
      failed = String(e);
      hidden = new Set([...hidden].filter((id) => id !== g.id));
    }
  }
  async function show(face: number) {
    const p = await facesApi.where(face).catch(() => null);
    if (p) onshow(p);
  }
</script>

<div class="rows">
  <p class="top">
    Each row is one person seen in several photos, most photos first. Name the ones you care about; leave the rest.
    {#if failed}<span class="bad">{failed}</span>{/if}
  </p>
  {#each shown as g (g.id)}
    <section>
      <div class="acts">
        <span class="n">{g.count.toLocaleString()} photos</span>
        <NameBox onname={(name) => act(g, facesApi.name(g.id, name))} />
        <div class="small">
          <button onclick={() => act(g, facesApi.notAPerson({ group: g.id }))} title="A poster, a statue, a pattern: don't show it again">Not a person</button>
          <button onclick={() => (hidden = new Set([...hidden, g.id]))} title="Not now">Skip</button>
        </div>
      </div>
      <div class="faces">
        {#each faces[g.id] ?? [g.cover ?? 0] as f (f)}
          <button ondblclick={() => show(f)} title="Double-click to see the photo" aria-label="Face"><FaceDot face={f} size={84} round={false} /></button>
        {/each}
      </div>
    </section>
  {:else}
    <p class="empty">No unnamed faces that were seen in three photos or more.</p>
  {/each}
  {#if people.groups.length - hidden.size > many}
    <button class="more" onclick={() => (many += STEP)}>Show more ({(people.groups.length - hidden.size - many).toLocaleString()} left)</button>
  {/if}
</div>

<style>
  .rows { flex: 1; min-height: 0; overflow-y: auto; padding: 12px 20px 40px; }
  .top { margin: 2px 0 10px; font-size: var(--fs-sm); color: var(--text-dim); }
  .bad { margin-left: 8px; color: var(--reject); }
  .empty { margin: 60px auto; text-align: center; color: var(--text-faint); font-size: var(--fs-md); }
  section { display: flex; align-items: center; gap: 24px; padding: 10px 0; border-top: 1px solid var(--border-soft); }
  .faces { flex: 1; min-width: 0; display: flex; gap: 8px; height: 84px; flex-wrap: wrap; overflow: hidden; }
  .faces button { line-height: 0; border-radius: var(--radius-sm); }
  .acts { flex: 0 0 230px; display: flex; flex-direction: column; gap: 6px; }
  .n { font-size: var(--fs-sm); color: var(--text-faint); }
  .small { display: flex; gap: 6px; }
  .small button, .more { padding: 4px 10px; border-radius: var(--radius-sm); font-size: var(--fs-sm); color: var(--text-dim); }
  .small button:hover, .more:hover { background: var(--bg-hover); color: var(--text); }
  .more { display: block; margin: 14px auto 0; }
</style>
