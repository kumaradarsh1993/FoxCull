<script lang="ts">
  // Info panel → who is in this photo. Click a face to say who it is, or that it
  // isn't who FoxCull thinks.
  import { onDestroy } from "svelte";
  import { facesApi, type FaceHere } from "$lib/faces";
  import { people } from "$lib/people.svelte";
  import FaceDot from "./FaceDot.svelte";
  import NameBox from "./NameBox.svelte";

  let { rel, onbox }: { rel: string; /** Show where a face is, or nothing. */ onbox?: (box: FaceHere | null) => void } = $props();

  let faces = $state.raw<FaceHere[]>([]);
  let open = $state<number | null>(null);
  let failed = $state("");
  let last = "";

  $effect(() => {
    void people.version;
    const file = rel;
    if (!people.on) {
      faces = [];
      return;
    }
    let stale = false;
    // Stepping through quickly asks for nothing.
    const t = setTimeout(async () => {
      const got = await facesApi.inFile(file).catch(() => []);
      if (stale) return;
      if (last !== file) open = null;
      last = file;
      faces = got.filter((f) => !f.thing);
    }, 90);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  });

  const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
  const when = (f: FaceHere) => (f.spans.length ? f.spans.slice(0, 3).map((s) => clock(s[0])).join(", ") + (f.spans.length > 3 ? "…" : "") : "");

  async function act(what: Promise<unknown>) {
    failed = "";
    open = null;
    try {
      await what;
    } catch (e) {
      failed = String(e);
    }
  }
  let here = $derived(faces.find((f) => f.id === open));
  let over = $state<number | null>(null);
  $effect(() => {
    // In a video a face is somewhere else every second: no box there.
    const f = faces.find((f) => f.id === (over ?? open));
    onbox?.(f && f.t === null ? f : null);
  });
  onDestroy(() => onbox?.(null));
</script>

{#if faces.length}
  <div class="who">
    {#each faces as f (f.id)}
      <button class="face" class:on={open === f.id} class:dim={!f.name} onclick={() => (open = open === f.id ? null : f.id)} onpointerenter={() => (over = f.id)} onpointerleave={() => (over = null)} title={f.name ? `${f.name}. Click to change` : "Click to say who this is"}>
        <FaceDot face={f.id} size={34} />
        <span>{f.name ?? (f.maybe ? `${f.maybe}?` : "Who?")}{#if when(f)}<small>{when(f)}</small>{/if}</span>
      </button>
    {/each}
  </div>
  {#if here}
    {@const f = here}
    <div class="acts">
      {#if f.name && f.person !== null}
        {@const person = f.person}
        <button onclick={() => ((people.known = "all"), (people.how = "any"), (people.picked = new Set([person])), (open = null))}>Show only {f.name}</button>
        <button onclick={() => act(facesApi.deny([f.id], person))}>Not {f.name}</button>
      {:else if f.maybe}
        <button onclick={() => act(facesApi.say([f.id], { name: f.maybe! }))}>Yes, {f.maybe}</button>
      {/if}
      <NameBox placeholder={f.name ? "Someone else: who?" : "Who is this?"} onname={(name) => act(facesApi.say([f.id], { name }))} />
      <button onclick={() => act(facesApi.notAPerson({ faces: [f.id] }))}>Not a person</button>
    </div>
  {/if}
  {#if failed}<div class="bad">{failed}</div>{/if}
{/if}

<style>
  /* On top of a photo: the panel's own white on dark, whatever the theme. */
  .who { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 9px; pointer-events: auto; }
  .who .face {
    display: inline-flex; align-items: center; gap: 8px; margin: 0; padding: 3px 11px 3px 3px; border-radius: 999px;
    background: rgba(255, 255, 255, 0.12); color: #fff; font-size: var(--fs-md); line-height: 1.15; text-align: left;
  }
  .who .face:hover { background: rgba(255, 255, 255, 0.22); }
  .who .face.on { background: rgba(255, 255, 255, 0.3); }
  .who .dim { color: rgba(255, 255, 255, 0.72); }
  small { display: block; font-size: var(--fs-xs); color: rgba(255, 255, 255, 0.66); }
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 8px; pointer-events: auto; }
  .acts > button { margin: 0; height: var(--control-h-sm); padding: 0 11px; border-radius: var(--radius-sm); background: rgba(255, 255, 255, 0.14); color: #fff; font-size: var(--fs-md); }
  .acts > button:hover { background: rgba(255, 255, 255, 0.24); }
  .bad { margin-top: 6px; font-size: var(--fs-sm); }
</style>
