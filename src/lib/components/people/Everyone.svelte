<script lang="ts">
  // Everyone with a name; one of them opened: their faces, to take out the wrong
  // ones, choose the picture, rename, or join them with somebody.
  import { facesApi } from "$lib/faces";
  import { people } from "$lib/people.svelte";
  import FaceDot from "./FaceDot.svelte";
  import NameBox from "./NameBox.svelte";

  let { onshow, onclose }: { onshow: (path: string) => void; onclose: () => void } = $props();

  const STEP = 120;
  let who = $derived(people.focus === null ? undefined : people.person(people.focus));
  let faces = $state.raw<number[]>([]);
  let many = $state(STEP);
  let picked = $state.raw<ReadonlySet<number>>(new Set());
  let doing = $state<"" | "rename" | "join">("");
  let failed = $state("");
  let last: number | null = null;

  $effect(() => {
    void people.version;
    const id = people.focus;
    if (id === null) return;
    const want = many;
    let stale = false;
    facesApi.of([id], want).then(
      ([of]) => {
        if (stale) return;
        if (last !== id) {
          picked = new Set();
          doing = "";
        }
        last = id;
        faces = of;
      },
      () => {},
    );
    return () => (stale = true);
  });

  function toggle(f: number) {
    const next = new Set(picked);
    if (!next.delete(f)) next.add(f);
    picked = next;
  }
  async function act<T>(what: Promise<T>): Promise<T | undefined> {
    failed = "";
    doing = "";
    try {
      return await what;
    } catch (e) {
      failed = String(e);
    }
  }
  async function wrong(id: number) {
    const out = [...picked];
    picked = new Set();
    faces = faces.filter((f) => !out.includes(f));
    await act(facesApi.deny(out, id));
  }
  async function show(f: number) {
    const p = await facesApi.where(f).catch(() => null);
    if (p) onshow(p);
  }
</script>

{#if who}
  {@const p = who}
  <div class="bar">
    <button class="back" onclick={() => (people.focus = null)}>Everyone</button>
    <FaceDot face={p.cover} size={40} />
    <div class="t"><h3>{p.name ?? "No name yet"}</h3><span>{p.count.toLocaleString()} photos and videos on this drive</span></div>
    {#if doing === "rename"}
      <NameBox value={p.name ?? ""} placeholder="Name" without={p.id} focus oncancel={() => (doing = "")} onname={async (n) => (people.focus = (await act(facesApi.name(p.id, n))) ?? p.id)} />
    {:else if doing === "join"}
      <NameBox
        placeholder="Same person as…"
        known
        without={p.id}
        focus
        oncancel={() => (doing = "")}
        onname={async (n) => {
          const into = people.named.find((o) => o.name!.toLowerCase() === n.toLowerCase());
          if (!into) return;
          await act(facesApi.join(p.id, into.id));
          if (!failed) people.focus = into.id;
        }}
      />
    {:else}
      <button onclick={() => (doing = "rename")}>Rename…</button>
      <button onclick={() => (doing = "join")} title="These two are one person: put them together">Same person as…</button>
    {/if}
    <button onclick={() => (people.clear(), people.pick(p.id), onclose())}>Show their photos</button>
    <span class="gap"></span>
    {#if picked.size}
      {#if picked.size === 1}<button onclick={() => (void act(facesApi.cover(p.id, [...picked][0])), (picked = new Set()))}>Use as their picture</button>{/if}
      <button class="main" onclick={() => wrong(p.id)}>{picked.size === 1 ? "This isn't" : `These ${picked.size} aren't`} {p.name}</button>
    {:else}
      <span class="hint">Click faces that are somebody else</span>
    {/if}
    {#if failed}<span class="bad">{failed}</span>{/if}
  </div>
  <div class="grid faces">
    {#each faces as f (f)}
      <button class:on={picked.has(f)} aria-pressed={picked.has(f)} onclick={() => toggle(f)} ondblclick={() => show(f)} title="Double-click to see the photo" aria-label="Face"><FaceDot face={f} size={104} round={false} /></button>
    {/each}
    {#if faces.length >= many}<button class="more" onclick={() => (many += STEP)}>Show more</button>{/if}
  </div>
{:else}
  <div class="grid cards">
    {#each people.named as p (p.id)}
      <button class="card" onclick={() => ((many = STEP), (people.focus = p.id))}>
        <FaceDot face={p.cover} size={92} />
        <span class="nm">{p.name}</span><span class="n">{p.count.toLocaleString()}</span>
      </button>
    {:else}
      <p class="empty">Nobody has a name yet. Start under “New faces”, or learn names from a Google Photos export in Settings.</p>
    {/each}
  </div>
{/if}

<style>
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; padding: 10px 20px; border-bottom: 1px solid var(--border-soft); }
  .bar > button { height: var(--control-h-sm); padding: 0 12px; border-radius: var(--radius-sm); border: 1px solid var(--border); font-size: var(--fs-md); color: var(--text); }
  .bar > button:hover { background: var(--bg-hover); }
  .bar .main { background: var(--accent); border-color: transparent; color: var(--accent-on); }
  .bar .main:hover { background: var(--accent-hover); }
  .t { margin-right: 10px; }
  h3 { margin: 0; font-size: var(--fs-lg); font-weight: var(--fw-semibold); }
  .t span, .hint { font-size: var(--fs-sm); color: var(--text-faint); }
  .gap { flex: 1; }
  .bad { color: var(--reject); font-size: var(--fs-sm); }
  .grid { flex: 1; min-height: 0; overflow-y: auto; padding: 16px 20px 40px; display: flex; flex-wrap: wrap; align-content: flex-start; }
  .faces { gap: 8px; }
  .faces > button:not(.more) { padding: 2px; line-height: 0; border-radius: 9px; }
  .faces > button.on { box-shadow: 0 0 0 3px var(--reject); }
  .more { align-self: center; padding: 6px 14px; border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-md); }
  .cards { gap: 6px; }
  .card { width: 132px; padding: 14px 8px 12px; display: flex; flex-direction: column; align-items: center; border-radius: var(--radius-md); }
  .card:hover { background: var(--bg-panel); }
  .nm { margin-top: 9px; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-md); }
  .n { font-size: var(--fs-xs); color: var(--text-faint); font-variant-numeric: tabular-nums; }
  .empty { margin: 60px auto; text-align: center; color: var(--text-faint); font-size: var(--fs-md); }
</style>
