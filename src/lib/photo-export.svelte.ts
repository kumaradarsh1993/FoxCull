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
  /** RAWs were to be marked as rejected. */
  reject: boolean;
  folder: string | null;
}

/** One export, from the question to the result. Each has its own: a second one can
 *  be asked for while the first works in the background. */
class Export {
  photos = $state.raw<MediaItem[]>([]);
  stage = $state<"ask" | "running" | "done">("ask");
  outcome = $state.raw<Outcome | null>(null);
  error = $state<string | null>(null);
  /** In the job centre, while it runs. */
  job = $state("");
  /** Stop was pressed. */
  stopped = false;
  /** What it exports, from the start on: the choices are for the next one then. */
  private going = $state.raw<MediaItem[] | null>(null);

  /** JPEGs nobody touched, asked for beside themselves at full size: a second copy
   *  of the same file helps no one. */
  pointless = $derived(
    choice.place === "beside" && choice.size === "full"
      ? this.photos.filter((i) => /^jpe?g$/i.test(i.ext) && !develop.saved.has(i.path))
      : [],
  );
  chosen = $derived(this.going ?? (this.pointless.length ? this.photos.filter((i) => !this.pointless.includes(i)) : this.photos));

  constructor(photos: MediaItem[]) {
    this.photos = photos;
  }
  start(job: string): string[] {
    this.going = this.chosen;
    this.job = job;
    this.stage = "running";
    return this.going.map((i) => i.path);
  }
}

class PhotoExport {
  /** The one in the window; null: no window. */
  private shown = $state.raw<Export | null>(null);
  /** How many are running, with or without the window. */
  running = $state(0);
  private runs = 0;

  photos = $derived(this.shown?.photos ?? []);
  chosen = $derived(this.shown?.chosen ?? []);
  pointless = $derived(this.shown?.pointless ?? []);
  raws = $derived(this.chosen.filter((i) => i.kind === "raw"));
  stage = $derived(this.shown?.stage ?? "closed");
  outcome = $derived(this.shown?.outcome ?? null);
  error = $derived(this.shown?.error ?? null);
  job = $derived(this.shown?.job ?? "");

  open(photos: MediaItem[]) {
    if (!photos.length) return;
    develop.save();
    choice.reject = false; // asked anew each time
    this.shown = new Export(photos);
  }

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
    const x = this.shown;
    if (x?.stage !== "ask" || !x.chosen.length) return;
    const options = this.options();
    const reject = choice.reject && !saves.blocked();
    const job = `export-photos-${++this.runs}`;
    const paths = x.start(job);
    this.running++;
    try {
      // What is on screen is what is exported: the last change may still be on its
      // way to the catalog.
      develop.save();
      await saves.settled();
      if (saves.lost("develop", paths)) throw "The last changes to these photos couldn't be saved, so they would be missing in the files. The line at the bottom of the window says why.";
      const r: PhotosExported = x.stopped ? { ...NOTHING, cancelled: true } : await api.exportPhotos(paths, { ...options, rejectOriginals: reject }, job);
      const folder = r.made.length && options.place !== "beside" ? r.made[0].to.replace(/[\\/][^\\/]*$/, "") : null;
      const o: Outcome = { ...r, asked: paths.length, reject, folder };
      x.outcome = o;
      await after(o);
      // Looking at the result here: no second one in the job centre.
      if (this.shown === x) activity.dismiss(job);
      else activity.setActions(job, [{ label: "See the result", run: () => (this.shown = x) }]);
    } catch (e) {
      x.error = String(e);
      if (this.shown !== x) activity.error(job, "The photos couldn't be exported", x.error);
    } finally {
      x.stage = "done";
      x.job = "";
      this.running--;
    }
  }
  stop() {
    const x = this.shown;
    if (!x?.job) return;
    x.stopped = true;
    void api.cancelJob(x.job);
  }
  close() {
    this.shown = null;
  }
}
const NOTHING: PhotosExported = { made: [], copied: 0, fromPreview: [], rejected: [], failed: [], skipped: 0, cancelled: false, bytes: 0, originalBytes: 0 };

export const photoExport = new PhotoExport();
