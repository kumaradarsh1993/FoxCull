import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ViewerInfo } from "$lib/second-screen";
import type { WorkReport } from "$lib/activity.svelte";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type {
  TreeDir,
  ScanExcludes,
  SuggestedFolder,
  MergeClip,
  MergeConvert,
  MergeOutcome,
  MediaItem,
  TrashOutcome,
  TrashItem,
  LibraryInfo,
  FilmstripInfo,
  Develop,
  DevelopOpened,
  DevelopPicture,
  DevelopPreview,
  FailedPhoto,
  LookInfo,
  PhotoExportOptions,
  PhotosExported,
  MoveOutcome,
  DriveState,
  EditExportRequest,
  ExportEnded,
  ExportNow,
  MediaProbe,
  EditSnapshotRequest,
  VideoSegment,
  ClipShape,
  ClipWanted,
  EventInfo,
  ScanReport,
  RelinkOutcome,
  MergeStatus,
  BeatInfo,
} from "./types";

export interface SavedList {
  path: string;
  items: number;
  /** Left out: the photo is still on the drive. */
  kept: number;
  /** Left out: gone before the bytes could be read. */
  unread: number;
}

/** `develop_preview` answers with width, height and a JPEG. */
async function preview(b: ArrayBuffer): Promise<DevelopPreview> {
  const v = new DataView(b);
  const image = await createImageBitmap(new Blob([new Uint8Array(b, 8)], { type: "image/jpeg" }));
  return { width: v.getUint32(0, true), height: v.getUint32(4, true), image };
}

