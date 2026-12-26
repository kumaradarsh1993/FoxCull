export interface TreeDir {
  name: string;
  path: string;
  has_children: boolean;
}

/** Folders every scan skips (Settings → Excluded folders). The five groups are
 *  built-in rule sets; `paths` and `names` are the user's own. Mirrors the Rust
 *  `ScanExcludes` — the backend applies it to the tree, scans and badges. */
export interface ScanExcludes {
  windowsSystem: boolean;
  macosSystem: boolean;
  appData: boolean;
  developer: boolean;
  games: boolean;
  /** Specific folders (absolute paths), including everything inside them. */
  paths: string[];
  /** Folder names skipped wherever they appear; `*` is a wildcard. */
  names: string[];
}

/** A starting point offered on the welcome screen. */
export interface SuggestedFolder {
  label: string;
  path: string;
  kind: "pictures" | "videos" | "desktop" | "downloads" | "card";
}

export interface MediaItem {
  name: string;
  path: string;
  rel: string;
  kind: "image" | "raw" | "video" | "other";
  ext: string;
  mtime: number;
  size: number;
  rating: number;
  label: string | null;
  flag: "pick" | "reject" | null;
  tags: string[];
  /** Events this file belongs to, in join order — `[0]` is the primary event
   *  (what the grid groups it under when several apply). */
  events: string[];
  /** A catalog entry whose file was not on disk at the last scan. Its marks are
   *  intact; the grid draws it as a "?" placeholder so it can be relinked. */
  missing: boolean;
  /** A video's marked in/out ranges (Focus → Mark range, else its trim).
   *  Absent = the whole clip. Each becomes a segment on the Edit timeline. */
  ranges?: VideoSegment[];
  /** A clip exported from a video in the same list: that video. */
  clip_of?: string;
  /** Taken out of its stack for good. */
  apart?: boolean;
}

/** A clip handed from the library to the Edit window (drag, paste, E). */
export interface ClipRef {
  path: string;
  name: string;
  /** "audio": a song copied in Explorer. */
  kind: "image" | "raw" | "video" | "audio" | "other";
  ext: string;
  mtime: number;
  size: number;
  /** In/out ranges marked in the library, the rejected ones too; empty = the
   *  whole clip (`toUse` in segments.ts). */
  ranges: VideoSegment[];
  missing?: boolean;
}

/** What the library sends the Edit window: clips for the open film (a new one
 *  when none is), or for a new film whatever is open. */
export interface EditInbox {
  type: "add";
  clips: ClipRef[];
  to: "open" | "new";
  /** The owner stayed in the library: say there what happened. */
  stay: boolean;
}

/** What the library sends the Reel window. */
export interface ReelInbox {
  type: "add";
  clips: ClipRef[];
}

/** A song's beats (backend `analyze_beats`). */
export interface BeatInfo {
  duration: number;
  bpm: number;
  /** Every beat, seconds, ascending. */
  beats: number[];
  /** The downbeats (a subset of `beats`): the strong cut points. */
  major: number[];
  /** Peak level 0..1 per bucket, `wave_rate` buckets a second. */
  wave: number[];
  wave_rate: number;
}

/** What the library sends the Merge window. */
export type MergeInbox = { type: "review"; items: MediaItem[]; sourceDir: string } | { type: "show" };

/** The merge that's running or just finished (backend-owned). */
export interface MergeStatus {
  state: "idle" | "running" | "done" | "error" | "cancelled";
  paused: boolean;
  label: string;
  name: string;
  out_path: string;
  dest_dir: string;
  clips: number;
  /** Pieces joined: more than `clips` when some go in as their segments. */
  parts: number;
  total_s: number;
  in_bytes: number;
  convert: boolean;
  pct: number;
  detail: string | null;
  started_ms: number;
  finished_ms: number;
  out_bytes: number;
  error: string | null;
}

/** A named virtual collection ("Monar trip") — a peer of tags, not a folder. */
export interface EventInfo {
  id: number;
  name: string;
  created_at: number;
  /** Rel-path of the member that fronts the event's block, or null for "first". */
  cover_rel: string | null;
  count: number;
}

/** Result of a catalog integrity pass (see `api.catalogScan`). */
export interface ScanReport {
  tracked: number;
  missing: number;
  relinked: number;
  still_missing: number;
  scanned_files: number;
  elapsed_ms: number;
  /** Those it found: old path, new path. */
  moved: [string, string][];
}

