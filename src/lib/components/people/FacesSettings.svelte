<script lang="ts">
  // Settings → People. Turning Faces on (what is downloaded, from whom, under
  // which licence), what it is doing, names from Google Photos, and the way out.
  import { onMount } from "svelte";
  import { fmtBytes } from "$lib/activity.svelte";
  import { facesApi } from "$lib/faces";
  import { facesDoing, fmtLeft, people } from "$lib/people.svelte";

  let { onreview }: { onreview: () => void } = $props();

  let whole = $state(true);
  let failed = $state("");
  let busy = $state(false);
  let sure = $state(false);
  let s = $derived(people.status);
  let drive = $derived(s?.drive?.replace(/[\\/]+$/, "") ?? "");
  let left = $derived(s ? s.counts.photos_left + s.counts.videos_left : 0);
  let moving = $derived(!!s && ["download", "learn", "look", "scan", "wait"].includes(s.phase));
  let size = $derived(fmtBytes(s?.download_bytes ?? 0));

  onMount(() => void people.refresh());

  async function act(what: () => Promise<unknown>) {
    failed = "";
    busy = true;
    try {
      await what();
    } catch (e) {
      failed = String(e);
    }
    busy = false;
    await people.refresh();
  }
  const set = (key: Parameters<typeof facesApi.set>[0], v: boolean) => act(() => facesApi.set(key, v));

  async function learn() {
    const dir = await facesApi.pickFolder("Choose the unpacked Google Photos export (the Takeout folder)");
    if (dir) await act(() => facesApi.learn(dir));
  }
  async function bring() {
    const file = await facesApi.pickIndex();
    if (file) await act(() => facesApi.import(file));
  }
</script>

