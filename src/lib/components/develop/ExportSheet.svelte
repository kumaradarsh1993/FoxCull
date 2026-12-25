<script lang="ts">
  // Export photos: one window that asks, shows how it goes, and says what came out.
  import { onMount, untrack } from "svelte";
  import { api } from "$lib/api";
  import { activity, fmtBytes } from "$lib/activity.svelte";
  import { develop, name } from "$lib/develop-session.svelte";
  import { choice, photoExport as x, type Outcome, type SizeChoice } from "$lib/photo-export.svelte";
  import { REVEAL } from "$lib/platform";

  let {
    writable,
    ondone,
    onrejects,
  }: {
    /** New files can be made next to the originals. */
    writable: boolean;
    /** Files were made and marks changed: the library reads its folder again. */
    ondone: (o: Outcome) => Promise<void> | void;
    /** Show the rejected originals in the grid. */
    onrejects: () => void;
  } = $props();

  const n = (c: number, one = "photo", many = `${one}s`) => `${c.toLocaleString()} ${c === 1 ? one : many}`;
  let raws = $derived(x.raws.length);
  let others = $derived(x.chosen.length - raws);
  let originals = $derived(x.chosen.reduce((a, i) => a + i.size, 0));
  let job = $derived(x.job ? activity.jobs[x.job] : undefined);
  let el = $state<HTMLDivElement | null>(null);

  // $effect.pre: a drive that can't be written to has only "another folder".
  onMount(() => {
    if (!writable && choice.place !== "folder") choice.place = "folder";
    el?.focus();
  });

  const SIZES: [SizeChoice, string, string][] = [
    ["full", "Full size", "Every pixel. For keeping, and when the RAW goes"],
    ["4k", "4K screen", "3840 pixels on the long side"],
    ["insta", "Instagram", "1800 pixels on the long side: a 4:5 post comes out at 1440 x 1800"],
    ["custom", "Custom", "Your own long side"],
  ];
  const QUALITIES: ["high" | "standard" | "small", string, string][] = [
    ["high", "High", "No visible loss. For keeping"],
    ["standard", "Standard", "Looks the same on a screen, less than half the space"],
    ["small", "Small", "For sending"],
  ];

  // How big it all gets. Really makes a few of them, so only once things stand still.
  let estimate = $state<number | null>(null);
  let guessing = $state(false);
  let asked = 0;
  $effect(() => {
    if (x.stage !== "ask" || !x.chosen.length) return;
    void [choice.size, choice.custom, choice.quality]; // where they go doesn't matter here
    const paths = x.chosen.map((i) => i.path);
    const options = untrack(() => x.options());
    const mine = ++asked;
    guessing = true;
    const t = setTimeout(async () => {
      const r = await api.exportPhotosEstimate(paths, { ...options, place: "beside", folder: null }).catch(() => null);
      if (mine !== asked) return;
      estimate = r?.bytes ?? null;
      guessing = false;
    }, 600);
    return () => clearTimeout(t);
  });

  async function pick() {
    const d = await api.pickFolder();
    if (d) {
      choice.folder = d;
      choice.place = "folder";
    }
  }
  let ready = $derived(x.chosen.length > 0 && (choice.place !== "folder" || !!choice.folder));
  const go = () => ready && void x.run(ondone);

  function key(e: KeyboardEvent) {
    e.stopPropagation(); // nothing here may rate or reject the photos behind it
    if (e.key === "Escape") x.close();
    else if (e.key === "Enter" && x.stage === "ask" && (e.target as HTMLElement).tagName !== "BUTTON") go();
    else if (e.key === "Tab") return;
    else return;
    e.preventDefault();
  }
  let o = $derived(x.outcome);
  let doubtful = $derived(o ? o.fromPreview : []);
  let freed = $derived.by(() => {
    const gone = new Set(o?.rejected);
    return x.photos.reduce((a, i) => a + (gone.has(i.path) ? i.size : 0), 0);
  });
</script>