export interface RelinkOutcome {
  relinked: number;
  unresolved: string[];
  /** Old path, new path. */
  moved: [string, string][];
}

export interface MediaProbe {
  duration: number;
  width: number;
  height: number;
  fps: number;
  codec: string | null;
  camera: string | null;
  captured: number | null;
  /** HDR transfer present (PQ/HLG) — the Instagram export tone-maps these to SDR. */
  hdr: boolean;
  /** Of the two kinds of HDR it is PQ, not HLG. Missing: read before this was asked. */
  pq?: boolean;
  /** Has a sound track (drones record none). */
  audio?: boolean;
}

/** A marked part of a video. */
export interface VideoSegment {
  in_s: number;
  out_s: number;
  /** 1 to 5; missing = none. */
  stars?: number;
  /** Not wanted: left out of exports, Merge, Reel and Edit. */
  reject?: boolean;
  /** Where it is cropped to another shape: the middle of the rectangle, in
   *  parts of the picture, and how far it is zoomed in. The shape itself is
   *  chosen when exporting. Missing = the middle of the picture. */
  frame?: { x: number; y: number; zoom: number };
}

/** The shape of an exported clip; "filmed" = its own, nothing changed. */
export type ClipShape = "filmed" | "9:16" | "4:5" | "1:1";
export interface ClipWanted {
  path: string;
  /** null = the whole video. */
  in_s: number | null;
  out_s: number | null;
  stars: number;
  frame: { x: number; y: number; zoom: number };
  /** The day it was filmed (2026-10-12), for the name. */
  date: string;
}

export interface TrashOutcome {
  deleted: number;
  failed: string[];
  errors: string[];
  /** Trash keys of what this dispose put in the in-app Trash — the handle an
   *  Undo needs to restore exactly this batch. Empty in OS-recycle-bin mode. */
  trashed: string[];
  /** Stopped half way: the files not named here weren't touched. */
  cancelled: boolean;
}

export interface LibraryInfo {
  /** Drive/volume root the library belongs to (catalog keys are relative to it). */
  root: string;
  /** The active library folder: `<drive>/_FoxCull` or an app-data fallback. */
  dir: string;
  catalog: string;
  recycle: string;
  /** True if on the drive itself; false = app-data fallback (read-only mount). */
  on_drive: boolean;
  /** Whether the drive root is writable (proxy for "can delete here"). */
  writable: boolean;
  /** Where marks go: the drive's own catalog; "here" = the drive can't be written
   *  to and has none, so this computer keeps them; "none" = it can't be written
   *  to, its own catalog is only looked at. */
  marks: "drive" | "here" | "none";
  /** Files with marks that were kept on this computer while the drive couldn't be
   *  written to, and that may or may not be the same files. */
  left_here: number;
}

export interface TrashItem {
  stored: string;
  orig: string;
  /** Absolute path of the file inside the recycle folder (for its thumbnail). */
  path: string;
  name: string;
  kind: "image" | "raw" | "video" | "other";
  ext: string;
  deleted_at: number;
}

/** A tiled sprite of frames for decode-free video scrubbing (Tier 2). */
export interface FilmstripInfo {
  src: string;
  cols: number;
  rows: number;
  count: number;
  tile_w: number;
  tile_h: number;
  duration: number;
}

/** How a photo is developed (`develop.rs`; `docs/design/develop.md`). Every field
 *  may be left out: it then does nothing. */
export interface Develop {
  /** Version of the engine; the backend fills it in. */
  v?: number;
  /** A look's id from `looksList`, or null. */
  look?: string | null;
  /** How much of the look, 0..1 (1 when left out). */
  amount?: number;
  /** Stops, -5..5. */
  exposure?: number;
  // -100..100
  contrast?: number;
  highlights?: number;
  shadows?: number;
  whites?: number;
  blacks?: number;
  temp?: number;
  tint?: number;
  vibrance?: number;
  saturation?: number;
  clarity?: number;
  dehaze?: number;
  vignette?: number;
  // 0..100
  sharpen?: number;
  noise?: number;
  grain?: number;
  /** Auto chose the light and colour. Send it back without this once a light or
   *  colour slider moves; it changes nothing about the picture. */
  auto?: boolean;
  /** Turned, straightened and cropped; left out for the whole photo. */
  frame?: Frame;
}