{#snippet toggle(on: boolean, set: (v: boolean) => void, label: string)}
  <button class="switch" class:on role="switch" aria-checked={on} aria-label={label} onclick={() => set(!on)}><span class="knob"></span></button>
{/snippet}

{#if !s?.drive}
  <p class="note">Open a folder first. Each drive has its own people.</p>
{:else if !s.on}
  <div class="card">
    <div class="row">
      <span class="text">
        <span class="label">Find people on {drive}</span>
        <span class="desc">FoxCull looks for faces in your photos and videos and groups the ones that are the same person. You give each a name once; then you can show only the photos somebody is in. Nothing leaves this computer, and nothing is written into your photos.</span>
      </span>
    </div>
    <div class="row">
      <span class="text"><span class="label">Where to look</span><span class="desc">The whole drive can take a day or more, in the background. You can use FoxCull meanwhile.</span></span>
      <span class="seg" role="radiogroup" aria-label="Where to look">
        <button class:on={whole} role="radio" aria-checked={whole} onclick={() => (whole = true)}>Whole drive</button>
        <button class:on={!whole} role="radio" aria-checked={!whole} onclick={() => (whole = false)}>Folders I open</button>
      </span>
    </div>
    {#if !s.ready}
      <div class="row">
        <span class="text">
          <span class="label">What is downloaded: {size}, once</span>
          <span class="desc">The face recognition model “buffalo_l” from the InsightFace project (github.com/deepinsight), and Microsoft's ONNX Runtime, which runs it.</span>
          <span class="desc strong">The model's licence allows non-commercial research use only. It isn't part of FoxCull: by downloading it you agree to use it for that, for yourself.</span>
        </span>
      </div>
    {/if}
    <div class="row end">
      <button class="btn sm" disabled={busy} onclick={bring} title="An index made earlier for this drive, on this computer or another">Use an index I have…</button>
      <button class="btn sm accent" disabled={busy} onclick={() => act(() => facesApi.turnOn(whole))}>{s.ready ? "Turn on" : `Download ${size} and turn on`}</button>
    </div>
  </div>
{:else}
  <div class="card">
    <div class="row">
      <span class="text">
        <span class="label">{facesDoing(s) || (left ? "Starting…" : "Up to date")}</span>
        <span class="desc">
          {#if s.phase === "download"}
            {fmtBytes(s.done)} of {fmtBytes(s.total)}
          {:else}
            {(s.counts.done + s.counts.failed).toLocaleString()} of {s.counts.files.toLocaleString()} files on {drive}. {s.counts.faces.toLocaleString()} faces, {s.counts.named.toLocaleString()} with a name.
            {#if s.phase === "look" && s.left_s}{fmtLeft(s.left_s)} of work left.{/if}
          {/if}
        </span>
        {#if s.error}<span class="desc bad">{s.error}</span>{/if}
        {#if s.device === "cpu"}<span class="desc">The graphics card can't be used here, so this is slow.{#if s.fallback}&nbsp;({s.fallback}){/if}</span>{/if}
        {#if moving && s.total}<span class="bar"><i style="width:{Math.min(100, (s.done / s.total) * 100)}%"></i></span>{/if}
      </span>
      {#if left || moving || s.paused}<button class="btn sm" disabled={busy} onclick={() => set("paused", !s.paused)}>{s.paused ? "Go on" : "Pause"}</button>{/if}
      <button class="btn sm accent" onclick={onreview}>Review people</button>
    </div>
    <div class="row">
      <span class="text"><span class="label">Only when I'm not using the computer</span><span class="desc">Works after two minutes without mouse or keyboard. Off: works beside you, slowly, and still stands aside for games, exports and battery.</span></span>
      {@render toggle(s.away, (v) => set("away", v), "Only when I'm not using the computer")}
    </div>
    <div class="row">
      <span class="text"><span class="label">Look through the whole drive</span><span class="desc">Off: only folders you open.</span></span>
      {@render toggle(s.whole, (v) => set("whole", v), "Look through the whole drive")}
    </div>
  </div>

  <div class="card">
    <div class="row">
      <span class="text">
        <span class="label">Learn names from Google Photos</span>
        <span class="desc">
          {#if s.learned}
            Learned {s.learned.people.toLocaleString()} people from {s.learned.named_files.toLocaleString()} photos with names.
          {:else}
            Google's export (takeout.google.com) lists who is in each photo. FoxCull learns those faces and finds them everywhere else.
          {/if}
        </span>
      </span>
      <button class="btn sm" disabled={busy || s.phase === "learn"} onclick={learn}>{s.learned ? "Learn again…" : "Choose the folder…"}</button>
    </div>
  </div>

  <div class="card">
    <div class="row">
      <span class="text">
        <span class="label">Turn off for this drive</span><span class="desc">People disappear from FoxCull; what was found is kept.</span>
      </span>
      <button class="btn sm" disabled={busy} onclick={() => set("on", false)}>Turn off</button>
    </div>
    <div class="row">
      <span class="text">
        <span class="label">Delete all face data</span>
        <span class="desc">{sure ? `Every face, name and answer on ${drive} will be gone and can't be brought back. Your photos are not touched.` : "Faces, names and answers of this drive. Your photos are not touched."}</span>
      </span>
      {#if sure}
        <button class="btn sm" onclick={() => (sure = false)}>Keep it</button>
        <button class="btn sm danger" disabled={busy} onclick={() => ((sure = false), act(facesApi.deleteAll))}>Delete for good</button>
      {:else}
        <button class="btn sm" disabled={busy} onclick={() => (sure = true)}>Delete…</button>
      {/if}
    </div>
  </div>
{/if}
{#if failed}<p class="note bad">{failed}</p>{/if}

<style>
  /* The sheet's cards and rows (SettingsSheet). */
  .card { margin-bottom: 14px; border: 1px solid var(--border-soft); border-radius: var(--radius-md); background: color-mix(in srgb, var(--bg-elev) 82%, transparent); overflow: hidden; }
  .row { display: flex; align-items: center; gap: 12px; min-height: 52px; padding: 10px 14px; }
  .row + .row { border-top: 1px solid var(--border-soft); }
  .end { justify-content: flex-end; }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .label { font-size: var(--fs-md); font-weight: var(--fw-medium); color: var(--text); }
  .desc { font-size: var(--fs-sm); line-height: 1.45; color: var(--text-faint); max-width: 64ch; }
  .strong { margin-top: 4px; color: var(--text-dim); }
  .bad { color: var(--reject); }
  .note { margin: 6px 2px; font-size: var(--fs-md); color: var(--text-dim); }
  .bar { height: 4px; margin-top: 7px; border-radius: 2px; overflow: hidden; background: color-mix(in srgb, var(--text-faint) 25%, transparent); }
  .bar i { display: block; height: 100%; background: var(--accent); transition: width 300ms linear; }
  .seg { display: inline-flex; gap: 2px; padding: 2px; border: 1px solid var(--border-soft); border-radius: 9px; background: color-mix(in srgb, var(--bg) 75%, transparent); }
  .seg button { padding: 5px 11px; border-radius: var(--radius-sm); font-size: var(--fs-sm); color: var(--text-dim); white-space: nowrap; }
  .seg button.on { background: var(--bg-elev); color: var(--text); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22), 0 0 0 1px var(--border-soft); }
  .switch { position: relative; width: 38px; height: 22px; flex: none; border-radius: 999px; background: color-mix(in srgb, var(--text-faint) 38%, var(--bg-elev)); transition: background var(--dur-fast, 140ms) ease; }
  .knob { position: absolute; top: 2px; left: 2px; width: 18px; height: 18px; border-radius: 50%; background: #fff; box-shadow: 0 1px 3px rgba(0, 0, 0, 0.3); transition: transform var(--dur-fast, 140ms) ease; }
  .switch.on { background: var(--accent); }
  .switch.on .knob { transform: translateX(16px); }
</style>
