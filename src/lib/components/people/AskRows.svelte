<script lang="ts">
  // "Is this …?": one row a person, the faces that might be them, closest first.
  // Y, N and S answer for the marked face and go to the next. A row is usually a
  // mix, so an answer for all that is left of it takes Shift: a wrong name is worse
  // than none.
  import { onMount } from "svelte";
  import { facesApi, type Asked, type AskRow } from "$lib/faces";
  import { people } from "$lib/people.svelte";
  import FaceDot from "./FaceDot.svelte";

  let { left = $bindable(null), onshow }: { left?: number | null; onshow: (path: string) => void } = $props();

  /** Faces of a row in view; the others move up as these are answered. */
  const IN_VIEW = 12;
  const EACH = 60;

  let rows = $state<AskRow[] | null>(null);
  let known = $state.raw<Record<number, number[]>>({});
  let row = $state(0);
  let col = $state(0);
  let failed = $state("");
  type Undo = { person: number; asked: Asked[]; at: number; sent: boolean };
  let undo = $state.raw<Undo[]>([]);
  /** Skipped faces go to the end and aren't asked again this time. */
  const skipped = new Set<number>();

  async function load() {
    try {
      const got = await facesApi.questions(EACH);
      for (const r of got) r.asked = r.asked.filter((a) => !skipped.has(a.faces[0]));
      rows = got.filter((r) => r.asked.length);
      row = Math.min(row, Math.max(0, rows.length - 1));
      col = 0;
      const who = rows.map((r) => r.person);
      const of = await facesApi.of(who, 4);
      known = Object.fromEntries(who.map((p, i) => [p, of[i]]));
    } catch (e) {
      failed = String(e);
      rows ??= [];
    }
  }
  onMount(() => {
    void load();
    const key = (e: Event) => keys((e as CustomEvent<KeyboardEvent>).detail);
    window.addEventListener("people-key", key);
    return () => window.removeEventListener("people-key", key);
  });
  $effect(() => {
    left = rows ? rows.reduce((n, r) => n + r.total, 0) : null;
  });

  const view = (r: AskRow) => r.asked.slice(0, IN_VIEW);

  /** Take these out of the row and send the answer. */
  function settle(ri: number, asked: Asked[], send: ((faces: number[], person: number) => Promise<void>) | null) {
    const r = rows?.[ri];
    if (!r || !asked.length) return;
    const gone = new Set(asked.map((a) => a.faces[0]));
    undo = [...undo.slice(-40), { person: r.person, asked, at: r.asked.findIndex((a) => gone.has(a.faces[0])), sent: !!send }];
    r.asked = r.asked.filter((a) => !gone.has(a.faces[0]));
    r.total = Math.max(0, r.total - asked.length);
    if (send) {
      failed = "";
      send(asked.flatMap((a) => a.faces), r.person).catch((e) => (failed = String(e)));
    } else for (const f of gone) skipped.add(f);
    if (!r.asked.length) {
      if (r.total) void load();
      else if (rows!.length > 1) {
        rows!.splice(ri, 1);
        row = Math.min(ri, rows!.length - 1);
        col = 0;
      } else rows = [];
    }
    const now = rows?.[row];
    if (now) col = Math.min(col, Math.max(0, view(now).length - 1));
  }
  const yes = (ri: number, a: Asked[]) => settle(ri, a, (f, person) => facesApi.say(f, { person }));
  const no = (ri: number, a: Asked[]) => settle(ri, a, facesApi.deny);

  function back() {
    const u = undo.at(-1);
    if (!u || !rows) return;
    undo = undo.slice(0, -1);
    for (const a of u.asked) skipped.delete(a.faces[0]);
    let i = rows.findIndex((r) => r.person === u.person);
    if (i < 0) {
      rows.unshift({ person: u.person, name: people.nameOf(u.person), total: 0, asked: [] });
      i = 0;
    }
    rows[i].asked.splice(Math.max(0, u.at), 0, ...u.asked);
    rows[i].total += u.asked.length;
    row = i;
    col = Math.min(Math.max(0, u.at), IN_VIEW - 1);
    if (u.sent) facesApi.unsay(u.asked.flatMap((a) => a.faces), u.person).catch((e) => (failed = String(e)));
  }

  function keys(e: KeyboardEvent) {
    const r = rows?.[row];
    const k = e.key.toLowerCase();
    if ((e.ctrlKey || e.metaKey) && k === "z") return back();
    if (e.ctrlKey || e.metaKey || e.altKey || !r) return;
    const seen = view(r);
    const a = seen[col];
    if (k === "y" && a) yes(row, e.shiftKey ? seen : [a]);
    else if (k === "n" && a) no(row, e.shiftKey ? seen : [a]);
    else if (k === "s" && a) settle(row, [a], null);
    else if (k === "z" || k === "backspace") back();
    else if (k === "arrowright") col = Math.min(col + 1, seen.length - 1);
    else if (k === "arrowleft") col = Math.max(col - 1, 0);
    else if (k === "arrowdown" || k === "arrowup") {
      row = Math.min(Math.max(row + (k === "arrowdown" ? 1 : -1), 0), rows!.length - 1);
      col = 0;
    } else return;
    e.preventDefault();
  }
  async function show(a: Asked) {
    const p = await facesApi.where(a.faces[0]).catch(() => null);
    if (p) onshow(p);
  }

  let els = $state<(HTMLElement | null)[]>([]);
  $effect(() => els[row]?.scrollIntoView({ block: "nearest" }));