<button class="back" aria-label="Close" onclick={() => x.close()}></button>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="sheet" role="dialog" aria-modal="true" aria-label="Export photos" tabindex="-1" bind:this={el} onkeydown={key}>
  {#if x.stage === "ask"}
    <h2>Export {n(x.photos.length)}</h2>
    <p class="sub">
      {#if raws}{n(raws, "RAW")} {raws === 1 ? "becomes a JPEG" : "become JPEGs"}{others ? ", " : ""}{/if}{#if others}{n(others)} {others === 1 ? "keeps its format, or is saved with its" : "keep their format, or are saved with their"} changes{/if}.
      {#if x.pointless.length}{raws || others ? "" : "Nothing to do: "}{n(x.pointless.length, "JPEG")} without changes {x.pointless.length === 1 ? "is" : "are"} left out, because {x.pointless.length === 1 ? "it is" : "they are"} already there.{/if}
      The originals stay as they are.
    </p>

    <div class="row">
      <span class="lbl">Where</span>
      <div class="opts">
        <div class="seg">
          <button class:on={choice.place === "beside"} disabled={!writable} onclick={() => (choice.place = "beside")}>Beside the originals</button>
          <button class:on={choice.place === "subfolder"} disabled={!writable} onclick={() => (choice.place = "subfolder")}>In a subfolder</button>
          <button class:on={choice.place === "folder"} onclick={() => (choice.folder ? (choice.place = "folder") : void pick())}>Another folder</button>
        </div>
        {#if !writable}<p class="hint">This drive is read-only, so the JPEGs have to go somewhere else.</p>{/if}
        {#if choice.place === "subfolder"}
          <input class="txt" bind:value={choice.subfolder} aria-label="Name of the subfolder" placeholder="JPEG" />
        {:else if choice.place === "folder"}
          <div class="path"><span title={choice.folder ?? ""}>{choice.folder ?? "No folder chosen yet"}</span><button class="btn small" onclick={pick}>Choose…</button></div>
        {/if}
      </div>
    </div>

    <div class="row">
      <span class="lbl">Size</span>
      <div class="opts">
        <div class="seg">
          {#each SIZES as [id, label] (id)}<button class:on={choice.size === id} onclick={() => (choice.size = id)}>{label}</button>{/each}
        </div>
        {#if choice.size === "custom"}
          <label class="num"><input class="txt" type="number" min="200" max="12000" bind:value={choice.custom} /> pixels on the long side</label>
        {:else}<p class="hint">{SIZES.find((s) => s[0] === choice.size)![2]}</p>{/if}
      </div>
    </div>

    <div class="row">
      <span class="lbl">Quality</span>
      <div class="opts">
        <div class="seg">
          {#each QUALITIES as [id, label] (id)}<button class:on={choice.quality === id} onclick={() => (choice.quality = id)}>{label}</button>{/each}
        </div>
        <p class="hint">{QUALITIES.find((q) => q[0] === choice.quality)![2]}</p>
      </div>
    </div>

    <div class="space" class:guessing>
      {#if x.chosen.length}
        <strong>{estimate === null ? (guessing ? "Working out the size…" : "Size unknown") : `About ${fmtBytes(estimate)}`}</strong>
        <span>The originals take {fmtBytes(originals)}</span>
      {:else}<strong>Nothing to export</strong>{/if}
    </div>

    <label class="chk"><input type="checkbox" bind:checked={choice.keepLocation} /><span>Keep the place each photo was taken<small>Turn off for photos you post in public</small></span></label>
    {#if raws}
      <label class="chk"><input type="checkbox" bind:checked={choice.reject} /><span>Mark the {raws === 1 ? "RAW" : `${raws.toLocaleString()} RAWs`} as rejected when {raws === 1 ? "its JPEG is" : "their JPEGs are"} ready<small>Nothing is deleted. A RAW is marked only after its JPEG was opened again and checked</small></span></label>
    {/if}

    <div class="end">
      <button class="btn" onclick={() => x.close()}>Cancel</button>
      <button class="btn accent" disabled={!ready} onclick={go}>Export {x.chosen.length ? n(x.chosen.length) : ""}</button>
    </div>
  {:else if x.stage === "running"}
    <h2>Exporting {n(x.chosen.length)}</h2>
    <p class="sub">{job ? `${job.done.toLocaleString()} of ${job.total.toLocaleString()} done` : "Starting…"}{#if job && x.job}{@const eta = activity.eta(x.job)}{eta ? ` · ${eta}` : ""}{/if}</p>
    <div class="meter"><span style="width:{job?.total ? (job.done / job.total) * 100 : 0}%"></span></div>
    <p class="hint one">{job?.detail ?? ""}&nbsp;</p>
    <div class="end">
      <button class="btn" onclick={() => x.stop()}>Stop</button>
      <button class="btn accent" onclick={() => x.close()}>Go on in the background</button>
    </div>
  {:else if x.error}
    <h2>The export didn't work</h2>
    <p class="sub">{x.error}</p>
    <div class="end"><button class="btn accent" onclick={() => x.close()}>Close</button></div>
  {:else if o}
    <h2>{o.cancelled ? `Stopped after ${n(o.made.length)}` : o.made.length ? `${n(o.made.length)} exported` : "Nothing was exported"}</h2>
    {#if o.made.length}
      <p class="sub">
        {fmtBytes(o.bytes)} in all, from originals of {fmtBytes(o.originalBytes)}. Every file was opened again and checked.
      </p>
    {/if}
    {#if doubtful.length}
      <div class="box warn">
        <strong>Keep {doubtful.length === 1 ? "this RAW" : `these ${doubtful.length} RAWs`}</strong>
        <p>FoxCull couldn't read the RAW data, so the JPEG comes from the camera's own preview inside the file. It has less in it than the RAW.{#if choice.reject}{" "}{doubtful.length === 1 ? "It was" : "They were"} not marked as rejected.{/if}</p>
        <ul>{#each doubtful as f (f.path)}<li title={f.path}>{name(f.path)}</li>{/each}</ul>
      </div>
    {/if}
    {#if o.failed.length}
      <div class="box bad">
        <strong>{n(o.failed.length)} could not be exported</strong>
        <ul>{#each o.failed as f (f.path)}<li title={f.path}><b>{name(f.path)}</b> {f.reason}</li>{/each}</ul>
      </div>
    {/if}
    {#if o.rejected.length}
      <p class="sub">{n(o.rejected.length, "RAW")} {o.rejected.length === 1 ? "is" : "are"} now marked as rejected. Look through them, then hold "Delete rejected" to free {fmtBytes(freed)}.</p>
    {/if}
    <div class="end">
      {#if o.made.length}<button class="btn" onclick={() => void api.reveal(o!.made[0].to)}>{REVEAL}</button>{/if}
      {#if o.rejected.length}<button class="btn" onclick={() => { x.close(); onrejects(); }}>Show the rejected RAWs</button>{/if}
      <button class="btn accent" onclick={() => x.close()}>Done</button>
    </div>
  {/if}
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 294; border: 0; background: rgba(0, 0, 0, 0.6); cursor: default; }
  .sheet {
    position: fixed;
    left: 50%;
    top: 50%;
    z-index: 296;
    width: min(600px, 92vw);
    max-height: calc(100vh - 48px);
    overflow-y: auto;
    padding: 22px 24px 18px;
    transform: translate(-50%, -50%);
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    background: var(--bg-elev);
    box-shadow: var(--shadow);
    outline: none;
  }
  h2 { margin: 0 0 6px; font-family: var(--font-display); font-size: var(--fs-xl); font-weight: var(--fw-semibold); }
  .sub { margin: 0 0 16px; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.5; }
  .row { display: grid; grid-template-columns: 70px 1fr; align-items: start; margin-bottom: 14px; }
  .lbl { padding-top: 7px; color: var(--text-dim); font-size: var(--fs-md); }
  .seg { display: flex; gap: 2px; padding: 2px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-panel); }
  .seg button { flex: 1 1 auto; padding: 5px 8px; border-radius: 6px; color: var(--text-dim); font-size: var(--fs-md); white-space: nowrap; }
  .seg button:hover:not(:disabled):not(.on) { background: var(--bg-hover); color: var(--text); }
  .seg button.on { background: var(--accent); color: var(--accent-on); font-weight: var(--fw-medium); }
  .seg button:disabled { opacity: 0.4; }
  .hint { margin: 5px 2px 0; color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.4; }
  .hint.one { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .txt { height: 30px; padding: 0 9px; border: 1px solid var(--border); border-radius: var(--radius-xs); background: var(--bg-panel); color: var(--text); font-size: var(--fs-md); }
  .opts > .txt { width: 100%; margin-top: 7px; }
  .num { display: flex; align-items: center; gap: 8px; margin-top: 7px; color: var(--text-dim); font-size: var(--fs-md); }
  .num .txt { width: 92px; }
  .txt:focus { border-color: var(--accent); outline: none; }
  .path { display: flex; align-items: center; gap: 8px; margin-top: 7px; font-size: var(--fs-md); }
  .path span { flex: 1; min-width: 0; overflow: hidden; color: var(--text-dim); text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
  .btn.small { min-height: 28px; padding: 0 10px; font-size: var(--fs-sm); }
  .space { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; margin: 4px 0 14px; padding: 10px 13px; border-radius: var(--radius-sm); background: var(--bg-panel); font-size: var(--fs-md); }
  .space strong { font-weight: var(--fw-semibold); font-variant-numeric: tabular-nums; transition: opacity var(--dur-fast); }
  .space.guessing strong { opacity: 0.55; }
  .space span { color: var(--text-dim); font-variant-numeric: tabular-nums; }
  .chk { display: flex; gap: 10px; align-items: flex-start; margin: 0 0 10px; font-size: var(--fs-md); cursor: pointer; }
  .chk input { width: 16px; height: 16px; margin: 1px 0 0; accent-color: var(--accent); }
  .chk small { display: block; margin-top: 2px; color: var(--text-faint); font-size: var(--fs-sm); }
  .end { display: flex; justify-content: flex-end; gap: 8px; margin-top: 18px; }
  .meter { height: 6px; border-radius: 3px; overflow: hidden; background: var(--bg-panel); }
  .meter span { display: block; height: 100%; border-radius: inherit; background: var(--accent); transition: width var(--dur-sheet); }
  .box { margin: 0 0 12px; padding: 10px 13px; border-radius: var(--radius-sm); background: color-mix(in srgb, var(--star) 13%, var(--bg-elev)); font-size: var(--fs-md); }
  .box.bad { background: color-mix(in srgb, var(--reject) 13%, var(--bg-elev)); }
  .box p { margin: 4px 0 0; color: var(--text-dim); line-height: 1.45; }
  .box ul { max-height: 132px; margin: 7px 0 0; padding: 0; overflow-y: auto; list-style: none; color: var(--text-dim); font-size: var(--fs-sm); line-height: 1.6; }
  .box b { color: var(--text); font-weight: var(--fw-medium); }
</style>
