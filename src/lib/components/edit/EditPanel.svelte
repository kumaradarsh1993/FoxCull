<script lang="ts">
  // Beside the picture: how it looks, this clip, and the sound. Everything here
  // shows at once in the film; nothing has an "apply".
  import type { BeatInfo, EditAdjustments, MediaProbe } from "$lib/types";
  import { LOOKS, LOOK_GROUPS, lookCss, lookOf, needsSvg, type LookId } from "$lib/edit/looks";
  import { NEUTRAL, PLAIN, STILL_FILE, clipsOf, isPlain, lengthOf, soundsOf, type Clip, type Edit, type Look, type Sound } from "$lib/edit/model";
  import LookFilter from "./LookFilter.svelte";

  type Tab = "look" | "clip" | "sound";
  let {
    edit,
    tab = $bindable(),
    whole = $bindable(),
    clip,
    sounds,
    count,
    crops,
    poster,
    probe,
    differs,
    songs,
    keys,
    onlook,
    onclip,
    ontrim,
    onlasts,
    onhere,
    onframing,
    ontrack,
    onsound,
    onslip,
    onbring,
    onselect,
    onremove,
    onaddsong,
  }: {
    edit: Edit;
    tab: Tab;
    /** The look goes on the whole film (else on the selected clips). */
    whole: boolean;
    /** The selected clip, or the one playing. */
    clip: Clip | null;
    /** The selected sounds, or the sound of the clip playing. */
    sounds: Sound[];
    /** How many clips a change to "this clip" reaches. */
    count: number;
    crops: boolean;
    poster: string | null;
    probe: MediaProbe | null;
    differs: string | null;
    /** Songs: their beats. */
    songs: Record<string, BeatInfo | null>;
    /** The keys that cut away what is before and after the playhead. */
    keys: { before: string; after: string };
    onlook: (l: Look, key: string) => void;
    onclip: (p: Partial<Pick<Clip, "cropX" | "cropY" | "zoom" | "drift">>, key: string) => void;
    ontrim: (edge: "in" | "out", v: number) => void;
    /** A photo shows this long (every selected one). */
    onlasts: (s: number) => void;
    /** Start or end the clip at the playhead. */
    onhere: (edge: "in" | "out") => void;
    /** Give every clip this one's framing. */
    onframing: () => void;
    /** The volume of a sound track. */
    ontrack: (id: string, gain: number) => void;
    onsound: (ids: Set<string>, p: Partial<Pick<Sound, "volume" | "fadeIn" | "fadeOut">>, key: string) => void;
    onslip: (id: string, inS: number) => void;
    /** The clip's own sound was removed: bring it back. */
    onbring: () => void;
    onselect: (id: string) => void;
    onremove: (id: string) => void;
    onaddsong: () => void;
  } = $props();

  const order: LookId[] = LOOK_GROUPS.flatMap((g) => g.looks);
  let look = $derived(clip?.look ?? PLAIN);
  let many = $derived(clipsOf(edit).length > 1);
  /** The clip's own sound, when it still has it. */
  let own = $derived(clip?.link ? soundsOf(edit).filter((s) => s.link === clip.link && s.path === clip.path) : []);
  let ids = $derived(new Set(sounds.map((s) => s.id)));
  /** What added sounds there are: the ones without a picture. */
  let added = $derived(soundsOf(edit).filter((s) => !s.link));
  const FADES = 5; // seconds at most

  const SLIDERS: { k: keyof EditAdjustments; label: string; min: number; max: number }[] = [
    { k: "brightness", label: "Brightness", min: -0.5, max: 0.5 },
    { k: "contrast", label: "Contrast", min: 0.5, max: 1.8 },
    { k: "saturation", label: "Colour", min: 0, max: 2 },
    { k: "warmth", label: "Warmth", min: -0.5, max: 0.5 },
    { k: "splitTone", label: "Teal and orange", min: 0, max: 1.5 },
    { k: "sharpen", label: "Sharpness (seen in the export)", min: 0, max: 1 },
  ];
  /** -100..100 (or 0..100) round the neutral point, so 0 always means "as shot". */
  function shown(k: keyof EditAdjustments, min: number, max: number): string {
    const d = look.adj[k] - NEUTRAL[k];
    const n = Math.round((d / (d < 0 ? NEUTRAL[k] - min : max - NEUTRAL[k])) * 100) || 0;
    return n > 0 ? `+${n}` : String(n);
  }
  const set = (k: keyof EditAdjustments, v: number) => onlook({ preset: null, amount: 1, adj: { ...look.adj, [k]: v } }, `adj-${k}`);
  const num = (e: Event) => Number((e.currentTarget as HTMLInputElement).value);
  const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;
  const pct = (v: number) => `${Math.round(v * 100)}%`;
  let facts = $derived(
    clip?.still ? (probe?.width ? "Photo" : "") : probe ? [probe.width ? `${probe.width}×${probe.height}` : null, probe.fps ? `${Math.round(probe.fps)} fps` : null, probe.codec, probe.hdr ? "HDR" : null, probe.audio === false ? "no sound" : null].filter(Boolean).join(" · ") : "",
  );