export const api = {
  // ── separate windows (Edit, Merge) ────────────────────────────────────────
  /** Open or focus the Edit/Merge window, queueing `payload` (JSON) for it.
   *  `quiet`: if it is open already, stay where you are. */
  openToolWindow: (kind: "edit" | "merge" | "reel", payload: unknown = null, quiet = false) =>
    invoke<void>("open_tool_window", { kind, payload: payload == null ? null : JSON.stringify(payload), quiet }),
  /** Everything queued for this window since it last looked. */
  takeToolInbox: <T>(kind: "edit" | "merge" | "reel") =>
    invoke<string[]>("take_tool_inbox", { kind }).then((xs) => xs.map((x) => JSON.parse(x) as T)),
  /** "Something new in your inbox" (sent to the window after a queue). */
  onToolInbox: (cb: () => void): Promise<UnlistenFn> => listen("tool-inbox", () => cb()),
  /** Library left half, `kind` right half of the library's screen. */
  tileWindows: (kind: "edit" | "merge" | "reel") => invoke<{ tiled: boolean }>("tile_windows", { kind }),
  // ── second screen (second_screen.rs) ──────────────────────────────────────
  /** Open the viewer: full screen on the bigger monitor, the library on the
   *  other; an ordinary window when only one screen is connected. */
  viewerOpen: () => invoke<ViewerInfo>("viewer_open"),
  viewerClose: () => invoke<void>("viewer_close").catch(() => {}),
  viewerSwap: () => invoke<ViewerInfo>("viewer_swap"),
  viewerFullscreen: (on: boolean | null = null) => invoke<ViewerInfo>("viewer_fullscreen", { on }),
  /** Where things are; ends the mode if the viewer's screen was unplugged. */
  viewerCheck: () => invoke<ViewerInfo>("viewer_check"),
  /** Shared scratchpad between windows (⌘C clips, the drag in progress). */
  stashSet: (key: string, value: unknown) =>
    invoke<void>("stash_set", { key, value: value == null ? null : JSON.stringify(value) }).catch(() => {}),
  stashGet: <T>(key: string) =>
    invoke<string | null>("stash_get", { key }).then((v) => (v ? (JSON.parse(v) as T) : null)).catch(() => null),
  /** Beats of a song (every beat, the downbeats, tempo, a loudness outline). */
  analyzeBeats: (path: string) => invoke<BeatInfo>("analyze_beats", { path }),
  /** Export a reel: 1080×1920, the pieces in order, the song from `musicStartS`.
   *  Job "reel-export" (Stop through `cancelJob`). */
  reelExport: (req: {
    pieces: { path: string; in_s: number; out_s: number }[];
    musicPath: string;
    musicStartS: number;
    fps: number | null;
    quality: string;
    destDir: string;
    name: string;
  }) => invoke<{ path: string; mode: string; reencoded: boolean }>("reel_export", { req }),
  /** Bring the library forward, with this clip selected in its folder if given. */
  showInLibrary: (path: string | null = null) => invoke<void>("show_in_library", { path }),
  /** A tool window asked the library to show a clip (library window only). */
  onLibraryReveal: (cb: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("library-reveal", (e) => cb(e.payload)),
  /** A merge/export/snapshot wrote a file (any window refreshes its folder). */
  onMediaOutput: (cb: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("media-output", (e) => cb(e.payload)),
  /** The backend asks the library to confirm quitting with work running. */
  onConfirmQuit: (cb: () => void): Promise<UnlistenFn> => listen("confirm-quit", () => cb()),
  /** An update is downloaded, but closing for it would end running work (true)
   *  or lose marks that are being saved (false). */
  onConfirmInstall: (cb: (working: boolean) => void): Promise<UnlistenFn> => listen<boolean>("confirm-install", (e) => cb(e.payload)),
  /** Marks or edits are on their way to the catalog: a close waits for them. */
  unsaved: (on: boolean) => invoke<void>("unsaved", { on }),
  /** The window was closed while something wasn't saved: save it, then quit. */
  onSaveFirst: (cb: () => void): Promise<UnlistenFn> => listen("save-first", () => cb()),
  /** Quit now: stop running work, remove half-written files. */
  quitApp: () => invoke<void>("quit_app"),
  /** The running (or just finished) merge. */
  mergeStatus: () => invoke<MergeStatus>("merge_status"),
  mergePause: (paused: boolean) => invoke<MergeStatus>("merge_pause", { paused }),
  mergeDismiss: () => invoke<void>("merge_dismiss").catch(() => {}),

  /** Raw byte-range read, returned as an ArrayBuffer (binary IPC — no JSON
   *  overhead). I/O primitive of the WebCodecs scrub engine: the frontend
   *  parses MP4 sample tables and fetches exactly the bytes it decodes.
   *  A short/empty result means EOF. */
  readFileRange: (path: string, offset: number, len: number) =>
    invoke<ArrayBuffer>("read_file_range", { path, offset, len }),
  /** Activate the per-drive library for `root` and return where it lives. */
  /** A save failed with this: what is wrong, in words ("Drive E: is full"). Opens
   *  the catalog again when its drive is back. */
  /** Marks this computer kept for the open drive: take them across. How many came. */
  bringMarksHome: () => invoke<number>("bring_marks_home"),
  catalogTrouble: (error: string) => invoke<string>("catalog_trouble", { error }),
  setLibraryRoot: (root: string) =>
    invoke<LibraryInfo>("set_library_root", { root }),
  listDrives: () => invoke<TreeDir[]>("list_drives"),
  listTree: (dir: string) => invoke<TreeDir[]>("list_tree", { dir }),
  /** Push the exclude rules the backend applies to every folder walk. */
  setScanExcludes: (excludes: ScanExcludes) =>
    invoke<void>("set_scan_excludes", { excludes }).catch(() => {}),
  /** Is `dir` the root of the drive the OS runs from (`C:\`, `/`)? */
  isSystemRoot: (dir: string) => invoke<boolean>("is_system_root", { dir }).catch(() => false),
  /** Pictures/Movies/Desktop/Downloads plus camera cards, for the welcome screen. */
  suggestedFolders: () => invoke<SuggestedFolder[]>("suggested_folders").catch(() => [] as SuggestedFolder[]),
  /** Recursive media counts for the given folders (cached; left-pane badges). */
  folderCounts: (paths: string[], recompute = false) =>
    invoke<{ path: string; count: number }[]>("folder_counts", { paths, recompute }),
  /** Drop every cached folder count so the badges recompute. */
  clearFolderCounts: () => invoke<void>("clear_folder_counts").catch(() => {}),
  /** Lengths (seconds) of the videos among `paths`; cached per drive. */
  videoDurations: (dir: string, paths: string[]) =>
    invoke<{ path: string; duration: number }[]>("video_durations", { dir, paths }),
  /** Stream signature, length and recording time per clip, in shooting order. */
  mergeProbe: (paths: string[]) => invoke<MergeClip[]>("merge_probe", { paths }),
  /** Join clips end to end (or convert, then join). Runs as job "merge":
   *  progress through `activity` events and `mergeStatus`, stop with
   *  `cancelJob("merge")`, pause with `mergePause`. */
  mergeVideos: (req: {
    paths: string[];
    destDir: string;
    name: string;
    convert?: MergeConvert | null;
    /** The pieces in play order: a whole clip (no in/out) or one marked
     *  segment. Absent = every path whole. */
    parts?: { path: string; in_s?: number | null; out_s?: number | null }[] | null;
  }) =>
    invoke<MergeOutcome>("merge_videos", { req }),
  /** Free bytes on the volume holding `path`. */
  diskFree: (path: string) => invoke<number>("disk_free", { path }),
  /** `also`: more folders of the same drive, listed together with it. */
  listFolderMedia: (dir: string, recursive: boolean, also?: string[]) =>
    invoke<MediaItem[]>("list_folder_media", { dir, recursive, also }),
  probeMediaInfo: (path: string) =>
    invoke<MediaProbe>("probe_media_info", { path }),
  thumbnail: (path: string, max: number) =>
    invoke<string>("thumbnail", { path, max }),
  /** Fire-and-forget: pre-warm the whole folder's thumbnails in parallel.
   *  `heavy` opts in to RAW previews + video posters (the explicit Prepare
   *  button only — automatic folder-open warming stays images-only). */
  warmThumbnails: (paths: string[], max: number, heavy = false) =>
    invoke<void>("warm_thumbnails", { paths, max, heavy }).catch(() => {}),
  /** Abandon in-flight background warming (free the SSD for previews/playback). */
  cancelWarm: () => invoke<void>("cancel_warm").catch(() => {}),
  /** Write one line into the app log. For decisions the Rust side can't see —
   *  chiefly whether the live scrub decoder took a clip — so a machine we can't
   *  sit in front of can still be diagnosed from its log. Never throws. */
  logNote: (msg: string) => invoke<void>("log_note", { msg }).catch(() => {}),
  /** The picture for a full window. `max` is the long edge wanted
   *  (`display.loupeEdge`); the backend builds one of two sizes. */
  loupeSrc: (path: string, max?: number) => invoke<string>("loupe_src", { path, max: max ?? null }),
  /** Cached poster frame (filesystem path) for a video, via bundled ffmpeg. */
  videoPoster: (path: string) => invoke<string>("video_poster", { path }),
  /** Sharp ~1280px poster for Focus view (grid uses videoPoster's 480px). */
  videoPosterHires: (path: string) => invoke<string>("video_poster_hires", { path }),
  /** Tiled sprite of frames for decode-free scrubbing (built lazily, cached). */
  videoFilmstrip: (path: string) =>
    invoke<FilmstripInfo>("video_filmstrip", { path }),
  videoScrubstrip: (path: string) =>
    invoke<FilmstripInfo>("video_scrubstrip", { path }),
  /** The hover strip IF already cached — never triggers a build. */
  /** Frames of one part of a clip (a marked segment), times from `inS`. */
  videoRangeStrip: (path: string, inS: number, outS: number) =>
    invoke<FilmstripInfo>("video_range_strip", { path, inS, outS }),
  videoScrubstripCached: (path: string) =>
    invoke<FilmstripInfo | null>("video_scrubstrip_cached", { path }).catch(() => null),
  /** Dense Focus filmstrip IF already cached — never triggers a build. */
  videoFilmstripCached: (path: string) =>
    invoke<FilmstripInfo | null>("video_filmstrip_cached", { path }).catch(() => null),
  /** Stop an in-flight sprite build ("film" = Focus filmstrip, "scrub" = hover strip). */
  cancelSprite: (path: string, kind: "film" | "scrub") =>
    invoke<void>("cancel_sprite", { kind, path }).catch(() => {}),
  /** Cancel every pending sprite build (folder switch). */
  cancelAllSprites: () => invoke<void>("cancel_all_sprites").catch(() => {}),
  /** Real capture timestamps (EXIF/creation_time), cached; for sort + grouping. */
  /** Display sizes: from the catalog only, or read from the files' headers. */
  mediaShapes: (dir: string, paths: string[], cachedOnly: boolean) =>
    invoke<{ path: string; w: number; h: number }[]>("media_shapes", { dir, paths, cachedOnly }),
  captureDates: (dir: string, paths: string[]) =>
    invoke<{ path: string; captured: number }[]>("capture_dates", { dir, paths }),
  /** Which camera took each file, from the catalog or the files' own tags.
   *  Pass the date and size they were listed with. */
  mediaCameras: (dir: string, files: { path: string; mtime: number; size: number }[], cachedOnly: boolean) =>
    invoke<{ path: string; make: string; model: string; taken: number | null; taken_ms: number | null }[]>("media_cameras", { dir, files, cachedOnly }),
  /** The ones with a note from Google's Takeout beside them. */
  googleSidecars: (paths: string[]) => invoke<string[]>("google_sidecars", { paths }),
  /** Convert a clip the webview can't decode into a cached H.264 preview. */
  videoProxy: (path: string) => invoke<string>("video_proxy", { path }),
  /** Path of an already-built H.264 proxy for the clip, or null. */
  videoProxyCached: (path: string) =>
    invoke<string | null>("video_proxy_cached", { path }).catch(() => null),
  // ── Develop and photo export (docs/design/develop.md) ────────────────────
  /** Settings of those of `paths` that have any. */
  developGet: (paths: string[]) => invoke<Record<string, Develop>>("develop_get", { paths }),
  /** Give all of `paths` these settings; null takes them away. */
  developSet: (paths: string[], develop: Develop | null) => invoke<void>("develop_set", { paths, develop }),
  /** Auto, saved photo by photo. Progress under `job`; stop with `cancelJob`. */
  developAuto: (paths: string[], job: string) =>
    invoke<{ done: number; changed: { path: string; before: Develop | null; after: Develop | null }[]; failed: FailedPhoto[]; cancelled: boolean }>("develop_auto", { paths, job }),
  /** Get a photo ready, so its first preview comes at once. `edge` 0: every pixel.
   *  `develop` is what it will be shown with: a cropped photo is read larger. The
   *  sizes in the answer are the whole photo's. */
  developOpen: (path: string, edge: number, develop: Develop | null = null, lane = "main") => invoke<DevelopOpened>("develop_open", { path, edge, develop, lane }),
  /** The photo with these settings, or null when a newer request in the same
   *  `lane` overtook this one. `draft`: about half the size, for a slider on the
   *  move. `onanswer` is called when the engine is done with it, before the picture
   *  is unpacked: time to ask for the next one. */
  developPreview: (path: string, develop: Develop | null, edge: number, lane = "main", draft = false, onanswer = () => {}): Promise<DevelopPreview | null> =>
    invoke<ArrayBuffer>("develop_preview", { path, develop, edge, lane, draft }).finally(onanswer).then(preview, (e) => {
      if (e === "stale") return null;
      throw e;
    }),
  looksList: () => invoke<LookInfo[]>("looks_list"),
  /** This photo once with each look, in the order of `looksList`. */
  lookStrip: async (path: string, edge: number, develop: Develop | null = null, lane = "panel"): Promise<DevelopPicture[]> => {
    const b = await invoke<ArrayBuffer>("look_strip", { path, edge, develop, lane });
    const v = new DataView(b);
    const [n, width, height] = [0, 4, 8].map((i) => v.getUint32(i, true));
    const size = width * height * 4;
    return Array.from({ length: n }, (_, i) => ({ width, height, data: new Uint8ClampedArray(b, 12 + i * size, size) }));
  },
  /** The colour part as a 33x33x33 RGBA table for a video preview (red fastest,
   *  then green, then blue). */
  lookLut: (develop: Develop) => invoke<ArrayBuffer>("look_lut", { develop }).then((b) => new Uint8Array(b)),
  /** The same as the text of a `.cube` file, for ffmpeg's `lut3d`. */
  lookCube: (develop: Develop) => invoke<string>("look_cube", { develop }),
  /** Settings changed (null: taken away), from any window or from Auto. */
  onDevelopChanged: (cb: (c: { paths: string[]; develop: Develop | null }) => void): Promise<UnlistenFn> =>
    listen<{ paths: string[]; develop: Develop | null }>("develop-changed", (e) => cb(e.payload)),
  /** Photos out as JPEGs, edits applied. Progress under `job`; stop with `cancelJob`. */
  exportPhotos: (paths: string[], options: PhotoExportOptions, job: string) =>
    invoke<PhotosExported>("export_photos", { paths, options, job }),
  /** About how much space that would take (makes up to three of them: 1-6 s). */
  exportPhotosEstimate: (paths: string[], options: PhotoExportOptions) =>
    invoke<{ photos: number; bytes: number; originalBytes: number }>("export_photos_estimate", { paths, options }),
  /** Dimensions/size of a RAW's embedded camera JPEG, without writing anything. */
  rawEmbeddedProbe: (path: string) =>
    invoke<{ width: number; height: number; bytes: number; needs_rotate: boolean }>(
      "raw_embedded_probe",
      { path },
    ),
  /** Move (or with `copy`, copy) files into `dest`, on this drive or another.
   *  Progress arrives as `activity` events under `job`; stop with `cancelJob`. */
  moveMediaFiles: (paths: string[], dest: string, opts: { copy?: boolean; job?: string; names?: string[] } = {}) =>
    invoke<MoveOutcome>("move_media_files", { paths, dest, copy: opts.copy ?? false, job: opts.job ?? null, names: opts.names ?? null }),
  /** Stop a running job (a move, a merge). False when it already finished. */
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }).catch(() => false),
  /** Hold a job where it is, or let it go on. */
  pauseJob: (id: string, paused: boolean) => invoke<boolean>("pause_job", { id, paused }).catch(() => false),
  /** What the owner waits for, for the taskbar, sleep and closing (jobs.rs). */
  workRunning: (work: WorkReport) => invoke<void>("work_running", { work }).catch(() => {}),
  /** Every FoxCull window to the taskbar, while the work goes on. */
  outOfTheWay: () => invoke<void>("out_of_the_way").catch(() => {}),
  /** FoxCull's button in the taskbar asks to be looked at. */
  lookAtMe: () => invoke<void>("look_at_me").catch(() => {}),
  /** How the open drive is doing; null when no folder is open. */
  driveState: () => invoke<DriveState | null>("drive_state"),
  /** The last merge once more. */
  mergeAgain: () => invoke<MergeOutcome>("merge_again"),
  /** Create a subfolder inside `parent` and return its absolute path. */
  createFolder: (parent: string, name: string) =>
    invoke<string>("create_folder", { parent, name }),

  // ── catalog integrity: moved/renamed files keep their metadata ────────────
  /** Verify every metadata-carrying entry still resolves to a file, and (with
   *  `relink`) auto-reconnect what moved. Cheap when nothing is missing — it
   *  only walks the library once an absence is actually found. */
  catalogScan: (relink = true) => invoke<ScanReport>("catalog_scan", { relink }),
  listMissing: () => invoke<string[]>("list_missing"),
  relinkMissing: (rel: string, path: string) =>
    invoke<string>("relink_missing", { rel, path }),
  relinkFolder: (relDir: string, newDir: string) =>
    invoke<RelinkOutcome>("relink_folder", { relDir, newDir }),
  /** Drop the marks of entries the user confirms are gone — the only path that
   *  deletes metadata for a missing file. */
  forgetMissing: (rels: string[]) => invoke<number>("forget_missing", { rels }),

  // ── events (virtual collections that span folders) ────────────────────────
  listEvents: () => invoke<EventInfo[]>("list_events"),
  createEvent: (name: string) => invoke<number>("create_event", { name }),
  renameEvent: (id: number, name: string) =>
    invoke<void>("rename_event", { id, name }),
  deleteEvent: (id: number) => invoke<void>("delete_event", { id }),
  addToEvent: (id: number, paths: string[]) =>
    invoke<void>("add_to_event", { id, paths }),
  removeFromEvent: (id: number, paths: string[]) =>
    invoke<void>("remove_from_event", { id, paths }),
  setEventCover: (id: number, path: string | null) =>
    invoke<void>("set_event_cover", { id, path }),
  getTrim: (path: string) => invoke<[number, number] | null>("get_trim", { path }),
  // NB the argument names. Tauri 2 deserializes command args as camelCase by
  // default (tauri-macros: ArgumentCase::Camel, and no `rename_all` override
  // exists in src-tauri), so the Rust `in_s`/`out_s` params are looked up as
  // `inS`/`outS`. These two calls passed snake_case and therefore FAILED
  // deserialization on every invocation — silently, because of the `.catch`
  // that used to sit on setTrim. Net effect: in/out points were never once
  // written to the catalog and looked like they "reset" on every navigation,
  // and Focus's Cut button could never have worked. Fixed 2026-07-22; the
  // failure is now surfaced instead of swallowed.
  setTrim: (path: string, inS: number, outS: number) =>
    invoke<void>("set_trim", { path, inS, outS }),
  clearTrim: (path: string) => invoke<void>("clear_trim", { path }).catch(() => {}),
  /** Each clip's marked ranges (segments, else trim) from its own drive's
   *  catalog, whatever drive the library is showing. The rejected ones too, with
   *  `reject`: an empty list means that nothing is marked (`toUse` tells). */
  videoRanges: (paths: string[]) => invoke<Record<string, VideoSegment[]>>("video_ranges", { paths }),
  getVideoSegments: (path: string) =>
    invoke<VideoSegment[]>("get_video_segments", { path }),
  /** Never with a `.catch` here: it hid every failed save. See `saves`. */
  setVideoSegments: (path: string, segments: VideoSegment[]) =>
    invoke<void>("set_video_segments", { path, segments }),
  /** Parts of videos as files of their own, in `FoxCull Clips`. Progress under
   *  `job`; each clip is told as it's done (`onClipMade`). `left`: which of
   *  `clips` weren't made. */
  exportClips: (clips: ClipWanted[], shape: ClipShape, job: string) =>
    invoke<{ made: number; left: number[] }>("export_clips", { clips, shape, job }),
  /** Those files as the library lists them. */
  clipItems: (paths: string[]) => invoke<MediaItem[]>("clip_items", { paths }),
  onClipMade: (cb: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("clip-made", (e) => cb(e.payload)),
  /** Queue an export; its id. Exports run one after another. */
  editExport: (req: EditExportRequest) => invoke<number>("edit_export", { req }),
  exportsNow: () => invoke<ExportNow[]>("exports_now").catch(() => []),
  /** Stop one, running or waiting; its unfinished file is deleted. */
  stopExport: (id: number) => invoke<boolean>("export_stop", { id }),
  onExports: (cb: (list: ExportNow[]) => void): Promise<UnlistenFn> => listen<ExportNow[]>("exports", (e) => cb(e.payload)),
  onExportEnded: (cb: (end: ExportEnded) => void): Promise<UnlistenFn> => listen<ExportEnded>("export-ended", (e) => cb(e.payload)),
  /** Existence check for the export dialog's filename-taken hint. */
  pathExists: (path: string) =>
    invoke<boolean>("path_exists", { path }).catch(() => false),
  editSnapshot: (req: EditSnapshotRequest) =>
    invoke<string>("edit_snapshot", { req }),
  setRating: (path: string, rating: number) =>
    invoke<void>("set_rating", { path, rating }),
  setLabel: (path: string, label: string | null) =>
    invoke<void>("set_label", { path, label }),
  setFlag: (path: string, flag: string | null) =>
    invoke<void>("set_flag", { path, flag }),
  setRatingMany: (paths: string[], rating: number) =>
    invoke<void>("set_rating_many", { paths, rating }),
  setLabelMany: (paths: string[], label: string | null) =>
    invoke<void>("set_label_many", { paths, label }),
  setFlagMany: (paths: string[], flag: string | null) =>
    invoke<void>("set_flag_many", { paths, flag }),
  addTag: (paths: string[], tag: string) =>
    invoke<void>("add_tag", { paths, tag }),
  removeTag: (paths: string[], tag: string) =>
    invoke<void>("remove_tag", { paths, tag }),
  listTags: () => invoke<[string, number][]>("list_tags"),
  disposeRejected: (paths: string[], mode: string) =>
    invoke<TrashOutcome>("dispose_rejected", { paths, mode }),
  /** In-app, per-drive Trash (folder-mode deletes). */
  listTrash: () => invoke<TrashItem[]>("list_trash"),
  /** `undo`: rejected files come back as rejects, for Ctrl+Z after a delete. */
  restoreTrash: (stored: string[], undo = false) =>
    invoke<{ restored: number; failed: string[]; why: string | null }>("restore_trash", { stored, undo }),
  purgeTrash: (stored: string[]) => invoke<number>("purge_trash", { stored }),
  /** Take files out of their stack for good, or let them stack again. */
  setApart: (paths: string[], apart: boolean) => invoke<void>("set_apart", { paths, apart }),
  /** Files deleted on this drive so far, and their list for Google Photos. */
  removedCount: () => invoke<number>("removed_count"),
  saveRemovedList: (path: string) => invoke<SavedList>("save_removed_list", { path }),
  pickSaveJson: (name: string) => saveDialog({ defaultPath: name, filters: [{ name: "JSON", extensions: ["json"] }] }),
  libraryInfo: () => invoke<LibraryInfo>("library_info"),
  /** Size of the active drive's preview cache (Settings → Speed & storage). */
  cacheUsage: () => invoke<{ dir: string; bytes: number; files: number }>("cache_usage").catch(() => null),
  reveal: (path: string) => invoke<void>("reveal", { path }).catch(() => {}),
  openExternal: (path: string) =>
    invoke<void>("open_external", { path }).catch(() => {}),
  folderWritable: (dir: string) => invoke<boolean>("folder_writable", { dir }),
  logEvent: (msg: string) => invoke<void>("log_event", { msg }).catch(() => {}),

  /** Convert an absolute filesystem path into a webview-loadable asset URL. */
  fileSrc: (path: string) => convertFileSrc(path),

  pickFolder: async (): Promise<string | null> => {
    const r = await openDialog({ directory: true, multiple: false });
    return typeof r === "string" ? r : null;
  },
  /** Point-at-the-file picker for relinking a missing catalog entry. */
  pickMediaFile: async (): Promise<string | null> => {
    const r = await openDialog({
      directory: false,
      multiple: false,
      filters: [
        {
          name: "Photos & video",
          extensions: [
            "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif",
            "nef", "cr2", "cr3", "arw", "dng", "raf", "orf", "rw2",
            "mp4", "mov", "m4v", "mkv", "avi", "webm", "mts", "m2ts",
          ],
        },
      ],
    });
    return typeof r === "string" ? r : null;
  },
  pickAudio: async (): Promise<string | null> => {
    const r = await openDialog({
      directory: false,
      multiple: false,
      filters: [{ name: "Audio", extensions: ["mp3", "m4a", "aac", "wav", "flac", "ogg"] }],
    });
    return typeof r === "string" ? r : null;
  },
  pickVideos: async (): Promise<string[]> => {
    const r = await openDialog({
      directory: false,
      multiple: true,
      filters: [
        {
          name: "Videos",
          extensions: ["mp4", "mov", "m4v", "mkv", "avi", "webm", "mts", "m2ts"],
        },
      ],
    });
    if (Array.isArray(r)) return r.filter((path): path is string => typeof path === "string");
    return typeof r === "string" ? [r] : [];
  },
};