/** Which part of a photo is kept (the sums are in `frame.ts`). */
export interface Frame {
  /** Quarter turns to the right. */
  turn?: number;
  /** Degrees to the right, -45..45. */
  angle?: number;
  /** Left, top, width and height as fractions of the turned photo. */
  crop?: [number, number, number, number] | null;
  /** The shape the box is held to while it is dragged; the picture doesn't need it. */
  ratio?: string | null;
}

/** A photo that could not be done, and why (a sentence to show). */
export interface FailedPhoto {
  path: string;
  reason: string;
}

export interface DevelopOpened {
  width: number;
  height: number;
  /** Long side of the photo itself, in pixels. */
  fullEdge: number;
  /** The sensor's own data: highlights and shadows can come back. */
  raw: boolean;
  /** Why a RAW shows the camera's JPEG instead of its own data. */
  note: string | null;
}

/** A finished preview. Draw it, then call `image.close()`. */
export interface DevelopPreview {
  width: number;
  height: number;
  image: ImageBitmap;
}

/** RGBA pixels as they come back from the engine. */
export interface DevelopPicture {
  width: number;
  height: number;
  data: Uint8ClampedArray;
}

export interface LookInfo {
  id: string;
  name: string;
  group: string;
  note: string;
}

export interface PhotoExportOptions {
  place?: "beside" | "subfolder" | "folder";
  /** The subfolder's name, or the folder's full path. */
  folder?: string | null;
  /** Long side at most, in pixels; null for full size. */
  maxEdge?: number | null;
  quality?: "high" | "standard" | "small";
  /** Sharpen a little when the photo gets smaller. */
  sharpen?: boolean;
  keepLocation?: boolean;
  /** Rating, colour, pick, tags and events go to the new file too. */
  copyMarks?: boolean;
  /** Mark each RAW as rejected once a JPEG of its own data is there and checked. */
  rejectOriginals?: boolean;
}

export interface PhotosExported {
  made: { from: string; to: string }[];
  /** How many of those are the untouched original, copied. */
  copied: number;
  /** RAWs whose own data couldn't be read: made from the camera's JPEG inside. */
  fromPreview: FailedPhoto[];
  /** RAWs that were marked as rejected. */
  rejected: string[];
  failed: FailedPhoto[];
  /** Files that aren't photos. */
  skipped: number;
  cancelled: boolean;
  bytes: number;
  originalBytes: number;
}

export interface MoveRecord {
  from: string;
  to: string;
}

export interface MoveOutcome {
  moved: number;
  dest: string;
  files: MoveRecord[];
  failed: string[];
  errors: string[];
  /** The originals were kept. */
  copied: boolean;
  /** Went to another drive (its catalog took the marks). */
  cross_drive: boolean;
  /** Stopped from the job centre; `files` lists what got through. */
  cancelled: boolean;
  /** A drive that is full or gone ended it: what happened, what to do. */
  stopped_by: string | null;
}

/** How the open drive is doing (jobs.rs). */
export interface DriveState {
  name: string;
  connected: boolean;
  free: number | null;
}

export interface EditClip {
  path: string;
  in_s: number;
  out_s: number;
  crop_x: number;
  crop_y: number;
  zoom: number;
  /** This clip's own look; null = the request's. */
  adjustments?: EditAdjustments | null;
  /** A photo, shown from in_s to out_s; its zoom grows by zoom_per_s from
   *  zoom_from_s seconds after it starts to (0 = it stands still). */
  photo?: { zoom_from_s: number; zoom_per_s: number } | null;
  /** No clip at all: black for out_s seconds. */
  gap?: boolean;
}

/** One piece of sound in an export, at its place in the film. */
export interface EditSound {
  path: string;
  in_s: number;
  out_s: number;
  at_s: number;
  /** 1 = as recorded. */
  volume: number;
  fade_in_s?: number;
  /** Seconds of the fade in that are over where the piece begins. */
  faded_s?: number;
  /** Up to its end; longer than the piece when part of it is over already. */
  fade_out_s?: number;
}

export interface EditAdjustments {
  brightness: number;
  contrast: number;
  saturation: number;
  warmth: number;
  sharpen: number;
  /** Orange & teal split-tone strength, 0 = off. Optional so requests built
   *  before this field existed still satisfy the type. */
  splitTone: number;
}

