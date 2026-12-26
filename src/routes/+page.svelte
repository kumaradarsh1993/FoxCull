<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { api } from "$lib/api";
  import { cast, type CastDevice, type CastStatus } from "$lib/cast";
  import { settings, type FilmstripPos } from "$lib/settings.svelte";
  import { activity, fmtEta } from "$lib/activity.svelte";
  import { resetThumbs, prefetchLoupe, loaderStats, loadVideoFilmstrip } from "$lib/thumbnail-loader";
  import {
    LABELS,
    LABEL_BY_DIGIT,
    LABEL_VAR,
    type MediaItem,
    type TreeDir,
    type TrashOutcome,
    type LibraryInfo,
    type TrashItem,
    type EventInfo,
    type ClipRef,
    type VideoSegment,
  } from "$lib/types";
  import TreeNode from "$lib/components/TreeNode.svelte";
  import Thumb from "$lib/components/Thumb.svelte";
  import Loupe, { openIn, rememberOpen } from "$lib/components/Loupe.svelte";
  import PhotoGrid from "$lib/components/PhotoGrid.svelte";
  import type { GridSection } from "$lib/grid-layout";
  import VirtualStrip from "$lib/components/VirtualStrip.svelte";
  import DetailsView from "$lib/components/DetailsView.svelte";
  import ContextMenu, { type MenuEntry } from "$lib/components/ContextMenu.svelte";
  import ActivityBar from "$lib/components/ActivityBar.svelte";
  import { mediaDrag } from "$lib/drag.svelte";
  import SettingsSheet, { type SettingsPage } from "$lib/components/SettingsSheet.svelte";
  import { keepInView } from "$lib/keep-in-view";
  import Welcome from "$lib/components/Welcome.svelte";
  import { updates, primeUpdateCheck, finishInstall, install } from "$lib/updates.svelte";
  import { glyphSvg } from "$lib/icons";
  import { isMac, MOD, REVEAL } from "$lib/platform";
  const MOUSE_SVG = `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true"><rect x="6.5" y="3.5" width="11" height="17" rx="5.5"/><path d="M12 7v3"/></svg>`;
  import { display, thumbTier, BIG_CSS_WIDTH, LOUPE_4K, LOUPE_HD } from "$lib/display.svelte";
  import SecondScreenBar from "$lib/components/SecondScreenBar.svelte";
  import CompareGrid from "$lib/components/CompareGrid.svelte";
  import { origins } from "$lib/origins.svelte";
  import { people } from "$lib/people.svelte";
  import { facesApi, type Person } from "$lib/faces";
  import PeopleList from "$lib/components/people/PeopleList.svelte";
  import PeopleFilters from "$lib/components/people/PeopleFilters.svelte";
  import PeoplePage from "$lib/components/people/PeoplePage.svelte";
  import { aimedAt, isPicked, only, Place, reach, section, these, toggle, type Choice } from "$lib/place";
  import { glide } from "$lib/glide";
  import { partlyRejected, stacks, type Shown, type StackTile } from "$lib/stack-view.svelte";
  import { ownFiles, toMove } from "$lib/stacks";
  import { sum, tallies } from "$lib/tally.svelte";
  import { moments } from "$lib/moments.svelte";
  import MomentsFilter from "$lib/components/MomentsFilter.svelte";
  import DeleteRejected from "$lib/components/DeleteRejected.svelte";
  import ExportClips from "$lib/components/ExportClips.svelte";
  import { clipExport } from "$lib/clip-export.svelte";
  import { withFrames, type Cuts, type CutStep } from "$lib/segments";
  import { bareMoves, filesOf, followed, plainPath, renamer, wayBack, type Moved } from "$lib/undo-follow";
  import { commonFolder, deletedAs, folderRange, liesElsewhere, shownIn, toggleFolder } from "$lib/folder-set";
  import OriginFilters from "$lib/components/OriginFilters.svelte";
  import { openFilm } from "$lib/edit/open-film.svelte";
  import FilmChip from "$lib/components/edit/FilmChip.svelte";
  import FilmSaid from "$lib/components/edit/FilmSaid.svelte";
  import { canLetGo, hear, tell, type PlayerState, type ViewerInfo, type ViewerKey, type ViewerShow } from "$lib/second-screen";
  import { develop, isPhoto, type DevelopUndo } from "$lib/develop-session.svelte";
  import DevelopPanel from "$lib/components/develop/DevelopPanel.svelte";
  import DevelopStage from "$lib/components/develop/DevelopStage.svelte";
  import DevelopMenu from "$lib/components/develop/DevelopMenu.svelte";
  import ExportSheet from "$lib/components/develop/ExportSheet.svelte";
  import { photoExport, type Outcome } from "$lib/photo-export.svelte";
  import { saves, type Mark, type Marked, type Shown as Change } from "$lib/saves.svelte";
  import StatusLine from "$lib/components/StatusLine.svelte";
  import { closeLater } from "$lib/close-later.svelte";
  import { driveWatch } from "$lib/drive-watch.svelte";
  import { pad, PAD_ACTIONS, buttonName, type PadActionId } from "$lib/gamepad.svelte";

  type FlagFilter = "all" | "pick" | "reject" | "unflagged";
  type ViewMode = "grid" | "details" | "loupe";

  // Decode thumbnails at (roughly) the size they're DISPLAYED at, not a fixed
  // 320px. At the smallest grid a 320px thumb is ~6× the pixels actually shown —
  // wasted decode + memory. Snapping the request to a few tiers (so dragging the
  // zoom slider doesn't spawn dozens of cache variants) keeps the cached files,
  // the decoded bitmaps and the transfer all proportional to what's on screen.
  // Both follow the window from screen to screen (display.svelte.ts).
  // How many shots ahead/behind the active one to keep warm in Focus view.
  const PREFETCH_AHEAD = 3;
  const PREFETCH_BEHIND = 2;

  let drives = $state<TreeDir[]>([]);
  /** The open folder; with several open, the one clicked last. */
  let currentDir = $state<string | null>(null);
  /** Every open folder (Ctrl+click and Shift+click in the sidebar). They are
   *  shown as one list, and everything that works on `items` works on all. */
  let openDirs = $state.raw<string[]>([]);
  let several = $derived(openDirs.length > 1);
  /** What's open, as one value: a late answer for another view is dropped. */
  let openKey = $derived(openDirs.join("\n"));
  /** The folder that holds them all: what the catalog is asked about. */
  let scopeDir = $derived(commonFolder(openDirs));
  let items = $state<MediaItem[]>([]);
  let loading = $state(false);
  let writable = $state(true);
  /** Why the folder couldn't be opened, until it can. */
  let openFailed = $state<string | null>(null);

  // Where you are and what is selected (place.ts). Only `setChoice` writes these.
  let activeIndex = $state(0);
  let selected = $state.raw<ReadonlySet<string>>(new Set());
  let selectionAnchor = $state<string | null>(null);
  // (Up here because the effect that keeps your place runs at once, and closes it.)
  let menu = $state<{ x: number; y: number; entries: MenuEntry[] } | null>(null);
  let draggingPaths = $state<string[]>([]);
  let cutPaths = $state<string[]>([]);
  let movingFiles = $state(false);

  type RatingOp = ">=" | "<=" | "=";
  let minRating = $state(0);
  // Rating comparison mode: ≥ (default), ≤, or = so a set of ratings can be
  // targeted (e.g. "= 3" isolates exactly-three-star shots). Modifier only —
  // it never counts toward activeFilterCount on its own.
  let ratingOp = $state<RatingOp>(">=");
  // Label filter is Lightroom-style multi-select with OR semantics: any number
  // of colours toggle on independently, plus a distinct "None" that matches
  // unlabeled items. Empty set + labelNone=false ⇒ label filter inactive.
  let labelFilters = $state<Set<string>>(new Set());
  let labelNone = $state(false);
  let flagFilter = $state<FlagFilter>("all");
  let tagFilter = $state<string | null>(null);
  let allTags = $state<[string, number][]>([]);
  let tagInput = $state("");
  /** Isolate one event across every folder in view — the "virtual collection"
   *  read of an event, as opposed to grouping the whole grid by it. */
  let eventFilter = $state<string | null>(null);
  let allEvents = $state<EventInfo[]>([]);
  /** Catalog entries whose files are gone — surfaced as "?" placeholders. */
  let missingRels = $state<string[]>([]);
  let scanning = $state(false);

  let labelFilterActive = $derived(labelFilters.size > 0 || labelNone);

  // How many popover filters are active — shown as a badge. The rating operator
  // is a modifier, not a filter, so only a chosen star count contributes.
  let activeFilterCount = $derived(
    (settings.s.typeFilter !== "all" ? 1 : 0) +
      (flagFilter !== "all" ? 1 : 0) +
      (minRating > 0 ? 1 : 0) +
      (labelFilterActive ? 1 : 0) +
      (tagFilter ? 1 : 0) +
      (eventFilter ? 1 : 0) +
      moments.active +
      origins.active +
      people.active,
  );

  /** Active filters as removable chips beside the Filters button, so what's
   *  filtered stays visible after the menu closes (audit L3). */
  let filterChips = $derived.by(() => {
    const out: { key: string; label: string; clear: () => void }[] = [];
    const tf = settings.s.typeFilter;
    if (tf !== "all") out.push({ key: "type", label: tf === "image" ? "Photos" : tf === "video" ? "Videos" : "RAW", clear: () => void settings.set({ typeFilter: "all" }) });
    if (flagFilter !== "all") out.push({ key: "flag", label: flagFilter === "pick" ? "Picks" : flagFilter === "reject" ? "Rejected" : "Undecided", clear: () => (flagFilter = "all") });
    if (minRating > 0) out.push({ key: "rating", label: `★ ${ratingOp === ">=" ? "≥" : ratingOp === "<=" ? "≤" : "="} ${minRating}`, clear: () => { minRating = 0; ratingOp = ">="; } });
    if (labelFilterActive) {
      const names = [...labelFilters].map((k) => LABELS.find((l) => l.key === k)?.name ?? k);
      if (labelNone) names.push("none");
      out.push({ key: "label", label: `Colour: ${names.join(", ")}`, clear: clearLabelFilter });
    }
    if (tagFilter) out.push({ key: "tag", label: `#${tagFilter}`, clear: () => (tagFilter = null) });
    if (eventFilter) out.push({ key: "event", label: eventFilter, clear: () => (eventFilter = null) });
    out.push(...moments.chips(), ...origins.chips(), ...people.chips());
    return out;
  });

  function toggleLabelFilter(key: string) {
    const next = new Set(labelFilters);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    labelFilters = next;
  }
  function clearLabelFilter() {
    labelFilters = new Set();
    labelNone = false;
  }

  /** One-click reset of every popover filter (the "no results" escape hatch). */
  function clearAllFilters() {
    settings.set({ typeFilter: "all" });
    flagFilter = "all";
    minRating = 0;
    ratingOp = ">=";
    tagFilter = null;
    eventFilter = null;
    clearLabelFilter();
    moments.clear();
    origins.clear();
    people.clear();
  }

  let dimLevel = $state(0); // 0 normal · 1 dim panels · 2 lights out
  let showInfoOverlay = $state(false);
  let settingsOpen = $state(false);
  let settingsPage = $state<SettingsPage>("appearance");
  let filtersOpen = $state(false);
  let arrangeOpen = $state(false);
  let clearOpen = $state(false);
  // ── Cast to TV ────────────────────────────────────────────────────────────
  let castOpen = $state(false);
  let castDevices = $state<CastDevice[]>([]);
  let castDiscovering = $state(false);
  let castStatus = $state<CastStatus>({
    connected: false,
    deviceName: null,
    playingPath: null,
    playerState: null,
    currentTime: null,
    duration: null,
  });
  let castStateLabel = $derived(
    !castStatus.connected
      ? "Connecting"
      : castStatus.playerState === "PAUSED"
        ? "Paused"
        : castStatus.playerState === "BUFFERING"
          ? "Loading"
          : "Live",
  );
  function castLog(message: string) {
    void api.logNote(`cast-ui: ${message}`);
  }
  async function discoverCast() {
    castDiscovering = true;
    try {
      castDevices = await cast.discover();
      castLog(`discovery found ${castDevices.length} device(s)`);
    } catch (e) {
      castDevices = [];
      castLog(`discovery failed: ${e}`);
      activity.error("cast", `Cast discovery failed (${e})`);
    } finally {
      castDiscovering = false;
    }
  }
  function toggleCastMenu() {
    const v = !castOpen;
    closeAllPopovers();
    castOpen = v;
    // Re-browse on every open: cast devices come and go with TV power state,
    // and mDNS discovery is cheap (~3s, non-blocking behind the spinner).
    if (castOpen) void discoverCast();
  }
  /// The device of the live cast session — kept so navigation can re-cast the
  /// newly active item to the same TV without the user reopening the menu.
  let castDevice = $state<CastDevice | null>(null);
  /// What the TV can actually render. The Default Media Receiver is a Chrome
  /// page: videos stream as-is (the TV's hardware decodes HEVC natively), but
  /// still images render in an <img> — which cannot decode HEIC/RAW/TIFF. For
  /// those, cast the cached Focus preview JPEG (1920px — at or beyond what the
  /// receiver canvas renders anyway) instead of the original bytes.
  const CAST_DIRECT_STILL = new Set(["jpg", "jpeg", "jpe", "png", "webp", "gif", "bmp"]);
  async function castablePath(item: MediaItem): Promise<string> {
    if (item.kind === "video") return item.path;
    if (item.kind === "image" && CAST_DIRECT_STILL.has(item.ext.toLowerCase())) return item.path;
    // RAW / HEIC / TIFF / anything else: the loupe cache is a ready-made JPEG.
    return await api.loupeSrc(item.path);
  }
  /// The item we last ASKED the TV to show. Deliberately a plain `let`, not
  /// `$state`: it guards the follow effect below, and if it were reactive the
  /// status poll would re-enter that effect and re-cast on its own.
  let castWantedPath: string | null = null;
  /// Bumped per cast request so a slow one can't land after a newer one.
  let castSeq = 0;
  async function castTo(item: MediaItem, d: CastDevice) {
    const my = ++castSeq;
    castLog(`LOAD requested for ${item.name} -> ${d.name} (sequence ${my})`);
    // This can be SLOW — for RAW/HEIC it generates a JPEG preview first. Two
    // quick presses of → could therefore finish out of order and leave the TV
    // on the earlier shot; the sequence check drops anything superseded.
    const path = await castablePath(item);
    if (my !== castSeq) {
      castLog(`LOAD abandoned before send (sequence ${my} was superseded)`);
      return;
    }
    const st = await cast.start(path, d);
    if (my !== castSeq) {
      castLog(`LOAD response ignored (sequence ${my} was superseded)`);
      return;
    }
    // Track by the LIBRARY path, not the (possibly cache-file) casted path, so
    // the UI names what the user is looking at.
    castStatus = {
      ...st,
      playingPath: item.path,
      playerState: item.kind === "video" ? "BUFFERING" : null,
      currentTime: item.kind === "video" ? 0 : null,
      duration: null,
    };
    castLog(`LOAD queued; backend connected=${st.connected}, playing=${st.playingPath ?? "pending"}`);
  }
  async function startCast(d: CastDevice) {
    if (!active) return;
    castDevice = d;
    try {
      castWantedPath = active.path;
      await castTo(active, d);
      castOpen = false;
    } catch (e) {
      castLog(`start failed for ${d.name}: ${e}`);
      if (castDevice?.id === d.id) castDevice = null;
      castWantedPath = null;
      activity.error("cast", `Cast failed (${e})`);
    }
  }
  async function stopCast() {
    castLog(`stop requested${castDevice ? ` for ${castDevice.name}` : ""}`);
    castDevice = null;
    castWantedPath = null;
    castSeq++; // abandon anything in flight
    try {
      castStatus = await cast.stop();
    } catch {
      castStatus = {
        connected: false,
        deviceName: null,
        playingPath: null,
        playerState: null,
        currentTime: null,
        duration: null,
      };
    }
    castOpen = false;
  }
  // ── cast follows the active item ──────────────────────────────────────────
  // While a session is live, browsing the library IS the remote control: the
  // TV shows whatever photo/video is active, photos and videos alike. Debounced
  // so holding an arrow key across 20 shots sends one LOAD, not 20.
  let castFollowTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const it = active;
    // `castDevice` is the user's live-session intent. Do not gate this on a
    // cached status snapshot: doing that once deadlocked the whole feature when
    // cast_start returned before its actor thread updated `connected`.
    if (!castDevice || !it) return;
    // Compare against what we last ASKED for, not against what the backend
    // reports as playing: the backend answer arrives one round-trip later, and
    // gating on it meant a re-render mid-flight could fire a second LOAD for
    // the same item.
    if (it.path === castWantedPath) return;
    clearTimeout(castFollowTimer);
    const d = castDevice;
    castFollowTimer = setTimeout(() => {
      // Re-check at fire time — the session may have ended mid-debounce.
      if (!castDevice) {
        castLog(`follow skipped for ${it.name}: session ended during debounce`);
        return;
      }
      castWantedPath = it.path;
      castLog(`follow sending ${it.name} -> ${d.name}`);
      castTo(it, d).catch((e) => {
        castLog(`follow failed for ${it.name}: ${e}`);
        castWantedPath = null; // let a later navigation retry
        activity.error("cast", `Cast failed (${e})`);
      });
    }, 350);
    return () => clearTimeout(castFollowTimer);
  });
  // ── the TV follows the laptop's transport ─────────────────────────────────
  // Loupe reports every settled playback change (play / pause / landed seek)
  // from the <video> element's own events, so this one hook covers the
  // transport bar, the keyboard, the controller and a scrub drag alike.
  //
  // Seeks are throttled hard on purpose. A held shuttle trigger lands a seek
  // every ~120 ms locally; the receiver would queue them and lag seconds
  // behind, so we send at most one every CAST_SEEK_EVERY_MS and always send a
  // trailing one so the TV settles on the frame you stopped at. Play/pause is
  // rare and goes through immediately.
  const CAST_SEEK_EVERY_MS = 450;
  let castSeekAt = 0;
  let castSeekTimer: ReturnType<typeof setTimeout> | undefined;
  async function ensureCastVideoTarget(): Promise<CastDevice | null> {
    const d = castDevice;
    const item = active;
    if (!d || !item || item.kind !== "video") return null;
    if (castWantedPath !== item.path) {
      clearTimeout(castFollowTimer);
      castWantedPath = item.path;
      castLog(`control loading ${item.name} before transport command`);
      try {
        await castTo(item, d);
      } catch (e) {
        castWantedPath = null;
        castLog(`control LOAD failed for ${item.name}: ${e}`);
        activity.error("cast", `Cast failed (${e})`);
        return null;
      }
    }
    return castDevice?.id === d.id ? d : null;
  }
  async function toggleCastPlayback() {
    const d = await ensureCastVideoTarget();
    if (!d) return;
    castLog(`TOGGLE -> ${d.name}`);
    await cast.toggle();
  }
  async function seekCastBy(delta: number) {
    const d = await ensureCastVideoTarget();
    if (!d) return;
    castLog(`SEEK ${delta > 0 ? "+" : ""}${delta}s -> ${d.name}`);
    await cast.seekBy(delta);
  }
  function onLoupeTransport(st: { kind: "play" | "pause" | "seek"; paused: boolean; time: number }) {
    // Local play/pause events are deliberately ignored during casting: the TV
    // is the playback authority. A timeline/scrub seek remains useful and is
    // sent as an absolute receiver position.
    if (st.kind !== "seek") return;
    // Only mirror when the TV is actually showing the clip we're scrubbing —
    // during the 350 ms follow debounce it is still on the previous item, and
    // seeking that one would be visible nonsense.
    if (!castDevice) return;
    if (!active || active.kind !== "video") {
      castLog("transport skipped: active item is not a video");
      return;
    }
    if (castWantedPath !== active.path) {
      castLog(`transport skipped: TV target has not followed ${active.name} yet`);
      return;
    }
    const now = performance.now();
    clearTimeout(castSeekTimer);
    if (now - castSeekAt >= CAST_SEEK_EVERY_MS) {
      castSeekAt = now;
      castLog(`SEEK -> ${castDevice.name} at ${st.time.toFixed(2)}s`);
      void cast.seek(st.time);
    } else {
      castSeekTimer = setTimeout(() => {
        castSeekAt = performance.now();
        if (castDevice) castLog(`SEEK (trailing) -> ${castDevice.name} at ${st.time.toFixed(2)}s`);
        void cast.seek(st.time);
      }, CAST_SEEK_EVERY_MS - (now - castSeekAt));
    }
  }

  // ── notice when the session actually dies ─────────────────────────────────
  // Nothing polled the backend, so a connection that dropped (TV off, network
  // blip, someone else casting to it) left the button saying "casting" forever
  // and every subsequent navigation quietly went nowhere. Poll while a session
  // is live and fold the session up honestly when it's gone.
  $effect(() => {
    // Poll whenever the user has an intended session, including while the last
    // status snapshot is false. That lets status self-heal instead of making
    // the poll depend on the very value it exists to refresh.
    if (!castDevice) return;
    const poll = setInterval(async () => {
      try {
        const st = await cast.status();
        castStatus = st;
        if (st.connected) return;
        castLog("backend reports the cast session ended");
        castDevice = null;
        castWantedPath = null;
        castSeq++;
        castStatus = {
          connected: false,
          deviceName: null,
          playingPath: null,
          playerState: null,
          currentTime: null,
          duration: null,
        };
        activity.error("cast", "Cast session ended");
      } catch {
        // A failed status call is not evidence the session is dead — leave it.
      }
    }, 1000);
    return () => clearInterval(poll);
  });
  let libInfo = $state<LibraryInfo | null>(null);
  // The Trash is a real, visible folder now (`<drive>\FoxCull Trash`), so it is
  // browsed like any other: full grid, thumbnails, size, sorting, playback. The
  // old modal that listed names and nothing else is gone. These rows only carry
  // the provenance the filesystem can't (where each file came from).
  let trashItems = $state<TrashItem[]>([]);
  // Inlined rather than using `samePath` — that helper is declared further down
  // and a $derived reads at declaration order.
  let inTrashFolder = $derived(
    !!libInfo &&
      !!currentDir &&
      currentDir.replace(/[\\/]+$/, "").toLowerCase() ===
        libInfo.recycle.replace(/[\\/]+$/, "").toLowerCase(),
  );
  let trashByName = $derived(
    new Map(trashItems.map((t) => [t.stored.toLowerCase(), t])),
  );
  /** The trash row for a media item, when we're browsing the Trash folder. */
  function trashRowFor(it: MediaItem): TrashItem | undefined {
    if (!inTrashFolder) return undefined;
    return trashByName.get(basename(it.path).toLowerCase());
  }
  /** Where "Back" goes when leaving the Trash: the folder, and the photo, it
   *  was opened from. Cleared by navigating anywhere else. */
  let trashReturn = $state<{ dir: string; dirs: string[]; selectPath: string | null } | null>(null);
  /** Files in the active drive's Trash: the sidebar entry's badge. */
  let trashCount = $state(0);
  /** The exclude rules as they were when the panel opened, to tell on close
   *  whether anything needs re-scanning. */
  let excludesBefore = "";
  /** Bumped when folders may have appeared or gone (a folder created, ↻, the
   *  exclude rules changed): every expanded tree node re-lists its children,
   *  keeping what's expanded. */
  let treeGen = $state(0);
  /** A folder the tree should scroll to and expand its way down to. */
  let revealPath = $state<string | null>(null);
  /** A system drive root that was open last session and deliberately NOT
   *  reopened at launch (see onMount). The welcome screen offers it back. */
  let resumeDir = $state<string | null>(null);
  /** Open "Merge videos" window: everything selected (photos too; the window
   *  flags what can't be merged rather than FoxCull dropping it silently). */
  // Merge and Edit are separate windows (2026-10-04): the library hands them
  // work through the backend (open_tool_window) and hears back through events.
  /** Video lengths (seconds) by path: the tile badge and the selection summary.
   *  Filled per folder from the per-drive cache (MP4/MOV headers, so cheap). */
  let durations = $state.raw<Record<string, number>>({}); // always replaced whole
  let durationsDir: string | null = null;
  let padHelpOpen = $state(false);
  let shortcutsOpen = $state(false);

  /** True while any toolbar popover/menu is open (they share light-dismiss). */
  function anyPopoverOpen(): boolean {
    return filtersOpen || arrangeOpen || clearOpen || castOpen || developOpen;
  }
  function closeAllPopovers() {
    filtersOpen = false;
    arrangeOpen = false;
    clearOpen = false;
    castOpen = false;
    developOpen = false;
  }
  // Light dismiss, the way every native menu works: pressing anywhere outside
  // an open popover (or its toggle) closes it. Toggles keep working because
  // their wrapping group is excluded from the dismissal test.
  function onGlobalPointerDown(e: PointerEvent) {
    if (!anyPopoverOpen()) return;
    const t = e.target as HTMLElement | null;
    if (t?.closest(".filtermenu, .arrangeMenu, .clearMenu, .castMenu, .arrange, .filterwrap, .clearWrap, .castWrap, .developWrap, .gear")) return;
    closeAllPopovers();
  }
  let treeCollapsed = $state(false);
  // Bumped by the tree's ↻ button to make expanded folders recount their badges.
  let countsGen = $state(0);
  let folderRefreshKey = $state(0);
  let gridComp = $state<{ scrollToIndex: (i: number, center?: boolean) => void; above: (i: number, dir: 1 | -1) => number } | null>(null);
  let loupeComp = $state<ReturnType<typeof Loupe> | null>(null);

  let holdRAF = 0;

  const basename = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;
  let openLabel = $derived(several ? `${openDirs.length} folders` : currentDir ? basename(currentDir) || currentDir : "");
  let viewMode = $derived(settings.s.viewMode as ViewMode);

  // Folder-grouped, human-numeric path order (IMG_2 < IMG_10, and each
  // subfolder's shots stay together instead of interleaving by bare filename —
  // that interleaving was the "random order" on recursive folder loads).
  /** The order "sort by type" puts them in. */
  const KIND_ORDER = ["image", "other", "raw", "video"];
  const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

  // Real capture timestamps (path → Unix secs), filled lazily after a folder
  // loads so folder-open stays instant. Falls back to file mtime until/unless a
  // file's EXIF/creation_time is known.
  // `.raw`: it is only ever replaced whole, and one tracked entry per photo made
  // every sort by date several times slower.
  let captureMap = $state.raw<Record<string, number>>({});
  const captureOf = (it: MediaItem) => captureMap[it.path] ?? it.mtime;

  // Grouping that needs real capture dates (the date-based sections); folder/type
  // group on the path/kind we already have, so they cost nothing extra.
  const DATE_GROUPS = new Set(["year", "month", "week", "day"]);
  const TYPE_ORDER: Record<string, number> = { image: 0, raw: 1, video: 2, other: 3 };
  const TYPE_LABEL: Record<string, string> = {
    image: "Photos",
    raw: "RAW",
    video: "Video",
    other: "Other",
  };
  const parentOf = (p: string) => p.replace(/[\\/][^\\/]*$/, "");
  const parentName = (p: string) => parentOf(p).split(/[\\/]/).filter(Boolean).pop() ?? "/";
  const samePath = (a: string, b: string) =>
    a.replace(/[\\/]+$/, "").toLowerCase() === b.replace(/[\\/]+$/, "").toLowerCase();
  const isUnder = (path: string, folder: string) => {
    const f = folder.replace(/[\\/]+$/, "").toLowerCase();
    const p = path.toLowerCase();
    return p.length > f.length && p.startsWith(f) && (p[f.length] === "\\" || p[f.length] === "/");
  };

  // ── events ────────────────────────────────────────────────────────────────
  // An event ("Monar trip", "Mum's birthday") is a virtual collection stored
  // as catalog metadata, deliberately NOT a folder: the same event spans any
  // number of directories, so the block it forms in the grid stays whole no
  // matter how the shots are filed on disk. An item may belong to several; the
  // FIRST one it joined is its primary and decides which block it sits in.
  const eventOf = (it: MediaItem) => it.events[0] ?? null;

  let eventByName = $derived(new Map(allEvents.map((e) => [e.name, e])));

  // ── the event rail ────────────────────────────────────────────────────────
  // Events do NOT reorder the grid. The timeline (month/week/year) stays the
  // spine, and an event paints as a continuous banner down the left of exactly
  // the rows its photos occupy — the way Google Photos surfaces an album inside
  // a date feed. Anything not in the event simply carries on in the same flow.
  //
  // This is why it can be a decoration rather than a grouping: a trip's shots
  // are contiguous in capture order anyway, so a run over the ALREADY-SORTED
  // view is the event. A stray photo in the middle (a screenshot, something
  // someone sent) just splits the run in two, which is honest — and moving it
  // out of the way is a cull decision, not something the grid should hide.
  type EventRun = { name: string; start: number; end: number };

  /** Rails only make sense along a time axis. Under name/size/type ordering the
   *  photos of one trip are scattered, so a "continuous" banner would be a lie —
   *  the toggle disables itself rather than drawing nonsense. */
  let eventRailPossible = $derived(
    settings.s.sortBy === "capture" ||
      settings.s.sortBy === "date" ||
      DATE_GROUPS.has(settings.s.groupBy) ||
      DATE_GROUPS.has(settings.s.subgroupBy),
  );
  let eventRailOn = $derived(settings.s.eventRail && eventRailPossible && viewMode === "grid");

  let eventRuns = $derived.by(() => {
    if (!eventRailOn) return [] as EventRun[];
    const runs: EventRun[] = [];
    let cur: EventRun | null = null;
    for (let i = 0; i < view.length; i++) {
      const name = eventOf(view[i]);
      if (cur && name === cur.name) {
        cur.end = i;
        continue;
      }
      if (cur) runs.push(cur);
      cur = name ? { name, start: i, end: i } : null;
    }
    if (cur) runs.push(cur);
    return runs;
  });

  // Section helpers for the grouped grid (folder · type · year · month · week
  // · day). Dates are read as UTC because that is how capture times are
  // stored: a photo's EXIF time is the camera's wall clock, saved as if it
  // were UTC. Week = calendar week-of-month (days 1–7 = Week 1, …).
  //
  // Videos are the exception. Their container time is REAL UTC, so a clip
  // shot at 8 pm in Seattle reads as 3 am the next day, and Day grouping put
  // a trip's evening videos under the wrong date. Phones and cameras write the
  // local wall clock into the file name (DJI_20260926201500, PXL_20260926_…,
  // VID_…, 20260926_201500), so for sectioning a video uses that when present.
  const NAME_TIME = /(?:^|[^0-9])((?:19|20)\d{2})(\d{2})(\d{2})[_-]?(\d{2})(\d{2})(\d{2})/;
  const wallCache = new Map<string, number>();
  function wallTime(it: MediaItem): number {
    if (it.kind !== "video") return captureOf(it);
    let t = wallCache.get(it.name);
    if (t === undefined) {
      const m = it.name.match(NAME_TIME);
      t = NaN;
      if (m) {
        const [y, mo, d, h, mi, se] = m.slice(1).map(Number);
        if (mo >= 1 && mo <= 12 && d >= 1 && d <= 31 && h < 24 && mi < 60 && se < 61) t = Date.UTC(y, mo - 1, d, h, mi, se) / 1000;
      }
      wallCache.set(it.name, t);
    }
    return Number.isNaN(t) ? captureOf(it) : t;
  }
  /** Names more than one folder in view has ("S23 Ultra" in 2022 and in 2023):
   *  a heading for those says the parent too. */
  let sameNamed = $derived.by(() => {
    const out = new Set<string>();
    if (settings.s.groupBy !== "folder" && settings.s.subgroupBy !== "folder") return out;
    const seen = new Map<string, string>();
    for (const it of items) {
      const dir = parentOf(it.path);
      const name = basename(dir);
      if ((seen.get(name) ?? dir) !== dir) out.add(name);
      seen.set(name, dir);
    }
    return out;
  });
  function sectionPartKey(it: MediaItem, g: typeof settings.s.groupBy): string {
    if (g === "folder") return parentOf(it.path);
    if (g === "type") return it.kind;
    if (g === "camera") return origins.camera(it.path);
    if (g === "none") return "";
    const d = new Date(wallTime(it) * 1000);
    if (g === "year") return `${d.getUTCFullYear()}`;
    const base = `${d.getUTCFullYear()}-${String(d.getUTCMonth()).padStart(2, "0")}`;
    if (g === "week") return `${base}-${Math.floor((d.getUTCDate() - 1) / 7)}`;
    if (g === "day") return `${base}-${String(d.getUTCDate()).padStart(2, "0")}`;
    return base; // month
  }
  // Made once: building a date formatter costs more than using it, and a folder
  // grouped by day needs one label per day.
  const dayInMonth = new Intl.DateTimeFormat(undefined, { weekday: "short", day: "numeric", timeZone: "UTC" });
  const fullDay = new Intl.DateTimeFormat(undefined, { weekday: "short", day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
  const dayThisYear = new Intl.DateTimeFormat(undefined, { weekday: "short", day: "numeric", month: "short", timeZone: "UTC" });
  const shortMonth = new Intl.DateTimeFormat(undefined, { month: "short", timeZone: "UTC" });
  const wholeMonth = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric", timeZone: "UTC" });
  function sectionPartLabel(it: MediaItem, g: typeof settings.s.groupBy): string {
    if (g === "folder") return sameNamed.has(parentName(it.path)) ? folderAndParent(parentOf(it.path)) : parentName(it.path);
    if (g === "type") return TYPE_LABEL[it.kind] ?? it.kind;
    if (g === "camera") return origins.camera(it.path) || "Camera not read yet";
    if (g === "none") return "";
    const d = new Date(wallTime(it) * 1000);
    if (g === "year") return `${d.getUTCFullYear()}`;
    if (g === "day") {
      // Shot times are wall-clock time kept as UTC, so "today" is worked out the same way.
      const now = new Date();
      const ago = Math.round((Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) - Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate())) / 86_400_000);
      if (ago === 0) return "Today";
      if (ago === 1) return "Yesterday";
      // Under a month/week parent the month is already said: "Fri 26".
      const parentHasMonth = settings.s.groupBy === "month" || settings.s.groupBy === "week";
      return parentHasMonth && settings.s.subgroupBy === "day"
        ? dayInMonth.format(d)
        : (d.getUTCFullYear() === now.getFullYear() ? dayThisYear : fullDay).format(d);
    }
    const mon = wholeMonth.format(d);
    if (g === "week") return `${mon} · Week ${Math.floor((d.getUTCDate() - 1) / 7) + 1}`;
    return mon;
  }

  // type → rating/label/flag/tag filters → sort, in one pass. Grouping by month
  // implies sorting by capture date (that's the order the sections need).
  let baseView = $derived.by(() => {
    // The Trash is its own mode: library filters, grouping and sort don't
    // apply there (a hidden rating filter would hide trashed files), and the
    // natural order is most recently deleted first, like every other Trash.
    if (inTrashFolder) {
      const at = (i: MediaItem) => trashByName.get(basename(i.path).toLowerCase())?.deleted_at ?? 0;
      return [...items].sort((a, b) => at(b) - at(a) || collator.compare(a.name, b.name));
    }
    let arr = items;
    const tf = settings.s.typeFilter;
    if (tf !== "all") arr = arr.filter((i) => i.kind === tf);
    if (minRating > 0) {
      if (ratingOp === "<=") arr = arr.filter((i) => i.rating <= minRating);
      else if (ratingOp === "=") arr = arr.filter((i) => i.rating === minRating);
      else arr = arr.filter((i) => i.rating >= minRating);
    }
    // Multi-select label OR: a colour match OR (labelNone && unlabeled).
    if (labelFilterActive)
      arr = arr.filter((i) => (i.label ? labelFilters.has(i.label) : labelNone));
    if (tagFilter) arr = arr.filter((i) => i.tags.includes(tagFilter!));
    if (eventFilter) arr = arr.filter((i) => i.events.includes(eventFilter!));
    if (flagFilter === "reject") arr = arr.filter((i) => i.flag === "reject");
    else if (flagFilter === "pick") arr = arr.filter((i) => i.flag === "pick");
    else if (flagFilter === "unflagged") arr = arr.filter((i) => !i.flag);
    arr = people.apply(origins.apply(moments.apply(arr)));

    const g = settings.s.groupBy;
    const hasGrouping = settings.s.groupBy !== "none" || settings.s.subgroupBy !== "none";
    const dir = settings.s.sortDir === "asc" ? 1 : -1;
    // Date groupings imply a capture-date order (that's the order their sections
    // need); folder/type keep their groups contiguous via a direction-independent
    // primary key, then order within each group by the chosen sort.
    const by = DATE_GROUPS.has(g) || DATE_GROUPS.has(settings.s.subgroupBy) ? "capture" : settings.s.sortBy;
    const cameraRank = by === "camera" ? new Map(origins.list.map((c, i) => [c.name, i])) : null;
    const sortValue = (it: MediaItem): number => {
      if (cameraRank) return cameraRank.get(origins.camera(it.path)) ?? cameraRank.size;
      // Wall-clock time, so a DJI video and the DJI photo shot a minute
      // later sort in shooting order (see wallTime).
      if (by === "capture") return wallTime(it);
      if (by === "date") return it.mtime;
      if (by === "size") return it.size;
      if (by === "type") return KIND_ORDER.indexOf(it.kind);
      return 0;
    };
    // Work each file's section and sort value out ONCE, then compare plain
    // numbers. Doing it inside the comparison meant a date and two strings built
    // for both files some thirty thousand times for a folder of 3,000.
    const sub = settings.s.subgroupBy !== g ? settings.s.subgroupBy : "none";
    const ranks = (keys: string[]) => new Map([...new Set(keys)].sort(collator.compare).map((key, i) => [key, i]));
    const outer = arr.map((it) => (hasGrouping ? sectionPartKey(it, g) : ""));
    const inner = arr.map((it) => (hasGrouping ? sectionPartKey(it, sub) : ""));
    const outerRank = ranks(outer);
    const innerRank = ranks(inner);
    // Dates follow the sort direction (newest first puts the newest day on top,
    // not just the newest photo of each day); folders and types stay A to Z.
    const od = DATE_GROUPS.has(g) ? dir : 1;
    const id = DATE_GROUPS.has(sub) ? dir : 1;
    return arr
      .map((it, i) => ({
        it,
        path: it.path,
        value: sortValue(it),
        outer: (outerRank.get(outer[i]) ?? 0) * od,
        inner: (innerRank.get(inner[i]) ?? 0) * id,
      }))
      .sort(
        (a, b) =>
          a.outer - b.outer ||
          a.inner - b.inner ||
          // "name" (and every tie) resolves to folder-grouped numeric path order.
          (a.value - b.value || collator.compare(a.path, b.path)) * dir,
      )
      .map((r) => r.it);
  });

  // Stacks (stack-view.svelte.ts): a folded one is one tile.
  stacks.source = () => ({ items: baseView, off: inTrashFolder });
  let view = $derived(stacks.view);

  // Grouped grid sections over the sorted view. Group + subgroup render as true
  // nested headers: the parent carries a total count, the child owns the cells.
  let sections = $derived.by(() => {
    const out: (GridSection & { videos: number })[] = [];
    const primaryBy = settings.s.groupBy !== "none" ? settings.s.groupBy : settings.s.subgroupBy;
    const subBy =
      settings.s.groupBy !== "none" && settings.s.subgroupBy !== "none" && settings.s.subgroupBy !== settings.s.groupBy
        ? settings.s.subgroupBy
        : "none";
    let primaryKey = "";
    let subKey = "";
    let primary: (typeof out)[number] | null = null;
    let leaf: (typeof out)[number] | null = null;
    // The timeline's marks: years, or months when it is all one year.
    const dated = DATE_GROUPS.has(primaryBy) && view.length > 0;
    const yearOf = (it: MediaItem) => new Date(wallTime(it) * 1000).getUTCFullYear();
    const manyYears = dated && yearOf(view[0]) !== yearOf(view[view.length - 1]);
    const size = (g: typeof settings.s.groupBy) => (g === "day" ? "day" : "title") as "day" | "title";
    for (const it of view) {
      const stack = stacks.of(it.path);
      const anchor = stack?.items[0] ?? it;
      // Headings count files; a folded stack is one tile with several.
      const files = stack && stacks.folded(stack) ? stack.items : [it];
      const clips = files.reduce((n, f) => n + (f.kind === "video" ? 1 : 0), 0);
      const pk = sectionPartKey(anchor, primaryBy);
      if (pk !== primaryKey) {
        primary = {
          label: sectionPartLabel(anchor, primaryBy) || "All media",
          count: 0,
          videos: 0,
          level: 1,
          cellCount: 0,
          size: size(primaryBy),
          tick: dated ? (manyYears ? `${yearOf(anchor)}` : shortMonth.format(new Date(wallTime(anchor) * 1000))) : undefined,
        };
        out.push(primary);
        primaryKey = pk;
        subKey = "";
        leaf = null;
      }
      if (subBy !== "none") {
        const sk = sectionPartKey(anchor, subBy);
        if (sk !== subKey) {
          leaf = { label: sectionPartLabel(anchor, subBy) || "Other", count: 0, videos: 0, level: 2, cellCount: 0, size: "day" };
          out.push(leaf);
          subKey = sk;
        }
        if (primary) {
          primary.count += files.length;
          primary.videos += clips;
        }
        if (leaf) {
          leaf.count += files.length;
          leaf.cellCount = (leaf.cellCount ?? 0) + 1;
        }
      } else if (primary) {
        primary.count += files.length;
        primary.videos += clips;
        primary.cellCount = (primary.cellCount ?? 0) + 1;
      }
    }
    // Large headings say what's in them; a day just says how many.
    const say = (n: number, one: string) => `${n.toLocaleString()} ${one}${n === 1 ? "" : "s"}`;
    for (const s of out) {
      if (s.size !== "title") continue;
      const photos = s.count - s.videos;
      s.note = [photos && say(photos, "photo"), s.videos && say(s.videos, "video")].filter(Boolean).join(" · ");
    }
    return out;
  });
  let grouped = $derived((settings.s.groupBy !== "none" || settings.s.subgroupBy !== "none") && viewMode === "grid" && !inTrashFolder);

  let active = $derived(view.length ? view[Math.min(activeIndex, view.length - 1)] : null);
  /** Selected, itself or as the folded stack it stands for. */
  const chosen = (it: MediaItem) => isPicked(it, selected, stacks.filesOf);
  /** The files every action means: marks, tags, events, moving, deleting, Edit,
   *  exporting. What shows as selected right now (place.ts), and a folded stack is
   *  all its files, but not the clips made of its video (`stacks.expand`). None while
   *  another folder is being opened: the list is still the old one then, and the
   *  catalog already the new one's. */
  let actionTargets = $derived.by(() => {
    if (loading) return [];
    const tiles = aimedAt(view, { at: activeIndex, picked: selected, anchor: null }, stacks.filesOf);
    if (tiles.length < 2) return stacks.expand(tiles);
    const on = new Set(tiles.map((i) => i.path));
    return stacks.expand(items.filter((i) => on.has(i.path)));
  });
  let allTargetsRejected = $derived(actionTargets.length > 0 && actionTargets.every((i) => i.flag === "reject"));
  // "?" entries are excluded from the counts that drive the delete sweep — a
  // rejected mark on a file that is already gone is not something to dispose of.
  // Counted in groups: this runs on every pick and reject.
  let tallyParts = $derived(tallies(items, openDirs, settings.s.includeSub));
  let tally = $derived(sum(tallyParts));
  let rejectedCount = $derived(tally.reject);
  let pickCount = $derived(tally.pick);
  let undecidedCount = $derived(tally.undecided);
  /** Catalog entries in this folder view whose file was not found. */
  let missingInView = $derived(tally.missing);
  let stripCell = $derived(Math.max(64, settings.s.filmstripSize - 24));
  // Thumbnail decode sizes, matched to how big the cells are actually drawn.
  // A photo in its own shape is wider than the square it used to sit in.
  let gridThumbTier = $derived(thumbTier(settings.s.gridSize * (settings.s.tileShape === "square" ? 1 : 1.5), display.dpr));
  let stripThumbTier = $derived(thumbTier(stripCell, display.dpr));

  // The window's screen changed (or was measured for the first time): that
  // screen's own sidebar, strip and tile sizes come back.
  $effect(() => {
    const key = display.screen;
    const width = display.screenW;
    if (settings.ready) untrack(() => settings.useScreen(key, width));
  });

  // ── your place, and what is selected (place.ts) ─────────────────────────
  // The list changes under you: you stay on your photo, or on the next that is
  // left, and what leaves the list is no longer selected.
  const place = new Place<MediaItem>(stacks.filesOf);
  const choice = (): Choice => ({ at: activeIndex, picked: selected, anchor: selectionAnchor });
  function setChoice(c: Choice) {
    // A menu says how many files it is about.
    if (menu && c.picked.size < selected.size) menu = null;
    activeIndex = c.at;
    selected = c.picked;
    selectionAnchor = c.anchor;
  }
  /** Every click and key that chooses something ends here. */
  function choose(c: Choice) {
    setChoice(c);
    place.chose(c, view);
    rememberActive();
  }
  $effect.pre(() => {
    const now = view;
    const reviewing = flagFilter !== "all";
    untrack(() => {
      const { choice: c, show } = place.changed(choice(), now, reviewing);
      setChoice(c);
      if (show) requestAnimationFrame(scrollActive);
    });
  });

  onMount(() => people.start());
  onMount(async () => {
    // Dev-only WebCodecs feasibility probe (inert without VITE_SCRUB_PROBE).
    if (import.meta.env.DEV) {
      import("$lib/scrub-probe").then((m) => m.maybeRunScrubProbe());
    }
    await settings.init();
    // Before anything lists a folder: the exclude rules decide what the tree,
    // the scan and the badges may enter.
    await api.setScanExcludes($state.snapshot(settings.s.scanExcludes));
    // One unauthenticated GitHub call per app run, so the gear can show a dot
    // when a newer build exists. Failures are silent on purpose - being offline
    // is not news, and a settings button that shouts because GitHub was
    // unreachable trains you to ignore it.
    void primeUpdateCheck();
    try {
      drives = await api.listDrives();
    } catch {
      drives = [];
    }
    try {
      libInfo = await api.libraryInfo();
    } catch {
      /* */
    }
    // The Merge and Edit windows work in the background; the library's
    // progress panel is where their jobs show. A merge there gets Pause /
    // Resume and a way back to its window (which may have been closed).
    activity.addActions((j) => {
      if (j.id !== "merge") return [];
      return [{ label: "Show merge window", run: () => void api.openToolWindow("merge", { type: "show" }) }];
    });
    activity.always("merge", () => void api.mergeAgain().catch(() => {})); // its job says what went wrong
    activity.report = (w) => void api.workRunning(w);
    driveWatch.start();
    driveWatch.onback = () => {
      // The catalog was open on a drive that went: it has to be opened again.
      void api.catalogTrouble("the drive was away").finally(() => currentDir && void openFolder(currentDir));
    };
    activity.addActions((j) => (j.id === "edit-export" ? [{ label: "Show Edit window", run: () => void api.openToolWindow("edit") }] : []));
    activity.addActions((j) => (j.id === "reel-export" ? [{ label: "Show Reel window", run: () => void api.openToolWindow("reel") }] : []));
    // A merge, export or saved frame landed: it joins the list if it's in this
    // folder. Whoever is culling meanwhile stays where they are.
    void api
      .onMediaOutput((path) => {
        if (!currentDir) return;
        const dir = parentOf(path);
        if (shownIn(openDirs, dir, settings.s.includeSub)) void refreshAfterMediaOutput();
        else countsGen++;
      })
      .catch(() => {});
    void api.onClipMade((path) => void showClip(path)).catch(() => {});
    openFilm.listen();
    // "Show in library" from the Merge/Reel window: select that clip, opening
    // its folder if it isn't in view.
    void api
      .onLibraryReveal(async (path) => {
        let idx = displayIndexForPath(path);
        if (idx < 0) {
          await openFolder(parentOf(path), { selectPath: path });
          idx = displayIndexForPath(path);
        }
        if (idx >= 0) {
          setActiveTo(idx);
          setTimeout(scrollActive, 60);
        } else {
          showUndoToast(`${basename(path)} is hidden by the filters. Clear them to see it`);
        }
      })
      .catch(() => {});
    // Closing with work running: finish it first, or stop. The backend ends
    // ffmpeg and removes what is half written.
    void api
      .onConfirmQuit(() => {
        const running = activity.foreground.map((j) => j.label.split(" → ")[0]);
        openAsk({
          title: "FoxCull is still working",
          body:
            (running.length ? `${running.join("\n")}\n\n` : "") +
            "It can finish out of your way and close by itself. If you stop it, what is done stays and nothing half finished is left.",
          confirmLabel: "Finish first, then close",
          onconfirm: () => closeLater.start(),
          other: { label: "Stop and close", run: () => void saveThenQuit() },
        });
      })
      .catch(() => {});
    void api.onSaveFirst(() => void saveThenQuit()).catch(() => {});
    // The same for an update: its installer closes FoxCull.
    void api
      .onConfirmInstall((working) => {
        const go = () => finishInstall(true);
        if (!working) return void saveThenQuit(go);
        const running = activity.foreground.map((j) => j.label.split(" → ")[0]);
        openAsk({
          title: "The update is ready, but FoxCull is still working",
          body:
            (running.length ? `${running.join("\n")}\n\n` : "") +
            "It can finish out of your way and install the update afterwards. If you stop it, what is done stays and nothing half finished is left.",
          confirmLabel: "Finish first, then install",
          onconfirm: () =>
            closeLater.start(async () => {
              await finishInstall(false);
              if (install.error) await api.lookAtMe();
            }),
          other: { label: "Stop and install", run: () => void saveThenQuit(go) },
        });
      })
      .catch(() => {});
    // Reopen the last folder AND land on the last photo we were looking at —
    // unless it was a whole system drive (C:\ or the Mac's startup disk). That
    // is the one folder whose scan costs minutes, so it is never re-run
    // silently at launch; the welcome screen offers it back instead.
    if (settings.s.lastDir && (await api.isSystemRoot(settings.s.lastDir))) {
      resumeDir = settings.s.lastDir;
    } else if (settings.s.lastDir) {
      await openFolder(settings.s.lastDir, { selectPath: settings.s.lastActivePath, dirs: settings.s.lastDirs?.length ? [...settings.s.lastDirs] : undefined });
      // Then verify the catalog still matches the disk. Deliberately AFTER the
      // folder is on screen — the user should never wait on it to start work,
      // and the pass is cheap unless something actually moved. Silent when
      // everything resolves; it only speaks up if files are unaccounted for.
      if (settings.s.scanOnLaunch) void runCatalogScan();
    }
  });

  // Closing waits for marks and edits that are still being saved (tool_windows.rs
  // holds the window): a few seconds at most, then it asks.
  const SAVE_FIRST_MS = 4000;
  let unsaved = $derived(saves.waiting || develop.dirty);
  let toldUnsaved = false;
  function tellUnsaved(on: boolean) {
    if (on !== toldUnsaved) void api.unsaved(on).catch(() => {});
    toldUnsaved = on;
  }
  saves.leaves = () => tellUnsaved(true);
  $effect(() => {
    if (unsaved) return tellUnsaved(true);
    // (Not after each mark: culling sets one every second.)
    const t = setTimeout(() => tellUnsaved(false), 300);
    return () => clearTimeout(t);
  });
  let quitting = false;
  async function saveThenQuit(go: () => Promise<unknown> = api.quitApp) {
    if (quitting) return;
    quitting = true;
    develop.save();
    const saved = await Promise.race([saves.settled().then(() => true), new Promise<boolean>((r) => setTimeout(() => r(false), SAVE_FIRST_MS))]);
    quitting = false;
    if (saved && !saves.trouble) return void go().catch(() => {});
    openAsk({
      title: "Close without saving?",
      body: saved
        ? `Your last changes couldn't be saved: ${saves.trouble?.why}. If you close now, they are lost.`
        : "Your last changes aren't saved yet: another program is using the catalog, or its drive is slow. If you close now, they are lost.",
      confirmLabel: "Try again",
      onconfirm: async () => {
        await saves.tryAgain();
        await saveThenQuit(go);
      },
      other: { label: "Close without saving", run: () => void go().catch(() => {}) },
    });
  }

  // Heartbeat: log heap + loader caches every 20s so the logfile shows whether
  // memory climbs while scrolling a folder (not just across switches). In an
  // $effect (not the async onMount) so the interval is cleaned up correctly.
  $effect(() => {
    const beat = setInterval(() => {
      if (currentDir) logMem(`tick ${basename(currentDir)}`);
    }, 20000);
    return () => clearInterval(beat);
  });

  // ── Compositor (paint) liveness ────────────────────────────────────────────
  // The heartbeat above proves only that the JS TIMER queue still runs, NOT that
  // WebView2 is still presenting frames, and the two diverge in a compositor
  // stall: the screen frozen, input dead, timers firing. So ask for one frame
  // every two seconds and note how long it takes. (This was a frame loop that
  // never stopped, which kept the graphics chip awake all day to watch it.)
  let paintProbes = 0;
  $effect(() => {
    let asked = 0;
    const probe = setInterval(() => {
      if (asked || document.hidden) return;
      asked = performance.now();
      requestAnimationFrame(() => {
        const gap = performance.now() - asked;
        asked = 0;
        paintProbes++;
        if (gap > 1500) void api.logNote(`PAINT-RESUME gap=${Math.round(gap)}ms`);
      });
    }, 2000);
    return () => clearInterval(probe);
  });

  /** The volume a path is on, by the backend's rule (`drive_root`): what
   *  decides which catalog a file belongs to. Not `rootForDir`, which can
   *  answer the Home folder; Home is on the boot volume's catalog. */
  function driveRootOf(path: string): string {
    const win = path.match(/^[A-Za-z]:[\\/]/);
    if (win) return win[0];
    const vol = path.match(/^\/Volumes\/[^/]+/);
    return vol ? vol[0] : "/";
  }

  function rootForDir(dir: string): string {
    // The MOST specific drive that contains `dir`. On macOS the list holds `/`
    // before `/Volumes/SD_Card`, and every path starts with `/` — taking the
    // first match sent every external drive's catalog and thumbnail cache to
    // the Mac's own disk instead of the drive itself.
    const lower = dir.toLowerCase();
    const d = drives
      .filter((dr) => {
        const root = dr.path.toLowerCase();
        return lower === root || lower.startsWith(/[\\/]$/.test(root) ? root : root + (root.includes("\\") ? "\\" : "/"));
      })
      .sort((a, b) => b.path.length - a.path.length)[0];
    if (d) return d.path;
    const m = dir.match(/^[A-Za-z]:[\\/]/);
    return m ? m[0] : dir;
  }

  async function refreshTags() {
    try {
      allTags = await api.listTags();
    } catch {
      allTags = [];
    }
  }

  // Diagnostic memory probe → the on-disk logfile (UI MEM …). Lets us confirm the
  // JS heap + loader caches stay FLAT across folder switches instead of climbing
  // (the signature of the old "progressively worse" leak). `performance.memory`
  // is the renderer JS heap; watch msedgewebview2.exe in Task Manager for the
  // decoded-image memory, which Chromium manages off-heap.
  function logMem(tag: string) {
    try {
      const mem = (performance as unknown as { memory?: { usedJSHeapSize: number; jsHeapSizeLimit: number } })
        .memory;
      const s = loaderStats();
      const heap = mem
        ? `heapMB=${Math.round(mem.usedJSHeapSize / 1048576)}/${Math.round(mem.jsHeapSizeLimit / 1048576)}`
        : "heap=n/a";
      api.logEvent(
        `MEM ${tag} ${heap} memo=${s.memo} loupe=${s.loupe} pending=${s.pending} queue=${s.queue}/${s.queueStorage} inflight=${s.inflight}/${s.heavyInflight} paints=${paintProbes}`,
      );
    } catch {
      /* diagnostics only — never throw */
    }
  }

  // Recompute the left-pane folder counts (they're cached and never auto-stale,
  // so this is the manual "I added/removed files" refresh).
  let recounting = $state(false);
  async function refreshCounts() {
    if (recounting) return;
    recounting = true;
    const dir = currentDir;
    try {
      // Re-enumerate physical drives first, so a just-plugged-in USB/SSD shows up
      // in the sidebar on manual refresh (there's no OS mount-event listener, so
      // this button is the discovery path). Never let a listing hiccup wipe the
      // tree — keep the previous list if the call fails or returns nothing.
      try {
        const found = await api.listDrives();
        if (found.length) drives = found;
      } catch {
        /* keep existing drives */
      }
      await api.clearFolderCounts();
      countsGen++;
      treeGen++; // ↻ also picks up folders made or removed outside FoxCull
      if (dir) {
        await openFolder(dir);
      }
    } finally {
      // Brief spin so the click feels acknowledged even when it's instant.
      setTimeout(() => (recounting = false), 400);
    }
  }

  /** Bumped by every folder open. A scan of a huge tree (a whole drive root)
   *  can take minutes, so the user must be free to click elsewhere meanwhile —
   *  the backend abandons the superseded walk, and this guard makes sure a late
   *  reply from it can never overwrite the folder they actually landed on. */
  let openGen = 0;
  /** The folders the list on screen was read from, and a photo asked for by a read
   *  that hasn't come back yet. */
  let listed: string[] = [];
  let askedFor: { of: string; path: string } | null = null;
  /** Drives are changed one after the other: of two folders clicked quickly, the
   *  first one's catalog could be opened last, under the second one's photos. */
  let driveTurn: Promise<unknown> = Promise.resolve();
  function toDrive(root: string, wanted: () => boolean): Promise<boolean> {
    const mine = driveTurn.then(async () => {
      if (!wanted()) return false;
      if (libInfo && !samePath(root, libInfo.root)) {
        // What was just changed belongs to the drive being left.
        develop.save();
        await tick();
        await saves.settled();
        if (!wanted()) return false;
      }
      libInfo = await api.setLibraryRoot(root);
      return wanted();
    });
    driveTurn = mine.catch(() => {});
    return mine;
  }
  async function openFolder(
    dir: string,
    opts: { selectPath?: string | null; dirs?: string[] } = {},
  ) {
    const gen = ++openGen;
    // Asking for the open folder again reads all the open ones again.
    const dirs = opts.dirs ?? (several && currentDir && samePath(dir, currentDir) ? openDirs : [dir]);
    // The list on screen again: after a job, a delete, a refresh, a catalog check. It
    // stays, with your place and what is selected, until the new one is there.
    const key = dirs.join("\n");
    const same = key === listed.join("\n");
    // A folder added to the open ones: what's known about the others still holds.
    const keep = same || dirs.some((d) => listed.some((o) => samePath(o, d)));
    const here = active?.path;
    if (opts.selectPath && !(same && opts.selectPath === here)) askedFor = { of: key, path: opts.selectPath };
    else if (askedFor?.of !== key) askedFor = null;
    if (!keep) durations = {};
    if (!libInfo || dir.replace(/[\\/]+$/, "").toLowerCase() !== libInfo.recycle.replace(/[\\/]+$/, "").toLowerCase()) trashReturn = null;
    durationsDir = null;
    currentDir = dir;
    openDirs = dirs;
    resumeDir = null;
    if (!same) {
      loading = true;
      menu = null; // it is about the photos that are going
      resetThumbs(); // on a re-read the queue is still about what's on screen
    }
    capturesDir = null; // look again: files may have come or gone
    const marked = same ? saves.hear() : null;
    try {
      if (!(await toDrive(rootForDir(dir), () => gen === openGen))) return;
      openFailed = null;
      const [found, takesFiles] = await Promise.all([
        api.listFolderMedia(dir, settings.s.includeSub, several ? dirs.filter((d) => d !== dir) : undefined),
        api.folderWritable(dir).catch(() => false),
      ]);
      if (gen !== openGen) return; // superseded — the newer open owns the view
      if (marked) bringUpToDate(found, marked.news);
      // With the new list, not before it: clearing the dates first sorted the
      // folder being left all over again. A re-read (after a delete) keeps them,
      // or everything would fall back to file dates until they came in again.
      if (!keep) captureMap = {};
      items = found;
      listed = dirs;
      writable = takesFiles;
      stacks.open(found, keep);
      void origins.open(scopeDir, found, keep);
      void people.open(dirs, found, keep);
      folderRefreshKey++;
    } catch (e) {
      if (gen !== openGen) return;
      items = [];
      listed = [];
      folderRefreshKey++;
      openFailed = String(e);
      console.error(e);
    } finally {
      marked?.stop();
    }
    // Land on the requested photo (restore on launch); after a re-read on the photo
    // you were on, or the next one left, with what is still there of a selection;
    // else at the top. (No `await` since the list came: a key
    // pressed in between would have gone to whatever photo had that number.)
    setChoice(place.opened(choice(), view, { again: same, path: askedFor?.path, reviewing: flagFilter !== "all" }));
    askedFor = null;
    loading = false;
    settings.set({ lastDir: dir, lastDirs: several ? [...dirs] : [] });
    // Let the grid mount, then bring the restored/next photo into view. Not after a
    // re-read that left you where you were: you may be looking somewhere else.
    if (!same || active?.path !== here) setTimeout(scrollActive, 80);
    // Warm thumbnails in the order they're shown (top-down), but only after the
    // visible cells have had a head start — the on-screen lazy loads grab the
    // disk first, then the warmer trickles the rest in. Guard against a folder
    // switch landing during the delay.
    // Folder-open warming is images-only and capped at 600 on the backend, so
    // send only the first 600 image paths — not thousands of paths (mostly
    // videos it discards) serialized over IPC on every folder open.
    const order = baseView.filter((i) => i.kind === "image" && !i.missing).slice(0, 600).map((i) => i.path);
    const tier = gridThumbTier;
    setTimeout(() => {
      if (gen === openGen) api.warmThumbnails(order, tier);
    }, 500);
    logMem(`open ${openLabel} n=${items.length}`);
    refreshTags();
    refreshEvents();
    // Index real capture dates in the background — only when a date-driven view
    // needs them (sort-by-capture or month grouping). Cached after the first pass.
    maybeFetchCaptures();
    void fetchDurations();
    shapesFor = ""; // a re-read may have brought new files
    void fetchShapes();
  }

  /** What was marked while the folder was being read is newer than what was read.
   *  The photo you are on stays the same object, or the player would open it anew. */
  function bringUpToDate(found: MediaItem[], news: Change[]) {
    const byPath = new Map(news.map((s) => [s.path, null as MediaItem | null]));
    let here = -1;
    found.forEach((f, i) => {
      if (byPath.has(f.path)) byPath.set(f.path, f);
      if (f.path === active?.path) here = i;
    });
    for (const { path, field, value } of news) {
      const f = byPath.get(path);
      if (!f || field === "develop" || field === "cover") continue;
      Object.assign(f, { [field === "segments" ? "ranges" : field]: value });
    }
    const [now, was] = [found[here], active];
    if (now && was && now.mtime === was.mtime && now.size === was.size && !now.missing && !was.missing) found[here] = Object.assign(was, now);
  }

  /** The folder Shift+click counts from. */
  let folderAnchor: string | null = null;
  /** A click in the sidebar: that folder, or with Ctrl (⌘) one more or one
   *  fewer, or with Shift everything from the last one to this one. */
  function pickFolder(path: string, e?: MouseEvent) {
    const add = !!e && (e.ctrlKey || e.metaKey);
    const range = !!e?.shiftKey;
    if (!currentDir || inTrashFolder || !(add || range)) {
      folderAnchor = path;
      void openFolder(path, { dirs: [path] });
      return;
    }
    if (!samePath(rootForDir(path), rootForDir(currentDir))) {
      showUndoToast("Folders from two drives can't be open together: each drive keeps its own ratings");
      return;
    }
    let dirs: string[];
    if (range) {
      const root = rootForDir(path);
      const rows = [...document.querySelectorAll<HTMLElement>(".tree [data-folder]")].map((el) => el.dataset.folder!).filter((r) => samePath(rootForDir(r), root));
      dirs = folderRange(rows, folderAnchor ?? currentDir, path, settings.s.includeSub);
      if (add) dirs = [...openDirs, ...dirs.filter((d) => !openDirs.some((o) => samePath(o, d)))];
    } else {
      dirs = toggleFolder(openDirs, path);
      folderAnchor = path;
    }
    openFolders(dirs, path);
  }
  /** Open these as one list, staying on the photo you were on if it's there. */
  function openFolders(dirs: string[], lead: string) {
    if (dirs.join("\n") === openKey) return;
    const dir = dirs.find((d) => samePath(d, lead)) ?? dirs[dirs.length - 1];
    void openFolder(dir, { dirs, selectPath: active?.path ?? null });
  }
  /** "2023 / S23 Ultra": enough to tell two folders of one name apart. */
  const folderAndParent = (p: string) => p.split(/[\\/]/).filter(Boolean).slice(-2).join(" / ");
  function openFoldersMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: r.left,
      y: r.bottom + 4,
      entries: [
        { header: "Shown together" },
        ...openDirs.map((d): MenuEntry => ({ label: `Leave out ${folderAndParent(d)}`, icon: "✕", action: () => openFolders(toggleFolder(openDirs, d), "") })),
        { separator: true },
        ...openDirs.slice(0, 12).map((d): MenuEntry => ({ label: `Only ${folderAndParent(d)}`, icon: "📁", action: () => pickFolder(d) })),
      ],
    };
  }

  /** Lengths of the folder's videos, in batches so a big folder's badges and
   *  the selection total fill in progressively rather than all at the end. */
  async function fetchDurations() {
    const [dir, key] = [scopeDir, openKey];
    if (durationsDir === key) return;
    durationsDir = key;
    const vids = items.filter((i) => i.kind === "video" && !i.missing && !(i.path in durations)).map((i) => i.path);
    for (let k = 0; k < vids.length; k += 64) {
      if (openKey !== key) return;
      try {
        const res = await api.videoDurations(dir, vids.slice(k, k + 64));
        if (openKey !== key) return;
        const next = { ...durations };
        for (const r of res) next[r.path] = r.duration;
        durations = next;
      } catch {
        durationsDir = null; // let a later open retry
        return;
      }
    }
  }

  // ── each photo's shape ────────────────────────────────────────────────────
  // Width over height as displayed. The ones seen before come at once from the
  // catalog; the rest are read from the files' headers in the order they are on
  // screen, and the grid settles around the photo you're looking at.
  let shapes = $state.raw<Record<string, number>>({});
  let shapesFor = "";
  async function fetchShapes() {
    const [dir, key] = [scopeDir, openKey];
    if (shapesFor === key || settings.s.tileShape === "square") return;
    shapesFor = key;
    const add = (rows: { path: string; w: number; h: number }[]) => {
      if (!rows.length) return;
      const next = { ...shapes };
      for (const r of rows) next[r.path] = r.w / r.h;
      shapes = next;
    };
    const stale = () => shapesFor !== key || openKey !== key;
    try {
      const all = view.map((it) => it.path);
      const known = new Set(all);
      for (const it of items) if (!known.has(it.path)) all.push(it.path);
      add(await api.mediaShapes(dir, all, true));
      const todo = all.filter((p) => !(p in shapes));
      for (let k = 0; k < todo.length && !stale(); k += k ? 240 : 80) add(await api.mediaShapes(dir, todo.slice(k, k + (k ? 240 : 80)), false));
    } catch {
      if (shapesFor === key) shapesFor = ""; // let a later open retry
    }
  }
  $effect(() => {
    // Switched over from squares: this folder's shapes were never asked for.
    if (settings.s.tileShape !== "square") untrack(() => currentDir && items.length && void fetchShapes());
  });
  // A long panorama or a tall screenshot keeps to these and shows whole, with
  // a margin: one photo must not take a line of its own.
  let aspectOf = $derived.by(() => {
    if (settings.s.tileShape === "square") return null;
    return new Map(baseView.map((it) => [it, Math.min(3.2, Math.max(0.5, shapes[it.path] ?? (it.kind === "video" ? 16 / 9 : it.kind === "raw" ? 1.5 : 4 / 3)))]));
  });
  let aspects = $derived(aspectOf && view.map((it) => aspectOf!.get(it) ?? 1.5));

  // The tick beside a heading. One selected photo is just the one you're on.
  const selectedIn = (start: number, n: number) => {
    if (selected.size < 2) return 0;
    let c = 0;
    for (let i = start; i < start + n; i++) if (view[i] && chosen(view[i])) c++;
    return c;
  };
  function selectSection(start: number, n: number, on: boolean) {
    choose(section(view, choice(), start, n, on, stacks.filesOf));
  }

  /** 83.4 → "1:23"; 3723 → "1:02:03". */
  function fmtDur(sec: number): string {
    const s = Math.round(sec);
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const ss = String(s % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
  }
  const fmtBytes = (b: number) =>
    b >= 1e12 ? `${(b / 1e12).toFixed(1)} TB` : b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : b >= 1e6 ? `${Math.round(b / 1e6)} MB` : `${Math.max(1, Math.round(b / 1e3))} KB`;

  /** The status line for a multi-selection: count, video length, size. Like a
   *  spreadsheet's status bar, so a batch of Osmo clips can be sized up before
   *  merging or moving it. */
  let selectionSummary = $derived.by(() => {
    if (selected.size < 2 || !actionTargets.length) return null;
    let videos = 0;
    let secs = 0;
    let unknown = 0;
    let others = 0;
    let bytes = 0;
    const piles = new Set<Shown>();
    for (const it of actionTargets) {
      const s = stacks.of(it.path);
      if (s && stacks.folded(s)) piles.add(s);
      bytes += it.size;
      if (it.kind === "video") {
        videos++;
        const d = durations[it.path];
        if (d == null) unknown++;
        else secs += d;
      } else others++;
    }
    const parts: string[] = [];
    if (videos) parts.push(`${videos} video${videos === 1 ? "" : "s"} · ${unknown ? "≥ " : ""}${fmtDur(secs)}`);
    if (others) parts.push(`${others} photo${others === 1 ? "" : "s"}`);
    parts.push(fmtBytes(bytes));
    const n = actionTargets.length;
    return { count: n, name: `${n} files selected`, text: [...(piles.size ? [`${piles.size} stack${piles.size === 1 ? "" : "s"}`] : []), ...parts].join(" · ") };
  });

  function openMerge() {
    const ts = ownFiles(targets()).filter((i) => !i.missing);
    const vids = ts.filter((i) => i.kind === "video");
    if (vids.length < 2 || !currentDir) return;
    const first = vids[0].path;
    const sourceDir = first.slice(0, Math.max(first.lastIndexOf("/"), first.lastIndexOf("\\"))) || currentDir;
    // One merge at a time: while one runs, the window shows it (and says
    // the new selection has to wait) instead of throwing it away.
    void api
      .openToolWindow("merge", { type: "review", items: $state.snapshot(ts), sourceDir })
      .catch((e) => openAsk({ title: "Couldn't open the Merge window", body: String(e) }));
  }

  /** Whether the current view depends on real capture dates. */
  // Event blocks ordered by date need real capture times too — an event's rank
  // is its earliest shot, and mtime would rank a re-copied folder wrongly.
  let needCaptures = $derived(DATE_GROUPS.has(settings.s.groupBy) || DATE_GROUPS.has(settings.s.subgroupBy) || settings.s.sortBy === "capture");

  let capturesDir: string | null = null;
  async function fetchCaptures(paths: string[]) {
    if (!paths.length) return;
    const key = openKey;
    capturesDir = key;
    try {
      const res = await api.captureDates(scopeDir, paths);
      if (openKey !== key) return;
      const m: Record<string, number> = {};
      let news = false;
      for (const r of res) {
        m[r.path] = r.captured;
        news ||= captureMap[r.path] !== r.captured;
      }
      if (news) captureMap = m; // else the order on screen is already right
    } catch {
      capturesDir = null; // allow a retry
    }
  }
  function maybeFetchCaptures() {
    if (!currentDir || !needCaptures) return;
    if (capturesDir === openKey) return; // already fetched for this folder
    fetchCaptures(items.map((i) => i.path));
  }

  async function openFolderPicker() {
    const picked = await api.pickFolder();
    if (picked) {
      if (!drives.length) {
        try {
          drives = await api.listDrives();
        } catch {
          /* */
        }
      }
      openFolder(picked);
    }
  }

  async function toggleSub() {
    await settings.set({ includeSub: !settings.s.includeSub });
    if (currentDir) await openFolder(currentDir);
  }

  function setView(v: ViewMode) {
    // With the second screen open, Focus IS the second screen: whatever is
    // active already fills it. Asking for it (Enter, a double-click, the pad)
    // plays the clip there instead of opening a second player here.
    if (v === "loupe" && viewerOn) {
      if (active?.kind === "video" && !active.missing) togglePlayback();
      return;
    }
    comparePaths = []; // Grid, Details or Focus: any of them ends a comparison
    settings.set({ viewMode: v });
  }

  // ── second screen: the picture on the other monitor ───────────────────────
  // The viewer window shows whatever is active here; this library stays the
  // one place that decides (protocol: $lib/second-screen.ts, windows:
  // second_screen.rs).
  let viewer = $state<ViewerInfo | null>(null);
  let viewerOn = $derived(!!viewer?.open);
  let viewerPlayer = $state<PlayerState | null>(null);
  let viewerOpening = false;
  let viewBeforeViewer: ViewMode = "grid";

  async function toggleSecondScreen() {
    if (viewerOpening) return;
    if (viewerOn) {
      await api.viewerClose();
      return;
    }
    viewerOpening = true;
    try {
      if (fullscreen) await applyFs(0);
      viewBeforeViewer = viewMode;
      if (viewMode === "loupe") setView("grid"); // one player, one sound
      viewer = await api.viewerOpen();
      api.logEvent(`SECOND-SCREEN open ${viewer.width}x${viewer.height} screens=${viewer.screens}`);
      if (viewer.screens < 2) showUndoToast("One screen connected: it opened as a window you can place anywhere");
    } catch (e) {
      openAsk({ title: "Couldn't open the second screen", body: String(e) });
    } finally {
      viewerOpening = false;
    }
  }
  function onViewerClosed() {
    if (!viewer) return;
    viewer = null;
    viewerPlayer = null;
    if (viewBeforeViewer === "loupe" && active) setView("loupe");
  }
  async function swapScreens() {
    try {
      viewer = await api.viewerSwap();
    } catch (e) {
      showUndoToast(String(e));
    }
  }
  async function viewerFullscreen() {
    viewer = await api.viewerFullscreen().catch(() => viewer);
  }

  /** What the viewer needs to know, sent whole whenever any of it changes. */
  let viewerState = $derived.by(() => {
    if (!viewerOn) return null;
    return {
      item: active ? $state.snapshot(active) : null,
      position: active ? `${activeIndex + 1} of ${view.length}${selected.size < 2 && actionTargets.length > 1 ? `, stack of ${actionTargets.length}` : ""}` : "",
      showInfo: showInfoOverlay,
      origin: active && showInfoOverlay ? origins.info(active) : null,
      nextVideo,
      casting: !!castDevice,
      castState: castStatus.playerState,
      compare: comparing ? $state.snapshot(compareItems) : null,
    };
  });
  let viewerShow: ViewerShow | null = null; // the last one sent, for a viewer still loading
  let sentIndex = 0;
  let travel = 1;
  $effect(() => {
    if (!viewerState) {
      viewerShow = null;
      return;
    }
    // The photos to have ready over there: three the way you're going, one back.
    if (activeIndex !== sentIndex) travel = activeIndex > sentIndex ? 1 : -1;
    sentIndex = activeIndex;
    const next: string[] = [];
    for (const k of [travel, travel * 2, travel * 3, -travel]) {
      const it = view[activeIndex + k];
      if (it && !it.missing && (it.kind === "image" || it.kind === "raw")) next.push(it.path);
    }
    viewerShow = { ...viewerState, next };
    tell("viewer", "viewer-show", viewerShow);
  });
  onMount(() => {
    const offs = [
      hear("viewer-hello", () => {
        if (viewerShow) tell("viewer", "viewer-show", viewerShow);
        tell("viewer", "viewer-live", developLive);
      }),
      hear("viewer-closed", onViewerClosed),
      hear("viewer-player", (s) => (viewerPlayer = s)),
      hear("viewer-pick", (path) => activatePath(path)),
      hear("viewer-show-other", showOther),
      hear("viewer-cuts", cutStep),
      hear("viewer-export", ({ path, only }) => exportPart(path, only)),
      hear("viewer-next", ({ path, why }) => skimOnTo(path, why)),
      hear("viewer-ranges", ({ path, ranges }) => {
        const it = items.find((i) => i.path === path);
        if (it) it.ranges = ranges;
      }),
      // A key pressed on the second screen does what it does here.
      hear("viewer-key", (k: ViewerKey) => document.body.dispatchEvent(new KeyboardEvent("keydown", { ...k, bubbles: true, cancelable: true }))),
    ];
    // Already open (this page was reloaded): pick it up where it is.
    void api.viewerCheck().then((v) => {
      if (v?.open) viewer = v;
    }).catch(() => {});
    return () => offs.forEach((o) => void o.then((off) => off()));
  });
  // Notice a monitor that was unplugged, or full screen changed over there.
  $effect(() => {
    if (!viewerOn) return;
    const t = setInterval(async () => {
      const v = await api.viewerCheck().catch(() => null);
      if (v && viewerOn && JSON.stringify(v) !== JSON.stringify(viewer)) {
        if (v.open) viewer = v;
        else onViewerClosed();
      }
    }, 2000);
    return () => clearInterval(t);
  });

  // ── compare: two to four shots side by side ───────────────────────────────
  // On the second screen when it's open, otherwise in place of the grid. Marks
  // go to the active one only; the arrows move between them.
  let comparePaths = $state<string[]>([]);
  let compareItems = $derived(comparePaths.map((p) => view.find((i) => i.path === p)).filter((i): i is MediaItem => !!i));
  let comparing = $derived(compareItems.length >= 2);
  function toggleCompare() {
    if (comparePaths.length) {
      comparePaths = [];
      return;
    }
    let picked = view.filter((i) => chosen(i) && i.kind !== "other");
    // On a stack it is the stack that you compare, opened first.
    const s = picked.length < 2 ? inStack(active) : undefined;
    if (s && s.items.length <= 4) {
      if (stacks.folded(s)) toggleStack(active?.path);
      picked = s.items;
    }
    if (picked.length < 2) return showUndoToast("Select 2 to 4 shots, then press C to see them side by side");
    if (picked.length > 4) return showUndoToast("Compare takes up to 4 shots at a time");
    comparePaths = picked.map((i) => i.path);
    activatePath(active && comparePaths.includes(active.path) ? active.path : comparePaths[0]);
  }
  function activatePath(path: string) {
    const i = view.findIndex((x) => x.path === path);
    if (i >= 0) setActiveTo(i);
  }
  let besideFilters: { path: string; restore: () => void } | null = null;
  /** Go to a file the info panel talks about, even when a filter hides it. */
  function showOther(path: string) {
    const from = active?.path;
    // Back to the copy the filters were cleared for: they return with it, so a
    // look at the original doesn't cost the place in a filtered list.
    if (besideFilters?.path === path && items.some((x) => x.path === path)) {
      besideFilters.restore();
      besideFilters = null;
    }
    let i = displayIndexForPath(path);
    if (i < 0 && items.some((x) => x.path === path)) {
      const s = { type: settings.s.typeFilter, flag: flagFilter, stars: minRating, op: ratingOp, tag: tagFilter, event: eventFilter, labels: labelFilters, none: labelNone, moments: moments.min, cameras: origins.cameras, google: origins.google, people: people.keep() };
      if (from) {
        besideFilters = {
          path: from,
          restore: () => {
            settings.set({ typeFilter: s.type });
            flagFilter = s.flag;
            minRating = s.stars;
            ratingOp = s.op;
            tagFilter = s.tag;
            eventFilter = s.event;
            labelFilters = s.labels;
            labelNone = s.none;
            moments.min = s.moments;
            origins.cameras = s.cameras;
            origins.google = s.google;
            s.people();
          },
        };
      }
      clearAllFilters();
      i = displayIndexForPath(path);
      showUndoToast("Filters are off to show it. Going back to the other one turns them on again");
    }
    if (i >= 0) setActiveTo(i);
  }
  function stepCompare(d: number) {
    const at = compareItems.findIndex((i) => i.path === active?.path);
    const next = compareItems[Math.max(0, Math.min(compareItems.length - 1, at + d))];
    if (next) activatePath(next.path);
  }
  // Choosing something else (a click in the grid, another folder) ends it.
  $effect(() => {
    if (comparePaths.length && (!active || !comparePaths.includes(active.path) || compareItems.length < 2)) comparePaths = [];
  });

  // ── the player, wherever it is ────────────────────────────────────────────
  // Focus here, a compared clip, or the second screen: the keyboard and the
  // controller drive it through this one object.
  type Player = Pick<ReturnType<typeof Loupe>, "togglePlay" | "seekBy" | "setInPoint" | "setOutPoint" | "nudgeMark" | "toggleSkim" | "grabHere" | "shortenPart" | "ratePart" | "rejectPart" | "clearPart" | "letGo" | "showCuts">;
  const remotePlayer: Player = {
    togglePlay: () => active && tell("viewer", "viewer-cmd", { cmd: "toggle", path: active.path }),
    seekBy: (s) => tell("viewer", "viewer-cmd", { cmd: "seekBy", s }),
    setInPoint: () => tell("viewer", "viewer-cmd", { cmd: "in" }),
    setOutPoint: () => tell("viewer", "viewer-cmd", { cmd: "out" }),
    toggleSkim: (slower = false) => tell("viewer", "viewer-cmd", { cmd: "skim", slower }),
    grabHere: () => tell("viewer", "viewer-cmd", { cmd: "grab" }),
    shortenPart: () => tell("viewer", "viewer-cmd", { cmd: "shorten" }),
    ratePart: (stars) => remotePart("stars", stars),
    rejectPart: () => remotePart("reject"),
    clearPart: () => remotePart("clear"),
    showCuts: (path, cuts) => tell("viewer", "viewer-cmd", { cmd: "cuts", path, cuts }),
    nudgeMark: (dir, big = false) => {
      if (!viewerPlayer?.picked) return false;
      tell("viewer", "viewer-cmd", { cmd: "nudge", dir, big });
      return true;
    },
    letGo: () => {
      if (!canLetGo(viewerPlayer)) return false;
      tell("viewer", "viewer-cmd", { cmd: "letGo" });
      return true;
    },
  };
  function remotePart(what: "stars" | "reject" | "clear", stars?: number) {
    if (!viewerPlayer?.part) return false;
    tell("viewer", "viewer-cmd", { cmd: "part", what, stars });
    return true;
  }
  /** Where Skim goes on after this video. */
  let nextVideo = $derived.by(() => {
    if (active?.kind !== "video" || inTrashFolder) return null;
    for (let i = activeIndex + 1; i < view.length; i++) if (view[i].kind === "video" && !view[i].missing && !view[i].clip_of) return view[i].path;
    return null;
  });
  function skimOnTo(path: string, why?: string) {
    if (why) showUndoToast(why);
    activatePath(path);
  }
  /** N in the grid: into Focus, and off. */
  async function skimHere(slower = false) {
    if (!player && !viewerOn) {
      setView("loupe");
      await tick();
    }
    player?.toggleSkim(slower);
  }
  /** The player holding the active video, or null when none is on show. */
  let player = $derived.by((): Player | null => {
    if (active?.kind !== "video" || active.missing) return null;
    if (viewerOn) return remotePlayer;
    return viewMode === "loupe" || comparing ? loupeComp : null;
  });
  function togglePlayback() {
    if (castDevice && active?.kind === "video") void toggleCastPlayback();
    else player?.togglePlay();
  }

  /** The library's clips as the Edit window takes them: path, kind, and the
   *  parts marked in Focus (each becomes its own segment there). The rejected ones
   *  go along as such: all rejected isn't the same as none marked. */
  function clipRefs(ts: MediaItem[]): ClipRef[] {
    return ownFiles(ts).map((i) => ({ path: i.path, name: i.name, kind: i.kind, ext: i.ext, mtime: i.mtime, size: i.size, ranges: i.ranges ?? [], missing: i.missing }));
  }

  /** What of a selection can go into a film. The RAW of a photo that is there
   *  as a JPEG too would be the same picture twice. */
  function forFilm(ts: MediaItem[]): MediaItem[] {
    const stem = (i: MediaItem) => i.path.replace(/\.[^.\\/]+$/, "").toLowerCase();
    const shot = new Set(ts.filter((i) => i.kind === "image").map(stem));
    return ts.filter((i) => !i.missing && (i.kind === "video" || i.kind === "image" || (i.kind === "raw" && !shot.has(stem(i)))));
  }
  const editFailed = (e: unknown) => openAsk({ title: "Couldn't open the Edit window", body: String(e) });
  /** The selected videos and photos into Edit. With a film open they join it at its end
   *  and you stay here to choose more (the film answers: `openFilm.said`);
   *  otherwise, or with `fresh`, they start a new film and Edit comes up. */
  async function toEdit(fresh = false) {
    const refs = clipRefs(forFilm(targets()));
    const stay = !fresh && !!openFilm.now && refs.length > 0;
    if (!refs.length && openFilm.now) return showUndoToast("Select videos or photos first, then add them to the film");
    try {
      await api.openToolWindow("edit", refs.length ? { type: "add", clips: refs, to: fresh ? "new" : "open", stay } : null, stay);
    } catch (e) {
      editFailed(e);
    }
  }

  /** Open (or bring forward) the Reel window with the selected videos. */
  async function openReel() {
    const refs = clipRefs(targets().filter((i) => i.kind === "video" && !i.missing));
    try {
      await api.openToolWindow("reel", refs.length ? { type: "add", clips: refs } : null);
    } catch (e) {
      openAsk({ title: "Couldn't open the Reel window", body: String(e) });
    }
  }

  /** ⌘C: remember the selection for ⌘V in the Edit window. */
  async function copyClips() {
    const ts = forFilm(targets());
    if (!ts.length) return;
    await api.stashSet("clips", clipRefs(ts));
    showUndoToast(`Copied ${kindsOf(ts)}. Click a place on the timeline in Edit and press ${MOD}V.`);
  }

  // ── Develop: light, colour and looks for photos ───────────────────────────
  // The settings live in $lib/develop-session.svelte.ts, the panel and the live
  // picture in components/develop/. Here is only what ties them to the library.
  develop.onundo = (e) => {
    undoStack = [...undoStack.slice(-(UNDO_CAP - 1)), { kind: "develop", ...e }];
    redoStack = [];
    api.logEvent(`DEVELOP ${e.label}`);
  };
  develop.say = (m) => showUndoToast(m);
  let developTargets = $derived(actionTargets.filter((i) => isPhoto(i) && !i.missing));
  let developStage = $state<ReturnType<typeof DevelopStage> | null>(null);
  /** The live picture lies over the photo in Focus. */
  let developing = $derived(develop.open && viewMode === "loupe" && !viewerOn && !!develop.item && !develop.item.missing && !develop.failed);
  /** The panel was closed: the live picture stays until Focus has its own. */
  let developLeaving = $state<{ item: MediaItem; develop: typeof develop.shown } | null>(null);
  let developTurn = 0; // which way the last step went
  let developAt = 0;
  let developNear = $derived.by(() => {
    if (!developing) return [];
    const i = activeIndex;
    const dir = untrack(() => developTurn) < 0 ? -1 : 1;
    // Four photos are kept open by the engine: this one, two ahead, one back.
    return [view[i + dir], view[i + 2 * dir], view[i - dir]].filter((it) => isPhoto(it) && !it.missing).map((it) => ({ item: it, develop: develop.saved.get(it.path) ?? null }));
  });
  $effect.pre(() => {
    // (Not while another folder opens: its catalog may be open already.)
    const it = develop.open && !inTrashFolder && !loading ? active : null;
    const i = activeIndex;
    untrack(() => {
      developTurn = i - developAt;
      developAt = i;
      develop.show(it);
    });
  });
  // On the second screen the picture follows the sliders too.
  let developLive = $derived(develop.open && develop.item && !develop.item.missing ? { path: develop.item.path, develop: develop.shown, before: develop.before } : null);
  $effect(() => {
    if (viewerOn) tell("viewer", "viewer-live", developLive);
  });
  let beforeTimer: ReturnType<typeof setTimeout> | undefined;
  // Which photos of this folder have settings (the marks on the tiles).
  $effect(() => {
    void [items, items.length, currentDir];
    untrack(() => void develop.learn(items.filter(isPhoto).map((i) => i.path)));
  });
  /** Develop for the whole selection, over the bottom bar. */
  let developOpen = $state(false);
  function openDevelopMenu() {
    closeAllPopovers();
    develop.start();
    developOpen = true;
  }
  /** Every way to export photos leads to the one window. */
  function openExport(ts: MediaItem[]) {
    const photos = stacks.once(ts.filter((i) => isPhoto(i) && !i.missing));
    if (!photos.length) return showUndoToast("Nothing to export here: this is for photos");
    closeAllPopovers();
    photoExport.open(photos);
  }
  /** Ctrl+Shift+E: photos to photos, videos to clips; both chosen: which? */
  function exportChosen() {
    const vids = ownFiles(actionTargets.filter((i) => i.kind === "video" && !i.missing));
    const photos = developTargets;
    if (!vids.length && !photos.length) return;
    if (!vids.length) return openExport(photos);
    if (!photos.length) return openClips(vids);
    openAsk({
      title: "Export which?",
      body: "Photos and videos are selected. They are exported in different ways.",
      confirmLabel: `${photos.length} photo${photos.length === 1 ? "" : "s"}`,
      onconfirm: () => openExport(photos),
      other: { label: `${vids.length} video${vids.length === 1 ? "" : "s"}`, run: () => openClips(vids) },
    });
  }
  /** Parts of videos as files of their own. `only`: that part, to begin with. */
  function openClips(vids: MediaItem[], only: VideoSegment | null = null) {
    if (!vids.length) return;
    closeAllPopovers();
    const nothing = clipExport.start(vids, only);
    if (nothing) showUndoToast(nothing > 1 ? `${nothing} videos left out: all their parts are rejected` : vids.length > 1 ? "1 video left out: all its parts are rejected" : "All parts of this video are rejected, so there is nothing to export");
    if (nothing === vids.length) return;
    // The day they were filmed goes in the name.
    void api
      .captureDates(scopeDir, vids.map((i) => i.path))
      .then((r) => (captureMap = { ...captureMap, ...Object.fromEntries(r.map((c) => [c.path, c.captured])) }))
      .catch(() => {});
  }
  const exportPart = (path: string, only: VideoSegment | null) => openClips(items.filter((i) => i.path === path), only);
  const dayOf = (i: MediaItem) => new Date(wallTime(i) * 1000).toISOString().slice(0, 10);
  /** Frames placed in the export window stay with their parts. */
  function rememberFrames(path: string, frames: { in_s: number; frame: { x: number; y: number; zoom: number } }[]) {
    const it = items.find((i) => i.path === path);
    if (!it?.ranges) return;
    const was = $state.snapshot(it.ranges);
    const next = was.map((s) => ({ ...s, frame: frames.find((f) => Math.abs(f.in_s - s.in_s) < 0.001)?.frame ?? s.frame }));
    putCuts(path, { segments: next, open: openIn(path) }, { segments: was, open: null });
    // Not a step itself, so the steps there are have to know: going back to one
    // of them would drop the frames.
    const framed = (l: UndoEntry[]) =>
      l.map((e): UndoEntry => {
        if (e.kind !== "cuts" || !samePath(e.path, path)) return e;
        const at = (c: Cuts): Cuts => ({ ...c, segments: withFrames(c.segments, next) });
        return { ...e, before: at(e.before), after: at(e.after) };
      });
    undoStack = framed(undoStack);
    redoStack = framed(redoStack);
  }
  async function afterExport(o: Outcome) {
    if (currentDir && (o.made.length || o.rejected.length)) await refreshAfterMediaOutput();
  }
  function showRejects() {
    clearAllFilters();
    settings.set({ typeFilter: "raw" });
    flagFilter = "reject";
    setView("grid");
  }
  /** It keeps its place while you visit the grid; it only shows with a photo. */
  let developShown = $derived(develop.open && !inTrashFolder && (viewMode === "loupe" || viewerOn));
  function toggleDevelop() {
    if (developShown) {
      if (developing && develop.item) {
        const left = { item: develop.item, develop: develop.shown };
        developLeaving = left;
        setTimeout(() => developLeaving === left && (developLeaving = null), 6000);
      }
      develop.open = false;
      develop.cropping = false;
      return;
    }
    if (inTrashFolder || !currentDir) return;
    developLeaving = null;
    develop.start();
    develop.open = true;
    if (viewMode !== "loupe" && !viewerOn) setView("loupe");
  }
  /** Keys of Develop, before the library's own. True when it was one. */
  function developKey(e: KeyboardEvent, k: string): boolean {
    if (inTrashFolder) return false;
    const mod = e.ctrlKey || e.metaKey;
    const paths = () => developTargets.map((i) => i.path);
    if (mod && e.shiftKey && k === "e" && actionTargets.length) {
      exportChosen();
      e.preventDefault();
      return true;
    }
    if (developing && develop.cropping && (k === "enter" || k === "escape")) develop.startCrop(false);
    else if (developing && !mod && !e.altKey && e.shiftKey && k === "c") { if (!e.repeat) develop.startCrop(); }
    else if (mod && e.shiftKey && k === "c" && isPhoto(active)) develop.copy(active.path);
    else if (mod && e.shiftKey && k === "v" && developTargets.length) develop.paste(paths());
    else if (mod && e.altKey && k === "v" && developTargets.length) develop.asPrevious(paths());
    else if (mod || e.altKey) return false;
    // E edits: a photo here, a video in the film. In a mixed selection the active
    // one decides.
    else if (k === "e" && !e.shiftKey && active?.kind !== "video" && (developTargets.length || develop.open)) { if (!e.repeat) toggleDevelop(); }
    else if (k === "a" && developTargets.length) { if (!e.repeat) void (developTargets.length === 1 && develop.path === developTargets[0].path ? develop.autoHere() : develop.autoMany(paths())); }
    else if (k === "z" && developing) developStage?.zoom();
    else if ((e.code === "Backslash" || e.key === "\\") && develop.open) {
      develop.before = develop.changed;
      // Pressed over on the second screen, the key is never heard to come up.
      clearTimeout(beforeTimer);
      if (viewerOn) beforeTimer = setTimeout(() => (develop.before = false), 900);
    }
    else return false;
    e.preventDefault();
    return true;
  }

  function targets(): MediaItem[] {
    return actionTargets;
  }

  function targetPaths(): string[] {
    return targets().map((i) => i.path);
  }

  function pathsForDrag(item: MediaItem): string[] {
    if (loading) return []; // these photos are going
    // Never hand a "?" entry to a move — there is no file to move, and the
    // catalog row it stands for is resolved by relinking, not by dragging.
    const ts = selected.size > 1 && chosen(item) ? targets() : stacks.expand([item]);
    return toMove(ts, elsewhere).filter((i) => !i.missing).map((i) => i.path);
  }
  /** A clip that is listed with its video, but not in a folder that is open. */
  const elsewhere = (i: MediaItem) => liesElsewhere(i, openDirs, settings.s.includeSub);

  function beginMediaDrag(e: DragEvent, item: MediaItem, i: number) {
    if (!(selected.size > 1 && chosen(item))) setActiveTo(i);
    const paths = pathsForDrag(item);
    draggingPaths = paths;
    mediaDrag.count = paths.length;
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = "copyMove";
      e.dataTransfer.setData("application/x-foxcull-paths", JSON.stringify(paths));
      e.dataTransfer.setData("text/plain", paths.join("\n"));
      // For the Edit window: the clips with their marked in/out ranges. Also
      // parked in the backend, because a drag into ANOTHER window may arrive
      // carrying only the plain text, depending on the platform's webview.
      const byPath = new Map(items.map((x) => [x.path, x]));
      const refs = clipRefs(paths.map((p) => byPath.get(p)).filter((x): x is MediaItem => !!x));
      e.dataTransfer.setData("application/x-foxcull-clips", JSON.stringify(refs));
      void api.stashSet("drag", refs);
      if (paths.length) setDragGhost(e, item, paths.length);
    }
  }

  /** The drag image: a small stack of up to three thumbnails with a count,
   *  the way Finder and Photos show a multi-item drag. Without it the browser
   *  snapshots the tile (or, in WebKit, the whole selection) at full size. */
  function setDragGhost(e: DragEvent, item: MediaItem, count: number) {
    const from = e.currentTarget as HTMLElement | null;
    const srcs: string[] = [];
    const firstImg = from?.querySelector<HTMLImageElement>("img.media");
    if (firstImg?.currentSrc) srcs.push(firstImg.currentSrc);
    if (count > 1) {
      for (const img of document.querySelectorAll<HTMLImageElement>(".cell.selected img.media, .row.selected img.media")) {
        if (srcs.length >= 3) break;
        if (img.currentSrc && !srcs.includes(img.currentSrc)) srcs.push(img.currentSrc);
      }
    }
    const cards = Math.min(3, Math.max(1, count));
    const ghost = document.createElement("div");
    ghost.className = "dragGhost";
    ghost.style.left = `${e.clientX - 4}px`;
    ghost.style.top = `${e.clientY - 4}px`;
    for (let c = cards - 1; c >= 0; c--) {
      const card = document.createElement("div");
      card.className = `dgCard dg${c}`;
      const src = srcs[c] ?? srcs[0];
      if (src) {
        const img = document.createElement("img");
        img.src = src;
        img.alt = "";
        card.appendChild(img);
      } else {
        card.textContent = item.kind === "video" ? "▶" : "";
      }
      ghost.appendChild(card);
    }
    if (count > 1) {
      const badge = document.createElement("span");
      badge.className = "dgBadge";
      badge.textContent = count > 999 ? "999+" : String(count);
      ghost.appendChild(badge);
    }
    document.body.appendChild(ghost);
    // The cursor sits just above-left of the stack, so the folder row under
    // it stays readable. The node only has to exist while the browser takes
    // its snapshot, which happens as dragstart returns.
    e.dataTransfer?.setDragImage(ghost, 4, 4);
    setTimeout(() => ghost.remove(), 0);
  }

  let dragStashTimer: ReturnType<typeof setTimeout> | null = null;
  function endMediaDrag() {
    draggingPaths = [];
    mediaDrag.count = 0;
    // The Edit window may still be reading the parked drag as this fires.
    if (dragStashTimer) clearTimeout(dragStashTimer);
    dragStashTimer = setTimeout(() => void api.stashSet("drag", null), 4000);
  }

  // Moves run one after another (two copies to one disk would each go at half
  // speed), each as its own entry in the job centre with bytes, speed, time
  // left and a Stop button. A drop while one runs is queued, not ignored.
  let moveQueue: Promise<void> = Promise.resolve();
  let moveSeq = 0;
  function movePathsTo(paths: string[], dest: string, copy = false) {
    if (!paths.length) return;
    const list = [...paths];
    const job = `${copy ? "copy" : "move"}-${++moveSeq}`;
    const n = list.length;
    const what = `${n.toLocaleString()} item${n === 1 ? "" : "s"}`;
    const destRoot = driveRootOf(dest);
    const otherDrive = !samePath(destRoot, driveRootOf(list[0]));
    // "Seattle on MAHINDRA" across drives; just "MAHINDRA" for a drive's top.
    const onRoot = samePath(dest, destRoot);
    const where = onRoot
      ? driveLabelOf(destRoot)
      : `${basename(dest) || dest}${otherDrive ? ` on ${driveLabelOf(destRoot)}` : ""}`;
    activity.start(job, {
      label: `${copy ? "Copying" : "Moving"} ${what} to ${where}`,
      detail: movingFiles ? "Starts when the one before it is done" : undefined,
      queued: movingFiles,
      kind: copy ? "copy" : "move",
      // A queued move isn't known to the backend yet: remember to skip it.
      cancel: () => {
        skipMoves.add(job);
        if (!activity.jobs[job]?.queued) return void api.cancelJob(job);
        activity.finish(job, { state: "cancelled", detail: "Nothing was changed" });
        arrived(job);
      },
    });
    if (!copy) setOff(job, list);
    draggingPaths = [];
    mediaDrag.count = 0;
    moveQueue = moveQueue.then(() => runMove(job, list, dest, copy, what, where));
  }

  const skipMoves = new Set<string>();
  async function runMove(job: string, paths: string[], dest: string, copy: boolean, what: string, where: string) {
    if (skipMoves.delete(job)) return; // stopped while it waited its turn
    movingFiles = true;
    activity.update(job, { detail: undefined, queued: false });
    try {
      const r = await api.moveMediaFiles(paths, dest, { copy, job });
      const verb = copy ? "Copied" : "Moved";
      const open = { label: "Open folder", run: () => void openFolder(dest) };
      // "Try again" is for what is left, not for what went already.
      const plain = (p: string) => p.replace(/^\\\\\?\\/, "").replace(/\\/g, "/").toLowerCase();
      const went = new Set(r.files.map((f) => plain(f.from)));
      const rest = paths.filter((p) => !went.has(plain(p)));
      activity.setAgain(job, () => movePathsTo(rest, dest, copy));
      if (r.stopped_by) {
        activity.finish(job, {
          state: "error",
          label: r.moved ? `${verb} ${r.moved} of ${paths.length} to ${where}` : `Couldn't ${copy ? "copy" : "move"} ${what} to ${where}`,
          detail: `${r.stopped_by}${r.moved ? "" : " Nothing was changed."}`,
          actions: r.moved ? [open] : [],
        });
      } else if (r.cancelled) {
        activity.finish(job, {
          state: "cancelled",
          label: `${copy ? "Copying" : "Moving"} ${what} to ${where}`,
          detail: r.moved ? `${r.moved} of ${paths.length} ${copy ? "copied" : "moved"} before stopping` : "Nothing was changed",
          actions: r.moved ? [open] : [],
        });
      } else if (r.moved && !r.failed.length && r.errors.length) {
        activity.finish(job, { state: "error", label: `${verb} ${what} to ${where}`, detail: r.errors[0], actions: [open] });
      } else if (r.moved && !r.failed.length) {
        activity.finish(job, {
          label: `${verb} ${what} to ${where}`,
          actions: [open],
        });
      } else if (r.moved) {
        activity.finish(job, {
          state: "error",
          label: `${verb} ${r.moved} of ${paths.length} to ${where}`,
          detail: `${r.failed.length} couldn't be ${copy ? "copied" : "moved"}${r.errors[0] ? `: ${r.errors[0]}` : ""}`,
          actions: [open],
        });
      } else {
        activity.finish(job, {
          state: "error",
          label: `Couldn't ${copy ? "copy" : "move"} ${what} to ${where}`,
          detail: r.errors[0] ?? "Nothing was changed",
        });
      }
      if (r.moved && !copy) {
        // The steps before go along with the files; then the move is one itself.
        const files = bareMoves(r.files);
        followFiles(files);
        undoStack = [...undoStack.slice(-(UNDO_CAP - 1)), { kind: "move", label: `Move ${r.moved} file${r.moved === 1 ? "" : "s"} to ${where}`, files }];
        redoStack = [];
      }
      if (r.moved && !copy) cutPaths = cutPaths.filter((p) => !r.files.some((f) => samePath(f.from, p)));
      countsGen++;
      if (currentDir && r.moved) {
        // Your photo is where you are, also under its new path. (It used to go to
        // the first one moved, whatever you were on by then.)
        const mine = r.files.find((m) => active && plain(m.from) === plain(active.path));
        await openFolder(currentDir, {
          selectPath: mine && shownIn(openDirs, dest, settings.s.includeSub) ? mine.to : null,
        });
      }
    } catch (e) {
      activity.setAgain(job, () => movePathsTo(paths, dest, copy));
      activity.finish(job, { state: "error", label: `Couldn't ${copy ? "copy" : "move"} ${what} to ${where}`, detail: String(e) });
    } finally {
      movingFiles = false;
      arrived(job);
    }
  }

  function cutSelection() {
    const paths = toMove(targets(), elsewhere).map((i) => i.path);
    if (!paths.length) return;
    cutPaths = paths;
    showUndoToast(`${paths.length} file${paths.length === 1 ? "" : "s"} cut. Open a folder and press ${MOD}V to put ${paths.length === 1 ? "it" : "them"} there`);
  }

  async function pasteCutSelection() {
    if (!currentDir || !cutPaths.length) return;
    if (several) {
      showUndoToast("Several folders are open. Click the one to put them in, then paste");
      return;
    }
    await movePathsTo(cutPaths, currentDir);
  }

  function scrollActive() {
    gridComp?.scrollToIndex(activeIndex);
  }

  function displayIndexForPath(path: string | null | undefined): number {
    if (!path) return -1;
    const exact = view.findIndex((i) => i.path === path);
    if (exact >= 0) return exact;
    const s = stacks.of(path); // folded: where its cover is
    const cover = s && stacks.cover(s).path;
    return cover ? view.findIndex((i) => i.path === cover) : -1;
  }

  async function refreshAfterMediaOutput(selectPath?: string | null) {
    if (!currentDir) return;
    countsGen++;
    // (Without a path you stay where you are; the photo you're on isn't asked for by
    // name, or it would be in a folder that is just being opened.)
    await openFolder(currentDir, { selectPath });
  }

  /** A clip was exported: it joins the list as it is. Reading the folder again
   *  would start the video you're watching from its beginning. */
  async function showClip(path: string) {
    const key = openKey;
    const [clip] = await api.clipItems([path]).catch(() => [] as MediaItem[]);
    countsGen++;
    if (!clip || key !== openKey || inTrashFolder || items.some((i) => i.path === path)) return;
    const source = clip.clip_of && items.find((i) => samePath(i.path, clip.clip_of!));
    if (!source && !(currentDir && shownIn(openDirs, parentOf(path), settings.s.includeSub))) return;
    if (source) clip.clip_of = source.path;
    else delete clip.clip_of;
    items.push(clip);
    stacks.add([items[items.length - 1]]);
    void api.videoDurations(scopeDir, [path]).then((r) => key === openKey && r[0] && (durations = { ...durations, [path]: r[0].duration })).catch(() => {});
  }

  // ── stacks ────────────────────────────────────────────────────────────────
  // Your place follows by itself (`follow`): folding a stack from its fifth file
  // leaves you on the stack.
  const inStack = (it: MediaItem | null) => (it ? stacks.of(it.path) : undefined);
  function toggleStack(path = active?.path) {
    const s = stacks.of(path);
    if (!s) return showUndoToast(stacks.count ? "This one isn't in a stack" : "Nothing here stacks: RAW with JPEG, bursts and edited copies do");
    outOfCover();
    stacks.toggle(s);
  }
  function outOfCover() {
    glide((path) => {
      const s = stacks.of(path);
      return s && stacks.cover(s).path;
    });
  }
  function toggleStacks() {
    if (!stacks.count) return showUndoToast("Nothing here stacks: RAW with JPEG, bursts and edited copies do");
    outOfCover();
    stacks.fold(!stacks.allFolded);
    showUndoToast(stacks.allFolded ? "Stacks folded: a mark goes to the whole stack" : "Stacks open: each file on its own");
  }
  /** The line or the badge on a tile: it doesn't choose the photo as well. */
  function stackClick(e: MouseEvent, path: string) {
    e.stopPropagation();
    e.preventDefault();
    toggleStack(path);
  }
  /** "Keep this one, reject the rest": the end of looking through a burst. */
  function keepOnly(it = active) {
    const s = inStack(it);
    if (!it || !s) return showUndoToast("This one isn't in a stack");
    if (stacks.folded(s) && !s.burst) return showUndoToast("Open the stack first (O), then choose the file to keep");
    if (loading || noMarks()) return;
    const rest = new Set(stacks.rest(it.path));
    if (!rest.size) return showUndoToast(it.clip_of ? "This is a clip of its own: nothing goes with it" : "The others are clips you exported. They stay");
    const mine = ownFiles(s.items).filter((i) => !rest.has(i) && i.flag === "reject"); // it was out, now it is the one
    const before = snapMarks([...new Set([it, ...rest, ...mine])]); // with the kept one, so undo stays on it
    for (const i of rest) i.flag = "reject";
    for (const i of mine) i.flag = null;
    void save("flag", [...rest], before, (all) => api.setFlagMany(all, "reject"));
    if (mine.length) void save("flag", mine, before, (all) => api.setFlagMany(all, null));
    commitUndo("Keep one of the stack", before);
    showUndoToast(`Kept ${it.name}, rejected ${rest.size}`);
  }
  async function setApart(path: string, apart: boolean) {
    if (await stacks.setApart(path, apart)) showUndoToast(apart ? "Taken apart for good. Right-click one of them to stack them again" : "They stack again");
  }
  function stackMenu(ctx: MediaItem): MenuEntry[] {
    const s = inStack(ctx);
    if (!s) return stacks.isApart(ctx.path) ? [{ label: "Stack it again", icon: "⧉", action: () => void setApart(ctx.path, false) }] : [];
    const folded = stacks.folded(s);
    return [
      { label: folded ? `Open the stack of ${s.items.length}` : "Fold the stack", icon: folded ? "⊞" : "⊟", keys: "O", action: () => toggleStack(ctx.path) },
      ...((s.burst || !folded) && stacks.rest(ctx.path).length ? [{ label: "Keep this one, reject the rest", icon: "✓", keys: `${isMac ? "⇧" : "Shift+"}X`, action: () => keepOnly(ctx) } as MenuEntry] : []),
      { label: "Take this stack apart for good", icon: "✂", action: () => void setApart(ctx.path, true) },
    ];
  }
  /** What a stack is, in words. */
  function stackSays(t: StackTile): string {
    const { stack, items: files, burst } = t.shown;
    const clips = files.length - ownFiles(files).length;
    if (clips && clips === files.length - 1) return `A video and ${clips === 1 ? "the clip" : `${clips} clips`} made of it. ${t.folded ? "Marks are for the video alone. Open it (O)" : "Fold it (O)"}`;
    const what = burst
      ? `Burst of ${new Set(files.map((f) => stacks.entry(f.path)?.shot)).size}`
      : stack.kinds.includes("RAW+JPEG")
        ? files.length > 2 ? `RAW, JPEG and ${files.length - 2} more` : "RAW and JPEG of one photo"
        : stack.kinds[0] === "Motion"
          ? "Photo with its clip"
          : stack.orphaned
            ? `${files.length} edits, the original isn't here`
            : `${files.length} versions of one ${files[0].kind === "video" ? "video" : "photo"}`;
    const part = t.folded ? partlyRejected(files) : null;
    return `${what}${part ? `. ${part.long}` : ""}. ${t.folded ? "Open it (O)" : "Fold it (O)"}`;
  }

  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  function rememberActive() {
    const a = view[activeIndex];
    if (!a) return;
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => settings.set({ lastActivePath: a.path }), 400);
  }

  function setActiveTo(i: number, opts: { extend?: boolean } = {}) {
    choose(opts.extend ? reach(view, choice(), i, stacks.filesOf) : only(view, i));
    scrollActive();
  }

  function move(delta: number, opts: { extend?: boolean } = {}) {
    setActiveTo(activeIndex + delta, opts);
  }

  function navDelta(key: string) {
    if (viewMode === "grid") {
      const dir = key === "ArrowDown" ? 1 : key === "ArrowUp" ? -1 : 0;
      if (dir) return gridComp ? gridComp.above(activeIndex, dir) - activeIndex : 0;
    }
    if (key === "ArrowRight" || key === "ArrowDown") return 1;
    if (key === "ArrowLeft" || key === "ArrowUp") return -1;
    return 0;
  }

  // ── Focus-view preview prefetch ────────────────────────────────────────────
  // Keep the shots just ahead/behind the active one decoded and warm, biased in
  // the direction of travel, so ←/→ in Focus is instant and short backtracks
  // don't re-blur. Videos are skipped (their poster is already warmed elsewhere).
  let lastPrefetchIndex = 0;
  function prefetchAroundActive() {
    if (viewMode !== "loupe" || !view.length) return;
    const dir = activeIndex >= lastPrefetchIndex ? 1 : -1;
    lastPrefetchIndex = activeIndex;
    const near: string[] = [];
    const tryAt = (i: number) => {
      const it = view[i];
      // With the Develop panel open its stage gets the neighbours ready itself.
      if (it && (it.kind === "image" || it.kind === "raw") && !(develop.open && develop.saved.has(it.path))) near.push(it.path);
    };
    for (let k = 1; k <= PREFETCH_AHEAD; k++) tryAt(activeIndex + dir * k);
    // 4K previews are four times the memory, so only the last one stays warm.
    const behind = display.loupeEdge > 1920 ? 1 : PREFETCH_BEHIND;
    for (let k = 1; k <= behind; k++) tryAt(activeIndex - dir * k);
    prefetchLoupe(near, display.loupeEdge);
  }
  // Fire whenever the active shot or the view changes while in Focus.
  $effect(() => {
    activeIndex;
    viewMode;
    view;
    prefetchAroundActive();
  });

  // ── neighbouring-clip scrub prefetch (opt-in) ──────────────────────────────
  // The photo equivalent above is cheap; a video scrub strip is ~40 keyframe
  // decodes, so this one is a SETTING and off by default. When it's on, the
  // clips either side of the one you're watching get their hover strip built in
  // the background, so stepping to the next clip finds skimming already live.
  // Deliberately conservative: only while a video is open in Focus, only with
  // Live Scrub on, a settle delay so arrowing through a folder doesn't queue a
  // build per clip you passed, and the backend still serializes the builds.
  // (Neighbour scrub prefetch was removed on 2026-07-21. It pre-built sprite
  //  sheets for the clips either side of the open one so stepping to the next
  //  could be skimmed immediately — worth it when skimming needed a sprite. It
  //  no longer does: Focus and armed grid tiles both decode frames live, so the
  //  prefetch was spending disk and CPU on artifacts nothing reads.)

  let prevViewMode: ViewMode = "grid";
  $effect(() => {
    const vm = viewMode;
    if (vm === "loupe" && prevViewMode !== "loupe") {
      // Entering Focus: abandon background warming so the big preview generation
      // and (especially) video playback get the USB SSD's read bandwidth instead
      // of stuttering behind the warmer.
      api.cancelWarm();
    }
    prevViewMode = vm;
  });
  // The grid is back, from Focus, Details or a comparison: the photo you're on in
  // the middle, not the top of the folder (it is a new component, at scroll 0).
  $effect(() => {
    if (gridComp) requestAnimationFrame(() => gridComp?.scrollToIndex(activeIndex, true));
  });

  // ── Build previews: pre-cache a folder's Focus previews up front ──────────
  // Was the toolbar's "Prepare" button. Retired from the toolbar 2026-10-04:
  // Focus already builds the next 3 and previous 2 previews as you step
  // (~150 ms each for a 12 MP JPEG on the owner's Mac), grid thumbnails are
  // built for what's on screen, and video skimming decodes live, so on an
  // internal or USB SSD there's nothing left to wait for. What remains is the
  // slow-card case (an SD card, a spinning disk): building every preview of
  // a folder while you do something else. That lives in the folder's
  // right-click menu now, and runs as a job-centre entry with a Stop button.
  let preparing = $state(false);
  let prepStop = false;
  async function prepareFolder() {
    if (!currentDir || preparing) return;
    // "?" entries have no file to pre-cache; they'd only add guaranteed misses.
    const src = baseView.filter((i) => !i.missing);
    if (!src.length) return;
    preparing = true;
    prepStop = false;
    const key = openKey;
    const what = openLabel;
    // Photos/RAW first (fast, and the usual reason), then video posters.
    const order = [
      ...src.filter((i) => i.kind === "image" || i.kind === "raw"),
      ...src.filter((i) => i.kind === "video"),
    ].map((i) => i.path);
    activity.start("prepare", {
      label: `Building previews for ${what}`,
      total: order.length,
      kind: "prepare",
      cancel: () => (prepStop = true),
      again: () => void prepareFolder(),
    });
    const CHUNK = 16;
    let done = 0;
    // Built for the best screen in use right now: preparing from the laptop
    // while the picture is on the big screen must not leave it soft there.
    const onBig = viewerOn && viewer && Math.max(viewer.width, viewer.height) > LOUPE_HD * 1.15;
    const loupeEdge = onBig ? LOUPE_4K : display.loupeEdge;
    try {
      for (let i = 0; i < order.length; i += CHUNK) {
        if (prepStop || openKey !== key) break; // stopped, or folder switched
        // heavy=true: RAW previews and video posters too (the automatic
        // folder-open warmer skips them by design).
        await api.warmThumbnails(order.slice(i, i + CHUNK), loupeEdge, true);
        done = Math.min(order.length, i + CHUNK);
        activity.update("prepare", { done });
      }
    } finally {
      preparing = false;
      const all = done >= order.length;
      activity.finish("prepare", {
        state: all ? "done" : "cancelled",
        label: all ? `Previews ready for ${what}` : `Building previews for ${what}`,
        detail: all ? `${order.length.toLocaleString()} items` : `${done.toLocaleString()} of ${order.length.toLocaleString()} built`,
      });
    }
  }

  // ── undo / redo for culling decisions ─────────────────────────────────────
  // Snapshot-based (never closures): every mark mutation records the affected
  // items' FULL mark state before and after, so undo/redo is just "re-apply a
  // snapshot" — immune to intervening changes and double-application. Files that
  // were moved go back as a step of their own, and the other steps follow a file
  // to its new place ($lib/undo-follow.ts).
  type MarkSnap = { path: string; rating: number; label: string | null; flag: MediaItem["flag"]; tags: string[] };
  type MarkEntry = { kind: "marks"; label: string; before: MarkSnap[]; after: MarkSnap[] };
  /** A dispose that went to the in-app Trash. Undoing it restores the files —
   *  a filesystem move, so unlike a mark it asks first, and it is deliberately
   *  NOT redoable: "redo" on a delete would silently re-trash files while the
   *  user is stepping back through history. */
  type DeleteEntry = { kind: "delete"; label: string; stored: string[]; run: number; root: string };
  type DevelopEntry = { kind: "develop" } & DevelopUndo;
  /** Parts of a video: grabbed, moved, rated, removed. */
  type CutsEntry = { kind: "cuts" } & CutStep;
  /** Files that were moved: `to` is where each is now. */
  type MoveEntry = { kind: "move"; label: string; files: Moved[] };
  type UndoEntry = MarkEntry | DeleteEntry | DevelopEntry | CutsEntry | MoveEntry;
  const UNDO_CAP = 100;
  let undoStack = $state<UndoEntry[]>([]);
  let redoStack = $state<UndoEntry[]>([]);
  let undoToast = $state<string | null>(null);
  let undoToastTimer: ReturnType<typeof setTimeout> | undefined;
  /** One in-app modal, used both to confirm a filesystem action and to show a
   *  failure the activity chip is too small to explain (`onconfirm` omitted =
   *  a notice with a single Close button). */
  type Ask = {
    title: string;
    body: string;
    confirmLabel?: string;
    /** Present, and the modal becomes a prompt: a single text field whose
     *  trimmed value is handed to `onconfirm`, and Confirm stays disabled while
     *  it is blank. Used for folder and event names. */
    input?: { placeholder?: string; value?: string };
    /** A second way to go on. */
    other?: { label: string; run: () => void };
    onconfirm?: (value: string) => void | Promise<void>;
  };
  let ask = $state<Ask | null>(null);
  let askValue = $state("");
  let askInputEl = $state<HTMLInputElement | null>(null);
  /** Always open the modal through here so the input field starts clean. */
  function openAsk(a: Ask) {
    askValue = a.input?.value ?? "";
    ask = a;
  }
  // A prompt is useless if you have to click into it first.
  $effect(() => {
    if (ask?.input && askInputEl) {
      askInputEl.focus();
      askInputEl.select();
    }
  });
  async function runAsk() {
    const a = ask;
    const value = askValue.trim();
    if (a?.input && !value) return;
    ask = null;
    askValue = "";
    await a?.onconfirm?.(value);
  }
  function runOther() {
    // Taken before the question goes: "Stop and close" did nothing at all.
    const other = ask?.other;
    ask = null;
    other?.run();
  }
  /** The open drive can't be written to: nothing is marked that would be lost.
   *  True = leave it; the line over the photos says why. */
  let noMarksTold = $state(0);
  function noMarks(): boolean {
    if (libInfo?.marks !== "none") return false;
    noMarksTold++;
    return true;
  }
  /** Save what was just changed on `ts`. One that can't be saved is taken back
   *  on screen, and a line says so (saves.svelte.ts). */
  function save(field: Mark, ts: Marked[], before: { path: string; [k: string]: unknown }[], run: (paths: string[]) => Promise<unknown>): Promise<boolean> {
    const was = new Map(before.map((s) => [s.path, s[field]]));
    return saves.add(field, ts, ts.map((i) => was.get(i.path) as MediaItem[Mark]), run);
  }
  saves.root = () => libInfo?.root ?? "";
  saves.blocked = noMarks;
  saves.opening = () => loading;
  saves.tookBack = (to) => {
    // Edits that didn't come about are no steps to take back either.
    const back = new Map(to.filter((s) => s.field === "develop").map((s) => [s.path, JSON.stringify(s.value ?? null)]));
    const parts = new Map(to.filter((s) => s.field === "segments").map((s) => [s.path, s.value as VideoSegment[]]));
    // Also for a video that isn't open in Focus.
    for (const it of parts.size ? items : []) if (parts.has(it.path)) it.ranges = parts.get(it.path)!.map((s) => ({ ...s }));
    const lost = (e: UndoEntry) =>
      (e.kind === "develop" && Object.entries(e.after).some(([p, d]) => back.has(p) && back.get(p) !== JSON.stringify(d ?? null))) ||
      (e.kind === "cuts" && parts.has(e.path) && JSON.stringify(parts.get(e.path)) !== JSON.stringify(e.after.segments));
    while (undoStack.length && lost(undoStack[undoStack.length - 1])) undoStack = undoStack.slice(0, -1);
  };
  saves.show = (to) => {
    const byPath = itemsByPath(to.map((s) => s.path));
    for (const s of to) {
      const it = byPath.get(s.path);
      if (it) Object.assign(it, { [s.field]: s.value });
    }
    // Steps that didn't come about are none to take back.
    const lost = (e: UndoEntry) => e.kind === "marks" && e.after.some((a) => byPath.has(a.path) && JSON.stringify(a) !== JSON.stringify(snapMarks([byPath.get(a.path)!])[0]));
    while (undoStack.length && lost(undoStack[undoStack.length - 1])) undoStack = undoStack.slice(0, -1);
    void refreshTags();
  };
  function showUndoToast(msg: string) {
    undoToast = msg;
    clearTimeout(undoToastTimer);
    undoToastTimer = setTimeout(() => (undoToast = null), 2600);
  }
  /** The open folder's items at `paths` (indexing the whole folder to find the
   *  one photo just marked was most of what a keystroke cost). */
  function itemsByPath(paths: string[]): Map<string, MediaItem> {
    const want = new Set(paths);
    const out = new Map<string, MediaItem>();
    for (const i of items) {
      if (!want.has(i.path)) continue;
      out.set(i.path, i);
      if (out.size === want.size) break;
    }
    return out;
  }
  function snapMarks(ts: MediaItem[]): MarkSnap[] {
    return ts.map((i) => ({ path: i.path, rating: i.rating, label: i.label, flag: i.flag, tags: [...i.tags] }));
  }
  /** Call AFTER a mutation, with the pre-mutation snapshot: pushes an undo entry
   *  (skipping no-ops) and doubles as the action log the user asked for. */
  function commitUndo(label: string, before: MarkSnap[]) {
    const byPath = itemsByPath(before.map((s) => s.path));
    const after = snapMarks(before.map((s) => byPath.get(s.path)).filter((i): i is MediaItem => !!i));
    if (JSON.stringify(before) === JSON.stringify(after)) return;
    undoStack = [...undoStack.slice(-(UNDO_CAP - 1)), { kind: "marks", label, before, after }];
    redoStack = [];
    api.logEvent(`MARK ${label} (${before.length} item${before.length === 1 ? "" : "s"})`);
  }
  function cutStep(s: CutStep) {
    const last = undoStack.at(-1);
    // A marker nudged frame by frame is one step.
    if (s.run && last?.kind === "cuts" && last.path === s.path && last.run === s.run) {
      undoStack = [...undoStack.slice(0, -1), { ...last, after: s.after }];
    } else undoStack = [...undoStack.slice(-(UNDO_CAP - 1)), { kind: "cuts", ...s }];
    redoStack = [];
    api.logEvent(`PARTS ${s.label}`);
  }
  /** Give a video these parts, wherever it is on show. */
  function putCuts(path: string, to: Cuts, from: Cuts) {
    const it = items.find((i) => i.path === path);
    if (it) it.ranges = to.segments.map((s) => ({ ...s }));
    rememberOpen(path, to.open);
    void saves.put("segments", [path], [to.segments], [from.segments], () => api.setVideoSegments(path, to.segments));
    (viewerOn ? remotePlayer : loupeComp)?.showCuts(path, to);
  }
  function applyCuts(e: CutsEntry, back: boolean): string {
    putCuts(e.path, back ? e.before : e.after, back ? e.after : e.before);
    // Go there, so that you see it; not while you're running through another one.
    const skimming = viewerOn ? viewerPlayer?.skim : loupeComp?.skimStats().skim;
    const other = active?.path !== e.path;
    if (other && !skimming) activatePath(e.path);
    return `${back ? "Undid" : "Redid"}: ${e.label}${other ? `, in ${basename(e.path)}` : ""}`;
  }

  /** Files have another path: every step that is about them goes along. */
  function followFiles(files: Moved[]) {
    const now = renamer(files);
    if (!now) return;
    const all = (l: UndoEntry[]) => l.map((e) => followed(e, now));
    undoStack = all(undoStack);
    redoStack = all(redoStack);
  }
  const pairsOf = (moved: [string, string][]) => moved.map(([from, to]) => ({ from, to }));
  /** Files on their way to another folder, or waiting for it. */
  const onTheWay = new Map<string, string>();
  const setOff = (job: string, paths: string[]) => paths.forEach((p) => onTheWay.set(plainPath(p), job));
  const arrived = (job: string) => onTheWay.forEach((j, p) => j === job && onTheWay.delete(p));
  /** The next step, once its files are where they are going: a mark written on the
   *  way would land on the old place. Null = there is nothing to do with it now. */
  async function nextStep(top: () => UndoEntry | undefined, none: string): Promise<UndoEntry | null> {
    while (filesOf(top()).some((p) => onTheWay.has(plainPath(p)))) {
      showUndoToast("Those files are being moved. This comes right after");
      await moveQueue;
      await new Promise((r) => setTimeout(r)); // never a loop that holds up the window
    }
    const e = top();
    if (!e) return (showUndoToast(none), null);
    if (loading) return (showUndoToast("One moment, the folder is still opening"), null);
    // A step on another drive than the open one waits there: each drive has its own
    // catalog and its own Trash, and this one's would be written to. A move finds the
    // drives of its files by itself.
    const file = e.kind === "move" ? undefined : filesOf(e)[0];
    const root = e.kind === "delete" ? e.root : file ? rootForDir(parentOf(file)) : "";
    if (!root || samePath(root, libInfo?.root ?? "") || (e.kind === "delete" && deleting?.run === e.run)) return e;
    showUndoToast(`${e.label}: that is on ${driveLabelOf(root)}. Open a folder there first`);
    return null;
  }
  /** Files back to the folders they were moved from, under the names they had. A
   *  job like any other. What was stopped stays a step to undo; what can't be
   *  moved (deleted since) doesn't, or it would block every step before it. */
  function takeBack(e: MoveEntry, back: boolean) {
    const put = (x: MoveEntry, undo: boolean) => (undo ? (undoStack = [...undoStack, x]) : (redoStack = [...redoStack, x]));
    if (back) undoStack = undoStack.filter((x) => x !== e);
    else redoStack = redoStack.filter((x) => x !== e);
    const ways = wayBack(e.files);
    const n = e.files.length;
    const what = `${n.toLocaleString()} file${n === 1 ? "" : "s"}`;
    const where = `${back ? "back " : ""}to ${basename(ways[0].dir) || driveLabelOf(ways[0].dir)}${ways.length > 1 ? ` and ${ways.length - 1} more folder${ways.length > 2 ? "s" : ""}` : ""}`;
    const job = `move-${++moveSeq}`;
    activity.start(job, { label: `Moving ${what} ${where}`, detail: movingFiles ? "Starts when the one before it is done" : undefined, queued: movingFiles, kind: "move", cancel: () => {
      skipMoves.add(job);
      if (!activity.jobs[job]?.queued) return void api.cancelJob(job);
      activity.finish(job, { state: "cancelled", detail: "Nothing was changed" });
      arrived(job);
      put(e, back);
    } });
    setOff(job, e.files.map((m) => m.to));
    const run = async () => {
      if (skipMoves.delete(job)) return;
      movingFiles = true;
      activity.update(job, { detail: undefined, queued: false });
      const went: Moved[] = [];
      let why = "";
      let again = false;
      try {
        for (const w of ways) {
          if (skipMoves.has(job)) break;
          const r = await api.moveMediaFiles(w.paths, w.dir, { job, names: w.names });
          went.push(...bareMoves(r.files));
          why ||= r.stopped_by ?? r.errors[0] ?? "";
          again = r.cancelled || !!r.stopped_by;
          if (again) break;
        }
      } catch (err) {
        why = String(err);
      }
      const stopped = skipMoves.delete(job);
      const done = new Set(went.map((m) => plainPath(m.from)));
      const left = e.files.filter((m) => !done.has(plainPath(m.to)));
      followFiles(went);
      // A step the other way, and what is left as a step this way again.
      if (went.length) put({ kind: "move", label: e.label, files: went }, !back);
      if (left.length && (again || stopped)) put({ ...e, files: left }, back);
      arrived(job);
      const said = `Moved ${went.length === n ? what : `${went.length} of ${what}`} ${where}`;
      if (!left.length) {
        activity.finish(job, { label: said });
        showUndoToast(said);
      } else if (stopped) activity.finish(job, { state: "cancelled", detail: went.length ? `${went.length} of ${n} moved before stopping` : "Nothing was changed" });
      else activity.finish(job, { state: "error", label: went.length ? said : `Couldn't move ${what} ${where}`, detail: why || "They aren't where they were any more" });
      api.logEvent(`${back ? "UNDO" : "REDO"} ${e.label}: ${went.length} of ${n}`);
      countsGen++;
      if (currentDir && went.length) {
        const first = went[0].to;
        await openFolder(currentDir, { selectPath: shownIn(openDirs, parentOf(first), settings.s.includeSub) ? first : null });
      }
    };
    moveQueue = moveQueue.then(run).catch((err) => api.logEvent(`UNDO of a move: ${err}`)).then(() => {
      movingFiles = false;
      arrived(job);
    });
  }
  /** The delete that is going on. It is a step to undo from its first moment:
   *  Ctrl+Z ends it after the file it is at, and brings back what went. */
  let deleting: { run: number; stop: boolean; ended: Promise<TrashOutcome | null> } | null = null;
  let deleteRuns = 0;
  function commitDeleteUndo(run: number, n: number) {
    undoStack = [...undoStack.slice(-(UNDO_CAP - 1)), { kind: "delete", label: `Delete ${n} file${n === 1 ? "" : "s"}`, stored: [], run, root: libInfo?.root ?? "" }];
    redoStack = [];
  }
  async function undoRunningDelete(d: NonNullable<typeof deleting>) {
    undoStack = undoStack.filter((e) => e.kind !== "delete" || e.run !== d.run);
    d.stop = true;
    let out: TrashOutcome | null | undefined;
    void d.ended.then((r) => (out = r));
    // Asked again until it ends: it may not have begun when this comes.
    while (out === undefined) {
      void api.cancelJob("trash-delete");
      await new Promise((r) => setTimeout(r, 60));
    }
    const went = out?.trashed ?? [];
    const back = went.length ? await api.restoreTrash(went, true) : { restored: 0, failed: [] as string[], why: null };
    const kept = (out?.deleted ?? 0) - went.length;
    showUndoToast(
      back.failed.length
        ? `${back.restored} came back, ${back.failed.length} couldn't be restored: see the Trash`
        : kept > 0
          ? `Stopped. ${kept} file${kept === 1 ? " is" : "s are"} in the Recycle Bin already`
          : back.restored
            ? `Delete undone: ${back.restored} file${back.restored === 1 ? "" : "s"} came back`
            : "Delete undone: nothing was deleted yet",
    );
    api.logEvent(`UNDO a running delete → restored ${back.restored}`);
    void refreshTrashCount();
    if (currentDir) await openFolder(currentDir);
  }
  /** Re-apply a snapshot: reconcile each item's marks to it and persist only the
   *  fields that actually differ (`from` = how the marks were until now). Files
   *  gone from the open folder are skipped; for those of other folders only the
   *  catalog changes. Answers how many there were, and shows them. */
  async function applySnaps(snaps: MarkSnap[], from: MarkSnap[]): Promise<{ done: number; away: string | null }> {
    const byPath = itemsByPath(snaps.map((s) => s.path));
    const here = active?.path;
    let tagsTouched = false;
    let done = 0;
    let away: string | null = null;
    // Saved together per value, like the marks themselves: one write for a
    // whole selection, not one per file.
    const writes = new Map<string, { field: Mark; its: Marked[]; was: MediaItem[Mark][]; save: (paths: string[]) => Promise<unknown> }>();
    // Called before the change, for what it was.
    const write = (field: Mark, to: unknown, it: MarkSnap, save: (paths: string[]) => Promise<unknown>) => {
      const key = `${field} ${to}`;
      const w = writes.get(key) ?? { field, its: [], was: [], save };
      writes.set(key, w);
      w.its.push(it);
      w.was.push((it as Marked)[field] as MediaItem[Mark]);
    };
    for (const [n, s] of snaps.entries()) {
      let it: MarkSnap | undefined = byPath.get(s.path);
      if (!it && !shownIn(openDirs, parentOf(s.path), settings.s.includeSub) && currentDir && samePath(rootForDir(s.path), rootForDir(currentDir))) {
        it = from[n]?.path === s.path ? { ...from[n] } : undefined;
        if (it) away = parentOf(s.path);
      }
      if (!it) continue;
      done++;
      if (it.rating !== s.rating) {
        write("rating", s.rating, it, (all) => api.setRatingMany(all, s.rating));
        it.rating = s.rating;
      }
      if (it.label !== s.label) {
        write("label", s.label, it, (all) => api.setLabelMany(all, s.label));
        it.label = s.label;
      }
      if (it.flag !== s.flag) {
        write("flag", s.flag, it, (all) => api.setFlagMany(all, s.flag));
        it.flag = s.flag;
      }
      const cur = it.tags;
      const plus = s.tags.filter((t) => !cur.includes(t));
      const minus = cur.filter((t) => !s.tags.includes(t));
      if (plus.length || minus.length) {
        write("tags", `${JSON.stringify([plus, minus])}`, it, async (all) => {
          for (const t of plus) await api.addTag(all, t);
          for (const t of minus) await api.removeTag(all, t);
        });
        it.tags = [...s.tags];
        tagsTouched = true;
      }
    }
    const saved = Promise.all([...writes.values()].map((w) => saves.add(w.field, w.its, w.was, w.save)));
    if (tagsTouched) void saved.then(refreshTags);
    // An undo you can't see is a guess: go to the photo it changed.
    if (byPath.size && !(here && byPath.has(here))) {
      const i = view.findIndex((x) => stacks.filesOf(x).some((f) => byPath.has(f.path)));
      if (i >= 0) {
        setActiveTo(i);
        requestAnimationFrame(scrollActive);
      }
    }
    return { done, away };
  }
  const saidOf = (what: string, label: string, r: { done: number; away: string | null }) =>
    r.done ? `${what}: ${label}${r.away ? `, in ${basename(r.away)}` : ""}` : `${label}: the file isn't here any more`;
  async function undoLast() {
    develop.save(); // a slider moved a moment ago is the last thing done
    const e = await nextStep(() => undoStack.at(-1), "Nothing to undo");
    if (!e) return;
    if (e.kind === "delete" && deleting?.run === e.run) return undoRunningDelete(deleting);
    if ((e.kind === "marks" || e.kind === "cuts") && noMarks()) return;
    if (e.kind === "move") return takeBack(e, true);
    if (e.kind === "delete") {
      // Files come back out of the Trash — a real filesystem move, and one that
      // can arrive mid-way through a run of rapid Ctrl+Z presses. Confirm before
      // undoing it, and never consume the entry unless the user says yes.
      const n = e.stored.length;
      openAsk({
        title: "Restore deleted files?",
        body: `${n} file${n === 1 ? "" : "s"} will be moved back out of the Trash to ${
          n === 1 ? "its" : "their"
        } original location.`,
        confirmLabel: `Restore ${n}`,
        onconfirm: async () => {
          undoStack = undoStack.slice(0, -1);
          const out = await api.restoreTrash(e.stored, true);
          showUndoToast(
            out.failed.length
              ? `Restored ${out.restored} · ${out.failed.length} couldn't be restored`
              : `Restored ${out.restored} file${out.restored === 1 ? "" : "s"}`,
          );
          api.logEvent(`UNDO ${e.label} → restored ${out.restored}`);
          if (inTrashFolder) trashItems = await api.listTrash().catch(() => []);
          if (currentDir) await openFolder(currentDir);
        },
      });
      return;
    }
    undoStack = undoStack.slice(0, -1);
    redoStack = [...redoStack, e];
    if (e.kind === "develop") await develop.write(e.before);
    showUndoToast(e.kind === "develop" ? `Undid: ${e.label}` : e.kind === "cuts" ? applyCuts(e, true) : saidOf("Undid", e.label, await applySnaps(e.before, e.after)));
    api.logEvent(`UNDO ${e.label}`);
  }
  async function redoLast() {
    const e = await nextStep(() => redoStack.at(-1), "Nothing to redo");
    if (!e) return;
    if ((e.kind === "marks" || e.kind === "cuts") && noMarks()) return;
    if (e.kind === "move") return takeBack(e, false);
    redoStack = redoStack.slice(0, -1);
    if (e.kind === "delete") return; // never re-delete from history (see DeleteEntry)
    undoStack = [...undoStack, e];
    if (e.kind === "develop") await develop.write(e.after);
    showUndoToast(e.kind === "develop" ? `Redid: ${e.label}` : e.kind === "cuts" ? applyCuts(e, false) : saidOf("Redid", e.label, await applySnaps(e.after, e.before)));
    api.logEvent(`REDO ${e.label}`);
  }

  function rate(r: number) {
    const ts = targets();
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    if (ts.length === 1) {
      const to = ts[0].rating === r ? 0 : r;
      ts[0].rating = to;
      void save("rating", ts, before, ([p]) => api.setRating(p, to));
    } else {
      // As for one: the rating they all have already comes off again.
      if (r && ts.every((i) => i.rating === r)) r = 0;
      for (const it of ts) it.rating = r;
      void save("rating", ts, before, (all) => api.setRatingMany(all, r));
    }
    commitUndo(r === 0 ? "Clear stars" : `Rate ${"★".repeat(r)}`, before);
  }
  function label(key: string) {
    const ts = targets();
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    if (ts.length === 1) {
      const to = ts[0].label === key ? null : key;
      ts[0].label = to;
      void save("label", ts, before, ([p]) => api.setLabel(p, to));
    } else {
      const next = ts.every((i) => i.label === key) ? null : key;
      for (const it of ts) it.label = next;
      void save("label", ts, before, (all) => api.setLabelMany(all, next));
    }
    commitUndo(`Label ${key}`, before);
  }
  function flag(f: "pick" | "reject") {
    const ts = targets();
    if (!ts.length || noMarks()) return;
    // Toggle semantics that match the Reject/Pick toolbar buttons (rejectSelected):
    // if EVERY target already carries this flag, pressing the key clears it on all
    // of them; otherwise it sets the flag on all. This makes X/P un-flag a whole
    // selection on the second press, not just single items.
    const before = snapMarks(ts);
    const next = ts.every((i) => i.flag === f) ? null : f;
    for (const it of ts) it.flag = next;
    void save("flag", ts, before, (all) => (all.length === 1 ? api.setFlag(all[0], next) : api.setFlagMany(all, next)));
    commitUndo(next === null ? `Un${f}` : f === "reject" ? "Reject" : "Pick", before);
  }
  function unset(ts = targets()) {
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    for (const it of ts) {
      it.rating = 0;
      it.label = null;
      it.flag = null;
    }
    void save("rating", ts, before, (all) => api.setRatingMany(all, 0));
    void save("label", ts, before, (all) => api.setLabelMany(all, null));
    void save("flag", ts, before, (all) => api.setFlagMany(all, null));
    commitUndo("Clear marks", before);
  }

  function clearRatings(ts = targets()) {
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    for (const it of ts) it.rating = 0;
    void save("rating", ts, before, (all) => api.setRatingMany(all, 0));
    commitUndo("Clear stars", before);
  }

  function clearLabels(ts = targets()) {
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    for (const it of ts) it.label = null;
    void save("label", ts, before, (all) => api.setLabelMany(all, null));
    commitUndo("Clear labels", before);
  }

  function clearFlags(ts = targets()) {
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    for (const it of ts) it.flag = null;
    void save("flag", ts, before, (all) => api.setFlagMany(all, null));
    commitUndo("Clear flags", before);
  }

  async function clearTagsOnTargets(ts = targets()) {
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    const tags = [...new Set(ts.flatMap((i) => i.tags))];
    for (const it of ts) it.tags = [];
    await save("tags", ts, before, async (all) => {
      for (const tag of tags) await api.removeTag(all, tag);
    });
    refreshTags();
    commitUndo("Clear tags", before);
  }

  async function clearAllMarks() {
    const ts = targets();
    unset(ts);
    await clearTagsOnTargets(ts);
  }

  const snapEvents = (ts: MediaItem[]) => ts.map((i) => ({ path: i.path, events: [...i.events] }));
  /** Remove every event membership from the selection (part of Clear metadata). */
  async function clearEventsOnTargets(ts = targets()) {
    if (!ts.length || noMarks()) return;
    const names = [...new Set(ts.flatMap((i) => i.events))];
    if (!names.length) return;
    const ids = names.flatMap((name) => eventByName.get(name)?.id ?? []);
    const before = snapEvents(ts);
    for (const it of ts) it.events = [];
    await save("events", ts, before, async (all) => {
      for (const id of ids) await api.removeFromEvent(id, all);
    });
    if (eventFilter && !items.some((i) => i.events.includes(eventFilter!))) eventFilter = null;
    await refreshEvents();
  }

  // ── Clear metadata dialog ─────────────────────────────────────────────────
  // Clearing used to be six one-shot menu items that each dismissed the popover,
  // so "drop the stars AND the colour AND the tags off these forty" was three
  // round trips. It is now one checklist applied in a single pass, and it is on
  // the right-click menu too, where a bulk selection actually lives.
  type ClearWhat = { stars: boolean; colors: boolean; flags: boolean; tags: boolean; events: boolean };
  let clearDialog = $state<ClearWhat | null>(null);
  let clearBusy = $state(false);
  let clearAny = $derived(
    !!clearDialog &&
      (clearDialog.stars || clearDialog.colors || clearDialog.flags || clearDialog.tags || clearDialog.events),
  );

  function openClearDialog() {
    if (!actionTargets.length) return;
    clearOpen = false;
    // Pre-tick only what the selection actually carries, so the default action
    // is "clear what is there" rather than a blank form.
    const ts = actionTargets;
    clearDialog = {
      stars: ts.some((i) => i.rating > 0),
      colors: ts.some((i) => i.label !== null),
      flags: ts.some((i) => i.flag !== null),
      tags: ts.some((i) => i.tags.length > 0),
      events: ts.some((i) => i.events.length > 0),
    };
  }

  async function runClearDialog() {
    const what = clearDialog;
    if (!what || clearBusy) return;
    clearBusy = true;
    // The same photos for all of it: with a filter for stars on, they are gone from
    // the list after the first step, and the next one would go to other photos.
    const ts = targets();
    try {
      // Marks first (they share one undo snapshot), then the many-to-many tables.
      if (what.stars) clearRatings(ts);
      if (what.colors) clearLabels(ts);
      if (what.flags) clearFlags(ts);
      if (what.tags) await clearTagsOnTargets(ts);
      if (what.events) await clearEventsOnTargets(ts);
    } finally {
      clearBusy = false;
      clearDialog = null;
    }
  }

  // ── tags ──────────────────────────────────────────────────────────────────
  async function addTagToTargets() {
    const tag = tagInput.trim();
    const ts = targets();
    if (!tag || !ts.length || noMarks()) return;
    const before = snapMarks(ts);
    for (const it of ts) if (!it.tags.includes(tag)) it.tags = [...it.tags, tag];
    tagInput = "";
    await save("tags", ts, before, (all) => api.addTag(all, tag));
    refreshTags();
    commitUndo(`Tag "${tag}"`, before);
  }
  /** Tags shown on the info bar. For a multi-selection this is the INTERSECTION
   *  — the tags every selected photo carries — so the × next to one always means
   *  the same thing: remove it from everything you have selected. Showing the
   *  union would offer to remove a tag from photos that never had it. */
  let targetTags = $derived.by(() => {
    const ts = actionTargets;
    if (!ts.length) return [] as string[];
    let acc = [...ts[0].tags];
    for (let i = 1; i < ts.length && acc.length; i++) {
      const s = new Set(ts[i].tags);
      acc = acc.filter((t) => s.has(t));
    }
    return acc;
  });

  /** Remove a tag from the whole selection. Adding was already bulk; removal was
   *  not, which made "tag these forty, then untag them" a forty-click undo. */
  async function removeTagFromTargets(tag: string) {
    const ts = targets();
    if (!ts.length || noMarks()) return;
    const before = snapMarks(ts);
    for (const it of ts) it.tags = it.tags.filter((t) => t !== tag);
    await save("tags", ts, before, (all) => api.removeTag(all, tag));
    refreshTags();
    if (tagFilter === tag && !items.some((i) => i.tags.includes(tag))) tagFilter = null;
    commitUndo(`Untag "${tag}"${ts.length > 1 ? ` (${ts.length})` : ""}`, before);
  }

  // ── events (virtual collections) ──────────────────────────────────────────
  // Membership is metadata, so every mutation is applied optimistically to the
  // in-memory items AND persisted; nothing here reloads the folder, which would
  // cost a full re-walk just to add a tag-like mark. Events are deliberately
  // OUTSIDE the undo stack for now — like tags they are additive and reversible
  // from the same menu, and the stack's snapshot shape covers marks only.
  async function refreshEvents() {
    try {
      allEvents = await api.listEvents();
    } catch {
      allEvents = [];
    }
  }

  async function addTargetsToEvent(id: number, name: string, ts = targets()) {
    if (!ts.length || noMarks()) return;
    const before = snapEvents(ts);
    for (const it of ts) if (!it.events.includes(name)) it.events = [...it.events, name];
    await save("events", ts, before, (all) => api.addToEvent(id, all));
    await refreshEvents();
  }

  async function removeTargetsFromEvent(id: number, name: string) {
    const ts = targets();
    if (!ts.length || noMarks()) return;
    const before = snapEvents(ts);
    for (const it of ts) it.events = it.events.filter((e) => e !== name);
    await save("events", ts, before, (all) => api.removeFromEvent(id, all));
    if (eventFilter === name && !items.some((i) => i.events.includes(name))) eventFilter = null;
    await refreshEvents();
  }

  function newEventForTargets() {
    const ts = targets();
    if (!ts.length || noMarks()) return;
    openAsk({
      title: "New event",
      body: `Name this event — the ${ts.length} selected item${ts.length === 1 ? "" : "s"} will start it. Events span folders, so anything you add later joins the same block wherever it lives.`,
      input: { placeholder: "Monar trip" },
      confirmLabel: "Create",
      onconfirm: async (name) => {
        try {
          const id = await api.createEvent(name);
          // The ones that were counted, as they are in the list now.
          await addTargetsToEvent(id, name, [...itemsByPath(ts.map((i) => i.path)).values()]);
          // Make the result visible immediately. Creating an event and seeing
          // nothing change is the whole failure this replaces, so if the current
          // sort can't draw a banner, move to the one that can.
          if (!settings.s.eventRail) settings.set({ eventRail: true });
          if (!eventRailPossible) {
            settings.set({ sortBy: "capture" });
            maybeFetchCaptures();
          }
        } catch (e) {
          openAsk({ title: "Could not create the event", body: String(e) });
        }
      },
    });
  }

  /** Make the active item the face of one of its events. */
  async function setEventCoverFromActive(ev: EventInfo) {
    if (!active || loading) return;
    const path = active.path;
    await saves.put("cover", [`event ${ev.id}`], [path], [ev.cover_rel], async () => {
      await api.setEventCover(ev.id, path);
      void refreshEvents();
    });
  }

  function renameEventPrompt(ev: EventInfo) {
    openAsk({
      title: "Rename event",
      body: `“${ev.name}” — ${ev.count} item${ev.count === 1 ? "" : "s"}.`,
      input: { value: ev.name },
      confirmLabel: "Rename",
      onconfirm: async (name) => {
        try {
          await api.renameEvent(ev.id, name);
        } catch (e) {
          openAsk({ title: "Could not rename the event", body: String(e) });
          return;
        }
        for (const it of items) {
          if (it.events.includes(ev.name)) it.events = it.events.map((e) => (e === ev.name ? name : e));
        }
        if (eventFilter === ev.name) eventFilter = name;
        await refreshEvents();
      },
    });
  }

  function renameCameraPrompt(name: string) {
    const own = origins.ownName(name);
    openAsk({
      title: "Name this camera",
      body: own ? `The files call it ${own}. Type that again to undo.` : `“${name}” is what the files call it. Give two cameras the same name to list them as one.`,
      input: { value: name },
      confirmLabel: "Save",
      onconfirm: (to) => origins.rename(name, to),
    });
  }

  function deleteEventPrompt(ev: EventInfo) {
    openAsk({
      title: `Delete the event “${ev.name}”?`,
      body: `The ${ev.count} photo${ev.count === 1 ? "" : "s"} in it are not touched — only the grouping goes away. Nothing is removed from disk.`,
      confirmLabel: "Delete event",
      onconfirm: async () => {
        try {
          await api.deleteEvent(ev.id);
        } catch (e) {
          openAsk({ title: "Could not delete the event", body: String(e) });
          return;
        }
        for (const it of items) {
          if (it.events.includes(ev.name)) it.events = it.events.filter((e) => e !== ev.name);
        }
        if (eventFilter === ev.name) eventFilter = null;
        await refreshEvents();
      },
    });
  }

  // ── folder management ─────────────────────────────────────────────────────
  /** Create a subfolder under `parent` — the other half of drag-to-move: you
   *  can build the destination without leaving the app. */
  function newSubfolderPrompt(parent: string) {
    openAsk({
      title: "New subfolder",
      body: `Inside ${basename(parent)}.`,
      input: { placeholder: "Folder name" },
      confirmLabel: "Create",
      onconfirm: async (name) => {
        try {
          const created = await api.createFolder(parent, name);
          await api.clearFolderCounts();
          countsGen++;
          // Re-list the tree and walk it open to the new folder, so it's in
          // view the moment it exists (it used to stay hidden until a restart).
          treeGen++;
          revealPath = created;
          // If files are staged for a move, land them straight in the new
          // folder — "make a folder for these" is the whole reason to be here.
          if (cutPaths.length) await movePathsTo(cutPaths, created);
        } catch (e) {
          openAsk({ title: "Could not create the folder", body: String(e) });
        }
      },
    });
  }

  // ── catalog integrity (missing files) ─────────────────────────────────────
  /** Verify the catalog against the disk and auto-reconnect what moved. Runs on
   *  launch (see settings.scanOnLaunch) and on demand from the folder menu. */
  async function runCatalogScan(opts: { announce?: boolean } = {}) {
    if (scanning) return;
    scanning = true;
    const job = "catalog-scan";
    activity.start(job, { label: "Looking for moved files" });
    try {
      const r = await api.catalogScan(true);
      followFiles(pairsOf(r.moved));
      missingRels = r.still_missing ? await api.listMissing().catch(() => []) : [];
      activity.finish(job);
      api.logEvent(
        `CATALOG-SCAN tracked=${r.tracked} missing=${r.missing} relinked=${r.relinked} unresolved=${r.still_missing} ${r.elapsed_ms}ms`,
      );
      if (r.relinked) {
        activity.notify("catalog-relink", `Found ${r.relinked} moved file${r.relinked === 1 ? "" : "s"}, marks and all`);
      }
      // At start-up only news gets a box: a file already reported stays in the
      // sidebar's "Missing on this drive" without another one at every launch.
      const news = missingNews(missingRels);
      if (r.still_missing && (opts.announce || news)) {
        const one = r.still_missing === 1;
        openAsk({
          title: `${r.still_missing} file${one ? "" : "s"} could not be found`,
          body:
            (r.relinked ? `${r.relinked} moved file${r.relinked === 1 ? " was" : "s were"} found again and reconnected. ` : "") +
            `${one ? "It keeps its" : "They keep their"} ratings, labels, tags and events, and ${one ? "shows" : "show"} as “?” in the grid. ` +
            `“Missing on this drive” in the sidebar lists ${one ? "it" : "them"}, so you can point FoxCull at the file or remove it from the catalog.`,
        });
      } else if (opts.announce) {
        openAsk({
          title: "Nothing is missing",
          body: `${r.tracked} file${r.tracked === 1 ? "" : "s"} with marks checked${r.relinked ? `, ${r.relinked} moved one${r.relinked === 1 ? "" : "s"} reconnected` : ""}.`,
        });
      }
      if (currentDir) await openFolder(currentDir);
      return r;
    } catch (e) {
      activity.finish(job, { state: "cancelled" });
      if (opts.announce && String(e) !== "stopped") openAsk({ title: "Moved files couldn't be looked for", body: `${String(e)}.` });
      return null;
    } finally {
      scanning = false;
    }
  }

  /** Is any of these missing files one we haven't told about yet? Remembers
   *  them, per drive, and forgets those that are back. */
  function missingNews(rels: string[]): boolean {
    const key = "foxcull-missing-told-v1";
    const drive = currentDir ? driveRootOf(currentDir) : "";
    try {
      const told = JSON.parse(localStorage.getItem(key) ?? "{}") as Record<string, string[]>;
      const known = new Set(told[drive] ?? []);
      localStorage.setItem(key, JSON.stringify({ ...told, [drive]: rels }));
      return rels.some((r) => !known.has(r));
    } catch {
      return rels.length > 0;
    }
  }

  // ── the missing-files list ────────────────────────────────────────────────
  // "1 file missing · Re-check" was a dead end: it named a count and offered no
  // way to find out WHICH file, and the "?" tile only appears if you happen to
  // open the folder the file used to be in. This lists them with their old
  // paths and takes you there.
  let missingOpen = $state(false);
  async function openMissingList() {
    missingRels = await api.listMissing().catch(() => []);
    missingOpen = true;
  }
  /** Jump to the folder a missing entry used to live in, so its "?" tile is on
   *  screen with its right-click actions. */
  async function goToMissing(rel: string) {
    const root = libInfo?.root;
    if (!root) return;
    const dir = rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "";
    const abs = (root.replace(/[\\/]+$/, "") + "\\" + dir.replace(/\//g, "\\")).replace(/\\+$/, "");
    missingOpen = false;
    await openFolder(abs || root);
  }

  /** Point one "?" entry at the real file — and, like Lightroom's "find nearby
   *  missing photos", reconnect the rest of its old folder from the folder the
   *  file was found in: when one file of a folder moved, the folder moved. */
  async function locateMissingFile(item: MediaItem) {
    const picked = await api.pickMediaFile();
    if (!picked) return;
    try {
      await api.relinkMissing(item.rel, picked);
      followFiles([{ from: item.path, to: picked }]);
      const oldDir = item.rel.includes("/") ? item.rel.slice(0, item.rel.lastIndexOf("/")) : "";
      let more = 0;
      // Not from the drive root: there "the same folder" is the whole drive,
      // and a filename match could pick up an unrelated IMG_0001.
      const rest = oldDir ? await api.relinkFolder(oldDir, parentOf(picked)).catch(() => null) : null;
      if (rest) followFiles(pairsOf(rest.moved));
      more = rest?.relinked ?? 0;
      if (more) showUndoToast(`${item.name} is back, and ${more} more from its folder`);
      missingRels = await api.listMissing().catch(() => []);
      if (currentDir) await openFolder(currentDir, { selectPath: picked });
    } catch (e) {
      openAsk({ title: "Could not reconnect that file", body: String(e) });
    }
  }

  /** "The whole folder moved over there" — relink every "?" under this item's
   *  old folder against a folder the user picks. */
  async function locateMissingFolder(item: MediaItem) {
    const dir = await api.pickFolder();
    if (!dir) return;
    const relDir = item.rel.includes("/") ? item.rel.slice(0, item.rel.lastIndexOf("/")) : "";
    try {
      const r = await api.relinkFolder(relDir, dir);
      followFiles(pairsOf(r.moved));
      missingRels = await api.listMissing().catch(() => []);
      if (currentDir) await openFolder(currentDir);
      openAsk({
        title: r.relinked ? `Reconnected ${r.relinked} file${r.relinked === 1 ? "" : "s"}` : "Nothing matched",
        body: r.unresolved.length
          ? `${r.unresolved.length} entr${r.unresolved.length === 1 ? "y" : "ies"} had no match in that folder and still show as “?”.`
          : "Every missing entry from that folder found its file.",
      });
    } catch (e) {
      openAsk({ title: "Could not reconnect that folder", body: String(e) });
    }
  }

  /** Drop the metadata of "?" entries the user confirms are gone for good. */
  function forgetMissingTargets(ts: MediaItem[]) {
    const gone = ts.filter((i) => i.missing);
    if (!gone.length) return;
    confirmRemoveMissing(gone.map((i) => i.rel), gone.length === 1 ? `“${gone[0].name}”` : `${gone.length} missing items`);
  }

  function confirmRemoveMissing(rels: string[], what: string) {
    if (!rels.length) return;
    openAsk({
      title: `Remove ${what} from the catalog?`,
      body: "Their ratings, labels, tags and events are deleted from the catalog. Nothing on disk changes: this only applies to entries whose file is already gone.\n\nIf a drive is unplugged, its files look missing too. Plug it in first.",
      confirmLabel: rels.length === 1 ? "Remove" : `Remove ${rels.length}`,
      onconfirm: async () => {
        await api.forgetMissing(rels).catch(() => {});
        missingRels = await api.listMissing().catch(() => []);
        if (currentDir) await openFolder(currentDir);
      },
    });
  }

  /** A folder's catalog-relative path on the active drive, or null when the
   *  folder is on another drive (whose catalog isn't the one open). */
  function relOfDir(path: string): string | null {
    const root = libInfo?.root;
    if (!root || !samePath(driveRootOf(path), root)) return null;
    const r = root.replace(/[\\/]+$/, "");
    const p = path.replace(/[\\/]+$/, "");
    if (samePath(p, r)) return "";
    return p.slice(r.length).replace(/^[\\/]+/, "").replace(/\\/g, "/");
  }
  /** Missing entries at or below a folder, from the last catalog check. */
  function missingUnder(path: string, list = missingRels): string[] | null {
    const rel = relOfDir(path);
    if (rel === null) return null;
    const pre = rel.toLowerCase() + "/";
    return list.filter((m) => rel === "" || m.toLowerCase() === rel.toLowerCase() || m.toLowerCase().startsWith(pre));
  }
  /** Folder menu → "Remove missing items": everything missing under it, at
   *  any depth, in one go (it used to take a right-click per tile). */
  async function removeMissingUnder(path: string) {
    const fresh = await api.listMissing().catch(() => missingRels);
    missingRels = fresh;
    const rels = missingUnder(path, fresh) ?? [];
    if (!rels.length) {
      openAsk({ title: "Nothing missing here", body: `Every catalog entry under ${basename(path) || path} still has its file.` });
      return;
    }
    confirmRemoveMissing(rels, `${rels.length} missing item${rels.length === 1 ? "" : "s"} under “${basename(path) || path}”`);
  }

  function selectAllFiltered() {
    choose(these(view, choice(), view.map((i) => i.path), stacks.filesOf));
  }
  function rejectSelected() {
    const sel = targets();
    if (!sel.length || noMarks()) return;
    const before = snapMarks(sel);
    const next = sel.every((i) => i.flag === "reject") ? null : "reject";
    for (const it of sel) it.flag = next;
    void save("flag", sel, before, (all) => api.setFlagMany(all, next));
    commitUndo(next === null ? "Unreject" : "Reject", before);
  }

  function gridCellClick(e: MouseEvent, i: number) {
    const it = view[i];
    if (!it) return;
    if (e.shiftKey && (e.ctrlKey || e.metaKey)) {
      // Add a range to what's already selected (Finder / Explorer behaviour):
      // select a range, Cmd-click some out, then Cmd+Shift-click another range
      // in, without losing the first. The anchor stays put.
      choose(reach(view, choice(), i, stacks.filesOf, true));
      scrollActive();
    } else if (e.shiftKey) {
      setActiveTo(i, { extend: true });
    } else if (e.ctrlKey || e.metaKey) {
      choose(toggle(view, choice(), i, stacks.filesOf));
      if (activeIndex === i) scrollActive(); // clicked out: you may be on one far away
    } else {
      setActiveTo(i);
    }
  }

  // ── right-click context menu (replaces the webview's native menu) ─────────

  async function copyPath(p: string) {
    try {
      await navigator.clipboard.writeText(p);
    } catch {
      /* clipboard unavailable — ignore */
    }
  }

  function mediaMenuEntries(ctx: MediaItem, ts: MediaItem[]): MenuEntry[] {
    const allPick = ts.length > 0 && ts.every((i) => i.flag === "pick");
    const allReject = ts.length > 0 && ts.every((i) => i.flag === "reject");
    // A "?" entry has no file behind it, so the menu becomes a relink menu:
    // everything that would touch the disk is replaced by the three ways out —
    // point at the file, point at the folder it moved to, or forget it.
    if (ts.some((i) => i.missing)) {
      const gone = ts.filter((i) => i.missing);
      return [
        {
          label: "Locate this file…",
          icon: "🔎",
          disabled: gone.length !== 1,
          action: () => locateMissingFile(gone[0] ?? ctx),
        },
        {
          label: "Locate the folder it moved to…",
          icon: "📁",
          action: () => locateMissingFolder(gone[0] ?? ctx),
        },
        { label: "Check the whole catalog again", icon: "↻", action: () => runCatalogScan({ announce: true }) },
        { separator: true },
        ...(missingInView > gone.length
          ? [{
              label: `Select all ${missingInView} missing items here`,
              icon: "▦",
              action: () => choose(these(view, choice(), view.filter((i) => i.missing).map((i) => i.path), stacks.filesOf)),
            }]
          : []),
        ...(gone.length < ts.length
          ? [{
              label: `Select only the ${ts.length - gone.length} that exist`,
              icon: "▣",
              action: () => choose(these(view, choice(), ts.filter((i) => !i.missing).map((i) => i.path), stacks.filesOf)),
            }]
          : []),
        {
          // Always says how many, and in a mixed selection that only the
          // missing ones go: the linked files in it are left alone.
          label:
            gone.length < ts.length
              ? `Remove the ${gone.length} missing of these ${ts.length} from the catalog…`
              : gone.length > 1
                ? `Remove ${gone.length} missing items from the catalog…`
                : "Remove this missing item from the catalog…",
          icon: "⌫",
          danger: true,
          action: () => forgetMissingTargets(gone),
        },
        { separator: true },
        { label: "Copy the path it used to have", icon: "⧉", action: () => copyPath(ctx.path) },
      ];
    }

    // Inside the Trash folder the menu is about disposition, not culling. The
    // items themselves are ordinary media here — previewable, playable, sortable
    // — which was the whole point of making the folder visible.
    if (inTrashFolder) {
      const rows = ts.map(trashRowFor).filter((r): r is TrashItem => !!r);
      const one = trashRowFor(ctx);
      const n = rows.length > 1 ? ` ${rows.length} files` : "";
      const originAbs = one && libInfo ? `${libInfo.root.replace(/[\\/]+$/, "")}/${originFolder(one.orig) === driveLabelOf(libInfo.root) ? "" : originFolder(one.orig)}` : null;
      return [
        { label: `Restore${n}`, icon: "↩", keys: "R", disabled: !rows.length, action: () => restoreSelected(rows) },
        { label: `Delete permanently${n}…`, icon: "⌫", keys: "Del", danger: true, disabled: !rows.length, action: () => purgeSelected(rows) },
        { separator: true },
        ...(viewerOn
          ? []
          : [
              {
                label: viewMode === "loupe" ? "Back to the grid" : "Preview in Focus",
                icon: viewMode === "loupe" ? "▦" : "⛶",
                keys: "Enter",
                action: () => setView(viewMode === "loupe" ? "grid" : "loupe"),
              } as MenuEntry,
            ]),
        { label: ctx.kind === "video" ? "Open in the default player" : "Open in the default app", icon: "▶", action: () => api.openExternal(ctx.path) },
        { separator: true },
        ...(originAbs ? [{ label: `Show original folder (${originFolder(one!.orig)})`, icon: "⤴", action: () => api.reveal(originAbs) } as MenuEntry] : []),
        { label: REVEAL, icon: "⤴", action: () => api.reveal(ctx.path) },
      ];
    }

    const videos = ts.filter((i) => i.kind === "video").length;
    const stills = ts.length - videos;
    const same = <T,>(f: (i: MediaItem) => T): T | null => (ts.every((i) => f(i) === f(ts[0])) ? f(ts[0]) : null);

    // Events: a tick means the whole selection is in it, and choosing it again
    // takes it out.
    const inAll = (name: string) => ts.length > 0 && ts.every((i) => i.events.includes(name));
    const newEvent: MenuEntry = { label: "New event…", icon: "＋", action: newEventForTargets };
    const covers = ctx.events.map((name) => eventByName.get(name)).filter((ev): ev is EventInfo => !!ev && ev.cover_rel !== ctx.rel);
    const events: MenuEntry = allEvents.length
      ? {
          label: "Events",
          icon: "✦",
          sub: [
            ...allEvents.map((ev): MenuEntry => {
              const on = inAll(ev.name);
              return { label: ev.name, on, action: () => (on ? removeTargetsFromEvent(ev.id, ev.name) : addTargetsToEvent(ev.id, ev.name)) };
            }),
            { separator: true },
            newEvent,
            ...covers.map((ev): MenuEntry => ({ label: `Use as the cover of “${ev.name}”`, icon: "★", action: () => setEventCoverFromActive(ev) })),
          ],
        }
      : { ...newEvent, icon: "✦" };

    // Most used first: look, decide, send somewhere, organise, the file itself.
    return [
      ...(ts.length > 1 ? [{ header: kindsOf(ts) } as MenuEntry] : []),
      ...(viewerOn
        ? []
        : [{ label: viewMode === "loupe" ? "Back to the grid" : "Open in Focus", icon: viewMode === "loupe" ? "▦" : "⛶", keys: "Enter", action: () => setView(viewMode === "loupe" ? "grid" : "loupe") } as MenuEntry]),
      ...(ts.length >= 2 && ts.length <= 4 ? [{ label: "Compare side by side", icon: "◫", keys: "C", action: toggleCompare } as MenuEntry] : []),
      { separator: true },
      { stars: same((i) => i.rating), set: rate },
      { colour: same((i) => i.label), set: label },
      { label: "Pick", icon: "✓", keys: "P", on: allPick, action: () => flag("pick") },
      { label: "Reject", icon: "✕", keys: "X", on: allReject, action: () => flag("reject") },
      { separator: true },
      ...(forFilm(ts).length
        ? [
            { label: openFilm.now ? `Add to “${openFilm.now.name}”` : stills ? `Make a film with ${ts.length === 1 ? "it" : "them"}` : "Edit", icon: "✎", keys: "E", action: () => void toEdit() } as MenuEntry,
            ...(openFilm.now ? [{ label: `Start a new film with ${ts.length === 1 ? "it" : "them"}`, icon: "✦", keys: `${isMac ? "⇧" : "Shift+"}E`, action: () => void toEdit(true) } as MenuEntry] : []),
          ]
        : []),
      ...(videos >= 2 ? [{ label: "Merge into one video…", icon: "⧉", action: openMerge } as MenuEntry] : []),
      ...(videos ? [{ label: videos > 1 ? `Export clips of ${videos} videos…` : "Export clips…", icon: "⇩", keys: stills ? undefined : `${MOD}${isMac ? "⇧" : "Shift+"}E`, action: () => openClips(ownFiles(ts.filter((i) => i.kind === "video"))) } as MenuEntry] : []),
      ...(videos ? [{ label: "Make a reel to music…", icon: "♫", action: () => void openReel() } as MenuEntry] : []),
      ...(stills
        ? [
            {
              label: "Develop",
              icon: "≡",
              sub: [
                { label: stills > 1 ? `Auto for ${stills} photos` : "Auto", icon: "⚡", keys: "A", action: () => void develop.autoMany(developTargets.map((i) => i.path)) },
                { label: "Looks…", icon: "▦", action: openDevelopMenu },
                { separator: true },
                { label: "Copy settings", icon: "⧉", keys: `${MOD}${isMac ? "⇧" : "Shift+"}C`, disabled: !develop.saved.has(ctx.path), action: () => develop.copy(ctx.path) },
                { label: "Paste settings", icon: "⤓", keys: `${MOD}${isMac ? "⇧" : "Shift+"}V`, disabled: !develop.clip, action: () => develop.paste(developTargets.map((i) => i.path)) },
                { label: "Reset", icon: "⟲", disabled: !ts.some((i) => develop.saved.has(i.path)), action: () => develop.resetMany(developTargets.map((i) => i.path)) },
                { separator: true },
                { label: developShown ? "Close the panel" : "Open the panel", icon: "⛶", keys: ctx.kind === "video" ? undefined : "E", action: toggleDevelop },
              ],
            } as MenuEntry,
            { label: stills > 1 ? `Export ${stills} photos…` : "Export photo…", icon: "⇩", keys: videos ? undefined : `${MOD}${isMac ? "⇧" : "Shift+"}E`, action: () => openExport(ts) } as MenuEntry,
          ]
        : []),
      { separator: true },
      events,
      ...(selected.size > 1 ? [] : stackMenu(ctx)),
      { separator: true },
      ...(forFilm(ts).length ? [{ label: "Copy, to paste in Edit", icon: "⧉", keys: `${MOD}C`, action: () => void copyClips() } as MenuEntry] : []),
      { label: "Cut, to move to another folder", icon: "✂", keys: `${MOD}X`, action: cutSelection },
      { label: ctx.kind === "video" ? "Open in the default player" : "Open in the default app", icon: "▶", action: () => api.openExternal(ctx.path) },
      { label: REVEAL, icon: "⤴", action: () => api.reveal(ctx.path) },
      { label: "Copy file path", icon: "⧉", action: () => copyPath(ctx.path) },
      { separator: true },
      { label: "Clear metadata…", icon: "⟲", action: openClearDialog },
    ];
  }

  /** "3 videos, 1 photo", for a menu about several things. */
  function kindsOf(ts: MediaItem[]): string {
    const n = (k: string, one: string, many: string) => {
      const c = ts.filter((i) => i.kind === k).length;
      return c ? `${c} ${c === 1 ? one : many}` : "";
    };
    return [n("image", "photo", "photos"), n("raw", "RAW", "RAWs"), n("video", "video", "videos")].filter(Boolean).join(", ") || `${ts.length} items`;
  }

  /** An event in the sidebar: what the list in Arrange used to do. */
  function openEventMenu(e: MouseEvent, ev: EventInfo) {
    e.preventDefault();
    e.stopPropagation();
    const on = eventFilter === ev.name;
    menu = {
      x: e.clientX,
      y: e.clientY,
      entries: [
        { label: on ? "Show everything again" : "Show only this event", icon: "✦", action: () => (eventFilter = on ? null : ev.name) },
        { separator: true },
        { label: "Rename…", icon: "✎", action: () => renameEventPrompt(ev) },
        { label: "Delete the event…", icon: "⌫", danger: true, action: () => deleteEventPrompt(ev) },
      ],
    };
  }

  function openPersonMenu(e: MouseEvent, p: Person) {
    e.preventDefault();
    e.stopPropagation();
    const page = () => {
      people.focus = p.id;
      people.page = "everyone";
    };
    const on = people.picked.has(p.id);
    menu = {
      x: e.clientX,
      y: e.clientY,
      entries: [
        { label: on ? "Show everybody again" : "Show only their photos", icon: "◎", action: () => (on ? people.clear() : people.pick(p.id)) },
        { separator: true },
        { label: "Rename…", icon: "✎", action: () => renamePersonPrompt(p) },
        { label: "Their faces, wrong ones, merging…", icon: "▦", action: page },
      ],
    };
  }
  function renamePersonPrompt(p: Person) {
    openAsk({
      title: "Rename",
      body: "The name of somebody else you know puts the two together.",
      input: { value: p.name ?? "" },
      confirmLabel: "Save",
      onconfirm: async (to) => {
        await facesApi.name(p.id, to).catch((e) => showUndoToast(String(e)));
      },
    });
  }

  function openContextMenu(e: MouseEvent, ctx: MediaItem, i: number) {
    e.preventDefault();
    // Focus the right-clicked item unless it's already in a multi-selection.
    if (!(selected.size > 1 && chosen(ctx))) setActiveTo(i);
    else choose({ ...choice(), at: i });
    menu = { x: e.clientX, y: e.clientY, entries: mediaMenuEntries(ctx, targets()) };
  }

  async function refreshFolderPath(path: string) {
    await api.clearFolderCounts();
    countsGen++;
    if (currentDir && openDirs.some((d) => samePath(d, path))) {
      await openFolder(currentDir);
    }
  }

  // Settings is one sheet (SettingsSheet.svelte); Excluded folders is a page
  // inside it, so the rules are re-applied once, when the sheet closes, and
  // only if they changed while it was open.
  function openSettings(page?: SettingsPage) {
    closeAllPopovers();
    if (page) settingsPage = page;
    excludesBefore = JSON.stringify(settings.s.scanExcludes);
    settingsOpen = true;
  }
  function closeSettings() {
    if (!settingsOpen) return;
    settingsOpen = false;
    if (JSON.stringify(settings.s.scanExcludes) !== excludesBefore) void applyScanExcludes();
  }
  function setFilmstripDock(v: FilmstripPos) {
    if (v !== "hidden") lastDock = v;
    // Record the intent for THIS view too, or the next view change would
    // undo the choice made here.
    settings.set({ filmstripPos: v, stripShow: { ...settings.s.stripShow, [viewMode]: v !== "hidden" } });
  }

  /** Push the rules to the backend and redo everything they affect: the tree
   *  re-lists, the badges recount, and the open folder re-scans. */
  async function applyScanExcludes() {
    await api.setScanExcludes($state.snapshot(settings.s.scanExcludes));
    await api.clearFolderCounts();
    treeGen++;
    if (currentDir) await openFolder(currentDir);
  }

  async function excludeFolder(path: string) {
    const ex = settings.s.scanExcludes;
    if (!ex.paths.some((p) => samePath(p, path))) {
      await settings.set({ scanExcludes: { ...ex, paths: [...ex.paths, path] } });
    }
    showUndoToast(`${basename(path)} is left out from now on. Settings has the list`);
    // The open folder itself can't vanish under the user; only its insides can.
    await applyScanExcludes();
  }

  function openFolderContextMenu(e: MouseEvent, path: string) {
    e.preventDefault();
    e.stopPropagation();
    const opened = { x: e.clientX, y: e.clientY, entries: folderMenuEntries(path, missingUnder(path)) };
    menu = opened;
    // The cached missing list is only as fresh as the last catalog check;
    // refresh it so the menu can say how many, then relabel if still open.
    if (relOfDir(path) !== null) {
      void api.listMissing().then((fresh) => {
        missingRels = fresh;
        // ($state proxies the object, so identity can't tell; the spot can.)
        if (menu && menu.x === opened.x && menu.y === opened.y) menu = { ...opened, entries: folderMenuEntries(path, missingUnder(path, fresh)) };
      }, () => {});
    }
  }

  function folderMenuEntries(path: string, missingHere: string[] | null): MenuEntry[] {
    const isOpen = openDirs.some((d) => samePath(d, path));
    const pinned = !!settings.s.pinned?.some((p) => samePath(p, path));
    const cut = cutPaths.length;
    return [
      ...(isOpen && !several ? [] : [{ label: several ? "Open only this one" : "Open", icon: "📁", action: () => pickFolder(path) } as MenuEntry]),
      ...(isOpen && several ? [{ label: "Leave out of what's shown", icon: "−", keys: `${MOD}click`, action: () => openFolders(toggleFolder(openDirs, path), "") } as MenuEntry] : []),
      ...(!isOpen && currentDir && !inTrashFolder && samePath(rootForDir(path), rootForDir(currentDir)) ? [{ label: "Show together with what's open", icon: "＋", keys: `${MOD}click`, action: () => openFolders([...openDirs, path], path) } as MenuEntry] : []),
      { label: "Refresh", icon: "↻", action: () => refreshFolderPath(path) },
      { separator: true },
      ...(cut ? [{ label: `Move ${cut} file${cut === 1 ? "" : "s"} here`, icon: "⇥", keys: isOpen && !several ? `${MOD}V` : undefined, action: () => movePathsTo(cutPaths, path) } as MenuEntry] : []),
      { label: cut ? `New subfolder for ${cut === 1 ? "it" : "them"}…` : "New subfolder…", icon: "＋", action: () => newSubfolderPrompt(path) },
      { separator: true },
      pinned
        ? { label: "Unpin from the sidebar", icon: "−", action: () => void settings.set({ pinned: settings.s.pinned.filter((p) => !samePath(p, path)) }) }
        : { label: "Pin to the sidebar", icon: "📌", action: () => void settings.set({ pinned: [...(settings.s.pinned ?? []), path] }) },
      {
        // The old toolbar "Prepare" (also in Settings → Speed & storage):
        // worth it on slow cards and disks only.
        label: preparing ? "Preparing previews…" : "Prepare its previews now",
        icon: "⚡",
        disabled: preparing,
        action: async () => {
          if (!isOpen || several) await openFolder(path, { dirs: [path] });
          void prepareFolder();
        },
      },
      // A whole drive can't be excluded from itself; untick groups instead.
      ...(drives.some((d) => samePath(d.path, path)) ? [] : [{ label: "Exclude from scans", icon: "⊘", action: () => excludeFolder(path) } as MenuEntry]),
      { separator: true },
      { label: REVEAL, icon: "⤴", action: () => api.reveal(path) },
      { label: "Copy folder path", icon: "⧉", action: () => copyPath(path) },
      { separator: true },
      // Reconnects marks to files moved outside FoxCull while it was open.
      { label: "Look for moved files", icon: "🔎", disabled: scanning, action: () => runCatalogScan({ announce: true }) },
      // Last, because the count can arrive while the menu is already open.
      ...(missingHere?.length ? [{ label: `Remove ${missingHere.length} missing file${missingHere.length === 1 ? "" : "s"} from the catalog…`, icon: "⌫", danger: true, action: () => removeMissingUnder(path) } as MenuEntry] : []),
    ];
  }

  /** Suppress the webview's native menu everywhere except real text inputs. */
  function onGlobalContextMenu(e: MouseEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
    e.preventDefault();
  }

  // ── long-press delete (no modal, no toast; DeleteRejected.svelte) ─────────
  async function executeDelete(what: "photos" | "videos") {
    // Exactly the ones the button counts: the rejects of the folder being viewed.
    // It used to ask the catalog, which answers for the whole drive, so rejects
    // left in other folders went along unseen.
    // Nor clips that are only listed here because their video is.
    const paths = items.filter((i) => deletedAs(i, openDirs, settings.s.includeSub) === what).map((i) => i.path);
    if (!paths.length || deleting || !writable || loading) return;
    const run = ++deleteRuns;
    let over: (r: TrashOutcome | null) => void = () => {};
    const mine = (deleting = { run, stop: false, ended: new Promise<TrashOutcome | null>((r) => (over = r)) });
    commitDeleteUndo(run, paths.length);
    try {
      await deleteNow(paths, mine, (r) => over(r));
    } finally {
      if (deleting === mine) deleting = null;
      over(null);
    }
  }
  async function deleteNow(paths: string[], mine: NonNullable<typeof deleting>, over: (r: TrashOutcome | null) => void) {
    // A sprite build / warm pass may hold one of these files open — on Windows
    // that open handle makes the dispose rename fail "in use". Cancel background
    // work and give the current ffmpeg frame extraction a beat to drain (builds
    // cancel between frames, ~100-300 ms) before touching the files.
    api.cancelAllSprites();
    api.cancelWarm();
    await new Promise((r) => setTimeout(r, 350));
    if (mine.stop) return;
    // "folder" -> the active drive's _FoxCull/recycle (recoverable in-app Trash);
    // "recycle" → the OS Recycle Bin / Trash.
    const out = await api.disposeRejected(paths, settings.s.deleteMode);
    // Taken back while it ran: whoever did that brings the files back.
    if (mine.stop) return over(out);
    // From here on Ctrl+Z restores exactly these, and asks first. (Nothing to
    // restore: they went to the Recycle Bin, or none could be deleted.)
    deleting = null;
    undoStack = undoStack.flatMap((e) => (e.kind !== "delete" || e.run !== mine.run ? [e] : out.trashed.length ? [{ ...e, label: `Delete ${out.trashed.length} file${out.trashed.length === 1 ? "" : "s"}`, stored: out.trashed }] : []));
    if (out.failed.length) {
      // How many and why, for as long as it takes to read it. In use by another
      // program and not allowed by Windows need opposite answers, so every
      // different reason is there.
      activity.error("trash-delete", `${out.failed.length} of ${paths.length} files couldn't be deleted`, [...new Set(out.errors)].join(" "));
    }
    void refreshTrashCount();
    // They leave at once. You stay on your photo, or on the next one left; after
    // a review of the rejects, back where the culling was.
    const failed = new Set(out.failed);
    const gone = new Set(paths.filter((p) => !failed.has(p)));
    // (Stopped half way: only reading the folder again tells which are left.)
    if (!out.cancelled) items = items.filter((i) => !gone.has(i.path));
    if (flagFilter === "reject" && !items.some((i) => i.flag === "reject")) flagFilter = "all";
    if (currentDir) await openFolder(currentDir);
  }

  // ── panel resizing ──────────────────────────────────────────────────────
  function startTreeResize(e: PointerEvent) {
    e.preventDefault();
    const startX = e.clientX;
    const startW = settings.s.treeWidth;
    const move = (ev: PointerEvent) => {
      settings.s.treeWidth = Math.max(170, Math.min(560, startW + (ev.clientX - startX)));
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      settings.set({ treeWidth: settings.s.treeWidth });
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
  // ── filmstrip show/hide ───────────────────────────────────────────────────
  // `filmstripPos: "hidden"` was already a valid dock, but the only way to reach
  // it was the Arrange popover — the folder tree has a one-click collapse and
  // the strip deserved the same. Hiding remembers the dock you were in, so
  // unhiding puts it back rather than defaulting to the bottom.
  let lastDock = $state<"bottom" | "left" | "right">("bottom");
  let stripHidden = $derived(settings.s.filmstripPos === "hidden");

  /** Show/hide the strip without touching the per-view memory. */
  function applyStrip(show: boolean) {
    const pos = settings.s.filmstripPos;
    if (show && pos === "hidden") {
      settings.set({ filmstripPos: lastDock });
    } else if (!show && pos !== "hidden") {
      lastDock = pos;
      settings.set({ filmstripPos: "hidden" });
    }
  }

  function stripWantedIn(v: ViewMode): boolean {
    return settings.s.stripShow?.[v] ?? v === "loupe";
  }

  function toggleFilmstrip() {
    const show = stripHidden; // we're about to show it
    applyStrip(show);
    // Teach this view the new answer, so it sticks until you change it again
    // here — but doesn't leak into the other view.
    settings.set({ stripShow: { ...settings.s.stripShow, [viewMode]: show } });
  }

  // ── the strip follows the view ────────────────────────────────────────────
  // In Grid the filmstrip is a second copy of what's already on screen, so it
  // just eats height; in Focus it's the only way to see where you are in the
  // folder. So it hides itself on the way into Grid and comes back on the way
  // into Focus. `stripViewApplied` makes this fire on VIEW CHANGES only — the
  // effect writes `filmstripPos`, which it also reads, and without the guard a
  // manual toggle would be undone on the very next run.
  let stripViewApplied: ViewMode | null = null;
  $effect(() => {
    const v = viewMode;
    if (stripViewApplied === v) return;
    stripViewApplied = v;
    applyStrip(stripWantedIn(v));
  });

  function startStripResize(e: PointerEvent) {
    e.preventDefault();
    const pos = settings.s.filmstripPos;
    const vertical = pos === "right" || pos === "left";
    const start = vertical ? e.clientX : e.clientY;
    const startS = settings.s.filmstripSize;
    const move = (ev: PointerEvent) => {
      // Drag AWAY from the viewport grows the strip: that's -x for a right dock
      // and a bottom dock (both handles sit before the panel), but +x on the
      // left, where the handle is on the panel's far edge.
      const d =
        pos === "left"
          ? ev.clientX - start
          : start - (vertical ? ev.clientX : ev.clientY);
      settings.s.filmstripSize = Math.max(84, Math.min(520, startS + d));
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      settings.set({ filmstripSize: settings.s.filmstripSize });
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  // ── full-screen mode (F): just the photo, everything else gone ───────────
  // Fullscreen is a 3-state cycle on F: 0 = off, 1 = play mode WITH the bottom
  // filmstrip (dimmed ~20%, so focus stays on the photo while you can still see
  // the strip), 2 = bare photo/video only. Escape always exits to 0. Edit mode
  // and the controller use the simple 0↔1 toggle (there is no filmstrip there).
  let fsMode = $state<0 | 1 | 2>(0);
  let fullscreen = $derived(fsMode > 0);
  let fsPrevView: ViewMode = "grid";
  async function applyFs(next: 0 | 1 | 2) {
    const wasFs = fsMode > 0;
    fsMode = next;
    const nowFs = next > 0;
    if (wasFs !== nowFs) {
      try {
        await getCurrentWindow().setFullscreen(nowFs);
      } catch {
        // wayland/odd WMs can refuse — the chrome still hides, which is most of it
      }
      if (nowFs) {
        fsPrevView = viewMode;
        if (active) setView("loupe");
      } else {
        setView(fsPrevView);
      }
    }
  }
  /** F in Focus/grid: off → play+strip → bare photo → off. */
  function cycleFullscreen() {
    void applyFs(((fsMode + 1) % 3) as 0 | 1 | 2);
  }
  /** Simple on/off toggle (edit mode, controller, Escape). */
  async function toggleFullscreen() {
    await applyFs(fsMode > 0 ? 0 : 1);
  }

  // ── in-app Trash (per-drive recycle folder) ──────────────────────────────
  // A mode of the library view, not an overlay: the grid, Details and Focus
  // still work (previewing a clip before deciding was the point of making the
  // folder visible), but the toolbar, bottom bar, keys and menu become the
  // Trash's own, and Back returns to where you came from, like Photos'
  // "Recently Deleted" or Finder's Trash.
  async function openTrash() {
    const dir = libInfo?.recycle;
    if (!dir || inTrashFolder) return;
    if (currentDir) trashReturn = { dir: currentDir, dirs: openDirs, selectPath: active?.path ?? null };
    await openFolder(dir);
  }

  async function leaveTrash() {
    const back = trashReturn;
    trashReturn = null;
    const dir = back?.dir ?? libInfo?.root ?? null;
    if (dir) await openFolder(dir, { selectPath: back?.selectPath ?? null, dirs: back?.dirs });
  }

  let trashBackLabel = $derived(trashReturn ? (trashReturn.dirs.length > 1 ? `${trashReturn.dirs.length} folders` : basename(trashReturn.dir) || trashReturn.dir) : libInfo ? driveLabelOf(libInfo.root) : "library");
  let trashBytes = $derived(inTrashFolder ? items.reduce((n, i) => n + i.size, 0) : 0);

  function driveLabelOf(root: string): string {
    return drives.find((d) => d.path.replace(/[\\/]+$/, "").toLowerCase() === root.replace(/[\\/]+$/, "").toLowerCase())?.name.replace(/[\\/]+$/, "") || basename(root) || root;
  }

  /** "DCIM/100MEDIA/DSC_1.JPG" → "DCIM/100MEDIA"; a file at the drive root → the drive. */
  function originFolder(orig: string): string {
    const parts = orig.split(/[\\/]/).filter(Boolean);
    parts.pop();
    return parts.length ? parts.join("/") : libInfo ? driveLabelOf(libInfo.root) : "drive root";
  }

  function deletedAgo(ts: number): string {
    const s = Math.max(0, Date.now() / 1000 - ts);
    if (s < 90) return "just now";
    if (s < 3600) return `${Math.round(s / 60)} min ago`;
    if (s < 86400) return `${Math.round(s / 3600)} h ago`;
    if (s < 2 * 86400) return "yesterday";
    if (s < 30 * 86400) return `${Math.round(s / 86400)} days ago`;
    return new Date(ts * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  }

  /** The Trash rows behind the current selection (or the active item). */
  function trashTargets(): TrashItem[] {
    return actionTargets.map(trashRowFor).filter((r): r is TrashItem => !!r);
  }

  async function refreshTrashCount() {
    try {
      const rows = await api.listTrash();
      trashCount = rows.length;
      if (inTrashFolder) trashItems = rows;
    } catch {
      trashCount = 0;
    }
  }
  // The badge follows the active drive.
  $effect(() => {
    if (libInfo?.recycle) void refreshTrashCount();
  });

  function restoreAll() {
    if (trashItems.length) void restoreSelected(trashItems);
  }

  function emptyTrash() {
    if (!trashItems.length) return;
    const n = trashItems.length;
    openAsk({
      title: `Empty the Trash?`,
      body: `This permanently deletes ${n} file${n === 1 ? "" : "s"} (${fmtBytes(trashBytes)}) from ${libInfo ? driveLabelOf(libInfo.root) : "this drive"}. There is no undo, and they don't go to the system Trash.`,
      confirmLabel: "Empty Trash",
      onconfirm: async () => {
        purged(n, await api.purgeTrash(trashItems.map((r) => r.stored)));
        await loadTrashRows();
        if (currentDir) await openFolder(currentDir);
      },
    });
  }

  /** Files that are gone need no message; ones that aren't do. */
  function purged(asked: number, gone: number) {
    const left = asked - gone;
    if (left > 0 && activity.jobs["trash-purge"]?.state !== "cancelled")
      activity.error("trash-purge", `${left} file${left === 1 ? "" : "s"} couldn't be deleted from the Trash`, "Another program may have them open. They are still in the Trash.");
  }

  async function loadTrashRows() {
    try {
      trashItems = await api.listTrash();
      trashCount = trashItems.length;
    } catch {
      trashItems = [];
    }
  }

  // Keep provenance loaded exactly while the Trash folder is open.
  $effect(() => {
    if (inTrashFolder) void loadTrashRows();
    else if (trashItems.length) trashItems = [];
  });

  /** Put trashed files back where they came from, then refresh the view. */
  async function restoreSelected(rows: TrashItem[]) {
    if (!rows.length) return;
    const out = await api.restoreTrash(rows.map((r) => r.stored));
    if (out.failed.length) activity.error("trash-restore", `${out.failed.length} of ${rows.length} files couldn't be restored`, `They are still in the Trash. ${out.why ?? "The drive may be locked, or another program has them open."}`);
    await loadTrashRows();
    if (currentDir) await openFolder(currentDir);
  }

  /** Permanent deletion — the only irreversible action in the app, so it asks. */
  function purgeSelected(rows: TrashItem[]) {
    if (!rows.length) return;
    openAsk({
      title: `Delete ${rows.length} file${rows.length === 1 ? "" : "s"} permanently?`,
      body:
        rows.length === 1
          ? "This erases it from the disk. There is no undo, and it doesn't go to the system Trash."
          : "This erases them from the disk. There is no undo, and they don't go to the system Trash.",
      confirmLabel: "Delete permanently",
      onconfirm: async () => {
        purged(rows.length, await api.purgeTrash(rows.map((r) => r.stored)));
        await loadTrashRows();
        if (currentDir) await openFolder(currentDir);
      },
    });
  }
  async function restoreFromTrash(stored: string[]) {
    const out = await api.restoreTrash(stored);
    if (out.failed.length) activity.error("trash-restore", `${out.failed.length} of ${stored.length} files couldn't be restored`, `They are still in the Trash. ${out.why ?? ""}`);
    trashItems = await api.listTrash();
    // A restored file may belong to the open folder — refresh it.
    if (currentDir) await openFolder(currentDir);
  }
  async function purgeFromTrash(stored: string[]) {
    await api.purgeTrash(stored);
    trashItems = await api.listTrash();
  }

  async function onkeydown(e: KeyboardEvent) {
    const t = e.target as HTMLElement;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT")) return;
    const k = e.key.toLowerCase();
    // A confirm/notice modal is exclusive: it swallows every key but Escape and
    // Enter, so a stray shortcut can't act on the grid behind an open question.
    if (ask) {
      if (e.key === "Escape") ask = null;
      else if (e.key === "Enter") void runAsk();
      e.preventDefault();
      return;
    }
    // Settings is a modal sheet with its own keys (Esc, ⌘F); nothing reaches
    // the library behind it. ⌘, opens it, as in every Mac app.
    if (settingsOpen) return;
    if (photoExport.stage !== "closed") {
      if (e.key === "Escape") photoExport.close();
      return;
    }
    if (clipExport.open) {
      if (e.key === "Escape") clipExport.close();
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key === ",") {
      openSettings();
      e.preventDefault();
      return;
    }
    // Overlays and popovers first, in every mode: ? toggles the shortcut guide,
    // Escape closes the topmost open thing before doing anything else.
    if (e.key === "?") {
      shortcutsOpen = !shortcutsOpen;
      e.preventDefault();
      return;
    }
    if (e.key === "Escape" && shortcutsOpen) {
      shortcutsOpen = false;
      return;
    }
    if (e.key === "Escape" && padHelpOpen) {
      padHelpOpen = false;
      return;
    }
    if (e.key === "Escape" && anyPopoverOpen()) {
      closeAllPopovers();
      return;
    }
    // A right-click menu closes itself on Escape; that press must not also
    // back out of the Trash or clear the selection underneath it.
    if (e.key === "Escape" && menu) {
      menu = null;
      return;
    }
    // Tab in Focus hides or shows the sidebar, as in Lightroom (audit L11).
    // Only in Focus: elsewhere Tab keeps moving keyboard focus.
    if (e.key === "Tab" && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && viewMode === "loupe" && !menu && !anyPopoverOpen()) {
      treeCollapsed = !treeCollapsed;
      e.preventDefault();
      return;
    }
    // Ctrl+Tab: over to Edit; the same key there comes back.
    if (e.key === "Tab" && e.ctrlKey) {
      void openFilm.go().catch(editFailed);
      e.preventDefault();
      return;
    }
    if (inTrashFolder) {
      // ⌘[ / Alt+← is Back everywhere on a Mac and in Explorer.
      if (((e.metaKey || e.ctrlKey) && e.key === "[") || (e.altKey && e.key === "ArrowLeft")) {
        void leaveTrash();
        e.preventDefault();
        return;
      }
      // Moving files out of the Trash by cut/paste would skip Restore's bookkeeping.
      if ((e.ctrlKey || e.metaKey) && (k === "x" || k === "v")) return;
    }
    if (developKey(e, k)) return;
    if ((e.ctrlKey || e.metaKey) && k === "z") {
      void (e.shiftKey ? redoLast() : undoLast());
      e.preventDefault();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && k === "y") {
      void redoLast();
      e.preventDefault();
      return;
    }
    // ⌘C: copy the selected clips for ⌘V in the Edit window. (Text fields
    // returned above, so copying text still works.)
    if ((e.ctrlKey || e.metaKey) && k === "c" && !inTrashFolder) {
      void copyClips();
      e.preventDefault();
      return;
    }
    // E: the selected videos (with their marked in/out ranges) into the open
    // film, or a new one. Shift+E always starts a new one.
    if (k === "e" && !e.ctrlKey && !e.metaKey && !e.altKey && !inTrashFolder) {
      if (!e.repeat) void toEdit(e.shiftKey);
      e.preventDefault();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && k === "x") {
      cutSelection();
      e.preventDefault();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && k === "v") {
      pasteCutSelection();
      e.preventDefault();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && k === "a") {
      selectAllFiltered();
      e.preventDefault();
      return;
    }
    if (k === "i") {
      showInfoOverlay = !showInfoOverlay;
      e.preventDefault();
      return;
    }
    // While casting a video, these are TV controls in every library view.
    // Handle them before Grid navigation or the local Focus player sees them.
    if (castDevice && active?.kind === "video") {
      if ((e.key === " " || e.code === "Space") && !e.ctrlKey && !e.metaKey && !e.altKey) {
        void toggleCastPlayback();
        e.preventDefault();
        return;
      }
      if (e.shiftKey && e.key === "ArrowRight") {
        void seekCastBy(5);
        e.preventDefault();
        return;
      }
      if (e.shiftKey && e.key === "ArrowLeft") {
        void seekCastBy(-5);
        e.preventDefault();
        return;
      }
    }
    // Video playback keys (wherever the active clip is on show, see `player`): Space toggles play/pause,
    // , / . and Shift+←/→ step the clip ±5s. For a video, Shift+←/→ seeks rather
    // than extending the selection (that stays the default for photos/grid).
    if (player) {
      // Ctrl+Space before plain Space, or the play toggle would swallow it.
      if ((e.key === " " || e.code === "Space") && (e.ctrlKey || e.metaKey)) {
        player.toggleSkim();
        e.preventDefault();
        return;
      }
      if (e.key === " " || e.code === "Space") { player.togglePlay(); e.preventDefault(); return; }
      if (e.key === "[") { player.setInPoint?.(); e.preventDefault(); return; }
      if (e.key === "]") { player.setOutPoint?.(); e.preventDefault(); return; }
      // A picked in/out marker takes ←/→ (one frame; Shift: ten) and Esc.
      if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && !e.metaKey && !e.ctrlKey && !e.altKey && player.nudgeMark?.(e.key === "ArrowLeft" ? -1 : 1, e.shiftKey)) {
        e.preventDefault();
        return;
      }
      if (e.key === "Escape" && player.letGo()) { e.preventDefault(); return; }
      // While a part's label is up, the marks are for that part.
      if (!e.ctrlKey && !e.metaKey && !e.altKey) {
        const done = e.key >= "1" && e.key <= "5" ? player.ratePart(+e.key) : e.key === "`" ? player.ratePart(0) : k === "x" && !e.shiftKey ? player.rejectPart() : k === "u" ? player.clearPart() : false;
        if (done) { e.preventDefault(); return; }
      }
      // (Not with the second screen: there the grid is still in front of you,
      // and Shift+arrow goes on extending the selection in it.)
      if (!viewerOn && e.shiftKey && e.key === "ArrowRight") { player.seekBy(5); e.preventDefault(); return; }
      if (!viewerOn && e.shiftKey && e.key === "ArrowLeft") { player.seekBy(-5); e.preventDefault(); return; }
      if (e.key === "," || e.key === "<") { player.seekBy(-5); e.preventDefault(); return; }
      if (e.key === "." || e.key === ">") { player.seekBy(5); e.preventDefault(); return; }
    }
    // N skims, M grabs what is on screen; a key held down does it once.
    if ((k === "n" || k === "m") && !e.ctrlKey && !e.metaKey && !e.altKey && active?.kind === "video" && !active.missing && !castDevice && !inTrashFolder) {
      if (!e.repeat) {
        if (k === "n") void skimHere(e.shiftKey);
        else if (!player) showUndoToast("M grabs a part of the video you're watching. Enter opens it, N runs through it");
        else if (noMarks()) void 0; // said over the photos
        else if (e.shiftKey) player.shortenPart();
        else player.grabHere();
      }
      e.preventDefault();
      return;
    }
    // Comparing: the arrows walk the compared shots, up/down by a row of two.
    if (comparing && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && e.key.startsWith("Arrow")) {
      stepCompare({ ArrowLeft: -1, ArrowRight: 1, ArrowUp: -2, ArrowDown: 2 }[e.key] ?? 0);
      e.preventDefault();
      return;
    }
    if (comparing && e.key === "Escape") {
      comparePaths = [];
      e.preventDefault();
      return;
    }
    const delta = e.key === "Home" ? -activeIndex : e.key === "End" ? view.length - 1 - activeIndex : navDelta(e.key);
    if (delta) {
      // Grid/detail/filmstrip buttons keep DOM focus after a mouse click. The
      // first arrow key then turns that OLD button's global :focus-visible ring
      // on while the real active selector moves, which looks like two selected
      // photos. This app owns arrow navigation at the window level, so release
      // only a media-cell focus before moving; ordinary controls retain their
      // keyboard focus contract.
      if (t?.matches(".cell, .scell, .row")) t.blur();
      // Shift+←/→ extends the selection in grid/details and for a photo in Focus.
      // For a video in Focus it seeks instead (handled in the block above).
      move(delta, { extend: e.shiftKey });
      e.preventDefault();
      return;
    }
    if (e.key === "Enter") { setView(viewMode === "loupe" ? "grid" : "loupe"); e.preventDefault(); return; }
    if (e.key === "Escape") {
      if (fullscreen) toggleFullscreen();
      else if (dimLevel > 0) dimLevel = 0;
      else if (viewMode === "loupe") setView("grid");
      else if (inTrashFolder && selected.size <= 1) void leaveTrash();
      else choose(only(view, activeIndex));
      return;
    }
    if (k === "s" && !e.ctrlKey && !e.metaKey && !e.altKey) { if (!e.repeat) void toggleSecondScreen(); e.preventDefault(); return; }
    if (k === "c" && !e.ctrlKey && !e.metaKey && !e.altKey) { if (!e.repeat) toggleCompare(); e.preventDefault(); return; }
    if (k === "f") { if (viewerOn) void viewerFullscreen(); else cycleFullscreen(); return; }
    if (k === "l") { dimLevel = (dimLevel + 1) % 3; return; }
    if (k === "g") { setView("grid"); return; }
    if (k === "d") { setView("details"); return; }
    if (k === "b") { toggleFilmstrip(); return; }
    if (inTrashFolder) {
      // Rating, labels and pick/reject mean nothing for a deleted file; the
      // Trash has its own two verbs.
      if (e.repeat) return; // as below
      if (k === "r" && !e.metaKey && !e.ctrlKey && !e.altKey) { void restoreSelected(trashTargets()); e.preventDefault(); return; }
      if (e.key === "Delete" || e.key === "Backspace") { purgeSelected(trashTargets()); e.preventDefault(); return; }
      return;
    }
    // From here on marks. A key that is held marks once: with "Undecided" on, every
    // repeat went to the next photo, which nobody had seen yet.
    if (e.repeat) return;
    if (e.key >= "1" && e.key <= "5") { rate(Number(e.key)); return; }
    if (e.key === "`") { rate(0); return; }
    if (e.key in LABEL_BY_DIGIT) { label(LABEL_BY_DIGIT[e.key]); return; }
    if (k === "o" && !e.ctrlKey && !e.metaKey && !e.altKey && !inTrashFolder) { if (!e.repeat) (e.shiftKey ? toggleStacks : toggleStack)(); return; }
    if (k === "x" && e.shiftKey) { if (!e.repeat) keepOnly(); return; }
    if (k === "x") { flag("reject"); return; }
    if (k === "p") { flag("pick"); return; }
    if (k === "u") { unset(); return; }
  }

  // ── game-controller culling (PS5/PS4 pad; see gamepad.svelte.ts) ─────────
  // One dispatcher turns remappable action ids into the SAME functions the
  // keyboard uses. The mouse's extra buttons route through it too, so both
  // input surfaces share the mapper in the Controller panel.
  function handlePadAction(a: PadActionId | string, _strength = 1) {
    // No culling marks on deleted files.
    if (inTrashFolder && /^(pick|reject|clearMarks|rate\d|label\d)$/.test(a)) return;
    switch (a) {
      case "prev": if (comparing) stepCompare(-1); else move(-1); break;
      case "next": if (comparing) stepCompare(1); else move(1); break;
      case "up": move(navDelta("ArrowUp")); break;
      case "down": move(navDelta("ArrowDown")); break;
      case "pick": flag("pick"); break;
      case "reject": flag("reject"); break;
      case "clearMarks": unset(); break;
      case "rate1": case "rate2": case "rate3": case "rate4": case "rate5":
        rate(Number(a.slice(4)));
        break;
      // label1..label5 follow the LABELS order (blue/purple/red/green/yellow),
      // which is the same order as the keyboard's 6/7/8/9/0.
      case "label1": case "label2": case "label3": case "label4": case "label5": {
        const def = LABELS[Number(a.slice(5)) - 1];
        if (def) label(def.key);
        break;
      }
      case "playPause":
        togglePlayback();
        break;
      // In/out marking is a Focus-on-a-video act. Say so rather than no-op:
      // from across the room a dead button is indistinguishable from a bug.
      case "markIn":
      case "markOut": {
        if (!player) {
          showUndoToast("In/out points need a video open in Focus or on the second screen");
          break;
        }
        if (a === "markIn") player.setInPoint?.();
        else player.setOutPoint?.();
        showUndoToast(a === "markIn" ? "In point set" : "Out point set");
        break;
      }
      case "seekBack":
      case "seekFwd": {
        const dir = a === "seekFwd" ? 1 : -1;
        if (castDevice && active?.kind === "video") {
          void seekCastBy(dir * 5);
        } else if (player) {
          // Predictable skip: the old strength curve fired at the trigger's
          // first 35% threshold (~2.4s), then jumped to 5s while the trigger was
          // still travelling and repeated every 120ms. One pull is now always
          // ±5s; holding deliberately repeats after the grace period defined in
          // gamepad.svelte.ts.
          player.seekBy(dir * 5);
        } else {
          move(dir * 10); // photos: triggers leaf through the folder fast
        }
        break;
      }
      case "gridView": setView("grid"); break;
      case "focusView": if (active) setView("loupe"); break;
      // The touchpad click is the pad's "Enter" — same in/out toggle the Enter
      // key performs, because double-click isn't available at TV distance.
      case "toggleView":
        if (viewMode === "loupe") setView("grid");
        else if (active) setView("loupe");
        break;
      case "viewBack": if (viewMode === "loupe") setView("grid"); else if (inTrashFolder) void leaveTrash(); break;
      case "viewForward": if (viewMode !== "loupe" && active) setView("loupe"); break;
      case "fullscreen": if (viewerOn) void viewerFullscreen(); else void toggleFullscreen(); break;
      case "toggleFilmstrip": toggleFilmstrip(); break;
      case "info": showInfoOverlay = !showInfoOverlay; break;
      case "stack": toggleStack(); break;
      case "help": padHelpOpen = !padHelpOpen; break;
    }
  }

  $effect(() => {
    pad.start((a, strength) => handlePadAction(a, strength));
    return () => pad.stop();
  });

  // Toast when a controller joins/leaves, so pairing feedback is visible from
  // across the room (the whole point of pad culling is TV distance).
  let padWasConnected = false;
  $effect(() => {
    const c = pad.connected;
    if (c && !padWasConnected) {
      showUndoToast(`${pad.name.replace(/\s*\(.*\)$/, "") || "Controller"} connected — Create/Share shows the button guide`);
    } else if (!c && padWasConnected) {
      showUndoToast("Controller disconnected");
      padHelpOpen = false;
    }
    padWasConnected = c;
  });

  /** Rows for the button-guide overlay: only actions that have a binding. */
  let padGuideRows = $derived(
    PAD_ACTIONS.map((a) => ({ ...a, btn: pad.buttonFor(a.id) })).filter((a) => a.btn >= 0),
  );

  // Mouse back/forward buttons, remappable in the Controller panel (defaults
  // keep the original behavior: Back leaves Focus, Forward enters it).
  // preventDefault stops the webview trying to navigate its history and
  // blanking the single-page app.
  function onmouseup(e: MouseEvent) {
    if (e.button === 3) {
      handlePadAction(settings.s.mouseBack);
      e.preventDefault();
    } else if (e.button === 4) {
      handlePadAction(settings.s.mouseForward);
      e.preventDefault();
    }
  }

  // A derivative's history reads off its filename suffix (see suggestName
  // in lib/edit/export.ts): show a tiny corner badge in the grid/strip so exports are
  // recognisable at a glance. Instagram/composite/crop/trim in priority order.
  function derivativeBadge(name: string): string | null {
    const stem = name.replace(/\.[^.]+$/, "").toLowerCase();
    if (/(^|_)mix($|_)/.test(stem)) return "MIX";
    if (/(^|_)ig($|_)|(^|_)reel($|_)|(^|_)sq($|_)|(^|_)wide($|_)/.test(stem)) return "IG";
    if (/(^|_)mobile($|_)/.test(stem)) return "MOB";
    if (/(^|_)crop($|_)/.test(stem)) return "CROP";
    if (/(^|_)trim($|_)/.test(stem)) return "TRIM";
    return null;
  }

  /** The kind on a tile's corner. A RAW always says so; a JPEG only beside its
   *  RAW, or every ordinary photo would carry a tag. */
  function tileKind(item: MediaItem, st: StackTile | undefined): string | null {
    const role = st && stacks.entry(item.path)?.role;
    if (st?.folded && st.shown.items.some((i) => i.kind === "raw") && st.shown.items.some((i) => i.kind === "image")) return "RAW+JPEG";
    if (item.kind === "raw") return "RAW";
    if (!st || st.folded) return null;
    if (role === "jpeg") return "JPEG";
    if (role === "motion" || item.clip_of) return "Clip";
    if (derivativeBadge(item.name)) return null; // says what it is on the other corner
    return role === "edit" ? "Edit" : role === "subclip" ? "Subclip" : null;
  }
</script>

<svelte:window {onkeydown} {onmouseup} onkeyup={(e) => (e.code === "Backslash" || e.key === "\\") && (develop.before = false)} onblur={() => { develop.before = false; develop.save(); }} onbeforeunload={() => develop.save()} oncontextmenu={onGlobalContextMenu} onpointerdown={onGlobalPointerDown} />

{#snippet viewModes()}
      <div class="tool-group viewGroup">
        <span class="ctl-label">View</span>
        <div class="seg modes" title="View">
          <button class="chip viewChip" class:on={viewMode === "grid"} onclick={() => setView("grid")} title="Grid (G)">
            <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg><span>Grid</span>
          </button>
          <button class="chip viewChip" class:on={viewMode === "details"} onclick={() => setView("details")} title="Details list (D)">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 6h13M8 12h13M8 18h13"/><circle cx="3.5" cy="6" r="1"/><circle cx="3.5" cy="12" r="1"/><circle cx="3.5" cy="18" r="1"/></svg><span>Details</span>
          </button>
          <button class="chip viewChip" class:on={viewMode === "loupe"} disabled={viewerOn} onclick={() => setView("loupe")} title={viewerOn ? "Focus is on the second screen" : "Focus — one item large (Enter)"}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 3H4a1 1 0 0 0-1 1v4M16 3h4a1 1 0 0 1 1 1v4M8 21H4a1 1 0 0 1-1-1v-4M16 21h4a1 1 0 0 0 1-1v-4"/><circle cx="12" cy="12" r="4"/></svg><span>Focus</span>
          </button>
        </div>
      </div>
{/snippet}

{#snippet gearButton()}
        <button class="ico gear" class:on={settingsOpen} class:hasUpdate={updates.available} onclick={() => (settingsOpen ? closeSettings() : openSettings())} title={updates.available ? `Settings (${isMac ? "⌘," : "Ctrl+,"}) · an update is available` : `Settings (${isMac ? "⌘," : "Ctrl+,"})`} aria-label="Settings">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="3.2"/><path d="M19.4 15a1.7 1.7 0 0 0 .34 1.87l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.7 1.7 0 0 0-1.87-.34 1.7 1.7 0 0 0-1.03 1.56V21a2 2 0 1 1-4 0v-.09a1.7 1.7 0 0 0-1.03-1.56 1.7 1.7 0 0 0-1.87.34l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.7 1.7 0 0 0 .34-1.87 1.7 1.7 0 0 0-1.56-1.03H3a2 2 0 1 1 0-4h.09a1.7 1.7 0 0 0 1.56-1.03 1.7 1.7 0 0 0-.34-1.87l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.7 1.7 0 0 0 1.87.34h.01a1.7 1.7 0 0 0 1.02-1.56V3a2 2 0 1 1 4 0v.09a1.7 1.7 0 0 0 1.03 1.56 1.7 1.7 0 0 0 1.87-.34l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.7 1.7 0 0 0-.34 1.87v.01a1.7 1.7 0 0 0 1.56 1.02H21a2 2 0 1 1 0 4h-.09a1.7 1.7 0 0 0-1.56 1.03z"/></svg>
        </button>
{/snippet}

<!-- A stack on a tile: its edge above the photo (folded), or the line that joins
     its open tiles; and the badge with its number. Either folds or opens it. -->
{#snippet stackEdge(st: StackTile, path: string)}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <span class="stk" class:folded={st.folded} class:first={st.first} class:last={st.last} role="button" tabindex="-1" title={stackSays(st)} onclick={(e) => stackClick(e, path)}></span>
{/snippet}
{#snippet stackBadge(st: StackTile, path: string)}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <span class="chp pile" class:open={!st.folded} role="button" tabindex="-1" title={stackSays(st)} onclick={(e) => stackClick(e, path)}>{@html glyphSvg("⧈", 12)}{st.shown.items.length}</span>
{/snippet}

{#snippet gridCell(item: MediaItem, i: number)}
  {@const st = stacks.tile(item.path)}
  {@const trow = inTrashFolder ? trashRowFor(item) : undefined}
  {@const len = settings.s.tileInfo.duration && item.kind === "video" ? durations[item.path] : undefined}
  <button
    class="cell"
    data-path={item.path}
    class:active={i === activeIndex}
    class:selected={chosen(item)}
    class:pick={item.flag === "pick"}
    class:reject={item.flag === "reject"}
    class:gone={item.missing}
    onclick={(e) => gridCellClick(e, i)}
    ondblclick={() => { setActiveTo(i); setView("loupe"); }}
    oncontextmenu={(e) => openContextMenu(e, item, i)}
    draggable={!item.missing && !inTrashFolder}
    ondragstart={(e) => beginMediaDrag(e, item, i)}
    ondragend={endMediaDrag}
    title={item.missing
      ? `File not found — ${item.path}\nIts marks are kept. Right-click to relink or forget it.`
      : undefined}
  >
    {#if st}{@render stackEdge(st, item.path)}{/if}
    <!-- The stack's edge is outside this clipping wrapper, in the gap above. -->
    <div class="cellclip" class:named={settings.s.tileInfo.name || inTrashFolder}>
      <Thumb {item} size={gridThumbTier} armed={i === activeIndex} badge={false} />
      {#if inTrashFolder}
        <!-- In the Trash the caption answers "where did this come from, and when". -->
        <span class="tileName trashCap" title={trow ? `${item.name}\nDeleted ${deletedAgo(trow.deleted_at)} from ${trow.orig}` : item.name}>
          {trow ? `${originFolder(trow.orig)} · ${deletedAgo(trow.deleted_at)}` : item.name}
        </span>
      {:else if settings.s.tileInfo.name}<span class="tileName" title={item.name}>{item.name}</span>{/if}
      <span class="ov">
        <!-- Four corners, one job each: what it is, where it came from, your
             rating, and what it carries. Chips in a corner line up by
             themselves, so none has to be placed around the others. -->
        <span class="edge top"><span class="tl">
          {#if item.flag === "pick"}<span class="fl pick">✓</span>{:else if item.flag === "reject"}<span class="fl x">✕</span>{/if}
          {#if st?.folded && partlyRejected(st.shown.items)}
            {@const part = partlyRejected(st.shown.items)!}
            <span class="chp part" title={part.long}><span class="all">{part.short} rejected</span><span class="few">✕ {part.short}</span></span>
          {:else if tileKind(item, st)}<span class="chp kind" class:raw={item.kind === "raw"}>{#if st?.folded}<span class="all">{tileKind(item, st)}</span><span class="few">{item.kind === "raw" ? "RAW" : "JPEG"}</span>{:else}{tileKind(item, st)}{/if}</span>{/if}
        </span>
        <span class="tr">
          {#if origins.sign(item.path)}<span class="chp gcopy" title="From Google Photos, usually compressed">{@html glyphSvg("☁", 13)}</span>{/if}
          {#if derivativeBadge(item.name)}<span class="chp deriv" title="Exported by FoxCull ({derivativeBadge(item.name)})">{derivativeBadge(item.name)}</span>{/if}
          {#if item.label}<span class="lbl-dot" style="background:var({LABEL_VAR[item.label]})"></span>{/if}
        </span></span>
        <span class="edge bottom"><span class="bl">
          {#if item.rating > 0}<span class="chp stars"><span class="all">{"★".repeat(item.rating)}</span><span class="few">★ {item.rating}</span></span>{/if}
        </span>
        <span class="br">
          {#if develop.saved.has(item.path)}<span class="chp devdot" title="Developed: it has its own light, colour or look"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.6"/><circle cx="8" cy="17" r="2.6"/></svg></span>{/if}
          {#if openFilm.has(item.path)}<span class="chp filmdot" title="In the film “{openFilm.now?.name}”"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 15h18M8 15v4M13 15v4"/></svg></span>{/if}
          {#if item.ranges?.length}<span class="chp cutdot" title={`${item.ranges.length} part${item.ranges.length === 1 ? "" : "s"} of it marked`}>✂{item.ranges.length > 1 ? item.ranges.length : ""}</span>{/if}
          {#if item.events.length}<span class="chp evtdot" title={`Event: ${item.events.join(", ")}`}>✦</span>{/if}
          {#if item.tags.length}
            <span class="chp tagdot" title={item.tags.join(", ")}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3.5 11.2V4.5a1 1 0 0 1 1-1h6.7a2 2 0 0 1 1.4.6l7.3 7.3a2 2 0 0 1 0 2.8l-5.7 5.7a2 2 0 0 1-2.8 0l-7.3-7.3a2 2 0 0 1-.6-1.4z"/><circle cx="8" cy="8" r="1.4"/></svg></span>
          {/if}
          {#if st?.first}{@render stackBadge(st, item.path)}{/if}
          {#if len != null}<span class="chp dur">{fmtDur(len)}</span>{/if}
        </span></span>
      </span>
    </div>
  </button>
{/snippet}

{#snippet stripCellSnip(item: MediaItem, i: number)}
  {@const st = stacks.tile(item.path)}
  <button
    class="scell"
    data-path={item.path}
    class:active={i === activeIndex}
    class:selected={chosen(item)}
    class:pick={item.flag === "pick"}
    class:reject={item.flag === "reject"}
    class:gone={item.missing}
    onclick={(e) => gridCellClick(e, i)}
    ondblclick={() => { setActiveTo(i); setView("loupe"); }}
    oncontextmenu={(e) => openContextMenu(e, item, i)}
  >
    {#if st}{@render stackEdge(st, item.path)}{/if}
    <div class="cellclip">
      <Thumb {item} size={stripThumbTier} armed={i === activeIndex} badge={false} />
      {#if st?.first}<span class="s-count" class:part={st.folded && !!partlyRejected(st.shown.items)}>{@render stackBadge(st, item.path)}</span>{/if}
      {#if item.label}<span class="s-lbl" style="background:var({LABEL_VAR[item.label]})"></span>{/if}
      {#if openFilm.has(item.path)}<span class="chp filmdot s-film" title="In the film “{openFilm.now?.name}”"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 15h18M8 15v4M13 15v4"/></svg></span>{/if}
      {#if item.rating > 0}<span class="s-stars">{"★".repeat(item.rating)}</span>{/if}
      {#if develop.saved.has(item.path)}<span class="s-dev" title="Developed"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.6"/><circle cx="8" cy="17" r="2.6"/></svg></span>{/if}
      {#if item.flag === "reject"}<span class="s-x">✕</span>{/if}
      {#if item.flag === "pick"}<span class="s-pick">✓</span>{/if}
      {#if item.missing}<span class="gonemark sm" title="File not found — right-click to relink">?</span>{/if}
      {#if derivativeBadge(item.name)}<span class="s-deriv">{derivativeBadge(item.name)}</span>{/if}
      {#if !st?.folded && tileKind(item, st)}<span class="s-kind" class:raw={item.kind === "raw"}>{tileKind(item, st)}</span>{/if}
    </div>
  </button>
{/snippet}

<div class="app" data-dim={dimLevel} data-badges={settings.s.tileBadges ?? "standard"} class:fs={fullscreen} class:treeCollapsed>
  <!-- ░ left: drives + folder tree ░ -->
  {#if !treeCollapsed}
    <aside class="tree" style="width:{settings.s.treeWidth}px">
      <div class="tree-head" data-tauri-drag-region>
        <button class="ico sm" onclick={() => (treeCollapsed = true)} title="Hide folders" aria-label="Hide folders">
          <!-- Standard "sidebar panel" glyph: rounded frame + left-panel divider. -->
          <svg class="panelGlyph" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="3"/><line x1="9.4" y1="4.6" x2="9.4" y2="19.4"/></svg>
        </button>
        <!-- No brand lockup here. The window's own title bar already says
             FoxCull and names the folder; repeating both under it spent a third
             of the sidebar header on information the user was already looking
             at. The header is now purely actions. -->
        <span class="headSpacer"></span>
        <div class="tree-actions">
          <button
            class="ico sm"
            disabled={!currentDir}
            onclick={() => currentDir && newSubfolderPrompt(currentDir)}
            title={currentDir ? `New subfolder inside ${basename(currentDir)}` : "Open a folder first"}
            aria-label="New subfolder"
          >
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 7.5h6l2 2h10v9.5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M12 13v5M9.5 15.5h5"/></svg>
          </button>
          <button
            class="ico sm"
            class:spin={recounting}
            onclick={refreshCounts}
            title="Refresh folders and current view"
            aria-label="Refresh folders and current view"
          >
            <svg class="refreshIcon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M20 7v5h-5" />
              <path d="M19 12a7 7 0 1 0-1.8 4.7" />
            </svg>
          </button>
          <button class="btn sm openFolder" onclick={openFolderPicker} title="Jump to a folder">
            <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 7.5h6l2 2h10v9.5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M3 8V5a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v2.5"/></svg>
            <span class="openLbl">Open</span>
          </button>
        </div>
      </div>
      <div class="tree-body">
        <!-- Sections, as in Finder and Photos (audit L5): drives, folders you
             pinned, a review of this folder's marks, then events. -->
        <div class="sbHead">Drives</div>
        {#if drives.length}
          {#each drives as d (d.path)}
            <TreeNode node={d} {currentDir} {openDirs} onselect={pickFolder} onmove={(dest, copy) => movePathsTo(draggingPaths, dest, copy)} onfoldercontext={openFolderContextMenu} {countsGen} {treeGen} {revealPath} />
          {/each}
        {:else}
          <p class="hint">No drives detected.</p>
        {/if}
        {#if settings.s.pinned?.length}
          <div class="sbHead">Pinned</div>
          {#each settings.s.pinned as p (p)}
            <button class="sbItem" class:on={openDirs.some((d) => samePath(d, p))} onclick={(e) => pickFolder(p, e)} oncontextmenu={(e) => openFolderContextMenu(e, p)} title={p}>
              <svg class="sbIco" viewBox="0 0 24 24" aria-hidden="true"><path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/></svg>
              <span class="sbName">{basename(p) || p}</span>
            </button>
          {/each}
        {/if}
        {#if currentDir && !inTrashFolder}
          <div class="sbHead">Review</div>
          <button class="sbItem" class:on={flagFilter === "pick"} onclick={() => (flagFilter = flagFilter === "pick" ? "all" : "pick")} title="Show only the picks here">
            <i class="sbDot" style="background:var(--pick)"></i><span class="sbName">Picks</span><em>{pickCount}</em>
          </button>
          <button class="sbItem" class:on={flagFilter === "reject"} onclick={() => (flagFilter = flagFilter === "reject" ? "all" : "reject")} title="Show only the rejects here">
            <i class="sbDot" style="background:var(--reject)"></i><span class="sbName">Rejected</span><em>{rejectedCount}</em>
          </button>
          <button class="sbItem" class:on={flagFilter === "unflagged"} onclick={() => (flagFilter = flagFilter === "unflagged" ? "all" : "unflagged")} title="Show only what you haven't picked or rejected yet">
            <i class="sbDot ring"></i><span class="sbName">Undecided</span><em>{undecidedCount}</em>
          </button>
          <MomentsFilter {items} />
          {#if missingRels.length}
            <button class="sbItem" onclick={() => (missingOpen = true)} title="Catalog entries on this drive whose files are gone">
              <i class="sbDot miss"></i><span class="sbName">Missing on this drive</span><em>{missingRels.length}</em>
            </button>
          {/if}
        {/if}
        <PeopleList oncontext={openPersonMenu} />
        {#if allEvents.length}
          <div class="sbHead">Events</div>
          {#each allEvents as ev (ev.id)}
            <button class="sbItem" class:on={eventFilter === ev.name} onclick={() => (eventFilter = eventFilter === ev.name ? null : ev.name)} oncontextmenu={(e) => openEventMenu(e, ev)} title={`Show only ${ev.name}. Right-click to rename or delete it.`}>
              <svg class="sbIco" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3.5 13.8 10.2 20.5 12l-6.7 1.8L12 20.5l-1.8-6.7L3.5 12l6.7-1.8z"/></svg>
              <span class="sbName">{ev.name}</span><em>{ev.count}</em>
            </button>
          {/each}
        {/if}
      </div>
      {#if libInfo}
        <!-- The Trash, pinned at the foot of the sidebar like Finder's and
             Photos' "Recently Deleted": always in the same place, for the
             drive you're on, with a count. -->
        <button
          class="trashNav"
          class:on={inTrashFolder}
          onclick={() => (inTrashFolder ? leaveTrash() : openTrash())}
          title={inTrashFolder ? `Back to ${trashBackLabel}` : `Files deleted from ${driveLabelOf(libInfo.root)}, kept until you empty the Trash`}
        >
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 7h16" /><path d="M9 7V4.8c0-.4.4-.8.8-.8h4.4c.4 0 .8.4.8.8V7" /><path d="M6 7l1 12.2c.1.9.8 1.8 1.8 1.8h6.4c1 0 1.7-.9 1.8-1.8L18 7" /></svg>
          <span class="tnLabel">Trash</span>
          {#if trashCount}<span class="tnCount">{trashCount}</span>{/if}
        </button>
      {/if}
      <!-- Background activity sits at the BOTTOM of the sidebar, where a status
           bar belongs — it spent long enough tucked under the header where it
           read as part of the folder chrome. It renders nothing when idle. -->
      <ActivityBar />
    </aside>
    <div class="vsplit treeSplit" role="separator" tabindex="-1" onpointerdown={startTreeResize}></div>
  {:else}
    <button class="treeRestore ico sm" onclick={() => (treeCollapsed = false)} title="Show folders" aria-label="Show folders">
      <svg class="panelGlyph" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="3"/><line x1="9.4" y1="4.6" x2="9.4" y2="19.4"/><path d="M13.5 9.5 16 12l-2.5 2.5"/></svg>
    </button>
    <!-- Sidebar hidden: the same chip floats bottom-left instead of disappearing
         with it. "Why is the disk busy" must be answerable in every layout. -->
    <div class="actFloat"><ActivityBar /></div>
  {/if}

  <!-- ░ center ░ -->
  <main class="center">
    {#if currentDir}
      <StatusLine info={libInfo} {writable} failed={openFailed} drive={driveLabelOf(libInfo?.root ?? currentDir)} nudge={noMarksTold} onreopen={() => void openFolder(currentDir!)} />
    {/if}

    {#if inTrashFolder}
      <!-- Trash mode's own bar: a way back, what you're looking at, and the
           two things you can do here. Nothing from culling or editing. -->
      <div class="bar trashBar" data-tauri-drag-region>
        <button class="btn sm backBtn" onclick={leaveTrash} title="Back to {trashBackLabel} ({isMac ? '⌘[' : 'Alt+←'} or Esc)">
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 18l-6-6 6-6" /></svg>
          <span class="backLabel">{trashBackLabel}</span>
        </button>
        <div class="trashTitle">
          <span class="ttIcon" aria-hidden="true"><svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16" /><path d="M9 7V4.8c0-.4.4-.8.8-.8h4.4c.4 0 .8.4.8.8V7" /><path d="M6 7l1 12.2c.1.9.8 1.8 1.8 1.8h6.4c1 0 1.7-.9 1.8-1.8L18 7" /></svg></span>
          <span class="ttText">
            <strong>Trash</strong>
            <span>{libInfo ? driveLabelOf(libInfo.root) : ""} · {items.length} item{items.length === 1 ? "" : "s"}{items.length ? ` · ${fmtBytes(trashBytes)}` : ""}</span>
          </span>
        </div>
        {#if items.length}
          <span class="div"></span>
          {@render viewModes()}
        {/if}
        <div class="spacer"></div>
        <div class="rightTools">
          <button class="btn sm" disabled={!trashItems.length} onclick={restoreAll} title="Put every file back in the folder it came from">Restore all</button>
          <button class="btn sm danger" disabled={!trashItems.length} onclick={emptyTrash} title="Permanently delete everything in the Trash">Empty Trash…</button>
          {@render gearButton()}
        </div>
      </div>
    {:else}
    <!-- top bar -->
    <div class="bar" data-tauri-drag-region>
      {@render viewModes()}

      {#if several}
        <button class="chip foldersChip" onclick={openFoldersMenu} title={`${openDirs.join("\n")}\n\n${MOD}click a folder to add it or leave it out`} aria-haspopup="menu">
          {@html glyphSvg("📁", 14)}<span>{openLabel}</span>
        </button>
      {/if}

      <span class="div"></span>

      {#if stacks.count}
        <button
          class="chip stacksBtn"
          class:on={stacks.allFolded}
          aria-pressed={stacks.allFolded}
          onclick={toggleStacks}
          title={`${stacks.count} ${stacks.count === 1 ? "stack" : "stacks"} here: RAW with JPEG, bursts, edited copies. ${stacks.allFolded ? "Folded, each is one photo and a mark goes to all of it. Open them all" : "Open, each file is on its own. Fold them all"} (${isMac ? "⇧" : "Shift+"}O), or the one you're on (O)`}
        >
          {@html glyphSvg("⧈", 15)}<span>{stacks.count}</span>
        </button>
      {/if}

      <!-- sort + grouping -->
      <div class="grp arrange">
        <button
          class="chip arrangeBtn"
          class:on={arrangeOpen || settings.s.groupBy !== "none" || settings.s.subgroupBy !== "none"}
          onclick={() => { const v = !arrangeOpen; closeAllPopovers(); arrangeOpen = v; }}
          title="Sort, group and subgroup"
        >
          <svg class="toolbarIcon" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h10M4 17h16M4 12h16"/><circle cx="17" cy="7" r="2"/><circle cx="8" cy="17" r="2"/><circle cx="10" cy="12" r="2"/></svg><span class="actionText">Arrange</span>
        </button>
        {#if arrangeOpen}
          <div class="arrangeMenu" use:keepInView>
            <div class="fm-row">
              <span class="fm-lbl">Sort</span>
              <select class="sel wide" title="Sort order" bind:value={settings.s.sortBy} onchange={() => { settings.set({ sortBy: settings.s.sortBy }); maybeFetchCaptures(); }}>
                <option value="name">Name</option>
                <option value="date">Modified</option>
                <option value="capture">Capture date</option>
                <option value="type">Type</option>
                <option value="camera">Camera</option>
                <option value="size">Size</option>
              </select>
              <button
                class="ico dirbtn"
                title={settings.s.sortDir === "asc" ? "Ascending — click for descending" : "Descending — click for ascending"}
                onclick={() => settings.set({ sortDir: settings.s.sortDir === "asc" ? "desc" : "asc" })}
              >
                {settings.s.sortDir === "asc" ? "↑" : "↓"}
              </button>
            </div>
            <div class="fm-row">
              <span class="fm-lbl">Group</span>
              <select class="sel wide" title="Primary grouped section" bind:value={settings.s.groupBy} onchange={() => { settings.set({ groupBy: settings.s.groupBy }); maybeFetchCaptures(); }}>
                <option value="none">No groups</option>
                <option value="folder">Folder</option>
                <option value="type">Type</option>
                <option value="camera">Camera</option>
                <option value="year">Year</option>
                <option value="month">Month</option>
                <option value="week">Week</option>
                <option value="day">Day</option>
              </select>
            </div>
            <div class="fm-row">
              <span class="fm-lbl">Subgroup</span>
              <select class="sel wide" title="Nested second grouping level" bind:value={settings.s.subgroupBy} onchange={() => { settings.set({ subgroupBy: settings.s.subgroupBy }); maybeFetchCaptures(); }}>
                <option value="none">None</option>
                <option value="folder">Folder</option>
                <option value="type">Type</option>
                <option value="camera">Camera</option>
                <option value="year">Year</option>
                <option value="month">Month</option>
                <option value="week">Week</option>
                <option value="day">Day</option>
              </select>
            </div>
            <!-- The event rail: events as a banner INSIDE the timeline, not as
                 a competing grouping. Self-disables under name/size/type
                 ordering, where one trip's photos are scattered and a
                 "continuous" band would be a lie. -->
            <div class="fm-row evtRow" class:off={!eventRailPossible}>
              <span class="fm-lbl">Events</span>
              <label
                class="chk"
                title={eventRailPossible
                  ? "Draw each event as a continuous banner down the left of the photos it covers, inside the normal date order."
                  : "Needs a date order — sort by Capture date or Modified, or group by Year/Month/Week."}
              >
                <input
                  type="checkbox"
                  disabled={!eventRailPossible}
                  checked={settings.s.eventRail}
                  onchange={(e) => settings.set({ eventRail: (e.currentTarget as HTMLInputElement).checked })}
                />
                <span>Show event banners</span>
              </label>
              {#if !eventRailPossible}
                <!-- The dead end this replaces: the toggle was on, the sort made
                     it impossible, and nothing on screen said so. -->
                <button class="chip" onclick={() => { settings.set({ sortBy: "capture" }); maybeFetchCaptures(); }}>
                  Sort by capture date to use it
                </button>
              {/if}
            </div>
          </div>
        {/if}
      </div>

      <span class="div"></span>

      <!-- media, culling and metadata filters -->
      <div class="grp filterwrap">
        <button class="chip" class:on={filtersOpen || activeFilterCount > 0} onclick={() => { const v = !filtersOpen; closeAllPopovers(); filtersOpen = v; }} title="Media, culling and metadata filters">
          <svg class="toolbarIcon" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h16l-6.4 7.2V19l-3.2 1.5v-8.3z"/></svg><span class="actionText">Filters</span>{#if activeFilterCount}<span class="filterCount">{activeFilterCount}</span>{/if}
        </button>
        <!-- N of M passing filters, pre-stack-folding — always visible while any
             filter is active (baseView = filtered; items = whole folder view). -->
        {#if activeFilterCount > 0}
          <div class="fChips">
            {#each filterChips as c (c.key)}
              <span class="fChip">{c.label}<button onclick={c.clear} aria-label={`Remove the filter ${c.label}`} title="Remove this filter">×</button></span>
            {/each}
            <span class="shown-count" title="Items passing the active filters, out of the whole folder">{baseView.length} of {items.length}</span>
          </div>
        {/if}
        {#if filtersOpen}
          <div class="filtermenu" use:keepInView>
            <div class="fm-row">
              <span class="fm-lbl">Type</span>
              <div class="seg">
                {#each [["all", "All"], ["image", "Photos"], ["video", "Video"], ["raw", "RAW"]] as [val, lbl]}
                  <button class="chip" class:on={settings.s.typeFilter === val} onclick={() => settings.set({ typeFilter: val as typeof settings.s.typeFilter })}>{lbl}</button>
                {/each}
              </div>
            </div>
            <div class="fm-row">
              <span class="fm-lbl">Status</span>
              <div class="seg flags">
                <button class="chip" class:on={flagFilter === "all"} onclick={() => (flagFilter = "all")}>All</button>
                <button class="chip pick" class:on={flagFilter === "pick"} onclick={() => (flagFilter = "pick")}>Picks</button>
                <button class="chip rej" class:on={flagFilter === "reject"} onclick={() => (flagFilter = "reject")}>Rejected</button>
                <button class="chip" class:on={flagFilter === "unflagged"} onclick={() => (flagFilter = "unflagged")}>Undecided</button>
              </div>
            </div>
            <div class="fm-row">
              <span class="fm-lbl">Rating</span>
              <div class="seg">
                <!-- Operator: ≥ (default) / ≤ / = so a set of ratings is targetable. -->
                <div class="opseg" title="Rating comparison: at least / at most / exactly">
                  {#each [[">=", "≥"], ["<=", "≤"], ["=", "="]] as [op, glyph]}
                    <button class="opbtn" class:on={ratingOp === op} onclick={() => (ratingOp = op as RatingOp)}>{glyph}</button>
                  {/each}
                </div>
                {#each [1, 2, 3, 4, 5] as n}
                  <button class="starf" class:on={minRating >= n} onclick={() => (minRating = minRating === n ? 0 : n)} title="{ratingOp} {n} stars">★</button>
                {/each}
                {#if minRating > 0}<button class="fm-clr" onclick={() => (minRating = 0)}>clear</button>{/if}
              </div>
            </div>
            <div class="fm-row">
              <span class="fm-lbl">Label</span>
              <div class="seg">
                <!-- Any = clear all label criteria. -->
                <button class="lblchip" class:on={!labelFilterActive} onclick={clearLabelFilter} title="Any label (clear)">Any</button>
                {#each LABELS as l}
                  <button class="dot" class:on={labelFilters.has(l.key)} style="background:var({l.varName})" title={l.name} aria-label={l.name} onclick={() => toggleLabelFilter(l.key)}></button>
                {/each}
                <!-- None = match unlabeled items; a clean outlined dot with a slash. -->
                <button class="dot none" class:on={labelNone} onclick={() => (labelNone = !labelNone)} title="No label" aria-label="No label">
                  <svg viewBox="0 0 14 14" aria-hidden="true"><circle cx="7" cy="7" r="5.5" fill="none" /><line x1="3.2" y1="10.8" x2="10.8" y2="3.2" /></svg>
                </button>
              </div>
            </div>
            <OriginFilters onrename={renameCameraPrompt} />
            <PeopleFilters onturnon={() => { filtersOpen = false; openSettings("people"); }} />
            {#if allTags.length}
              <div class="fm-row col">
                <span class="fm-lbl">Tag</span>
                <div class="fm-tags">
                  <button class="tagrow" class:on={tagFilter === null} onclick={() => (tagFilter = null)}>Any tag</button>
                  {#each allTags as [t, n]}
                    <button class="tagrow" class:on={tagFilter === t} onclick={() => (tagFilter = t)}>
                      <span>{t}</span><span class="cnt">{n}</span>
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
            <!-- Events are a peer of tags here: one click isolates a trip across
                 every subfolder in view. Arrange's event banners are the other
                 read of the same metadata: in date order, not alone. -->
            {#if allEvents.length}
              <div class="fm-row col">
                <span class="fm-lbl">Event</span>
                <div class="fm-tags">
                  <button class="tagrow" class:on={eventFilter === null} onclick={() => (eventFilter = null)}>Any event</button>
                  {#each allEvents as ev (ev.id)}
                    <div class="evtManageRow">
                      <button class="tagrow" class:on={eventFilter === ev.name} onclick={() => (eventFilter = eventFilter === ev.name ? null : ev.name)} oncontextmenu={(e) => openEventMenu(e, ev)}>
                        <span>{ev.name}</span><span class="cnt">{ev.count}</span>
                      </button>
                      <button class="ico xs" title="Rename the event" aria-label="Rename the event" onclick={() => renameEventPrompt(ev)}>{@html glyphSvg("✎", 14)}</button>
                      <button class="ico xs" title="Delete the event (its photos stay)" aria-label="Delete the event" onclick={() => deleteEventPrompt(ev)}>{@html glyphSvg("×", 14)}</button>
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
            <div class="fm-row">
              <span class="fm-lbl">Folders</span>
              <label class="chk" title="Show what's in the folders inside this one too">
                <input type="checkbox" checked={settings.s.includeSub} onchange={() => void toggleSub()} />
                <span>Include subfolders</span>
              </label>
            </div>
            {#if missingRels.length || missingInView}
              {@const n = Math.max(missingRels.length, missingInView)}
              <div class="fm-row">
                <span class="fm-lbl">Catalog</span>
                <button class="missingNote" title="Catalog entries whose file was not found on disk. Their marks are intact — click to see which." onclick={openMissingList}>
                  ⚠ {n} missing file{n === 1 ? "" : "s"} — show
                </button>
                <button class="chip" disabled={scanning} onclick={() => runCatalogScan({ announce: true })}>Re-check</button>
              </div>
            {/if}
          </div>
        {/if}
      </div>

      {#if viewMode === "grid"}
        <span class="div"></span>
        <div class="grp zoom" title="Thumbnail size">
          <span class="mini">▦</span>
          <input type="range" min="110" max={display.screenW >= BIG_CSS_WIDTH ? 560 : 360} bind:value={settings.s.gridSize} onchange={() => settings.set({ gridSize: settings.s.gridSize })} />
        </div>
      {/if}

      <div class="spacer"></div>

      <div class="rightTools">
        <!-- Cast to TV: discovery popover; the chip doubles as the connected
             indicator (name shown while casting). -->
        <div class="grp castWrap">
          {#if castDevice}
            <button
              class="castBadge"
              class:playing={castStatus.playerState === "PLAYING" || castStatus.playerState === "BUFFERING"}
              onclick={toggleCastMenu}
              title={`Casting to ${castDevice.name} — click to manage`}
            >
              <span class="castPulse" aria-hidden="true"></span>
              <strong>CASTING</strong>
              <span>{castStateLabel}</span>
            </button>
          {/if}
          <button
            class="ico castBtn"
            class:on={castOpen || !!castDevice}
            onclick={toggleCastMenu}
            title={castDevice ? `${castStatus.connected ? "Casting" : "Connecting"} to ${castDevice.name} — follows as you browse; click to manage` : "Cast to a TV (Chromecast) — the TV then follows whatever photo/video you're on"}
            aria-label="Cast to TV"
          >
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 20h.01"/><path d="M2 16.5a3.5 3.5 0 0 1 3.5 3.5"/><path d="M2 13a7 7 0 0 1 7 7"/><path d="M2 9.5V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-8.5"/></svg>
          </button>
          {#if castOpen}
            <div class="castMenu" use:keepInView>
              {#if castDevice}
                <div class="castNow">
                  {castStatus.connected ? "Casting" : "Connecting"} to
                  <strong>{castDevice.name}</strong> — the TV follows as you browse
                </div>
                <button class="castRow stop" onclick={() => void stopCast()}>Stop casting</button>
                <div class="menuSep"></div>
              {/if}
              {#if castDiscovering}
                <div class="castHint">Searching for Cast devices…</div>
              {:else if castDevices.length}
                {#each castDevices as d (d.id)}
                  <button class="castRow" disabled={!active} onclick={() => void startCast(d)} title={active ? `Cast ${active.name} to ${d.name}` : "Select a photo/video first"}>
                    <strong>{d.name}</strong><span>{d.addr}</span>
                  </button>
                {/each}
              {:else}
                <div class="castHint">No Cast devices found. TV on? Same Wi-Fi? <button class="linklike" onclick={() => void discoverCast()}>Search again</button></div>
              {/if}
              {#if castDevices.length && !castDiscovering}
                <button class="castRow sub" onclick={() => void discoverCast()}>Search again</button>
              {/if}
            </div>
          {/if}
        </div>
        <!-- The picture on the other monitor, the library on this one. -->
        <button
          class="ico"
          class:on={viewerOn}
          onclick={() => void toggleSecondScreen()}
          title={viewerOn ? "Close the second screen (S)" : "Second screen (S): the photo or video fills your other monitor, and the library stays here"}
          aria-label="Second screen"
          aria-pressed={viewerOn}
        >
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="4.5" width="13" height="10" rx="1.6"/><path d="M8.5 14.5V18M5 18h7"/><rect x="17.5" y="9" width="4.5" height="9" rx="1"/></svg>
        </button>
        <button class="btn sm developBtn" class:on={developShown} disabled={inTrashFolder || !currentDir} aria-pressed={developShown} onclick={toggleDevelop} title="Develop (E): Auto, looks, light and colour for photos">
          <svg class="btn-ico" viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="2.6"/><circle cx="8" cy="17" r="2.6"/></svg>
          <span class="actionText">Develop</span>
        </button>
        <!-- Edit is its own window (2026-10-04). With a film open, the chip goes
             to it and this button adds to it. -->
        <FilmChip onerror={editFailed} />
        <button class="btn sm editWinBtn" onclick={() => void toEdit()} title={openFilm.now ? `Add the selected videos and photos to “${openFilm.now.name}” (E). ${isMac ? "⇧" : "Shift+"}E starts a new film with them.` : "Make a film with the selected videos and photos (E)"}>
          <svg class="btn-ico" viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 15h18M8 15v4M13 15v4"/></svg>
          <span class="actionText">{openFilm.now ? "Add to film" : "Edit"}</span>
        </button>
        {@render gearButton()}
      </div>
    </div>
    {/if}

    {#if people.page && people.on}
      <PeoplePage
        onclose={() => (people.page = null)}
        onsettings={() => { people.page = null; openSettings("people"); }}
        onshow={(path) => { people.page = null; showOther(path); }}
      />
    {/if}

    {#if settingsOpen}
      <SettingsSheet
        bind:page={settingsPage}
        onclose={closeSettings}
        onfilmstrip={setFilmstripDock}
        onstacks={(m) => stacks.fold(m === "collapsed")}
        foldableCount={stacks.hidden}
        currentDir={several ? openLabel : currentDir}
        folderCount={inTrashFolder ? 0 : baseView.filter((i) => !i.missing).length}
        {preparing}
        onprepare={() => void prepareFolder()}
        {libInfo}
        driveLabel={libInfo ? driveLabelOf(libInfo.root) : ""}
        {trashCount}
        onopentrash={() => { closeSettings(); void openTrash(); }}
        {scanning}
        oncheckcatalog={() => runCatalogScan({ announce: true })}
        onshortcuts={() => { closeSettings(); shortcutsOpen = true; }}
        onpeople={() => { closeSettings(); people.page = "ask"; }}
      />
    {/if}

    <!-- Keyboard shortcut guide (?): the one place every key lives, grouped the
         way the app thinks — nothing to memorize up front. -->
    {#if shortcutsOpen}
      <button class="kbBackdrop" aria-label="Close shortcuts" onclick={() => (shortcutsOpen = false)}></button>
      <div class="kbGuide" role="dialog" aria-label="Keyboard shortcuts">
        <div class="kbHead"><span class="kbTitle">{@html glyphSvg("⌨", 18)} Keyboard shortcuts</span><button class="kbClose" onclick={() => (shortcutsOpen = false)} title="Close (Esc)">✕</button></div>
        <div class="kbCols">
          <div>
            <div class="kbGroup">Navigate</div>
            <div class="kbRow"><span class="keys"><kbd>←</kbd><kbd>→</kbd><kbd>↑</kbd><kbd>↓</kbd></span><span>Move between items</span></div>
            <div class="kbRow"><span class="keys"><kbd>Home</kbd><kbd>End</kbd></span><span>First and last item</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>←/→</kbd></span><span>Extend selection</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⇧" : "Shift"}</kbd>+click</span><span>Select a range</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+click</span><span>Add or remove one</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>{isMac ? "⇧" : "Shift"}</kbd>+click</span><span>Add a range</span></div>
            <div class="kbRow"><span class="keys"><kbd>Enter</kbd></span><span>Focus view ⇄ grid</span></div>
            <div class="kbRow"><span class="keys"><kbd>Esc</kbd></span><span>Close / back out</span></div>
            <div class="kbGroup">Views</div>
            <div class="kbRow"><span class="keys"><kbd>G</kbd></span><span>Grid</span></div>
            <div class="kbRow"><span class="keys"><kbd>D</kbd></span><span>Details</span></div>
            <div class="kbRow"><span class="keys"><kbd>F</kbd></span><span>Play mode — cycle: + strip → bare → off</span></div>
            <div class="kbRow"><span class="keys"><kbd>S</kbd></span><span>Second screen — picture there, library here</span></div>
            <div class="kbRow"><span class="keys"><kbd>C</kbd></span><span>Compare 2 to 4 selected, side by side</span></div>
            <div class="kbRow"><span class="keys"><kbd>L</kbd></span><span>Dim lights (cycle)</span></div>
            <div class="kbRow"><span class="keys"><kbd>I</kbd></span><span>Info overlay</span></div>
            <div class="kbRow"><span class="keys"><kbd>B</kbd></span><span>Hide / show the filmstrip</span></div>
            <div class="kbRow"><span class="keys"><kbd>Tab</kbd></span><span>Hide / show the sidebar (Focus)</span></div>
            <div class="kbGroup">Stacks</div>
            <div class="kbRow"><span class="keys"><kbd>O</kbd></span><span>Fold or open the stack you're on</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>O</kbd></span><span>Fold or open all of them</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>X</kbd></span><span>Keep this one, reject the rest of its stack</span></div>
            <div class="kbGroup">Edit</div>
            <div class="kbRow"><span class="keys"><kbd>E</kbd></span><span>Edit: a photo in Develop, videos into the open film</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>E</kbd></span><span>Start a new film with the selected videos</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>C</kbd></span><span>Copy videos, to paste on the timeline</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌃" : "Ctrl"}</kbd>+<kbd>Tab</kbd></span><span>Library ⇄ Edit</span></div>
            <div class="kbGroup">Files</div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>X</kbd> <kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>V</kbd></span><span>Move files (cut → paste in folder)</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>A</kbd></span><span>Select all (filtered)</span></div>
          </div>
          <div>
            <div class="kbGroup">Culling</div>
            <div class="kbRow"><span class="keys"><kbd>P</kbd></span><span>Pick</span></div>
            <div class="kbRow"><span class="keys"><kbd>X</kbd></span><span>Reject</span></div>
            <div class="kbRow"><span class="keys"><kbd>U</kbd></span><span>Clear marks</span></div>
            <div class="kbRow"><span class="keys"><kbd>1</kbd>–<kbd>5</kbd></span><span>Star rating</span></div>
            <div class="kbRow"><span class="keys"><kbd>`</kbd></span><span>Clear stars</span></div>
            <div class="kbRow"><span class="keys"><kbd>6</kbd>–<kbd>9</kbd></span><span>Color label</span></div>
            <div class="kbRow"><span class="keys">{#if isMac}<kbd>⌘</kbd>+<kbd>Z</kbd> / <kbd>⇧</kbd><kbd>⌘</kbd>+<kbd>Z</kbd>{:else}<kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Y</kbd>{/if}</span><span>Undo / redo marks, parts and moves</span></div>
            <div class="kbGroup">Develop (photos)</div>
            <div class="kbRow"><span class="keys"><kbd>A</kbd></span><span>Auto, on everything selected</span></div>
            <div class="kbRow"><span class="keys"><kbd>\</kbd></span><span>Hold to see the photo as it came</span></div>
            <div class="kbRow"><span class="keys"><kbd>Z</kbd></span><span>100 % and back (or click the photo)</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>C</kbd> / <kbd>V</kbd></span><span>Copy / paste settings</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>{isMac ? "⌥" : "Alt"}</kbd>+<kbd>V</kbd></span><span>Same as the photo before</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⌘" : "Ctrl"}</kbd>+<kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>E</kbd></span><span>Export photos, or clips of videos</span></div>
            <div class="kbGroup">Video (Focus or second screen)</div>
            <div class="kbRow"><span class="keys"><kbd>Space</kbd></span><span>Play / pause</span></div>
            <div class="kbRow"><span class="keys"><kbd>N</kbd></span><span>Skim: 2×, again 5×, 10×, then the next video. Shift: slower</span></div>
            <div class="kbRow"><span class="keys"><kbd>M</kbd></span><span>Grab {settings.s.grabSeconds} s around what you see. Again: longer</span></div>
            <div class="kbRow"><span class="keys"><kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>M</kbd></span><span>The part just grabbed: a second shorter</span></div>
            <div class="kbRow"><span class="keys"><kbd>1</kbd>–<kbd>5</kbd> <kbd>X</kbd> <kbd>U</kbd></span><span>For the part, while its label shows</span></div>
            <div class="kbRow"><span class="keys"><kbd>,</kbd> <kbd>.</kbd> · <kbd>{isMac ? "⇧" : "Shift"}</kbd>+<kbd>←/→</kbd></span><span>Step 5 s back / forward</span></div>
            <div class="kbRow"><span class="keys"><kbd>[</kbd> <kbd>]</kbd></span><span>Set in / out of a part by hand</span></div>
            <div class="kbGroup">Beyond the keyboard</div>
            <div class="kbRow"><span class="keys">{@html MOUSE_SVG}</span><span>Right-click anything for its menu; mouse Back/Forward are remappable</span></div>
            <div class="kbRow"><span class="keys">{@html glyphSvg("🎮", 18)}</span><span>PS5/PS4 pad — Settings → Controls → Game controller (Create/Share shows its guide)</span></div>
          </div>
        </div>
        <div class="kbFoot">Press <kbd>?</kbd> anytime to show this.</div>
      </div>
    {/if}

    <!-- Controller button guide: toggled by the bound "help" action (default
         Create/Share) so a new player can learn the layout from the couch. -->
    {#if padHelpOpen}
      <div class="padGuide" role="dialog" aria-label="Controller buttons">
        <div class="pgHead">{@html glyphSvg("🎮", 18)} {pad.name.replace(/\s*\(.*\)$/, "") || "Controller"}</div>
        {#each ["Navigate", "Mark", "View", "Video"] as g (g)}
          {@const rows = padGuideRows.filter((r) => r.group === g)}
          {#if rows.length}
            <div class="pgGroup">{g}</div>
            {#each rows as r (r.id)}
              <div class="pgRow"><span class="pgBtn">{buttonName(r.btn)}</span><span>{r.label}</span></div>
            {/each}
          {/if}
        {/each}
        <div class="pgFoot">Remap in Settings → Controls → Game controller</div>
      </div>
    {/if}

    <FilmSaid onerror={editFailed} />
    {#if undoToast}
      <div class="undoToast" aria-live="polite">{undoToast}</div>
    {/if}

    <!-- Which files are missing, and where they used to be. -->
    {#if missingOpen}
      <button class="kbBackdrop" aria-label="Close" onclick={() => (missingOpen = false)}></button>
      <div class="askBox wide" role="dialog" aria-label="Missing files">
        <div class="askTitle">{missingRels.length} file{missingRels.length === 1 ? "" : "s"} the catalog can't find</div>
        <div class="askBody">
          Every rating, label, tag and event on {missingRels.length === 1 ? "it" : "them"} is still here. Go to one to relink or forget it.
          {#if libInfo}<br />Paths are relative to <code>{libInfo.root}</code>.{/if}
        </div>
        {#if missingRels.length}
          <div class="missList">
            {#each missingRels as rel (rel)}
              <button class="missRow" onclick={() => goToMissing(rel)} title="Open the folder it used to be in">
                <span class="missName">{rel.split("/").pop()}</span>
                <span class="missPath">{rel}</span>
              </button>
            {/each}
          </div>
        {:else}
          <p class="tagempty">Nothing is missing on this drive.</p>
        {/if}
        <div class="askRow">
          <button
            class="askBtn"
            disabled={!missingRels.length}
            onclick={() => {
              const gone = missingRels;
              missingOpen = false;
              openAsk({
                title: `Forget all ${gone.length} missing file${gone.length === 1 ? "" : "s"}?`,
                body: "Their ratings, labels, tags and events are deleted from the catalog. Nothing on disk changes.\n\nCheck the drive is actually connected first — an unplugged drive makes every file on it look missing.",
                confirmLabel: "Forget all",
                onconfirm: async () => {
                  await api.forgetMissing(gone).catch(() => {});
                  missingRels = await api.listMissing().catch(() => []);
                  if (currentDir) await openFolder(currentDir);
                },
              });
            }}
          >Forget all…</button>
          <button class="askBtn primary" onclick={() => (missingOpen = false)}>Close</button>
        </div>
      </div>
    {/if}

    <!-- Clear metadata: one checklist, applied in a single pass to the whole
         selection. Nothing here touches the files themselves. -->
    {#if clearDialog}
      {@const n = actionTargets.length}
      <button class="kbBackdrop" aria-label="Close" onclick={() => (clearDialog = null)}></button>
      <div class="askBox" role="dialog" aria-label="Clear metadata">
        <div class="askTitle">Clear metadata from {n} item{n === 1 ? "" : "s"}</div>
        <div class="askBody">Tick what should go. The photos and videos themselves are untouched.</div>
        <div class="clearList">
          {#each [
            ["stars", "Star ratings"],
            ["colors", "Colour labels"],
            ["flags", "Pick / Reject"],
            ["tags", "Tags"],
            ["events", "Events"],
          ] as [key, label]}
            <label class="chk">
              <input
                type="checkbox"
                checked={clearDialog[key as keyof ClearWhat]}
                onchange={(e) => {
                  if (clearDialog) clearDialog = { ...clearDialog, [key]: (e.currentTarget as HTMLInputElement).checked };
                }}
              />
              <span>{label}</span>
            </label>
          {/each}
        </div>
        <div class="askRow">
          <button class="askBtn" onclick={() => (clearDialog = null)}>Cancel</button>
          <button class="askBtn primary" disabled={!clearAny || clearBusy} onclick={runClearDialog}>
            {clearBusy ? "Clearing…" : "Clear"}
          </button>
        </div>
      </div>
    {/if}

    {#if photoExport.stage !== "closed"}
      <ExportSheet {writable} ondone={afterExport} onrejects={showRejects} />
    {/if}
    {#if clipExport.open}
      <ExportClips {writable} day={dayOf} onremember={rememberFrames} />
    {/if}

    <!-- Confirm/notice modal: filesystem actions that undo can trigger, and
         delete failures whose real reason doesn't fit in the activity chip. -->
    {#if ask}
      <button class="kbBackdrop" aria-label="Close" onclick={() => (ask = null)}></button>
      <div class="askBox" role="dialog" aria-label={ask.title}>
        <div class="askTitle">{ask.title}</div>
        <div class="askBody">{ask.body}</div>
        {#if ask.input}
          <!-- The global key handler bails out on INPUT targets, so Enter and
               Escape have to be handled here or the modal would trap the user. -->
          <input
            class="askInput"
            bind:this={askInputEl}
            bind:value={askValue}
            placeholder={ask.input.placeholder ?? ""}
            onkeydown={(e) => {
              if (e.key === "Enter") { e.preventDefault(); runAsk(); }
              else if (e.key === "Escape") { e.preventDefault(); ask = null; }
            }}
          />
        {/if}
        <div class="askRow">
          {#if ask.onconfirm}
            <button class="askBtn" onclick={() => (ask = null)}>Cancel</button>
            {#if ask.other}
              <button class="askBtn" onclick={runOther}>{ask.other.label}</button>
            {/if}
            <button class="askBtn primary" disabled={!!ask.input && !askValue.trim()} onclick={runAsk}>{ask.confirmLabel ?? "Confirm"}</button>
          {:else}
            <button class="askBtn primary" onclick={() => (ask = null)}>Close</button>
          {/if}
        </div>
      </div>
    {/if}

    <!-- body: viewport, with the filmstrip optionally docked left or right -->
    <div class="body">
      {#if settings.s.filmstripPos === "left" && view.length && fsMode !== 2}
        <aside class="lstrip" class:fsDim={fullscreen} style="width:{settings.s.filmstripSize}px">
          <VirtualStrip items={view} {activeIndex} orientation="v" cellSize={stripCell} cell={stripCellSnip} />
        </aside>
        <div class="vsplit" role="separator" tabindex="-1" onpointerdown={startStripResize}></div>
      {/if}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="viewport"
        class:lit={dimLevel > 0}
        oncontextmenu={(e) => {
          if (viewMode === "loupe" && active) openContextMenu(e, active, activeIndex);
        }}
      >
        {#if loading}
          <!-- A drive root can take minutes to walk. Echo the backend's live
               file count here as well as in the activity chip, and say plainly
               that the folder tree still works — the freeze that wasn't a
               freeze was mostly a communication failure. -->
          <div class="welcome scanning">
            <p class="scanTitle">Scanning {openLabel}…</p>
            {#if activity.jobs["scan-folder"]?.state === "running"}
              <p class="scanCount">{activity.jobs["scan-folder"].label}</p>
              <p class="scanHint">Big folder. You can pick a different folder on the left at any time — this scan will be dropped.</p>
            {/if}
          </div>
        {:else if !currentDir}
          <Welcome
            treeVisible={!treeCollapsed}
            {resumeDir}
            onopen={(p) => openFolder(p)}
            onpick={openFolderPicker}
            onshowtree={() => (treeCollapsed = false)}
            onexcludes={() => openSettings("excludes")}
          />
        {:else if view.length === 0 && inTrashFolder}
          <div class="welcome trashEmpty">
            <span class="teIcon" aria-hidden="true">
              <svg viewBox="0 0 24 24" width="30" height="30" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16" /><path d="M9 7V4.8c0-.4.4-.8.8-.8h4.4c.4 0 .8.4.8.8V7" /><path d="M6 7l1 12.2c.1.9.8 1.8 1.8 1.8h6.4c1 0 1.7-.9 1.8-1.8L18 7" /></svg>
            </span>
            <h2>Trash is empty</h2>
            <p>Rejected shots you delete land here first, so you can preview them and change your mind before they're gone for good.</p>
            <button class="btn" onclick={leaveTrash}>‹ Back to {trashBackLabel}</button>
          </div>
        {:else if view.length === 0}
          <div class="welcome">
            {#if items.length > 0 && activeFilterCount > 0}
              <p>No items match the current filters ({items.length} in the folder).</p>
              <button class="btn" onclick={clearAllFilters}>Clear filters</button>
            {:else}
              <p>No photos or videos in this folder{settings.s.includeSub ? " or its subfolders" : ""}.</p>
            {/if}
          </div>
        {:else if comparing && !viewerOn}
          <CompareGrid
            items={compareItems}
            activePath={active?.path ?? null}
            onpick={activatePath}
            onclose={() => (comparePaths = [])}
            onranges={(path, r) => {
              const it = items.find((i) => i.path === path);
              if (it) it.ranges = r;
            }}
            oncuts={cutStep}
            onexport={exportPart}
            bind:player={loupeComp}
          />
        {:else if viewMode === "loupe"}
          <Loupe
            item={active}
            covered={developing}
            onshown={() => (developLeaving = null)}
            showInfo={showInfoOverlay}
            origin={active && showInfoOverlay ? origins.info(active) : null}
            onshow={showOther}
            ontransport={onLoupeTransport}
            casting={!!castDevice}
            castPlayerState={castStatus.playerState}
            oncasttoggle={() => void toggleCastPlayback()}
            onranges={(path, r) => {
              const it = items.find((i) => i.path === path);
              if (it) it.ranges = r;
            }}
            oncuts={cutStep}
            onexport={exportPart}
            {nextVideo}
            onnext={skimOnTo}
            bind:this={loupeComp}
          >
            {#if developing || developLeaving}
              <DevelopStage
                item={developing ? develop.item! : developLeaving!.item}
                develop={developing ? develop.shown : developLeaving!.develop}
                before={develop.before}
                near={developNear}
                tile={stripThumbTier}
                onopened={(path, info) => path === develop.path && (develop.info = info)}
                onfail={(path, reason) => path === develop.path && (develop.failed = reason)}
                cropping={developing && develop.cropping}
                shape={develop.shape}
                oncrop={(box) => develop.crop(box)}
                onhold={() => develop.hold()}
                onrelease={() => develop.release()}
                ondone={() => develop.startCrop(false)}
                bind:this={developStage}
              />
            {/if}
          </Loupe>
        {:else if viewMode === "details"}
          <DetailsView
            items={view}
            {activeIndex}
            isChosen={chosen}
            stackOf={(it) => {
              const t = stacks.tile(it.path);
              return t?.folded ? { n: t.shown.items.length, title: stackSays(t) } : null;
            }}
            onrowclick={gridCellClick}
            onrowdblclick={(i) => { setActiveTo(i); setView("loupe"); }}
            onrowcontext={(e, item, i) => openContextMenu(e, item, i)}
            onrowdragstart={beginMediaDrag}
            onrowdragend={endMediaDrag}
          />
        {:else}
          <PhotoGrid
            items={view}
            keyOf={(it) => it.path}
            {aspects}
            groups={grouped ? sections : null}
            {activeIndex}
            {eventRuns}
            size={settings.s.gridSize}
            caption={settings.s.tileInfo.name || inTrashFolder ? 19 : 0}
            {selectedIn}
            onsection={selectSection}
            bind:this={gridComp}
            cell={gridCell}
          />
        {/if}
      </div>

      {#if settings.s.filmstripPos === "right" && view.length && fsMode !== 2}
        <div class="vsplit" role="separator" tabindex="-1" onpointerdown={startStripResize}></div>
        <aside class="rstrip" class:fsDim={fullscreen} style="width:{settings.s.filmstripSize}px">
          <VirtualStrip items={view} {activeIndex} orientation="v" cellSize={stripCell} cell={stripCellSnip} />
        </aside>
      {/if}
    </div>

    {#if viewerOn && viewer}
      <SecondScreenBar
        info={viewer}
        {active}
        player={viewerPlayer}
        selectedCount={selected.size}
        {comparing}
        ontoggle={togglePlayback}
        onseek={(frac, final) => tell("viewer", "viewer-cmd", { cmd: "seekTo", frac, final })}
        oncompare={toggleCompare}
        onswap={() => void swapScreens()}
        onfullscreen={() => void viewerFullscreen()}
        onclose={() => void api.viewerClose()}
      />
    {/if}

    <!-- active-item info bar -->
    {#if active && inTrashFolder}
      {@const trows = trashTargets()}
      {@const one = trashRowFor(active)}
      <div class="info trashInfo">
        <span class="activeIdentity">
          {#if selectionSummary}
            <span class="name" title={`Active: ${active.name}`}>{selectionSummary.name}</span>
            <span class="meta selSum">{selectionSummary.text}</span>
          {:else}
            <span class="name" title={active.path}>{active.name}</span>
            <span class="meta selSum" title={one ? one.orig : ""}>{one ? `Deleted ${deletedAgo(one.deleted_at)} · from ${originFolder(one.orig)}` : "Where it came from isn't known"} · {fmtBytes(active.size)}</span>
          {/if}
        </span>
        <span class="spacer"></span>
        <button class="btn sm accent" disabled={!trows.length} onclick={() => restoreSelected(trows)} title="Put back where it came from (R)">
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 14L4 9l5-5" /><path d="M4 9h11a5 5 0 0 1 0 10h-3" /></svg>
          Restore{trows.length > 1 ? ` ${trows.length}` : ""}
        </button>
        <button class="btn sm danger" disabled={!trows.length} onclick={() => purgeSelected(trows)} title="Erase from the disk: no undo (Delete)">Delete permanently</button>
      </div>
    {:else if active}
      <div class="info" class:looking={libInfo?.marks === "none"}>
        <span class="activeIdentity">
          {#if selectionSummary}
            <span class="name" title={`Active: ${active.name}`}>{selectionSummary.name}</span>
            <span class="meta selSum">{selectionSummary.text}</span>
          {:else}
            <span class="name" title={active.path}>{active.name}</span>
            {#if inTrashFolder}
              {@const row = trashRowFor(active)}
              <span class="meta trashMeta" title={row ? `Deleted from ${row.orig}` : "Origin unknown"}>
                {@html glyphSvg("🗑", 13)} {row ? `from ${row.orig}` : "origin unknown"}
              </span>
            {:else}
              <span class="meta">{actionTargets.length > 1 ? `1 stack, ${actionTargets.length} files` : active.kind.charAt(0).toUpperCase() + active.kind.slice(1)} · {activeIndex + 1} of {view.length}</span>
            {/if}
          {/if}
        </span>
        <span class="infoDivider"></span>
        <div class="rate" title="Star rating (1–5 · ` clears)">
          {#each [1, 2, 3, 4, 5] as n}
            <button class="star" class:on={active.rating >= n} onclick={() => rate(n)}>★</button>
          {/each}
        </div>
        {#each LABELS as l}
          <button class="dot sm" class:on={active.label === l.key} style="background:var({l.varName})" title={l.name} aria-label={l.name} onclick={() => label(l.key)}></button>
        {/each}
        <button class="btn sm" class:on={active.flag === "pick"} onclick={() => flag("pick")} title="Pick (P)">Pick</button>
        <button class="btn sm danger" class:on={active.flag === "reject"} onclick={() => flag("reject")} title="Reject (X)">{active.flag === "reject" ? "Unreject" : "Reject"}</button>
        {#if developTargets.length && (viewMode !== "loupe" || developTargets.length > 1)}
          <div class="grp developWrap">
            <button class="btn sm" class:on={developOpen} aria-expanded={developOpen} onclick={() => (developOpen ? closeAllPopovers() : openDevelopMenu())} title={developTargets.length > 1 ? `Auto, looks and settings for the ${developTargets.length} selected photos` : "Auto, looks and settings for this photo"}>Develop{developTargets.length > 1 ? ` ${developTargets.length}` : ""}</button>
            {#if developOpen}
              <div class="developMenu">
                <DevelopMenu
                  photos={developTargets}
                  example={isPhoto(active) && !active.missing ? active : developTargets[0]}
                  onopen={() => { closeAllPopovers(); if (!isPhoto(active)) activatePath(developTargets[0].path); if (!developShown) toggleDevelop(); }}
                  onexport={() => openExport(developTargets)}
                  onclose={closeAllPopovers}
                />
              </div>
            {/if}
          </div>
        {/if}
        <!-- Clear lives with the marks it clears (it was on the top toolbar
             until 2026-10-04, next to a red Delete: the audit's L1). -->
        <div class="grp clearWrap">
          <button class="ico clearBtn" class:on={clearOpen} onclick={() => { const v = !clearOpen; closeAllPopovers(); clearOpen = v; }} disabled={actionTargets.length === 0} title="Clear stars, colour, pick/reject, tags or events from the active item or selection" aria-label="Clear marks">
            <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 8 14 2 3 13l6 6h4l7-7z"/><line x1="9" y1="19" x2="21" y2="19"/></svg>
          </button>
          {#if clearOpen}
            <div class="clearMenu up" use:keepInView>
              <button onclick={openClearDialog}>Choose what to clear…</button>
              <div class="cmSep"></div>
              <button onclick={() => { clearRatings(); clearOpen = false; }}>Stars</button>
              <button onclick={() => { clearLabels(); clearOpen = false; }}>Colour</button>
              <button onclick={() => { clearFlags(); clearOpen = false; }}>Pick/Reject</button>
              <button onclick={() => { void clearTagsOnTargets(); clearOpen = false; }}>Tags</button>
              <button onclick={() => { void clearEventsOnTargets(); clearOpen = false; }}>Events</button>
            </div>
          {/if}
        </div>

        <!-- events, then tags: the event says which trip this shot belongs to,
             which is the coarser fact, so it reads first. -->
        {#if active.events.length}
          <div class="tags evts">
            {#each active.events as name}
              {@const ev = eventByName.get(name)}
              <span class="tag evt" title="Event — click to see only this event">
                <button class="evtChip" onclick={() => (eventFilter = eventFilter === name ? null : name)}>✦ {name}</button>
                {#if ev}<button class="tagx" title="Remove from this event" aria-label="Remove from event" onclick={() => removeTargetsFromEvent(ev.id, name)}>×</button>{/if}
              </span>
            {/each}
          </div>
        {/if}
        <div class="tags">
          {#each targetTags as t}
            <span class="tag" title={actionTargets.length > 1 ? `On all ${actionTargets.length} selected — × removes it from every one` : t}>
              {t}<button class="tagx" onclick={() => removeTagFromTargets(t)} aria-label="Remove tag">×</button>
            </span>
          {/each}
          <input
            class="taginput"
            placeholder="+ tag"
            bind:value={tagInput}
            onkeydown={(e) => { if (e.key === "Enter") addTagToTargets(); }}
          />
        </div>

        <span class="spacer"></span>
        <button class="ico" title="Reveal in file manager" aria-label="Reveal in file manager" onclick={() => active && api.reveal(active.path)}><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M14 4h6v6"/><path d="m20 4-9 9"/><path d="M18 13v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h5"/></svg></button>
        <span class="counts"><span class="pickCount">✓ {pickCount}</span><span class="rejectCount">✕ {rejectedCount}</span></span>
        <!-- Deleting the rejects sits beside their count, as a quiet button
             you hold. Photos only; videos have a button of their own. -->
        <DeleteRejected photos={tally.photos} videos={tally.videos} videoBytes={tally.videoBytes} elsewhere={tally.reject - tally.photos - tally.videos} {writable} filtered={filterChips.length > 0} ondelete={executeDelete} />
      </div>
    {/if}

    <!-- bottom filmstrip — hidden in the bare fullscreen state (fsMode 2), shown
         and dimmed in play-mode-with-strip (fsMode 1), normal otherwise. -->
    <!-- The 8px handle doubles as the show/hide control and stays put when the
         strip is hidden, so there is always something to click to bring it back
         (and it costs 8px, not a panel). Hiding from a left/right dock parks the
         control here too — one consistent place for "the strip is away". -->
    {#if view.length && fsMode !== 2 && (settings.s.filmstripPos === "bottom" || stripHidden)}
      <div
        class="hsplit"
        class:collapsed={stripHidden}
        role="separator"
        tabindex="-1"
        onpointerdown={stripHidden ? undefined : startStripResize}
        title={stripHidden ? "" : "Drag to resize"}
      >
        <span class="grip"></span>
        <button
          class="stripToggle"
          onpointerdown={(e) => e.stopPropagation()}
          onclick={toggleFilmstrip}
          title={stripHidden ? "Show filmstrip (B)" : "Hide filmstrip (B)"}
          aria-label={stripHidden ? "Show filmstrip" : "Hide filmstrip"}
        >
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d={stripHidden ? "M6 15l6-6 6 6" : "M6 9l6 6 6-6"} />
          </svg>
        </button>
      </div>
      {#if !stripHidden}
        <div class="bstrip" class:fsDim={fullscreen} style="height:{settings.s.filmstripSize}px">
          <VirtualStrip items={view} {activeIndex} orientation="h" cellSize={stripCell} cell={stripCellSnip} />
        </div>
      {/if}
    {/if}
  </main>

  {#if developShown && fsMode !== 2}
    <DevelopPanel item={active} targets={developTargets} onclose={toggleDevelop} onedit={() => void toEdit()} onexport={() => openExport(developTargets)} />
  {/if}

  <!-- dim / lights-out scrim: darkens all chrome, the photo viewport stays lit -->
  {#if dimLevel > 0}
    <button class="scrim" aria-label="Exit dim mode" onclick={() => (dimLevel = 0)}></button>
  {/if}

  {#if menu}
    <!-- "?": its rows are worked out once more while it closes. -->
    <ContextMenu x={menu?.x ?? 0} y={menu?.y ?? 0} entries={menu?.entries ?? []} onclose={() => (menu = null)} />
  {/if}
</div>

<style>
  .app { position: relative; display: flex; height: 100vh; overflow: hidden; }
  /* Full-screen "play mode" (F, state 1): every panel and bar disappears except
     the filmstrip, which stays in WHICHEVER dock is configured — bottom, left or
     right — dimmed ~20% and still resizable. (It used to be bottom-only: left
     and right were hidden outright, and the resize handles went with them, so
     picking a side dock meant losing the strip the moment you pressed F.)
     State 2 is the bare picture and drops the strip entirely; that's what the
     `fsMode !== 2` gates on the markup do. */
  .app.fs .tree,
  .app.fs .treeSplit,
  .app.fs .bar,
  .app.fs :global(.statusLine:not(.bad)),
  .app.fs .info,
  .app.fs .treeRestore { display: none; }
  .tree { display: flex; flex-direction: column; background: var(--bg-panel); border-right: 1px solid var(--border); flex: 0 0 auto; min-width: 0; transition: width 0.14s ease; }
  .tree-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 45px; padding: 9px 10px; border-bottom: 1px solid var(--border); }
  .treeRestore {
    position: absolute;
    /* The command bar is an isolated z=100 stacking context so its popovers
       stay above media. This recovery control must sit above that context or
       collapsing the tree removes the only route to bring it back. */
    z-index: 160;
    left: 8px;
    top: 8px;
    background: var(--bg-elev);
    border-color: var(--border-strong);
    box-shadow: var(--shadow);
  }
  /* Floating stand-in for the sidebar's activity chip while the sidebar is
     collapsed. Self-hides when idle (the component renders nothing), so it only
     ever overlaps the filmstrip corner while there is something to report. */
  /* Sidebar hidden: the job centre floats bottom-left, above the status bar
     (it used to sit on top of the selection summary and the stars). Empty
     when idle, so it costs nothing then. */
  .actFloat {
    position: absolute;
    z-index: 80;
    left: 8px;
    bottom: 72px;
    width: 280px;
    max-width: 40vw;
    border-radius: var(--radius-md);
    overflow: hidden;
    box-shadow: var(--shadow);
  }
  .actFloat:has(:global(.dock)) { border: 1px solid var(--border); }
  .app.fs .actFloat { display: none; }
  .tree-actions { display: flex; align-items: center; gap: 6px; }
  .ico.sm { width: 26px; height: 26px; font-size: var(--fs-md); }
  .ico.spin { animation: spin 0.5s linear; color: var(--accent); border-color: var(--accent); }
  @keyframes spin { to { transform: rotate(360deg); } }
  .tree-body { overflow-y: auto; padding: 6px; flex: 1; }
  .hint { padding: 10px; color: var(--text-faint); font-size: var(--fs-md); }

  .vsplit { flex: 0 0 5px; cursor: col-resize; background: transparent; }
  .vsplit:hover { background: color-mix(in srgb, var(--accent) 40%, transparent); }
  .hsplit { position: relative; flex: 0 0 8px; cursor: row-resize; display: flex; align-items: center; justify-content: center; background: var(--bg-panel); border-top: 1px solid var(--border); }
  .hsplit .grip { width: 46px; height: 3px; border-radius: var(--radius-xs); background: var(--text-faint); opacity: 0.4; }
  .hsplit:hover { background: color-mix(in srgb, var(--accent) 22%, var(--bg-panel)); }
  .hsplit:hover .grip { opacity: 0.9; background: var(--accent); }
  /* With the strip hidden there is nothing to resize — only to restore. */
  .hsplit.collapsed { flex-basis: 14px; cursor: default; }
  .hsplit.collapsed:hover { background: var(--bg-panel); }
  .hsplit.collapsed .grip { opacity: 0.22; }
  /* Collapsed, the rail is the last thing in the window: a 17px toggle centred
     on a 14px rail hung 2px off the bottom edge. */
  .hsplit.collapsed .stripToggle { height: 13px; }
  /* Overhangs its 8px rail so it stays a real click target without the rail
     having to grow. */
  .stripToggle {
    position: absolute;
    right: 10px;
    top: 50%;
    transform: translateY(-50%);
    display: flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 17px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xs);
    background: var(--bg-panel);
    color: var(--text-dim);
    cursor: pointer;
    z-index: 3;
  }
  .stripToggle:hover { color: var(--accent); border-color: var(--accent); }

  .center { display: flex; flex-direction: column; flex: 1; min-width: 0; height: 100vh; }

  .bar { position: relative; z-index: 100; isolation: isolate; display: flex; align-items: center; gap: 8px; min-height: 48px; padding: 6px 10px; border-bottom: 1px solid var(--border); background: var(--bg-panel); flex-wrap: nowrap; }
  /* Reserve the restore button's footprint instead of covering the first
     command-bar control when the folder tree is hidden. */
  .treeCollapsed .bar { padding-left: 48px; }
  .tool-group { display: flex; align-items: center; gap: 5px; min-width: 0; flex: 0 0 auto; }
  .ctl-label { color: var(--text-faint); font-size: var(--fs-xs); font-weight: var(--fw-semibold); text-transform: none; letter-spacing: 0; white-space: nowrap; }
  .viewGroup { padding-right: 1px; }
  .rightTools { display: flex; align-items: center; gap: 7px; flex: 0 0 auto; }
  .grp { display: flex; align-items: center; gap: 4px; }
  .seg { display: flex; align-items: center; gap: 3px; }
  .seg.flags { gap: 2px; }
  .seg.modes { gap: 2px; padding: 2px; background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius-sm); }
  .spacer { flex: 1 1 auto; min-width: 10px; }
  .sel { max-width: 128px; background: var(--bg-elev); color: var(--text); border: 1px solid var(--border); border-radius: var(--radius-sm); padding: 4px 6px; font-size: var(--fs-md); }
  .sel.wide { flex: 1; max-width: none; min-width: 145px; }
  .ico { width: 28px; height: 28px; border-radius: var(--radius-sm); border: 1px solid var(--border); background: var(--bg-elev); font-size: var(--fs-lg); line-height: 1; }
  .ico:hover { background: var(--bg-hover); }
  .ico.on { border-color: var(--accent); color: var(--accent); }
  /* A newer build exists: a small dot on the gear (details in Settings → About). */
  .ico.gear.hasUpdate { position: relative; }
  .ico.gear.hasUpdate::after { content: ""; position: absolute; top: 3px; right: 3px; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 0 2px var(--bg-panel); }
  .panelGlyph { display: block; opacity: 0.9; }
  .refreshIcon { display: block; width: 15px; height: 15px; }
  .chip { padding: 4px 9px; border-radius: var(--radius-xs); font-size: var(--fs-sm); color: var(--text-dim); border: 1px solid transparent; white-space: nowrap; }
  .chip:hover { background: var(--bg-hover); }
  .chip.on { background: var(--accent); color: var(--accent-on); }
  .chip.rej.on { background: var(--reject); border-color: var(--reject); }
  .chip.pick.on { background: var(--pick); border-color: var(--pick); }
  .starf { font-size: var(--fs-lg); color: var(--text-faint); padding: 0 1px; }
  .starf.on { color: var(--star); }
  .dot { width: 14px; height: 14px; border-radius: var(--radius-xs); border: 1px solid rgba(0,0,0,0.25); opacity: 0.5; }
  .dot.sm { width: 13px; height: 13px; }
  .dot.on { opacity: 1; outline: 2px solid var(--accent); outline-offset: 1px; }
  .zoom { gap: 6px; }
  .zoom .mini { color: var(--text-faint); font-size: var(--fs-sm); }
  .zoom input { width: 90px; accent-color: var(--accent); }
  .btn.sm { padding: 5px 9px; border-radius: var(--radius-sm); font-size: var(--fs-md); }
  /* Opens the Edit window (it used to be a Library/Edit mode toggle). */
  .editWinBtn { border-color: color-mix(in srgb, var(--accent) 45%, var(--border)); color: var(--accent); }
  .editWinBtn:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 12%, var(--bg-elev)); }
  .btn.sm.on { border-color: var(--accent); color: var(--accent); }

  .div { flex: 0 0 auto; align-self: stretch; width: 1px; margin: 2px 4px; background: var(--border); }
  .arrange,
  .filterwrap { position: relative; }
  .arrangeMenu,
  /* Sized so the widest row (Status: All/Picks/Rejected/Undecided) fits, and
     rows WRAP as a backstop — a chip must never clip past the popover edge. */
  .filtermenu { position: absolute; top: 34px; left: 0; z-index: 120; width: 316px; max-width: min(316px, 90vw); background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius-md); box-shadow: var(--shadow); padding: 11px; display: flex; flex-direction: column; gap: 11px; }
  .filtermenu .seg { flex-wrap: wrap; min-width: 0; }
  /* "N of M" passing the active filters — lives beside the Filters chip. */
  .shown-count {
    font-size: var(--fs-sm);
    color: var(--text-dim);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    padding: 0 2px;
  }
  /* Rating comparison operator (≥ / ≤ / =). */
  .opseg { display: flex; gap: 1px; padding: 1px; margin-right: 4px; border: 1px solid var(--border); border-radius: var(--radius-xs); }
  .opbtn { width: 20px; padding: 1px 0; font-size: var(--fs-sm); line-height: 1.3; color: var(--text-faint); border-radius: var(--radius-xs); }
  .opbtn.on { background: var(--accent); color: var(--accent-on); }
  .opbtn:hover:not(.on) { color: var(--text); background: var(--bg-hover); }
  /* "Any" label chip (clears the multi-select). */
  .lblchip { font-size: var(--fs-xs); padding: 1px 7px; border: 1px solid var(--border); border-radius: 999px; color: var(--text-dim); }
  .lblchip.on { border-color: var(--accent); color: var(--accent); }
  /* "None" (unlabeled) — outlined dot with a slash, drawn crisply as SVG
     strokes instead of the old misaligned ∅ glyph. */
  .dot.none { display: inline-flex; align-items: center; justify-content: center; background: var(--bg-elev); opacity: 1; padding: 0; }
  .dot.none svg { width: 12px; height: 12px; display: block; }
  .dot.none svg circle, .dot.none svg line { stroke: var(--text-faint); stroke-width: 1.4; }
  .dot.none.on svg circle, .dot.none.on svg line { stroke: var(--accent); }
  .arrangeMenu { width: 315px; }
  .fm-row { display: flex; align-items: center; gap: 10px; }
  .fm-row.col { flex-direction: column; align-items: stretch; gap: 5px; }
  /* Wide enough for the longest label ("Subgroup") so every row's control
     column starts at the same x — mismatched indents read as misalignment. */
  .fm-lbl { flex: 0 0 58px; font-size: var(--fs-sm); color: var(--text-dim); }
  /* Arrange rows carry a glyph so Sort / Group / Subgroup are scannable
     without reading. Wide enough for "Subgroup". */
  .arrangeMenu .fm-lbl {
    flex: 0 0 82px;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  /* The direction arrow is the one control here you flip constantly, so it
     reads as a real button rather than a muted hint. */
  .arrangeMenu .dirbtn {
    font-size: var(--fs-xl);
    font-weight: var(--fw-semibold);
    color: var(--text);
    flex: 0 0 auto;
  }
  .arrangeMenu .dirbtn:hover {
    border-color: var(--accent);
    color: var(--accent);
  }
  .fm-tags { display: flex; flex-direction: column; gap: 2px; max-height: 200px; overflow-y: auto; }
  .fm-clr { font-size: var(--fs-xs); color: var(--text-faint); padding: 0 4px; margin-left: 4px; }
  .fm-clr:hover { color: var(--text); }
  .tagrow { display: flex; justify-content: space-between; gap: 10px; width: 100%; text-align: left; padding: 6px 9px; border-radius: var(--radius-xs); font-size: var(--fs-md); color: var(--text); }
  .tagrow:hover { background: var(--bg-hover); }
  .tagrow.on { background: var(--accent); color: var(--accent-on); }
  .tagrow .cnt { color: var(--text-faint); }
  .tagrow.on .cnt { color: var(--accent-on); }
  .tagempty { padding: 8px 9px; color: var(--text-faint); font-size: var(--fs-sm); margin: 0; }
  .trashMeta { color: color-mix(in srgb, var(--warn, #d9a441) 80%, var(--text-dim)); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 44ch; }
  .missingNote {
    font-size: var(--fs-sm);
    padding: 3px 7px;
    border-radius: var(--radius-xs);
    color: color-mix(in srgb, var(--warn, #d9a441) 85%, var(--text));
    text-align: left;
  }
  .missingNote:hover { background: color-mix(in srgb, var(--warn, #d9a441) 16%, transparent); }
  /* Missing-file list inside the dialog. */
  .askBox.wide { width: min(680px, 92vw); }
  .missList { display: flex; flex-direction: column; gap: 2px; max-height: 44vh; overflow-y: auto; margin-top: 12px; }
  .missRow { display: flex; flex-direction: column; gap: 2px; text-align: left; padding: 7px 9px; border-radius: var(--radius-sm); }
  .missRow:hover { background: var(--bg-hover); }
  .missName { font-size: var(--fs-md); color: var(--text); }
  .missPath { font-size: var(--fs-xs); color: var(--text-faint); word-break: break-all; }

  /* Arrange ▸ Events: the ordering toggles plus a compact manage list. */
  .evtRow { flex-wrap: wrap; }
  .evtRow.off { opacity: 0.5; }
  .chk { display: inline-flex; align-items: center; gap: 6px; font-size: var(--fs-sm); color: var(--text-dim); cursor: pointer; }
  .chk input { accent-color: var(--accent); }
  .chk input:disabled { cursor: default; }
  .evtManageRow { display: flex; align-items: center; gap: 1px; }
  .evtManageRow .tagrow { flex: 1; min-width: 0; }
  .evtManageRow .tagrow span:first-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ico.xs { width: 22px; height: 22px; font-size: var(--fs-sm); flex: 0 0 auto; }

  .clearWrap { position: relative; }
  .clearMenu { position: absolute; top: 32px; right: 0; z-index: 35; width: 170px; padding: 6px; display: grid; gap: 2px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-elev); box-shadow: var(--shadow); }
  .clearMenu button { text-align: left; padding: 7px 9px; border-radius: var(--radius-xs); color: var(--text-dim); font-size: var(--fs-sm); }
  .clearMenu button:hover { background: var(--bg-hover); color: var(--text); }
  .clearMenu .cmSep { height: 1px; margin: 3px 5px; background: var(--border-soft); }
  /* Clear-metadata dialog checklist. */
  .clearList { display: flex; flex-direction: column; gap: 9px; margin-top: 13px; }
  .clearList .chk { font-size: var(--fs-md); color: var(--text); }
  /* Inline icon inside a toolbar text button — optically aligned with the label. */
  .btn-ico { vertical-align: -1px; margin-right: 4px; }
  /* Cast to TV */
  .castWrap { position: relative; display: flex; align-items: center; gap: 5px; }
  .castBtn.on {
    color: var(--accent);
    border-color: var(--accent);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .castBadge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 25px;
    padding: 0 8px;
    border: 1px solid color-mix(in srgb, var(--accent) 70%, var(--border));
    border-radius: 999px;
    background: color-mix(in srgb, var(--accent) 14%, var(--bg-elev));
    color: var(--accent);
    font-size: var(--fs-xs);
    letter-spacing: 0.06em;
    box-shadow: 0 0 12px color-mix(in srgb, var(--accent) 20%, transparent);
  }
  .castBadge strong { font-size: var(--fs-xs); }
  .castBadge > span:last-child {
    color: var(--text-dim);
    letter-spacing: 0;
    text-transform: none;
  }
  .castPulse {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent);
  }
  .castBadge.playing .castPulse { animation: castGlow 1.45s ease-in-out infinite; }
  @keyframes castGlow {
    0%, 100% { box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 18%, transparent), 0 0 4px var(--accent); }
    50% { box-shadow: 0 0 0 6px transparent, 0 0 11px var(--accent); }
  }
  .castMenu { position: absolute; top: 32px; right: 0; z-index: 35; width: 230px; padding: 6px; display: grid; gap: 2px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-elev); box-shadow: var(--shadow); }
  .castRow { display: flex; flex-direction: column; gap: 1px; text-align: left; padding: 7px 9px; border-radius: var(--radius-xs); color: var(--text); font-size: var(--fs-md); }
  .castRow span { font-size: var(--fs-xs); color: var(--text-faint); }
  .castRow:hover:not(:disabled) { background: var(--bg-hover); }
  .castRow:disabled { opacity: 0.5; }
  .castRow.stop { color: var(--reject); font-weight: var(--fw-semibold); }
  .castRow.sub { color: var(--text-faint); font-size: var(--fs-sm); }
  .castNow { padding: 6px 9px 4px; font-size: var(--fs-sm); color: var(--text-dim); }
  .castNow strong { color: var(--text); }
  .castHint { padding: 8px 9px; font-size: var(--fs-sm); color: var(--text-dim); line-height: 1.45; }
  .linklike { display: inline; padding: 0; color: var(--accent); text-decoration: underline; font-size: inherit; }
  .menuSep { height: 1px; margin: 3px 4px; background: var(--border); }
  /* Undo/redo feedback (Ctrl+Z / Ctrl+Y): transient, bottom-center, never
     intercepts the pointer. */
  /* A drive that can't be written to: its marks show, and can't be changed. */
  .info.looking :is(.rate, .dot, .btn, .clearWrap, .tagx, .taginput) { opacity: 0.45; pointer-events: none; }
  .undoToast {
    position: fixed;
    left: 50%;
    bottom: 74px;
    transform: translateX(-50%);
    z-index: 300;
    padding: 7px 14px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg-elev);
    color: var(--text);
    font-size: var(--fs-md);
    box-shadow: var(--shadow);
    pointer-events: none;
  }

  /* Confirm / notice modal (shares the shortcut guide's backdrop). */
  .askBox {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 296;
    width: min(520px, 90vw);
    padding: 16px 18px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-elev);
    box-shadow: var(--shadow);
  }
  .askTitle { font-size: var(--fs-lg); font-weight: var(--fw-semibold); color: var(--text); }
  .askBody {
    margin-top: 8px;
    font-size: var(--fs-md);
    line-height: 1.55;
    color: var(--text-dim);
    white-space: pre-wrap;
    max-height: 46vh;
    overflow-y: auto;
  }
  /* Prompt field — the modal doubles as a name prompt (new folder, new event). */
  .askInput {
    width: 100%;
    margin-top: 12px;
    padding: 8px 11px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-panel);
    color: var(--text);
    font-size: var(--fs-md);
  }
  .askInput:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 26%, transparent);
  }
  .askRow { display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
  .askBtn {
    padding: 6px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font-size: var(--fs-md);
    cursor: pointer;
  }
  .askBtn:hover { background: color-mix(in srgb, var(--text) 8%, transparent); }
  .askBtn:disabled { opacity: 0.45; pointer-events: none; }
  .askBtn.primary { border-color: var(--accent); background: var(--accent); color: #fff; }

  /* Keyboard shortcut guide (?): centered card over a dim backdrop. */
  .kbBackdrop {
    position: fixed;
    inset: 0;
    z-index: 294;
    background: rgba(0, 0, 0, 0.45);
    border: none;
    cursor: default;
  }

  .kbGuide {
    position: fixed;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    z-index: 295;
    width: min(760px, calc(100vw - 60px));
    max-height: calc(100vh - 80px);
    overflow-y: auto;
    padding: 16px 20px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-xl);
    background: var(--bg-elev);
    box-shadow: var(--shadow);
  }
  .kbHead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-weight: var(--fw-semibold);
    font-size: var(--fs-lg);
    margin-bottom: 8px;
  }
  .kbClose {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    color: var(--text-dim);
  }
  .kbClose:hover {
    background: var(--bg-hover);
    color: var(--text);
  }
  .kbCols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px 28px;
  }
  @media (max-width: 720px) {
    .kbCols { grid-template-columns: 1fr; }
  }
  .kbGroup {
    margin: 10px 0 4px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-semibold);
    letter-spacing: 0.5px;
    text-transform: none;
    color: var(--text-faint);
  }
  .kbRow {
    display: flex;
    align-items: baseline;
    gap: 10px;
    font-size: var(--fs-md);
    line-height: 1.9;
    color: var(--text-dim);
  }
  .kbRow .keys {
    flex: 0 0 128px;
    white-space: nowrap;
    color: var(--text);
  }
  .kbGuide kbd,
  .kbFoot kbd {
    display: inline-block;
    min-width: 17px;
    padding: 0 5px;
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: var(--radius-xs);
    background: var(--bg-panel);
    font-family: inherit;
    font-size: var(--fs-xs);
    line-height: 1.6;
    text-align: center;
  }
  .kbFoot {
    margin-top: 12px;
    padding-top: 9px;
    border-top: 1px solid var(--border);
    font-size: var(--fs-sm);
    color: var(--text-faint);
  }

  /* Controller button-guide overlay: readable from TV distance, never blocks
     input (the pad keeps working while it's up). */
  .padGuide {
    position: fixed;
    right: 26px;
    top: 62px;
    z-index: 290;
    width: 300px;
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    padding: 14px 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--bg-elev) 92%, transparent);
    box-shadow: var(--shadow);
    pointer-events: none;
  }
  .kbTitle { display: inline-flex; align-items: center; gap: 8px; }
  .kbRow .keys :global(svg) { color: var(--text-dim); }
  .padGuide .pgHead {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: var(--fw-semibold);
    font-size: var(--fs-lg);
    margin-bottom: 4px;
  }
  .padGuide .pgGroup {
    margin: 9px 0 3px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-semibold);
    letter-spacing: 0.5px;
    text-transform: none;
    color: var(--text-faint);
  }
  .padGuide .pgRow {
    display: flex;
    align-items: baseline;
    gap: 9px;
    font-size: var(--fs-md);
    line-height: 1.75;
  }
  .padGuide .pgBtn {
    flex: 0 0 118px;
    font-weight: var(--fw-semibold);
    color: var(--accent);
  }
  .padGuide .pgFoot {
    margin-top: 10px;
    font-size: var(--fs-xs);
    color: var(--text-faint);
  }

  kbd { background: var(--bg-panel); border: 1px solid var(--border); border-radius: var(--radius-xs); padding: 0 5px; font-size: var(--fs-xs); }

  .body { flex: 1; display: flex; min-height: 0; }
  .viewport { flex: 1; min-width: 0; background: var(--viewport-bg); overflow: hidden; display: flex; flex-direction: column; }
  .viewport.lit { position: relative; z-index: 50; }
  .rstrip { flex: 0 0 auto; border-left: 1px solid var(--border); }
  .lstrip { flex: 0 0 auto; border-right: 1px solid var(--border); background: var(--bg-panel); }
  .bstrip { flex: 0 0 auto; }
  /* Play mode (fsMode 1): the strip stays in view but dimmed ~20% so attention
     stays on the photo/video. fsMode 2 doesn't render it at all. */
  .app.fs .lstrip.fsDim,
  .app.fs .rstrip.fsDim,
  .app.fs .bstrip.fsDim {
    filter: brightness(0.8);
    transition: filter 0.15s ease;
  }

  .welcome { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; color: var(--text-dim); text-align: center; padding: 24px; }
  .welcome.scanning { gap: 7px; }
  .scanTitle { margin: 0; font-size: var(--fs-lg); color: var(--text); }
  .scanCount { margin: 0; font-size: var(--fs-md); color: var(--accent); font-variant-numeric: tabular-nums; }
  .scanHint { margin: 4px 0 0; font-size: var(--fs-sm); max-width: 380px; color: var(--text-faint); line-height: 1.5; }

  /* The photo is the tile: it fills the cell to its edge. What marks it (the
     selection ring, a stack's edge, the pick and reject tabs) sits in
     the gaps around it, so nothing covers the picture or changes its size.
     Clipping to the rounded corners is .cellclip's job, not the cell's: the
     edge has to reach past the tile into the gap. */
  .cell { position: relative; display: block; width: 100%; height: 100%; padding: 0; border: 0; border-radius: var(--radius-sm); background: none; }
  .cell .cellclip { border-radius: var(--radius-sm); }
  .cell .cellclip::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text) 9%, transparent);
    pointer-events: none;
    transition: background var(--dur-fast) ease;
  }
  .cell .cellclip.named::after { bottom: 19px; }
  .cell:hover .cellclip::after { background: color-mix(in srgb, var(--text) 6%, transparent); }
  .cell.selected { box-shadow: 0 0 0 2px var(--viewport-bg), 0 0 0 4px color-mix(in srgb, var(--select) 78%, transparent); }
  .cell.active { box-shadow: 0 0 0 1px var(--viewport-bg), 0 0 0 4px var(--accent); }
  /* Rejected stay readable while culling (audit L7): the red tab and the ✕
     say it; the picture only steps back. */
  .cell.reject :global(.media) { opacity: 0.55; filter: saturate(0.55); }

  /* Tile badges (Settings → Appearance → Tile badges). Minimal: flag,
     stars, colour. Standard: length and stacks too; segments, events and
     tags appear on hover or selection. Everything: all of it, always. */
  .app[data-badges="minimal"] .cell .br,
  .app[data-badges="minimal"] .cell .gcopy,
  .app[data-badges="minimal"] .cell .tl .chp { display: none; }
  .cell .br > * { transition: opacity var(--dur-fast) ease; }
  .app[data-badges="standard"] .cell:not(:hover):not(.active):not(.selected) .br > :is(.cutdot, .evtdot, .tagdot) { opacity: 0; }
  /* Pick and reject, readable across a whole grid at a glance: a short green
     tab standing on the top edge of a picked tile, a red one hanging from the
     bottom edge of a rejected one (owner's ask, 2026-10-04). Unmarked tiles
     have neither, so the three states separate without reading any glyph. */
  .cell.pick::before,
  .cell.reject::after,
  .scell.pick::before,
  .scell.reject::after {
    content: "";
    position: absolute;
    left: 50%;
    width: 42%;
    height: 4px;
    transform: translateX(-50%);
    z-index: 6;
    pointer-events: none;
  }
  .cell.pick::before,
  .scell.pick::before {
    top: -5px;
    border-radius: 4px 4px 0 0;
    background: var(--pick);
    box-shadow: 0 -1px 7px color-mix(in srgb, var(--pick) 45%, transparent);
  }
  .cell.reject::after,
  .scell.reject::after {
    bottom: -5px;
    border-radius: 0 0 4px 4px;
    background: var(--reject);
    box-shadow: 0 1px 7px color-mix(in srgb, var(--reject) 40%, transparent);
  }
  .scell.pick::before { top: -2px; height: 3px; width: 38%; }
  .scell.reject::after { bottom: -2px; height: 3px; width: 38%; }
  /* Missing-file tile: a dashed frame says "this slot is a catalog entry, not a
     photo" at a glance, without stealing the selection colours. */
  .cell.gone { outline: 2px dashed color-mix(in srgb, var(--warn, #d9a441) 60%, transparent); outline-offset: -2px; }
  .scell.gone { border-style: dashed; border-color: color-mix(in srgb, var(--warn, #d9a441) 60%, transparent); }
  .scell.gone.active { border-color: var(--accent); }

  /* Clips the picture and its badges to the tile's rounded corners. */
  .cellclip { position: relative; width: 100%; height: 100%; overflow: hidden; border-radius: var(--radius-xs); }
  .scell .cellclip { border-radius: var(--radius-xs); }

  /* Stacks, said quietly. Folded: the edge of a second print behind the photo.
     Open: a hairline over its photos, joined across the gaps between them. The
     band above the tile folds and opens it. */
  .stk { position: absolute; top: -10px; left: 0; right: 0; height: 9px; z-index: 5; cursor: pointer; }
  .stk::before {
    content: "";
    position: absolute;
    left: -3px;
    right: -3px;
    top: 3px;
    height: 2px;
    background: color-mix(in srgb, var(--text) 40%, transparent);
    transition: background var(--dur-fast) ease;
  }
  .stk.first::before { left: 2px; border-radius: 2px 0 0 2px; }
  .stk.last::before { right: 2px; border-radius: 0 2px 2px 0; }
  .stk.folded::before { left: 6px; right: 6px; top: 6px; height: 3px; border-radius: 3px 3px 0 0; }
  /* The ring takes the first 4 px of the gap: the edge stands on top of it. */
  :is(.active, .selected) > .stk.folded::before { top: 2px; }
  .stk:hover::before { background: color-mix(in srgb, var(--text) 72%, transparent); }
  .ov { container: tile / inline-size; position: absolute; top: 0; left: 0; right: 0; bottom: 0; z-index: 3; pointer-events: none; }
  .edge { position: absolute; left: 6px; right: 6px; display: flex; justify-content: space-between; gap: 4px; }
  .edge.top { top: 6px; }
  .edge.bottom { bottom: 6px; }
  .tl, .tr, .bl, .br { display: flex; align-items: center; gap: 4px; min-width: 0; }
  .tr, .bl, .br { flex: 0 0 auto; }
  .few { display: none; }
  @container tile (max-width: 150px) {
    .all { display: none; }
    .few { display: inline; }
  }
  /* A narrow portrait clip has room for its length and nothing beside it. */
  @container tile (max-width: 112px) {
    .br > :is(.cutdot, .evtdot, .tagdot) { display: none; }
  }
  /* Marks sit on photos, not on the theme: one dark glass and one set of
     colours for every scheme, readable on a white sky and on a night shot. */
  .chp {
    display: inline-flex;
    align-items: center;
    height: 18px;
    min-width: 0;
    padding: 0 6px;
    overflow: hidden;
    border-radius: var(--radius-xs);
    background: rgba(12, 13, 15, 0.64);
    color: #fff;
    font-size: var(--fs-xs);
    font-weight: var(--fw-semibold);
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chp.kind.raw { color: #f0c274; }
  .chp.kind { letter-spacing: 0.03em; }
  .chp.stars { color: var(--photo-star); font-size: 12px; letter-spacing: 0.04em; }
  .chp.evtdot { color: #a9c6ff; }
  .developWrap { position: relative; }
  .developMenu { position: absolute; bottom: 40px; left: 0; z-index: 130; border: 1px solid var(--border); border-radius: var(--radius-md); background: var(--bg-elev); box-shadow: var(--shadow); }
  .chp.devdot svg, .s-dev svg { display: block; width: 12px; height: 12px; fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; }
  .s-dev { position: absolute; right: 3px; bottom: 3px; padding: 1px 2px; border-radius: 4px; background: rgba(12, 13, 14, 0.62); color: #fff; }
  .chp.dur { font-variant-numeric: tabular-nums; }
  .chp.pile { gap: 3px; padding: 0 5px; font-variant-numeric: tabular-nums; pointer-events: auto; cursor: pointer; transition: background var(--dur-fast) ease; }
  .chp.pile.open { background: rgba(255, 255, 255, 0.82); color: #17181b; }
  .chp.pile:hover { background: rgba(12, 13, 15, 0.92); color: #fff; }
  .chp.part { background: color-mix(in srgb, var(--reject) 80%, #000); }
  .chp.deriv { background: color-mix(in srgb, var(--accent) 88%, #000); color: var(--accent-on); letter-spacing: 0.03em; }
  .chp.gcopy { padding: 0 4px; opacity: 0.85; }
  .chp.tagdot, .chp.filmdot { padding: 0 4px; }
  .chp.filmdot { background: var(--accent); color: var(--accent-on); }
  .s-film { position: absolute; top: 3px; left: 50%; transform: translateX(-50%); }
  .chp.tagdot svg, .chp.filmdot svg { width: 11px; height: 11px; fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linejoin: round; }
  .fl { flex: 0 0 auto; display: grid; place-items: center; width: 18px; height: 18px; border-radius: 50%; color: #fff; font-size: 11px; font-weight: 800; line-height: 1; box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.28); }
  .fl.pick { background: #1f9d63; }
  .fl.x { background: #d8434f; }
  .lbl-dot { flex: 0 0 auto; width: 13px; height: 13px; border-radius: 50%; box-shadow: 0 0 0 1.5px rgba(255, 255, 255, 0.82), 0 1px 4px rgba(0, 0, 0, 0.5); }
  /* File-name caption (Settings → Tile details): the grid adds its height below
     the picture, which keeps its shape. */
  .cellclip.named { display: grid; grid-template-rows: minmax(0, 1fr) auto; }
  .cellclip.named .ov { bottom: 19px; }
  .tileName { height: 19px; padding: 0 6px; overflow: hidden; color: var(--text-dim); font-size: var(--fs-xs); line-height: 19px; text-align: center; text-overflow: ellipsis; white-space: nowrap; }
  .gonemark {
    flex: 0 0 auto;
    min-width: 18px;
    height: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 999px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-semibold);
    color: #fff;
    background: color-mix(in srgb, var(--warn, #d9a441) 88%, #000);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.5);
  }
  .gonemark.sm { position: absolute; min-width: 14px; height: 14px; top: 3px; right: 3px; }

  .scell { position: relative; width: 100%; height: 100%; border: 2px solid transparent; border-radius: var(--radius-xs); padding: 0; background: var(--viewport-bg); }
  .scell.selected { border-color: var(--select); }
  .scell.active { border-color: var(--accent); }
  .scell.reject .cellclip { opacity: 0.45; } /* not the line of its stack */
  .scell > .stk { top: -9px; left: -2px; right: -2px; height: 8px; }
  .scell > .stk.folded::before { top: 4px; }
  .scell > .stk:not(.folded)::before { top: 4px; }
  .s-lbl { position: absolute; top: 3px; right: 3px; width: 10px; height: 10px; border-radius: 2px; }
  .s-deriv {
    position: absolute; bottom: 2px; right: 3px;
    padding: 0 3px;
    font-size: var(--fs-xs); font-weight: var(--fw-semibold);
    color: var(--accent-on);
    background: color-mix(in srgb, var(--accent) 88%, #000);
    border-radius: var(--radius-xs);
  }
  .s-kind {
    /* Bottom-right, stacked just above .s-deriv (top-right belongs to the
       colour-label dot on these small tiles). */
    position: absolute; bottom: 15px; right: 3px;
    padding: 0 3px;
    font-size: var(--fs-xs); font-weight: var(--fw-semibold);
    color: #dfe6ea;
    background: rgba(40, 58, 70, 0.9);
    border-radius: var(--radius-xs);
  }
  .s-kind.raw { background: rgba(96, 66, 22, 0.92); }
  .s-stars { position: absolute; bottom: 2px; left: 3px; font-size: var(--fs-xs); color: var(--photo-star); text-shadow: 0 1px 2px rgba(0,0,0,0.6); }
  .s-x { position: absolute; top: 2px; left: 4px; color: var(--photo-reject); font-weight: var(--fw-semibold); text-shadow: 0 1px 2px rgba(0,0,0,0.6); }
  .s-pick { position: absolute; top: 2px; left: 4px; color: var(--photo-pick); font-weight: var(--fw-semibold); text-shadow: 0 1px 2px rgba(0,0,0,0.6); }
  .s-count { position: absolute; right: 2px; top: 2px; z-index: 3; }
  .scell:has(.s-count) .s-lbl { right: 36px; }
  .s-count.part .chp { background: color-mix(in srgb, var(--reject) 80%, #000); }
  .s-count .chp { height: 15px; padding: 0 4px; line-height: 15px; }

  .info { display: flex; align-items: center; gap: 10px; padding: 5px 12px; border-top: 1px solid var(--border); background: var(--bg-panel); }
  .info .name { font-weight: var(--fw-semibold); max-width: 240px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .info .meta { color: var(--text-faint); font-size: var(--fs-sm); }
  .info .counts { color: var(--text-faint); font-size: var(--fs-md); }
  .rate { display: flex; }
  .star { color: var(--text-faint); font-size: var(--fs-lg); }
  .star.on { color: var(--star); }

  .tags { display: flex; align-items: center; gap: 5px; flex-wrap: nowrap; overflow: hidden; }
  .tag { display: inline-flex; align-items: center; gap: 3px; font-size: var(--fs-xs); background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius-md); padding: 1px 4px 1px 8px; color: var(--text-dim); white-space: nowrap; }
  .tagx { font-size: var(--fs-md); line-height: 1; color: var(--text-faint); padding: 0 2px; }
  .tagx:hover { color: var(--reject); }
  /* Event chips carry the accent so a trip is distinguishable from a tag at a
     glance, and clicking one isolates that event across the whole view. */
  .tag.evt { border-color: color-mix(in srgb, var(--accent) 45%, var(--border)); padding-left: 3px; }
  .evtChip { font-size: var(--fs-xs); color: var(--accent); padding: 1px 4px; border-radius: var(--radius-sm); }
  .evtChip:hover { background: color-mix(in srgb, var(--accent) 14%, transparent); }
  .tags.evts { flex: 0 1 auto; }
  .taginput { width: 70px; background: var(--bg-elev); border: 1px solid var(--border); border-radius: var(--radius-md); padding: 2px 8px; font-size: var(--fs-sm); color: var(--text); }
  .taginput:focus { outline: none; border-color: var(--accent); width: 110px; }

  /* dim / lights-out scrim */
  .scrim { position: fixed; inset: 0; z-index: 40; border: none; padding: 0; cursor: pointer; background: rgba(0,0,0,0.55); transition: background 0.18s; }
  .app[data-dim="2"] .scrim { background: rgba(0,0,0,0.93); }

  /* ── 2026 studio finish ─────────────────────────────────────────────── */
  .app {
    background: var(--bg);
  }
  .tree {
    background:
      linear-gradient(180deg, color-mix(in srgb, var(--bg-panel) 96%, white 4%), var(--bg-panel));
    border-right-color: var(--border-soft);
    box-shadow: 1px 0 0 color-mix(in srgb, black 18%, transparent);
  }
  .tree-head {
    min-height: 54px;
    padding: 8px 10px;
    border-bottom-color: var(--border-soft);
  }
  .tree-actions { gap: 5px; }
  .tree-body { padding: 8px 7px 10px; }
  .hint { margin: 0; padding: 18px 10px; line-height: 1.5; }
  .vsplit { flex-basis: 4px; }
  .vsplit:hover { background: color-mix(in srgb, var(--accent) 55%, transparent); }

  .bar {
    min-height: 54px;
    gap: 7px;
    padding: 7px 10px;
    border-bottom-color: var(--border-soft);
    background: var(--bg-panel);
    box-shadow: 0 1px 0 color-mix(in srgb, black 18%, transparent), 0 7px 20px rgba(0,0,0,.08);
  }
  .ctl-label { margin-right: 2px; letter-spacing: .08em; }
  .div { margin: 5px 3px; background: var(--border-soft); }
  .seg.modes {
    gap: 1px;
    padding: 3px;
    border-color: var(--border-soft);
    border-radius: var(--radius-md);
    background: color-mix(in srgb, var(--bg-elev) 76%, transparent);
    box-shadow: inset 0 1px 3px rgba(0,0,0,.16);
  }
  .chip {
    min-height: 26px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 4px 9px;
    border-radius: var(--radius-sm);
    font-weight: var(--fw-medium);
    transition: background 100ms ease, color 100ms ease, border-color 100ms ease, transform 90ms ease;
  }
  .chip:hover { color: var(--text); }
  .chip:active { transform: translateY(1px); }
  .chip.on { box-shadow: inset 0 1px color-mix(in srgb, white 16%, transparent), 0 2px 7px color-mix(in srgb, var(--accent) 16%, transparent); }
  .viewChip svg,
  .toolbarIcon { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .filterCount { min-width: 17px; height: 17px; display: inline-flex; align-items: center; justify-content: center; margin-left: 1px; border-radius: 999px; background: var(--accent); color: var(--accent-on); font-size: var(--fs-xs); font-weight: var(--fw-semibold); }
  .ico {
    border-color: var(--border-soft);
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--bg-elev) 82%, transparent);
    box-shadow: inset 0 1px color-mix(in srgb, white 6%, transparent);
    transition: background 100ms ease, border-color 100ms ease, color 100ms ease, transform 90ms ease;
  }
  .ico:hover { border-color: var(--border-strong); color: var(--text); }
  .ico:active { transform: translateY(1px); }
  .btn.sm { min-height: 29px; border-radius: var(--radius-sm); font-weight: var(--fw-medium); }
  .rightTools { gap: 6px; }
  .zoom input { width: 78px; }
  .castBadge { height: 27px; padding-inline: 9px; border-color: color-mix(in srgb, var(--accent) 48%, var(--border)); background: color-mix(in srgb, var(--accent) 10%, var(--bg-elev)); }

  .arrangeMenu,
  .filtermenu,
  .clearMenu,
  .castMenu {
    border-color: color-mix(in srgb, var(--border-strong) 72%, transparent);
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--bg-elev) 94%, transparent);
    box-shadow: var(--shadow);
    backdrop-filter: blur(22px) saturate(1.12);
  }
  .arrangeMenu,
  .filtermenu { top: 37px; padding: 14px; gap: 12px; }
  .clearMenu,
  .castMenu { top: 35px; padding: 7px; }
  .clearMenu button,
  .castRow,
  .tagrow { border-radius: var(--radius-sm); }
  /* Scrolling lists inside menus: rows keep their height, the list scrolls. */
  .fm-tags > *,
  .missList > * { flex-shrink: 0; }
  .sel { min-height: 29px; border-color: var(--border-soft); }

  .welcome { gap: 0; padding: 42px; }
  .welcome p { max-width: 560px; margin: 13px auto 0; font-size: var(--fs-lg); line-height: 1.65; }

  .scell { border-radius: var(--radius-sm); }
  .scell .cellclip { border-radius: var(--radius-xs); }

  .info { min-height: 49px; gap: 9px; padding: 6px 11px; border-top-color: var(--border-soft); background: color-mix(in srgb, var(--bg-panel) 96%, transparent); box-shadow: 0 -6px 20px rgba(0,0,0,.08); }
  .activeIdentity { min-width: 0; display: flex; flex-direction: column; line-height: 1.1; }

  /* ── Trash mode ─────────────────────────────────────────────────────── */
  .trashBar { gap: 10px; }
  .backBtn { max-width: 220px; padding-inline: 8px 12px; gap: 4px; }
  .backLabel { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .trashTitle { display: flex; align-items: center; gap: 9px; min-width: 0; }
  .ttIcon { display: grid; place-items: center; width: 30px; height: 30px; border-radius: var(--radius-sm); background: color-mix(in srgb, var(--reject) 13%, transparent); color: var(--reject); flex: none; }
  .ttText { display: flex; flex-direction: column; min-width: 0; line-height: 1.2; }
  .ttText strong { color: var(--text); font-size: var(--fs-md); font-weight: var(--fw-semibold); }
  .ttText span { overflow: hidden; color: var(--text-faint); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .trashInfo .btn.accent svg { margin-right: 2px; }
  .trashCap { color: var(--text-faint); }
  .trashEmpty { gap: 10px; }
  .trashEmpty .teIcon { display: grid; place-items: center; width: 64px; height: 64px; border-radius: var(--radius-xl); background: color-mix(in srgb, var(--bg-elev) 60%, transparent); color: var(--text-faint); }
  .trashEmpty h2 { margin: 6px 0 0; color: var(--text); font-family: var(--font-display); font-size: var(--fs-xl); font-weight: var(--fw-semibold); }
  .trashEmpty p { max-width: 380px; margin: 0; color: var(--text-dim); font-size: var(--fs-md); line-height: 1.55; }
  .trashEmpty .btn { margin-top: 8px; }
  .trashNav {
    display: flex; align-items: center; gap: 9px;
    margin: 4px 8px 6px; padding: 7px 10px;
    border-radius: var(--radius-sm); color: var(--text-dim); font-size: var(--fs-md); text-align: left;
  }
  .trashNav:hover { background: var(--bg-hover); color: var(--text); }
  .trashNav.on { background: color-mix(in srgb, var(--accent) 14%, transparent); color: var(--text); }
  .tnLabel { flex: 1; }
  .tnCount { padding: 0 6px; border-radius: 999px; background: color-mix(in srgb, var(--text-faint) 22%, transparent); color: var(--text-dim); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; line-height: 18px; }
  .info .meta.selSum { text-transform: none; letter-spacing: 0; font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
  .info .name { max-width: 260px; font-size: var(--fs-sm); font-weight: var(--fw-semibold); }
  .info .meta { margin-top: 4px; font-size: var(--fs-xs); letter-spacing: 0.01em; text-transform: none; }
  .infoDivider { align-self: stretch; width: 1px; margin: 3px 1px; background: var(--border-soft); }
  .rate { gap: 1px; padding: 2px 5px; border: 1px solid var(--border-soft); border-radius: 999px; background: color-mix(in srgb, var(--bg-elev) 58%, transparent); }
  .star { width: 19px; height: 22px; padding: 0; font-size: var(--fs-lg); transition: color 90ms ease, transform 90ms ease; }
  .star:hover { color: color-mix(in srgb, var(--star) 65%, var(--text-faint)); transform: translateY(-1px); }
  .tag { border-color: var(--border-soft); background: color-mix(in srgb, var(--bg-elev) 70%, transparent); }
  .taginput { height: 25px; border-color: var(--border-soft); background: color-mix(in srgb, var(--bg-elev) 65%, transparent); transition: width 120ms ease, border-color 120ms ease; }
  .info .counts { display: inline-flex; gap: 9px; padding: 4px 7px; border: 1px solid var(--border-soft); border-radius: 999px; background: color-mix(in srgb, var(--bg-elev) 50%, transparent); }
  .pickCount { color: var(--pick); }
  .rejectCount { color: var(--reject); }

  .askBox,
  .kbGuide,
  .padGuide { border-color: var(--border-strong); border-radius: var(--radius-xl); background: color-mix(in srgb, var(--bg-elev) 96%, transparent); box-shadow: var(--shadow); backdrop-filter: blur(24px) saturate(1.1); }
  .askBox { padding: 21px 22px 18px; }
  .askTitle { font-family: var(--font-display); font-size: var(--fs-xl); }
  .askBtn { min-height: 33px; border-radius: var(--radius-sm); }
  .kbBackdrop { background: rgba(0,0,0,.60); backdrop-filter: blur(5px); }

  /* Breakpoints use the whole window, while the toolbar only owns the window
     minus the folder pane. Start compacting early enough for a 1440 px laptop. */
  @media (max-width: 1600px) {
    .ctl-label { display: none; }
    .bar { gap: 5px; }
    .div { margin-inline: 1px; }
    .rightTools { gap: 4px; }
    .zoom input { width: 62px; }
  }

  /* A 32-inch monitor: the bottom bar has room for the whole file name. */
  @media (min-width: 2100px) {
    .info .name { max-width: 620px; }
    .backBtn { max-width: 420px; }
  }

  /* XPS split-screen / small window: preserve every control in two calm rows
     instead of clipping the destructive actions off-screen. */
  @media (max-width: 1400px) {
    .tree { max-width: 230px; }
    .bar { flex-wrap: wrap; align-content: center; min-height: 91px; }
    .bar > .spacer { display: none; }
    .rightTools { width: 100%; justify-content: flex-end; }
    .viewGroup { margin-right: auto; }
  }

  @media (max-width: 760px) {
    .tree { max-width: 190px; }
    .openFolder { width: 29px; padding-inline: 0; font-size: 0; }
    .actionText { display: none; }
    .viewChip span { display: none; }
    .viewChip { width: 31px; padding-inline: 0; }
    .zoom { display: none; }
    .info .name { max-width: 145px; }
    .tags { display: none; }
  }


  /* ── 2026-10 redesign: library pieces (audit L1, L3, L5) ─────────────── */
  /* Active filters as removable chips beside Filters. */
  .chip.foldersChip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--text);
    box-shadow: none;
  }
  .fChips { display: flex; align-items: center; gap: 4px; min-width: 0; flex-wrap: nowrap; overflow: hidden; }
  .fChip {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: var(--control-h-xs);
    padding: 0 3px 0 9px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, transparent);
    background: color-mix(in srgb, var(--accent) 13%, transparent);
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-medium);
    white-space: nowrap;
  }
  .fChip button {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    color: var(--text-dim);
    font-size: var(--fs-md);
    line-height: 1;
  }
  .fChip button:hover { background: color-mix(in srgb, var(--accent) 22%, transparent); color: var(--text); }

  /* Sidebar sections. */
  .sbHead {
    margin: 14px 8px 4px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-semibold);
    color: var(--text-faint);
    letter-spacing: 0.02em;
  }
  .sbHead:first-child { margin-top: 2px; }
  .sbItem {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    color: var(--text-dim);
    font-size: var(--fs-md);
    text-align: left;
  }
  .sbItem:hover { background: color-mix(in srgb, var(--bg-hover) 70%, transparent); color: var(--text); }
  .sbItem.on { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--text); }
  .sbItem em { margin-left: auto; font-style: normal; font-size: var(--fs-xs); color: var(--text-faint); font-variant-numeric: tabular-nums; }
  .sbName { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sbIco { width: 15px; height: 15px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.75; stroke-linecap: round; stroke-linejoin: round; opacity: 0.85; }
  .sbDot { width: 9px; height: 9px; flex: none; margin: 0 3px; border-radius: 50%; }
  .sbDot.ring { box-shadow: inset 0 0 0 1.5px var(--text-faint); }
  .sbDot.miss { background: repeating-linear-gradient(45deg, var(--star) 0 2px, transparent 2px 4px); box-shadow: inset 0 0 0 1px var(--star); }

  /* Bottom bar: Clear with the marks, Delete rejected beside its count. */
  .clearMenu.up { top: auto; bottom: 38px; right: auto; left: 0; }
  .info .clearBtn { width: var(--control-h-sm); height: var(--control-h-sm); }
  .info .counts { flex: none; white-space: nowrap; display: inline-flex; gap: 8px; }
  /* The sidebar header never spills into the toolbar: a narrow sidebar
     (and the Mac's traffic lights) leaves Open as an icon. */
  .tree { container-type: inline-size; }
  .tree-head { overflow: hidden; }
  @container (max-width: 270px) { .openLbl { display: none; } }
  /* One control language with Settings and Edit (audit T1): segmented groups
     with a raised selected segment; toggles that are on get an accent tint,
     not a solid fill. 28 px targets (audit A2). */
  .ico.sm { width: var(--control-h-sm); height: var(--control-h-sm); }
  .filtermenu .seg {
    padding: 2px;
    gap: 2px;
    border-radius: 9px;
    border: 1px solid var(--border-soft);
    background: color-mix(in srgb, var(--bg) 75%, transparent);
  }
  .filtermenu .seg .chip.on,
  .seg.modes .chip.on {
    background: var(--bg-elev);
    color: var(--text);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.22), 0 0 0 1px var(--border-soft);
  }
  .filtermenu .seg .chip.pick.on { color: var(--pick); }
  .filtermenu .seg .chip.rej.on { color: var(--reject); }
  .arrange > .chip.on,
  .filterwrap > .chip.on {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--text);
    box-shadow: none;
  }
  /* In a column row the label's 58 px basis became a 58 px height: the
     empty gap above the tag and event lists. */
  .fm-row.col .fm-lbl { flex: none; }
  .filtermenu { width: 344px; max-width: min(344px, 92vw); }
  .tagrow.on { background: color-mix(in srgb, var(--accent) 16%, transparent); color: var(--text); }
  .tagrow.on .cnt { color: var(--text-dim); }
</style>