</script>

<div class="keys">
  <span><kbd>Y</kbd> yes</span><span><kbd>N</kbd> no</span><span><kbd>S</kbd> don't know</span>
  <span><kbd>Shift</kbd><kbd>Y</kbd> or <kbd>N</kbd> for the whole row</span><span><kbd>↑</kbd><kbd>↓</kbd> next person</span><span><kbd>Z</kbd> undo</span>
  {#if undo.length}<button onclick={back}>Undo</button>{/if}
  {#if failed}<span class="bad">{failed}</span>{/if}
</div>
<div class="rows">
  {#if !rows}
    <p class="empty">Looking…</p>
  {:else if !rows.length}
    <p class="empty">Nothing to ask. New questions come up as more faces are found.</p>
  {:else}
    {#each rows as r, ri (r.person)}
      <section class:on={ri === row} bind:this={els[ri]}>
        <div class="who">
          <div class="ref">
            {#each known[r.person] ?? [people.person(r.person)?.cover ?? 0] as f, i (f)}<FaceDot face={f} size={i ? 34 : 60} />{/each}
          </div>
          <h3>Is this {r.name}?</h3>
          <p>{r.total.toLocaleString()} to go</p>
          {#if view(r).length > 1}
            <div class="all">
              <button onclick={() => ((row = ri), yes(ri, view(r)))} title="These {view(r).length} are all {r.name}">All yes</button>
              <button onclick={() => ((row = ri), no(ri, view(r)))} title="None of these {view(r).length} is {r.name}">All no</button>
            </div>
          {/if}
        </div>
        <div class="faces">
          {#each view(r) as a, i (a.faces[0])}
            {@const on = ri === row && i === col}
            <div class="cell" class:on>
              <button class="pic" onclick={() => ((row = ri), (col = i))} ondblclick={() => show(a)} title="Double-click to see the photo" aria-label={`Face ${i + 1}`}>
                <FaceDot face={a.faces[0]} size={112} round={false} />
                {#if a.faces.length > 1}<span class="n" title="The same face in this many photos: one answer for all">{a.faces.length} photos</span>{/if}
              </button>
              <div class="yn">
                <button class="y" onclick={() => ((row = ri), yes(ri, [a]))}>Yes</button>
                <button class="x" onclick={() => ((row = ri), no(ri, [a]))}>No</button>
              </div>
            </div>
          {/each}
        </div>
      </section>
    {/each}
  {/if}
</div>

<style>
  .keys { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 18px; padding: 9px 20px; font-size: var(--fs-sm); color: var(--text-dim); border-bottom: 1px solid var(--border-soft); }
  kbd { display: inline-block; min-width: 20px; margin-right: 4px; padding: 1px 6px; border-radius: 5px; border: 1px solid var(--border); background: var(--bg-elev); font: inherit; font-size: var(--fs-xs); text-align: center; color: var(--text); }
  .keys button { padding: 3px 10px; border-radius: var(--radius-sm); background: var(--bg-elev); color: var(--text); font-size: var(--fs-sm); }
  .bad { color: var(--reject); }
  .rows { flex: 1; min-height: 0; overflow-y: auto; padding: 12px 20px 40px; }
  .empty { margin: 60px auto; text-align: center; color: var(--text-faint); font-size: var(--fs-md); }
  section { display: flex; gap: 22px; padding: 14px; border-radius: var(--radius-lg, 12px); border: 1px solid transparent; }
  section + section { margin-top: 4px; }
  section.on { background: var(--bg-panel); border-color: var(--border-soft); }
  .who { flex: 0 0 190px; min-width: 0; }
  .ref { display: flex; align-items: flex-end; gap: 5px; }
  h3 { margin: 9px 0 1px; font-size: var(--fs-md); font-weight: var(--fw-semibold); overflow-wrap: anywhere; }
  .who p { margin: 0 0 9px; font-size: var(--fs-sm); color: var(--text-faint); }
  .all { display: flex; gap: 5px; }
  .all button { height: var(--control-h-sm); padding: 0 12px; border-radius: var(--radius-sm); border: 1px solid var(--border); font-size: var(--fs-sm); color: var(--text-dim); }
  .all button:hover { background: var(--bg-hover); color: var(--text); }
  .faces { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; gap: 10px; align-content: flex-start; }
  .cell { display: flex; flex-direction: column; gap: 5px; }
  .pic { position: relative; padding: 3px; border-radius: 10px; line-height: 0; }
  .cell.on .pic { box-shadow: 0 0 0 2px var(--accent); }
  .n { position: absolute; left: 7px; bottom: 7px; padding: 3px 6px; border-radius: 5px; background: rgba(8, 10, 13, 0.72); color: #fff; font-size: var(--fs-xs); line-height: 1.1; }
  .yn { display: flex; gap: 4px; padding: 0 3px; visibility: hidden; }
  .cell.on .yn, .cell:hover .yn { visibility: visible; }
  .yn button { flex: 1; height: 25px; border-radius: var(--radius-sm); background: var(--bg-elev); font-size: var(--fs-sm); color: var(--text); }
  .yn .y:hover { background: color-mix(in srgb, var(--pick) 30%, var(--bg-elev)); }
  .yn .x:hover { background: color-mix(in srgb, var(--reject) 30%, var(--bg-elev)); }
</style>