export interface EditExportRequest {
  clips: EditClip[];
  output_w: number;
  output_h: number;
  fit: "crop" | "original";
  encoder: "auto" | "x264" | "nvenc";
  quality: "best" | "high" | "standard" | "small";
  adjustments: EditAdjustments;
  music_path: string | null;
  preserve_source_audio: boolean;
  destination: string | null;
  basename: string | null;
  /** Social normalisation: tone-map HDR→SDR + faststart (Instagram exports). */
  normalize?: boolean;
  /** When normalising, keep HDR (HLG 10-bit HEVC) instead of tone-mapping to SDR. */
  keep_hdr?: boolean;
  /** Target frame rate (source fps capped at 60). null = keep source timing. */
  fps?: number | null;
  /** The film's sound piece by piece; null = every clip's own, as recorded. */
  sounds?: EditSound[] | null;
  /** Hold the bitrate under Instagram's 25 Mbps. */
  cap_bitrate?: boolean;
  /** Keep spaces and punctuation in the name. */
  friendly_name?: boolean;
}

/** An export of the Edit window, running or waiting its turn. */
export interface ExportNow {
  id: number;
  name: string;
  waiting: boolean;
  pct: number;
}
/** How one ended. */
export interface ExportEnded {
  id: number;
  name: string;
  /** The finished film. */
  path: string | null;
  reencoded: boolean;
  /** It was to stay HDR, and this computer couldn't. */
  hdr_lost?: boolean;
  seconds: number;
  stopped: boolean;
  /** Why it failed, in a sentence. */
  error: string | null;
}

export interface EditSnapshotRequest {
  path: string;
  time_s: number;
  output_w: number;
  output_h: number;
  fit: "crop" | "original";
  crop_x: number;
  crop_y: number;
  zoom: number;
  adjustments: EditAdjustments;
  basename: string | null;
}

export interface Filter {
  minRating: number;
  label: string | null;
  flag: "pick" | "reject" | "unflagged" | null;
}

/** Color labels. Digits chosen to match the user's Lightroom muscle memory
 *  (8/9/0 = red/green/yellow), with 6/7 as bonus blue/purple. */
export interface LabelDef {
  key: string;
  digit: string;
  varName: string;
  name: string;
}

export const LABELS: LabelDef[] = [
  { key: "blue", digit: "6", varName: "--label-blue", name: "Blue" },
  { key: "purple", digit: "7", varName: "--label-purple", name: "Purple" },
  { key: "red", digit: "8", varName: "--label-red", name: "Red" },
  { key: "green", digit: "9", varName: "--label-green", name: "Green" },
  { key: "yellow", digit: "0", varName: "--label-yellow", name: "Yellow" },
];

export const LABEL_BY_DIGIT: Record<string, string> = Object.fromEntries(
  LABELS.map((l) => [l.digit, l.key]),
);

export const LABEL_VAR: Record<string, string> = Object.fromEntries(
  LABELS.map((l) => [l.key, l.varName]),
);

/** One clip as the merge dialog sees it (Rust `MergeClip`). */
export interface MergeClip {
  path: string;
  name: string;
  /** Everything selected is listed; only videos can be merged. */
  kind: "video" | "photo" | "other";
  size: number;
  duration: number;
  /** Recording time (unix secs) — clips arrive sorted by it. */
  captured: number | null;
  width: number;
  height: number;
  /** ffmpeg's AVERAGE rate: variable-rate clips read 29.73 for a 30. */
  fps: number;
  /** The nominal rate it was shot at (24, 25, 30, 60…): compare this. */
  fps_class: number;
  rotation: number;
  vcodec: string;
  profile: string;
  pix_fmt: string;
  /** Video bitrate, kb/s (0 = unknown). */
  vbitrate: number;
  /** "hlg" | "pq" | "sdr" */
  color: string;
  acodec: string | null;
  arate: number;
  alayout: string;
  /** Everything that must match for a lossless join, as one string. */
  signature: string;
  error: string | null;
}

/** "Convert to match": the one format every clip is re-encoded to. */
export interface MergeConvert {
  width: number;
  height: number;
  /** ffmpeg rate, "30" or "30000/1001". */
  fps: string;
  tenBit: boolean;
  color: string;
  bitrateKbps: number;
}

export interface MergeOutcome {
  path: string;
  bytes: number;
}

