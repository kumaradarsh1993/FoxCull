// Exporting photos: what was asked, how it goes, and what came out. The window is
// components/develop/ExportSheet.svelte; the work is `export_photos` (Rust), which
// never overwrites, never deletes, and counts a JPEG only once it was opened again.
import { api } from "./api";
import { saves } from "./saves.svelte";
import { activity } from "./activity.svelte";
import { develop } from "./develop-session.svelte";
import type { MediaItem, PhotoExportOptions, PhotosExported } from "./types";

export type SizeChoice = "full" | "4k" | "insta" | "custom";
/** What the window remembers from one export to the next, this session. */
export const choice = $state({
  place: "beside" as "beside" | "subfolder" | "folder",
  subfolder: "JPEG",
  folder: null as string | null,
  size: "full" as SizeChoice,
  custom: 2400,
  quality: "high" as "high" | "standard" | "small",
  keepLocation: true,
  reject: false,
});

const EDGE: Record<Exclude<SizeChoice, "custom">, number | null> = { full: null, "4k": 3840, insta: 1800 };

export interface Outcome extends PhotosExported {
  asked: number;
  /** RAWs marked as rejected: their JPEG is there and checked. */
  rejected: string[];
  folder: string | null;
}

class PhotoExport {
  photos = $state.raw<MediaItem[]>([]);
  stage = $state<"closed" | "ask" | "running" | "done">("closed");
  outcome = $state.raw<Outcome | null>(null);
  error = $state<string | null>(null);
  job = $state("");
  private runs = 0;

  open(photos: MediaItem[]) {
    if (!photos.length || (this.stage === "running" && this.job)) {
      if (this.job) this.stage = "running";
      return;
    }
    develop.save();
    this.photos = photos;
    this.outcome = null;
    this.error = null;
    choice.reject = false; // asked anew each time
    this.stage = "ask";
  }

  /** JPEGs nobody touched, asked for beside themselves at full size: a second copy
   *  of the same file helps no one. */
  pointless = $derived(
    choice.place === "beside" && choice.size === "full"
      ? this.photos.filter((i) => /^jpe?g$/i.test(i.ext) && !develop.saved.has(i.path))
      : [],
  );
  chosen = $derived(this.pointless.length ? this.photos.filter((i) => !this.pointless.includes(i)) : this.photos);
  raws = $derived(this.chosen.filter((i) => i.kind === "raw"));

  options(): PhotoExportOptions {
    return {
      place: choice.place,
      folder: choice.place === "beside" ? null : choice.place === "subfolder" ? choice.subfolder.trim() || "JPEG" : choice.folder,
      maxEdge: choice.size === "custom" ? Math.max(200, Math.round(choice.custom) || 2400) : EDGE[choice.size],
      quality: choice.quality,
      keepLocation: choice.keepLocation,
    };
  }

  async run(after: (o: Outcome) => Promise<void> | void) {
    const photos = this.chosen;
    const options = this.options();
    const reject = choice.reject;
    if (!photos.length) return;
    const job = `export-photos-${++this.runs}`;
    this.job = job;
    this.stage = "running";
    try {
      const r = await api.exportPhotos(photos.map((i) => i.path), options, job);
      const rejected: string[] = [];
      if (reject) {
        // Only RAWs with a checked JPEG made from their own data. One made from the
        // camera's preview is no reason to let the RAW go.
        const doubtful = new Set(r.fromPreview.map((f) => f.path));
        const kinds = new Map(photos.map((i) => [i.path, i]));
        const good = r.made.filter((m) => kinds.get(m.from)?.kind === "raw" && !doubtful.has(m.from));
        const raws = good.map((m) => m.from);
        const were = raws.map((p) => kinds.get(p)?.flag ?? null);
        if (await saves.put("flag", raws, raws.map(() => "reject"), were, (all) => api.setFlagMany(all, "reject"))) rejected.push(...raws);
        // A RAW that was rejected before hands its mark to the JPEG: not wanted here.
        const heirs = good.filter((m) => kinds.get(m.from)?.flag === "reject").map((m) => m.to);
        await saves.put("flag", heirs, heirs.map(() => null), heirs.map(() => "reject"), (all) => api.setFlagMany(all, null));
      }
      const folder = r.made.length && options.place !== "beside" ? r.made[0].to.replace(/[\\/][^\\/]*$/, "") : null;
      const o: Outcome = { ...r, asked: photos.length, rejected, folder };
      this.outcome = o;
      await after(o);
      if (this.stage === "running") {
        // He is looking at the result here: no second one in the job centre.
        this.stage = "done";
        activity.dismiss(job);
      } else activity.setActions(job, [{ label: "See the result", run: () => (this.stage = "done") }]);
    } catch (e) {
      this.error = String(e);
      if (this.stage === "running") this.stage = "done";
      else activity.error(job, "The photos couldn't be exported", this.error);
    } finally {
      this.job = "";
    }
  }
  stop() {
    if (this.job) void api.cancelJob(this.job);
  }
  close() {
    this.stage = "closed";
  }
}

export const photoExport = new PhotoExport();
