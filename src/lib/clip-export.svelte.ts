// Export clips: which parts, in which shape, and where the frame lies on each.
// The window is components/ExportClips.svelte, the work `export_clips` (Rust): a
// job like any other, so the window closes as soon as it starts.
import { api } from "$lib/api";
import { activity } from "$lib/activity.svelte";
import { CENTRE, type Middle } from "$lib/crop-frame";
import { allRejected, toUse } from "$lib/segments";
import type { ClipShape, MediaItem, VideoSegment } from "$lib/types";

export const SHAPES: { id: ClipShape; label: string; aspect: number | null; hint: string }[] = [
  { id: "filmed", label: "As filmed", aspect: null, hint: "At once, and nothing is lost. It can begin a moment early: such a cut only works where the camera saved a full picture" },
  { id: "9:16", label: "Vertical", aspect: 9 / 16, hint: "1080 × 1920, for a reel or the phone. Made anew, so it takes a while" },
  { id: "4:5", label: "4:5", aspect: 4 / 5, hint: "1080 × 1350, the tallest a post can be. Made anew, so it takes a while" },
  { id: "1:1", label: "Square", aspect: 1, hint: "1080 × 1080. Made anew, so it takes a while" },
];

export interface Row {
  key: string;
  item: MediaItem;
  /** The part; null = the whole video. */
  seg: VideoSegment | null;
  /** Its number among the parts of its video. */
  n: number;
  stars: number;
  on: boolean;
  frame: Middle;
  /** The frame was moved here, so the part should remember it. */
  placed: boolean;
}

class ClipExport {
  open = $state(false);
  rows = $state<Row[]>([]);
  at = $state(0);
  shape = $state<ClipShape>("filmed");
  /** Only parts from so many stars. */
  min = $state(0);
  /** Seconds per file, for whole videos and for the size. */
  lengths = $state<Record<string, number>>({});
  private runs = 0;

  aspect = $derived(SHAPES.find((s) => s.id === this.shape)!.aspect);
  shown = $derived(this.rows.filter((r) => r.stars >= this.min));
  chosen = $derived(this.shown.filter((r) => r.on));
  row = $derived<Row | null>(this.shown[Math.min(this.at, this.shown.length - 1)] ?? null);
  starred = $derived(this.rows.some((r) => r.stars > 0));

  lengthOf(r: Row): number {
    return r.seg ? r.seg.out_s - r.seg.in_s : (this.lengths[r.item.path] ?? 0);
  }
  /** About how much space it takes. Null = not known yet. */
  bytes = $derived.by(() => {
    let sum = 0;
    for (const r of this.chosen) {
      const len = this.lengthOf(r);
      const all = this.lengths[r.item.path];
      if (!len || (this.shape === "filmed" && !all)) return null;
      sum += this.shape === "filmed" ? (r.item.size * len) / all : len * RATE[this.shape];
    }
    return sum;
  });

  /** `only`: this one part ticked, the others there to add. Answers how many
   *  videos have nothing to export, because all their parts are rejected; when
   *  that is all of them, no window opens. */
  start(videos: MediaItem[], only: VideoSegment | null = null): number {
    this.rows = videos.flatMap((item): Row[] => {
      const parts = toUse(item.ranges, only);
      if (!parts) return [{ key: item.path, item, seg: null, n: 0, stars: item.rating, on: true, frame: { ...CENTRE }, placed: false }];
      return parts.map((seg) => ({
        key: `${item.path}#${seg.in_s}`,
        item,
        seg: { ...seg },
        n: (item.ranges ?? []).findIndex((s) => s.in_s === seg.in_s) + 1,
        stars: seg.stars ?? 0,
        on: !only || Math.abs(only.in_s - seg.in_s) < 0.001,
        frame: { ...(seg.frame ?? CENTRE) },
        placed: false,
      }));
    });
    const nothing = only ? 0 : videos.filter((i) => allRejected(i.ranges)).length;
    if (!this.rows.length) return nothing;
    this.min = 0;
    this.at = Math.max(0, this.rows.findIndex((r) => r.on));
    this.lengths = {};
    this.open = true;
    for (const item of videos) {
      void api
        .probeMediaInfo(item.path)
        .then((p) => p.duration > 0 && (this.lengths[item.path] = p.duration))
        .catch(() => {});
    }
    return nothing;
  }
  close() {
    this.open = false;
  }
  place(frame: Middle) {
    if (this.row) Object.assign(this.row, { frame, placed: true });
  }
  /** Where this one lies, for all of them. */
  placeAll() {
    const f = this.row?.frame;
    if (f) for (const r of this.rows) Object.assign(r, { frame: { ...f }, placed: true });
  }

  /** `day`: when a video was filmed, for the name. `remember`: the frames placed
   *  here, for the parts to keep. */
  run(day: (i: MediaItem) => string, remember: (path: string, frames: { in_s: number; frame: Middle }[]) => void) {
    const { shape } = this;
    const rows = this.chosen;
    if (!rows.length) return;
    this.close();
    const placed = new Map<string, { in_s: number; frame: Middle }[]>();
    if (shape !== "filmed") {
      for (const r of this.rows) {
        if (r.placed && r.seg) placed.set(r.item.path, [...(placed.get(r.item.path) ?? []), { in_s: r.seg.in_s, frame: { ...r.frame } }]);
      }
    }
    for (const [path, frames] of placed) remember(path, frames);
    this.send(
      rows.map((r) => ({ path: r.item.path, in_s: r.seg?.in_s ?? null, out_s: r.seg?.out_s ?? null, stars: r.stars, frame: { ...r.frame }, date: day(r.item) })),
      shape,
    );
  }
  private send(clips: Parameters<typeof api.exportClips>[0], shape: ClipShape) {
    const job = `clips-${Date.now()}-${++this.runs}`;
    activity.start(job, { label: `Exporting ${clips.length === 1 ? "1 clip" : `${clips.length} clips`}`, cancel: () => void api.cancelJob(job) });
    activity.setAgain(job, () => this.send(clips, shape));
    // How it ends, good or bad, is in the job's own line. "Try again" is for
    // what is left of it.
    void api
      .exportClips(clips, shape, job)
      .then((r) => r.left.length && activity.setAgain(job, () => this.send(r.left.map((i) => clips[i]), shape)))
      .catch(() => {});
  }
}

/** Bytes per second of clip, measured on Osmo, phone and drone clips. */
const RATE: Record<ClipShape, number> = { filmed: 0, "9:16": 1.5e6, "4:5": 1.2e6, "1:1": 1e6 };

export const clipExport = new ClipExport();
