<script lang="ts">
  // One sheet, one question: what is it for? That fills in the rest; the rest
  // can be changed. It always says whether the film is copied or re-encoded,
  // why, and how long it takes.
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import type { EditExportRequest, MediaProbe } from "$lib/types";
  import { SHAPES, clipsOf, filmLength, markedPart, pictures, wholeFilm, type Edit } from "$lib/edit/model";
  import { films } from "$lib/edit/films";
  import { PURPOSES, cutsOf, plan, request, suggestName, type Choices, type Plan, type Purpose, type Quality } from "$lib/edit/export";

  let {
    edit: all,
    probes,
    reading,
    cannot,
    title,
    behind,
    onclosegaps,
    onclose,
    onexport,
  }: {
    edit: Edit;
    probes: Record<string, MediaProbe>;
    /** Some files haven't been read yet. */
    reading: boolean;
    /** Names of clips that couldn't be read at all. */
    cannot: string[];
    /** The film's name, when the owner gave it one. */
    title: string | null;
    /** Exports that go before this one. */
    behind: number;
    /** Close every stretch of black in the film. */
    onclosegaps: () => void;
    onclose: () => void;
    onexport: (r: EditExportRequest, p: Plan, keepHdr: boolean) => void;
  } = $props();

  /** Only what is between the marks, when there are any. */
  let part = $state(true);
  let marked = $derived(markedPart(all));
  let entire = $derived(wholeFilm(all));
  let cuts = $derived(filmLength(marked) < filmLength(entire) - 1e-3);
  let edit = $derived(cuts && part ? marked : entire);

  const KEY = "foxcull-export-choice-v1";
  const saved = (() => {
    try {
      return JSON.parse(localStorage.getItem(KEY) ?? "{}") as { purpose?: Purpose; encoder?: Choices["encoder"] };
    } catch {
      return {};
    }
  })();
  const fill = (p: Purpose): Choices => ({
    purpose: p,
    // "As filmed" when the film is no bigger than the size this is for.
    size: p === "best" ? 0 : edit.shape === "original" && smaller(PURPOSES[p].short) ? 0 : PURPOSES[p].short,
    fps: 0,
    quality: PURPOSES[p].quality,
    keepHdr: !!PURPOSES[p].hdr,
    encoder: saved.encoder ?? "auto",
  });
  function smaller(short: number) {
    const sizes = clipsOf(edit).filter((c) => !c.still).map((c) => probes[c.path]).filter((p) => p?.width);
    return sizes.every((p) => Math.min(p.width, p.height) <= short);
  }
  // svelte-ignore state_referenced_locally
  let c = $state<Choices>(fill(saved.purpose && saved.purpose in PURPOSES ? saved.purpose : edit.shape === "original" ? "best" : "instagram"));
  /** Where a copy would start, by cut. */
  let starts = $state<Record<string, number>>({});
  const cutKey = (x: { path: string; in_s: number }) => `${x.in_s} ${x.path}`;
  let copied = $derived(plan(edit, probes, c));
  let asked = $derived(copied.reasons.length ? [] : cutsOf(edit));
  let looking = $derived(asked.some((x) => !(cutKey(x) in starts)));
  $effect(() => {
    const news = asked.filter((x) => !(cutKey(x) in starts));
    if (!news.length) return;
    let on = true;
    void films
      .copyStarts(news)
      .catch(() => news.map(() => null))
      // One that can't be read is taken to be right: the export says if it isn't.
      .then((at) => on && (starts = { ...starts, ...Object.fromEntries(news.map((x, i) => [cutKey(x), at[i] ?? x.in_s])) }));
    return () => (on = false);
  });
  let p = $derived(plan(edit, probes, c, Math.max(0, ...asked.map((x) => x.in_s - (starts[cutKey(x)] ?? x.in_s)))));
  const early = (s: number) => `${Math.max(0.1, s).toFixed(1)} s`;
  let named = $state<string | null>(null);
  let name = $derived(named ?? title ?? suggestName(edit, c.purpose));
  let folder = $state<string | null>(null);
  let shown = $derived(pictures(edit).filter((x) => x.clip));
  let first = $derived(shown[0]?.clip?.path ?? "");
  let home = $derived(folder ?? first.replace(/[\\/][^\\/]*$/, ""));
  let shortHome = $derived(home.split(/[\\/]/).filter(Boolean).slice(-2).join(" › "));
  let taken = $state(false);
  let more = $state(false);
  let box = $state<HTMLDivElement | null>(null);

  $effect(() => {
    const full = `${home}${home.includes("\\") ? "\\" : "/"}${name.trim()}.${p.ext}`;
    let on = true;
    void api.pathExists(full).then((v) => on && (taken = v));
    return () => (on = false);
  });

  const time = (s: number) => (s < 55 ? `${Math.max(1, Math.round(s))} s` : s < 90 ? "1 min" : s < 3300 ? `${Math.round(s / 60)} min` : `${(s / 3600).toFixed(1)} h`);
  const film = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
  const list = (a: string[]) => (a.length < 2 ? a.join("") : `${a.slice(0, -1).join(", ")} and ${a[a.length - 1]}`);
  const QUALITIES: { q: Quality; label: string }[] = [
    { q: "best", label: "Best (CRF 16), largest file" },
    { q: "high", label: "High (CRF 18), looks the same" },
    { q: "standard", label: "Standard (CRF 20)" },
    { q: "small", label: "Small (CRF 23), some loss" },
  ];

  let ready = $derived(!!shown.length && !reading && !looking && !cannot.length);
  function go() {
    if (!ready) return;
    try {
      localStorage.setItem(KEY, JSON.stringify({ purpose: c.purpose, encoder: c.encoder }));
    } catch {
      /* it asks again next time */
    }
    onexport(request(edit, p, c, name.trim() || suggestName(edit, c.purpose), folder), p, p.keepsHdr);
  }
  onMount(() => box?.focus());
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="back" onclick={onclose}>
  <div
    class="sheet"
    role="dialog"
    aria-modal="true"
    aria-labelledby="ex-title"
    tabindex="-1"
    bind:this={box}
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === "Escape") onclose();
      else if (e.key === "Enter" && (e.target as HTMLElement).tagName !== "BUTTON" && (e.target as HTMLElement).tagName !== "SELECT") go();
    }}
  >
    <header>
      <h2 id="ex-title">Export</h2>
      <span>{film(filmLength(edit))} · {SHAPES[edit.shape].label}</span>
      <button class="x" onclick={onclose} aria-label="Close">×</button>
    </header>

    <div class="scroll">
      <div class="for" role="radiogroup" aria-label="What is it for?">
        {#each Object.entries(PURPOSES) as [id, x] (id)}
          <button role="radio" aria-checked={c.purpose === id} class:on={c.purpose === id} onclick={() => (c = fill(id as Purpose))}><strong>{x.label}</strong><span>{x.hint}</span></button>
        {/each}
      </div>

      {#if cuts}
        <div class="scope" role="radiogroup" aria-label="How much of the film">
          <button role="radio" aria-checked={part} class:on={part} onclick={() => (part = true)}>The marked part ({film(filmLength(marked))})</button>
          <button role="radio" aria-checked={!part} class:on={!part} onclick={() => (part = false)}>The whole film ({film(filmLength(entire))})</button>
        </div>
      {/if}
      {#if p.gaps}
        <p class="warn top">{p.gaps.n === 1 ? "There is a gap" : `There are ${p.gaps.n} gaps`} between the clips: {p.gaps.seconds.toFixed(1)} s of black. <button class="link" onclick={onclosegaps}>{p.gaps.n === 1 ? "Close it" : "Close them"}</button></p>
      {/if}

      <div class="grid">
        <span class="h"></span><span class="h">Filmed</span><span class="h">Exported</span>
        <span class="k">Size</span><span class="f">{p.filmed.size}</span>
        <select bind:value={c.size} aria-label="Size">{#each p.sizes as s (s.short)}<option value={s.short}>{s.label}</option>{/each}{#if !p.sizes.some((s) => s.short === c.size)}<option value={c.size}>{p.w} × {p.h}</option>{/if}</select>
        <span class="k">Frame rate</span><span class="f">{p.filmed.fps}</span>
        <select bind:value={c.fps} aria-label="Frame rate">{#each p.rates as r (r.fps)}<option value={r.fps}>{r.label}</option>{/each}</select>
        {#if p.reasons.length}
          <span class="k">Quality</span><span class="f">{p.filmed.codec}</span>
          <select bind:value={c.quality} aria-label="Quality">{#each QUALITIES as q (q.q)}<option value={q.q}>{q.label}</option>{/each}</select>
        {/if}
        {#if p.hdr}
          <span class="k">Colour</span><span class="f">HDR</span>
          <select value={p.keepsHdr ? "hdr" : "sdr"} onchange={(e) => (c.keepHdr = (e.currentTarget as HTMLSelectElement).value === "hdr")} aria-label="Colour" disabled={!p.reasons.length}>
            {#if p.reasons.length}<option value="sdr">Normal, the same on every screen</option>{#if !p.hdrLost}<option value="hdr">HDR, brighter on phones that show it</option>{/if}{:else}<option value="sdr">HDR, untouched</option>{/if}
          </select>
        {/if}
      </div>
      {#if p.reasons.length && c.keepHdr && p.hdrLost}<p class="warn">HDR can't be kept: {p.hdrLost}. The film gets normal colours.</p>{/if}
      {#if p.choice}
        <div class="grid cuts">
          <span class="k">Cuts</span><span class="f">A full frame up to {early(p.early)} before</span>
          <select value={p.reasons.length ? "exact" : "copy"} onchange={(e) => (c.cuts = (e.currentTarget as HTMLSelectElement).value as "exact" | "copy")} aria-label="Cuts">
            <option value="exact">Exactly where you made them, re-encoded</option>
            <option value="copy">At the full frame before, an exact copy</option>
          </select>
        </div>
      {/if}
      {#if p.mixed}<p class="say">{p.mixed}</p>{/if}
      {#if p.soft}
        <p class="warn">{p.soft.name} has fewer pixels than this size: it's enlarged {p.soft.by.toFixed(1)}×{p.soft.by > 1.6 ? " and will look soft" : ", a little soft"}. {c.size > 720 || !c.size ? "A smaller size hides it." : ""}</p>
      {/if}

      <div class="where">
        <label><span>Name</span><span class="nm"><input type="text" value={name} spellcheck="false" oninput={(e) => (named = (e.currentTarget as HTMLInputElement).value)} /><em>.{p.ext}</em></span></label>
        <p class="note">
          {#if taken}That name is taken, so this one gets a number.{:else}Goes{folder ? "" : " beside the first clip,"} in <b title={home}>{shortHome}</b>.{/if}
          <button class="link" onclick={async () => (folder = (await api.pickFolder()) ?? folder)}>Another folder…</button>
        </p>
      </div>

      {#if p.reasons.length}
        <button class="link more" aria-expanded={more} onclick={() => (more = !more)}>{more ? "Hide" : "How it's encoded"}</button>
        {#if more}
          <div class="grid"><span class="k">Encoder</span><span class="f"></span>
            <select bind:value={c.encoder} aria-label="Encoder"><option value="auto">Graphics card if it can, else processor</option><option value="x264">Processor (x264)</option><option value="nvenc">Graphics card only (NVENC)</option></select>
          </div>
        {/if}
      {/if}
    </div>

    <footer>
      <div class="sum">
        {#if cannot.length}<strong>{cannot.length > 2 ? `${cannot.length} clips` : list(cannot)} can't be read</strong><span>Remove {cannot.length === 1 ? "it" : "them"} from the film, or try again when no other program is using {cannot.length === 1 ? "it" : "them"}.</span>
        {:else if reading || looking}<strong>Reading the clips…</strong>
        {:else if p.reasons.length}<strong>About {time(p.takes)}{behind ? `, after the ${behind === 1 ? "one" : behind} before it` : ""}</strong><span>Re-encoded because of {list(p.reasons)}.</span>
        {:else}<strong>An exact copy, in a moment</strong><span>Nothing is re-encoded.{p.early > 0.04 ? ` ${cutsOf(edit).length > 1 ? "Cuts start up to" : "It starts"} ${early(p.early)} early, at the full frame before.` : ""}</span>{/if}
      </div>
      <button class="soft" onclick={onclose}>Cancel</button>
      <button class="go" onclick={go} disabled={!ready}>Export</button>
    </footer>
  </div>
</div>

<style>
  .back { position: fixed; inset: 0; z-index: 200; display: grid; place-items: center; padding: 20px; background: rgba(0, 0, 0, 0.5); }
  .sheet { display: flex; flex-direction: column; width: min(580px, 100%); max-height: calc(100vh - 40px); border: 1px solid var(--border-strong); border-radius: var(--radius-lg); background: var(--bg-panel); box-shadow: var(--shadow); outline: none; }
  header { display: flex; align-items: baseline; gap: 10px; padding: 16px 20px 12px; }
  h2 { margin: 0; font-family: var(--font-display); font-size: var(--fs-xl); font-weight: var(--fw-semibold); letter-spacing: -0.01em; }
  header span { flex: 1; color: var(--text-faint); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }
  .x { width: 28px; height: 28px; border-radius: var(--radius-sm); color: var(--text-dim); font-size: 19px; line-height: 1; align-self: center; }
  .x:hover { color: var(--text); background: var(--bg-hover); }
  .scroll { min-height: 0; overflow-y: auto; padding: 2px 20px 16px; }

  .for { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin-bottom: 18px; }
  .for button { display: flex; flex-direction: column; gap: 2px; padding: 10px 12px; border-radius: var(--radius-md); border: 1px solid var(--border); background: var(--bg-elev); text-align: left; }
  .for button:hover { border-color: var(--border-strong); }
  .for button.on { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
  .for strong { font-size: var(--fs-md); font-weight: var(--fw-semibold); }
  .for span { color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.35; }

  .grid { display: grid; grid-template-columns: 84px minmax(0, 0.8fr) minmax(0, 1.4fr); gap: 8px 14px; align-items: center; }
  .grid .h { color: var(--text-faint); font-size: var(--fs-xs); }
  .grid .k { color: var(--text-dim); font-size: var(--fs-md); }
  .grid .f { color: var(--text-dim); font-size: var(--fs-md); font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
  select { width: 100%; height: 32px; padding: 0 8px; }
  .warn { margin: 12px 0 0; padding-left: 10px; border-left: 2px solid var(--star); color: var(--text-dim); font-size: var(--fs-sm); line-height: 1.5; }
  .cuts { margin-top: 8px; }
  .warn.top { margin: 0 0 16px; }
  .say { margin: 10px 0 0; color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.5; }
  .scope { display: flex; gap: 2px; padding: 2px; margin-bottom: 16px; border-radius: var(--radius-md); border: 1px solid var(--border-soft); background: var(--bg); }
  .scope button { flex: 1; height: 28px; border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
  .scope button.on { color: var(--text); background: var(--bg-elev); box-shadow: 0 0 0 1px var(--border); font-weight: var(--fw-medium); }
  .where { margin-top: 18px; }
  .where label { display: grid; grid-template-columns: 84px 1fr; gap: 14px; align-items: center; color: var(--text-dim); font-size: var(--fs-md); }
  .nm { display: flex; align-items: center; gap: 6px; }
  .nm input { flex: 1; min-width: 0; height: 32px; padding: 0 10px; }
  .nm em { font-style: normal; color: var(--text-faint); }
  .note { margin: 6px 0 0 98px; color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.5; }
  .note b { color: var(--text-dim); font-weight: var(--fw-medium); }
  .link { color: var(--accent); font-size: var(--fs-sm); padding: 1px 3px; }
  .link:hover { text-decoration: underline; }
  .more { display: block; margin: 14px 0 6px -3px; }

  footer { display: flex; align-items: center; gap: 10px; padding: 14px 20px; border-top: 1px solid var(--border-soft); }
  .sum { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .sum strong { font-size: var(--fs-md); font-weight: var(--fw-semibold); }
  .sum span { color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.4; }
  .soft, .go { flex: none; height: 34px; padding: 0 16px; border-radius: var(--radius-sm); font-size: var(--fs-md); }
  .soft { border: 1px solid var(--border); background: var(--bg-elev); }
  .soft:hover { background: var(--bg-hover); }
  .go { background: var(--accent); color: var(--accent-on); font-weight: var(--fw-semibold); }
  .go:hover:not(:disabled) { background: var(--accent-hover); }
  .go:disabled { opacity: 0.5; }
  @media (max-width: 560px) { .for { grid-template-columns: 1fr; } }
</style>
