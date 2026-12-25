<script lang="ts">
  // Settings → Files & catalog: save the list of deleted files, so the same
  // photos can be taken out of Google Photos later. FoxCull only writes the
  // file; it never talks to Google.
  import { onMount } from "svelte";
  import { api, type SavedList } from "$lib/api";

  let { driveLabel = "", ready = false }: { driveLabel?: string; ready?: boolean } = $props();

  let count = $state<number | null>(null);
  let saving = $state(false);
  let saved = $state<SavedList | null>(null);
  let error = $state("");

  onMount(() => {
    if (ready) void api.removedCount().then((n) => (count = n), () => (count = 0));
  });

  const files = (n: number) => `${n.toLocaleString()} file${n === 1 ? "" : "s"}`;

  async function save() {
    const drive = driveLabel.replace(/[^\p{L}\p{N}]+/gu, " ").trim();
    const day = new Date().toLocaleDateString("en-CA"); // 2026-12-25
    const path = await api.pickSaveJson(`FoxCull deleted files ${drive ? `${drive} ` : ""}${day}.json`);
    if (!path) return;
    saving = true;
    saved = null;
    error = "";
    try {
      saved = await api.saveRemovedList(path);
    } catch (e) {
      error = String(e);
    }
    saving = false;
  }
</script>

<div class="row">
  <span class="what">
    {#if !ready}Open a folder first{:else if count === null}&nbsp;{:else if count === 0}Nothing deleted on this drive yet{:else}{files(count)} deleted on this drive{/if}
  </span>
  <button class="btn sm" disabled={!ready || !count || saving} onclick={save}>{saving ? "Checking the drive…" : "Save the list for Google Photos…"}</button>
</div>
{#if saved}
  <div class="done" role="status">
    <span>
      Saved {files(saved.items)}.
      {#if saved.kept}{files(saved.kept)} left out, because the photo is still on this drive.{/if}
      {#if saved.unread}{files(saved.unread)} left out, because {saved.unread === 1 ? "it was" : "they were"} gone before FoxCull could read {saved.unread === 1 ? "it" : "them"}.{/if}
    </span>
    <button class="btn sm ghost" onclick={() => saved && api.reveal(saved.path)}>Show in folder</button>
  </div>
{:else if error}
  <div class="done bad" role="alert">{error}</div>
{/if}

<style>
  .row, .done { display: flex; align-items: center; gap: 12px; }
  .what { flex: 1; min-width: 0; font-size: var(--fs-md); color: var(--text-dim); font-variant-numeric: tabular-nums; }
  .done { margin-top: 8px; font-size: var(--fs-sm); color: var(--text-dim); }
  .done span { flex: 1; min-width: 0; text-wrap: pretty; }
  .bad { color: var(--reject); }
</style>