</script>

<aside class="panel">
  <div class="tabs" role="tablist" aria-label="Panel">
    {#each [["look", "Look"], ["clip", "Clip"], ["sound", "Sound"]] as [id, label] (id)}
      <button role="tab" aria-selected={tab === id} class:on={tab === id} onclick={() => (tab = id as Tab)}>{label}</button>
    {/each}
  </div>

  <div class="scroll">
    {#if tab === "look"}
      {#if many}
        <div class="scope" role="radiogroup" aria-label="What the look goes on">
          <button role="radio" aria-checked={whole} class:on={whole} onclick={() => (whole = true)}>Whole film</button>
          <button role="radio" aria-checked={!whole} class:on={!whole} onclick={() => (whole = false)}>{count > 1 ? `These ${count} clips` : "This clip"}</button>
        </div>
      {/if}
      <div class="looks" role="radiogroup" aria-label="Looks">
        <button class="look" class:on={isPlain(look)} role="radio" aria-checked={isPlain(look)} onclick={() => onlook(PLAIN, "")} title="As shot" disabled={!clip}>
          <span class="pic" style={poster ? `background-image:url("${poster}")` : ""}></span><span class="nm">None</span>
        </button>
        {#each order as id (id)}
          {@const l = LOOKS[id]}
          {#if needsSvg(l.values)}<LookFilter id="look-tile-{id}" adj={l.values} />{/if}
          <button class="look" class:on={look.preset === id} role="radio" aria-checked={look.preset === id} onclick={() => onlook(lookOf(id), "")} title={l.hint} disabled={!clip}>
            <span class="pic" style="{poster ? `background-image:url("${poster}");` : ''}filter:{lookCss(l.values, `look-tile-${id}`)}"></span><span class="nm">{l.label}</span>
          </button>
        {/each}
      </div>
      {#if look.preset && look.preset in LOOKS}
        <label class="row"><span>Strength <em>{pct(look.amount)}</em></span>
          <input type="range" min="0" max="1.5" step="0.01" value={look.amount} oninput={(e) => onlook(lookOf(look.preset as LookId, num(e)), "amount")} ondblclick={() => onlook(lookOf(look.preset as LookId), "")} />
        </label>
      {/if}
      <div class="head"><h3>Adjust</h3><button class="link" disabled={isPlain(look)} onclick={() => onlook(PLAIN, "")}>Reset</button></div>
      {#each SLIDERS as s (s.k)}
        <label class="row" title="Double-click to reset"><span>{s.label} <em>{shown(s.k, s.min, s.max)}</em></span>
          <input type="range" class="zero" style="--zero-f:{(NEUTRAL[s.k] - s.min) / (s.max - s.min)}" min={s.min} max={s.max} step="0.01" value={look.adj[s.k]} disabled={!clip} oninput={(e) => set(s.k, num(e))} ondblclick={() => set(s.k, NEUTRAL[s.k])} />
        </label>
      {/each}
    {:else if tab === "clip"}
      {#if clip}
        <div class="card">
          <span class="pic" style={poster ? `background-image:url("${poster}")` : ""}></span>
          <span class="txt"><strong title={clip.path}>{clip.name}</strong><span>{lengthOf(clip).toFixed(1)} s{clip.still ? "" : ` of ${clock(clip.duration)}`}</span></span>
        </div>
        {#if facts}<p class="note">{facts}</p>{/if}
        {#if differs}<p class="note warn">Differs from most of the film: {differs}. The export fits it in.</p>{/if}

        {#if clip.still}
        <div class="head"><h3>Time</h3></div>
        <div class="cut">
          <label><span>Shows for (seconds)</span><input type="number" min="0.1" max={STILL_FILE / 2} step="0.5" value={+lengthOf(clip).toFixed(2)} onchange={(e) => num(e) > 0 && onlasts(num(e))} /></label>
        </div>
        <label class="tick"><input type="checkbox" checked={!!clip.drift} onchange={(e) => onclip({ drift: (e.currentTarget as HTMLInputElement).checked }, "")} /> Zoom in slowly while it shows</label>
        {:else}
        <div class="head"><h3>Cut</h3></div>
        <div class="cut">
          <label><span>Starts at</span><input type="number" min="0" step="0.1" value={clip.inS.toFixed(2)} onchange={(e) => ontrim("in", num(e))} /></label>
          <label><span>Ends at</span><input type="number" min="0" step="0.1" value={clip.outS.toFixed(2)} onchange={(e) => ontrim("out", num(e))} /></label>
          <button class="soft" onclick={() => onhere("in")} title="Cut away what comes before the playhead, and close up">Start here <kbd>{keys.before}</kbd></button>
          <button class="soft" onclick={() => onhere("out")} title="Cut away what comes after the playhead, and close up">End here <kbd>{keys.after}</kbd></button>
        </div>
        {/if}

        <div class="head"><h3>Framing</h3>
          {#if crops}<button class="link" disabled={clip.cropX === 0.5 && clip.cropY === 0.5 && clip.zoom === 1} onclick={() => onclip({ cropX: 0.5, cropY: 0.5, zoom: 1 }, "")}>Reset</button>{/if}
        </div>
        {#if crops}
          <p class="note">Drag the picture itself, or:</p>
          <label class="row"><span>Zoom <em>{clip.zoom.toFixed(2)}×</em></span><input type="range" min="1" max="4" step="0.01" value={clip.zoom} oninput={(e) => onclip({ zoom: num(e) }, "zoom")} ondblclick={() => onclip({ zoom: 1 }, "")} /></label>
          <label class="row"><span>Left / right</span><input type="range" min="0" max="1" step="0.002" value={clip.cropX} oninput={(e) => onclip({ cropX: num(e) }, "cropx")} ondblclick={() => onclip({ cropX: 0.5 }, "")} /></label>
          <label class="row"><span>Up / down</span><input type="range" min="0" max="1" step="0.002" value={clip.cropY} oninput={(e) => onclip({ cropY: num(e) }, "cropy")} ondblclick={() => onclip({ cropY: 0.5 }, "")} /></label>
          {#if many}<button class="soft wide" onclick={onframing}>Frame every clip like this</button>{/if}
        {:else}
          <p class="note">In "Original" the whole picture shows. Pick a shape at the top to crop or zoom.</p>
        {/if}

        {#if !clip.still}
        <div class="head"><h3>Its sound</h3></div>
        {#if probe?.audio === false}
          <p class="note">This clip was filmed without sound.</p>
        {:else if own.length}
          <label class="row"><span>Volume <em>{own[0].volume < 0.001 ? "off" : pct(own[0].volume)}</em></span><input type="range" min="0" max="1" step="0.01" value={own[0].volume} oninput={(e) => onsound(new Set(own.map((s) => s.id)), { volume: num(e) }, "vol")} ondblclick={() => onsound(new Set(own.map((s) => s.id)), { volume: 1 }, "")} /></label>
        {:else}
          <p class="note">Its sound was removed, or isn't linked to it any more.</p>
          <button class="soft wide" onclick={onbring}>Bring its sound back</button>
        {/if}
        {/if}
      {:else}
        <p class="note">Bring in a clip and its cut, framing and sound are here.</p>
      {/if}
    {:else}
      {#if sounds.length}
        {@const s = sounds[0]}
        <div class="head first"><h3>{sounds.length > 1 ? `These ${sounds.length} sounds` : s.name.replace(/\.[^.]+$/, "")}</h3></div>
        <label class="row"><span>Volume <em>{s.volume < 0.001 ? "off" : pct(s.volume)}</em></span><input type="range" min="0" max="1" step="0.01" value={s.volume} oninput={(e) => onsound(ids, { volume: num(e) }, "vol")} ondblclick={() => onsound(ids, { volume: 1 }, "")} /></label>
        <label class="row"><span>Comes in over <em>{s.fadeIn ? `${s.fadeIn.toFixed(1)} s` : "at once"}</em></span><input type="range" min="0" max={FADES} step="0.1" value={s.fadeIn} oninput={(e) => onsound(ids, { fadeIn: num(e) }, "in")} ondblclick={() => onsound(ids, { fadeIn: 0 }, "")} /></label>
        <label class="row"><span>Fades out over <em>{s.fadeOut ? `${s.fadeOut.toFixed(1)} s` : "at once"}</em></span><input type="range" min="0" max={FADES} step="0.1" value={s.fadeOut} oninput={(e) => onsound(ids, { fadeOut: num(e) }, "out")} ondblclick={() => onsound(ids, { fadeOut: 0 }, "")} /></label>
        {#if sounds.length === 1 && !s.link}
          <label class="row"><span>Play it from <em>{clock(s.inS)}</em></span><input type="range" min="0" max={Math.max(0.1, s.duration - lengthOf(s))} step="0.05" value={s.inS} disabled={s.duration - lengthOf(s) < 0.1} oninput={(e) => onslip(s.id, num(e))} /></label>
          {#if songs[s.path]?.bpm}<p class="note">{Math.round(songs[s.path]!.bpm)} beats a minute. What you drag catches on its strong beats.</p>{/if}
        {/if}
      {:else}
        <p class="note">Click a sound on the timeline to change it.</p>
      {/if}
      <div class="head"><h3>Whole tracks</h3></div>
      {#each edit.audio as track, i (track.id)}
        <label class="row"><span>A{i + 1} <em>{track.off ? "silenced" : pct(track.gain ?? 1)}</em></span><input type="range" min="0" max="1" step="0.01" value={track.gain ?? 1} disabled={!track.items.length || track.off} oninput={(e) => ontrack(track.id, num(e))} ondblclick={() => ontrack(track.id, 1)} /></label>
      {/each}
      <div class="head"><h3>Songs and other sounds</h3></div>
      {#each added as s (s.id)}
        <div class="song" class:on={ids.has(s.id)}>
          <button class="sn" onclick={() => onselect(s.id)} title={s.path}><strong>{s.name.replace(/\.[^.]+$/, "")}</strong><span>{clock(lengthOf(s))}</span></button>
          <button class="x" onclick={() => onremove(s.id)} aria-label="Remove {s.name}" title="Remove it">×</button>
        </div>
      {/each}
      <button class="soft wide" onclick={onaddsong}>Add a song…</button>
    {/if}
  </div>
</aside>

<style>
  .panel { display: flex; flex-direction: column; min-width: 0; min-height: 0; height: 100%; background: var(--bg-panel); border-left: 1px solid var(--border-soft); }
  .tabs { flex: none; display: flex; gap: 2px; padding: 8px 12px 0; border-bottom: 1px solid var(--border-soft); }
  .tabs button { position: relative; height: 32px; padding: 0 12px; color: var(--text-dim); font-size: var(--fs-md); font-weight: var(--fw-medium); }
  .tabs button:hover { color: var(--text); }
  .tabs button.on { color: var(--text); }
  .tabs button.on::after { content: ""; position: absolute; left: 10px; right: 10px; bottom: -1px; height: 2px; border-radius: 2px; background: var(--accent); }
  .scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 12px 14px 20px; scrollbar-gutter: stable; }

  .scope { display: flex; gap: 2px; padding: 2px; margin-bottom: 12px; border-radius: var(--radius-md); border: 1px solid var(--border-soft); background: var(--bg); }
  .scope button { flex: 1; height: 27px; border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-sm); white-space: nowrap; }
  .scope button.on { color: var(--text); background: var(--bg-elev); box-shadow: 0 0 0 1px var(--border); font-weight: var(--fw-medium); }

  .looks { display: grid; grid-template-columns: repeat(auto-fill, minmax(78px, 1fr)); gap: 10px 6px; margin-bottom: 12px; }
  .look { padding: 0; display: flex; flex-direction: column; gap: 4px; min-width: 0; text-align: center; color: var(--text-dim); font-size: var(--fs-xs); }
  .look .pic { display: block; width: 100%; aspect-ratio: 4 / 3; border-radius: 7px; background: linear-gradient(135deg, #6d7f95, #c69f79) center / cover; outline: 1px solid var(--border-soft); outline-offset: -1px; }
  .look .nm { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .look:hover:not(:disabled) { color: var(--text); }
  .look.on { color: var(--text); font-weight: var(--fw-semibold); }
  .look.on .pic { outline: 2px solid var(--accent); outline-offset: 2px; }
  .look:disabled { opacity: 0.45; }

  .head { display: flex; align-items: center; justify-content: space-between; min-height: 22px; margin: 18px 0 6px; }
  .head.first { margin-top: 2px; }
  h3 { margin: 0; color: var(--text); font-size: var(--fs-md); font-weight: var(--fw-semibold); }
  .link { color: var(--accent); font-size: var(--fs-sm); padding: 2px 4px; }
  .link:hover:not(:disabled) { text-decoration: underline; }
  .link:disabled { color: var(--text-faint); opacity: 0.6; }
  .row { display: block; margin: 0 0 9px; }
  .row span { display: flex; justify-content: space-between; color: var(--text-dim); font-size: var(--fs-sm); margin-bottom: 3px; }
  .row em { font-style: normal; color: var(--text-faint); font-variant-numeric: tabular-nums; }
  /* A thin rail and a round knob, with no fill: half of these are zero in the
     middle, and a fill from the left would say otherwise. */
  .row input { appearance: none; display: block; width: 100%; height: 18px; margin: 0; background: transparent; cursor: pointer; }
  .row input::-webkit-slider-runnable-track { height: 3px; border-radius: 999px; background: var(--border-strong); }
  .row input.zero::-webkit-slider-runnable-track { height: 9px; border-radius: 0; background:
    linear-gradient(var(--text-faint), var(--text-faint)) calc(7px + (100% - 14px) * var(--zero-f, 0)) 0 / 2px 9px no-repeat,
    linear-gradient(var(--border-strong), var(--border-strong)) 0 3px / 100% 3px no-repeat; }
  .row input::-webkit-slider-thumb { appearance: none; width: 14px; height: 14px; margin-top: -5.5px; border-radius: 50%; border: 2px solid var(--bg-panel); background: var(--accent); }
  .row input.zero::-webkit-slider-thumb { margin-top: -2.5px; }
  .row input:hover:not(:disabled)::-webkit-slider-thumb { background: var(--accent-hover); }
  .row input:disabled { opacity: 0.45; cursor: default; }
  .note { margin: 0 0 9px; color: var(--text-faint); font-size: var(--fs-sm); line-height: 1.45; }
  .note.warn { color: var(--text-dim); padding-left: 9px; border-left: 2px solid var(--star); }

  .card { display: flex; align-items: center; gap: 11px; margin-bottom: 8px; }
  .card .pic { flex: none; width: 76px; aspect-ratio: 16 / 10; border-radius: 7px; background: var(--bg-elev) center / cover; }
  .card .txt { display: flex; flex-direction: column; min-width: 0; gap: 2px; color: var(--text-faint); font-size: var(--fs-sm); }
  .card strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text); font-size: var(--fs-md); font-weight: var(--fw-semibold); }
  .cut + .tick { margin-top: 10px; }
  .cut { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .cut label { display: flex; flex-direction: column; gap: 3px; min-width: 0; color: var(--text-dim); font-size: var(--fs-sm); }
  .cut input { width: 100%; height: 30px; padding: 0 8px; color: var(--text); background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius-sm); font-variant-numeric: tabular-nums; }
  .soft { height: 30px; padding: 0 10px; border-radius: var(--radius-sm); border: 1px solid var(--border); background: var(--bg-elev); color: var(--text); font-size: var(--fs-sm); white-space: nowrap; }
  .soft:hover:not(:disabled) { background: var(--bg-hover); border-color: var(--border-strong); }
  .soft:disabled { opacity: 0.5; }
  .soft.wide { width: 100%; margin-top: 4px; }
  kbd { margin-left: 4px; color: var(--text-faint); font-family: var(--font-mono); font-size: var(--fs-xs); }
  .song { display: flex; align-items: center; gap: 4px; padding: 3px 4px 3px 0; margin-bottom: 5px; border: 1px solid var(--border-soft); border-radius: var(--radius-md); }
  .song.on { border-color: var(--select); }
  .sn { display: flex; flex: 1; min-width: 0; align-items: baseline; gap: 8px; padding: 4px 4px 4px 11px; text-align: left; }
  .sn strong { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-md); font-weight: var(--fw-medium); }
  .sn span { color: var(--text-faint); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
  .x { flex: none; width: 24px; height: 24px; border-radius: var(--radius-sm); color: var(--text-faint); font-size: 16px; line-height: 1; }
  .x:hover { color: var(--text); background: var(--bg-hover); }
  .tick { display: flex; align-items: center; gap: 7px; margin-bottom: 9px; color: var(--text-dim); font-size: var(--fs-sm); }
  .tick input { accent-color: var(--accent); }
</style>
