# CLAUDE.md — FoxCull

Orientation file for Claude Code / any coding agent. Read this first, then
`CLAUDE_CODE_HANDOVER.md` (the running project narrative — its top dated
section is always the latest state of the world).

## What this is

FoxCull — a fast photo/video **culling + lightweight editing** desktop app.
Tauri 2 + SvelteKit 2 + Svelte 5 (runes) + SQLite (bundled rusqlite). Built for
one user's real workflow: cull huge Nikon D5200 RAW/JPEG and drone/phone video
shoots off external SSDs, then export social-ready clips. **Public** repo (the in-app
updater reads its releases without signing in), so nothing personal goes in it:
`github.com/kumaradarsh1993/FoxCull`. The sibling `fox-cull_archive/` repo is
frozen history — never edit it.

- **Dev port:** 1460 (workspace convention; `tax-fox` also claims 1460 — never run both).
- **App identifier:** `com.foxcull.app`; product name `FoxCull`.
- **Per-drive data:** a `_FoxCull/` folder at each drive root (catalog SQLite,
  thumbnail/preview cache, in-app Trash). See `STORAGE.md`.

## macOS build requirements — read before touching bundling

**Most work on this repo happens on Windows. macOS has a hard requirement that
Windows does not, and it has already shipped broken builds (fixed 2026-08-28).**

macOS refuses to run an app whose bundle is not code-signed. Tauri only signs
the `.app` when `bundle.macOS.signingIdentity` is set. Without it, `codesign`
still stamps the inner executable (the linker does that automatically on Apple
Silicon) but nothing seals the bundle, so `Contents/_CodeSignature/` is absent
while the embedded signature still claims sealed resources exist. macOS reads
that as a tampered app and reports **"FoxCull is damaged and can't be opened"** —
a hard block. There is no "Open Anyway" for this state, and right-click → Open
does not help.

There is no Windows equivalent, which is exactly why it keeps getting missed:
the build succeeds, CI is green, the `.dmg` mounts fine, and the artifact is
not corrupt. Only an actual Mac shows the failure.

### Rules

1. **Never remove `bundle.macOS.signingIdentity` from `tauri.conf.json`.** It is
   set to `"-"` (ad-hoc). That is free, needs no Apple account and no secrets.
2. **Keep `hardenedRuntime: false`** unless you are wiring up notarization. It
   defaults to **true** in Tauri 2, and hardened runtime denies access to protected resources
   regardless of what the user grants in System Settings.
3. **Do not tell users to right-click → Open.** That stopped bypassing
   Gatekeeper in macOS 15 (Sequoia). The correct instruction is
   **System Settings → Privacy & Security → Open Anyway**, or
   `xattr -dr com.apple.quarantine "/Applications/FoxCull.app"`.
4. **Do not delete the "Verify macOS bundle signature" step** in
   `.github/workflows/release.yml`. It is the only thing that catches this
   before users do.
5. The **ffmpeg sidecar** in `Contents/MacOS/ffmpeg` is nested code: it must
   itself be validly signed or it invalidates the whole bundle. The macOS build
   pulls a Developer ID-signed ffmpeg from martin-riedl.de — if you ever swap
   that source, verify the replacement is signed (`codesign -dv` on it) or the
   app will not launch.

### What ad-hoc signing does and does not buy

| | |
|---|---|
| Fixes "damaged" hard block | ✅ yes |
| Removes the first-launch warning | ❌ no — needs Apple notarization ($99/yr) |
| Stable identity across builds | ❌ no — hash changes every build |

Users still get **one** "Apple could not verify..." prompt and click Open Anyway.
Only enrolling in the Apple Developer Program removes it entirely.

### Verifying on a Mac

```bash
codesign --verify --deep --strict --verbose=2 /Applications/FoxCull.app
```

`valid on disk` + `satisfies its Designated Requirement` is correct.
`code has no resources but signature indicates they must be present` or
`code object is not signed at all` means the signing config was lost again.



## Doc map (all in-repo — keep it that way)

| Doc | What it is |
|---|---|
| `THETA_MEMORY.md` | **The project from 200 feet.** Turns and decisions, plus two tables: every question the owner raised with how sure the answer is, and the assumptions that turned out wrong. Read before reopening a question; add to it when the direction changes. |
| `docs/PROJECT-LOG.md` | **Start here if you are new.** Append-only, plain-language story of how the app evolved: what the owner asked for, what broke, what was decided and why. Not a diff — that's `docs/changes/`. |
| `CLAUDE_CODE_HANDOVER.md` | **Authoritative current state of the world.** Newest dated section first. Its "end of day" sections also carry the owner's working preferences and the releases table, so a new machine has continuity without local Claude memory. |
| `docs/UX-AUDIT-2026-10.md` | The October 2026 UI/UX audit: measured problems, the six themes, the design-system numbers (type, radii, sizes, motion) and every finding with the nightly that addressed it. Read before changing how anything looks. |
| `docs/TEST-PLAN-2026-10-04.md` | The owner's checklist for the nightlies of 2026-10-04 (.3–.9), the decisions waiting on them, and what has never been verified. Act on the owner's results first. |
| `BACKLOG.md` | Prioritized P0–P3 worklist (from the 2026-07 audit). Do P0s next. |
| `docs/AUDIT-2026-07.md` | Full independent audit writeup (perf/memory/security/Mac). |
| `docs/UX-AUDIT-2026-08.md` | Visual-system brief: workflow/permutation map, every audited surface, responsive contract and QA matrix. |
| `docs/HANDOFF-FROM-FABLE-AUDIT.md` | Short brief that accompanied audit PR #1. |
| `docs/ROADMAP.md` | Product direction. |
| `docs/INSTAGRAM_EXPORT_PLAYBOOK.md` | The IG export pipeline's reasoning. |
| `STORAGE.md` | On-disk layout of `_FoxCull/` per-drive data. |
| `RELEASE_NOTES.md` | User-facing notes for the NEXT tag — release.yml pastes it **verbatim** into the release body. Refresh per tag, and **never put a version heading in it**: it went stale twice and announced nightly.5 and .6 both as "nightly.4". The tag is the only version source. |
| `docs/changes/` | **Per-push change ledger (L2).** One file per push — see "Per-push change ledger" below. |
| `docs/DECISIONS.md` | ADR-lite log of standing technical decisions + reasoning. Read before re-litigating one. |
| `docs/design/video-player-migration.md` | **Self-contained brief on replacing the video player.** DECIDED 2026-07-21: Architecture C — a WebCodecs scrub engine inside the webview (§10), probe-proven on real hardware (§11). Also the full record of the two libmpv architectures tried (one worked with costs, one is OS-level impossible — branches `archive/libmpv-A/B`). Read this before touching video playback. |
| `docs/design/edit-from-the-ground-up.md` | **How Edit works:** the film as data, the player, the export, and the decisions behind them. Read before touching Edit. |
| `docs/design/precache-policy.md` | **Authoritative cache/pre-cache policy** — every derived artifact, its key, what triggers its build, the concurrency doctrine, known gaps. Human + machine readable; update it in the SAME commit as any caching change. |
| `docs/EVENTS-MOVES-AND-RELINK.md` | **How metadata survives the real world.** Events, in-app moves, and the missing-file/relink pass: happy paths, adversarial cases and the places they genuinely fail. Also the refresh inventory, the proposed external-agent CLI adapter, and the proposed Trash rework. Read before changing any of them. |

**Convention: everything about FoxCull lives in this repo** — design notes,
internal discussion, handover docs, roadmap, playbooks. Only secrets stay out
(`.env*` is gitignored; there are currently no secrets in this project).

## Commands

Frontend (Node 20):

```
npm ci                 # install
npm run check          # svelte-check — 0 errors / 0 warnings is the bar
npm run build          # vite build (static adapter)
npm run tauri dev      # full app, port 1460 — prefer the workspace launch config
```

**Layout QA without Tauri:** `npm run dev` and open `http://localhost:1460` in
a plain browser. A dev-only fake backend (`src/lib/dev/mock-ipc.ts`) supplies a
realistic library, and `await __sweep()` in the console audits every view, menu
and dialog for overlaps, clipping and off-screen content. Run it at each size in
`docs/UX-AUDIT-2026-08.md` → September re-audit before shipping UI changes: the
Windows-only QA of August missed overlaps a Mac window showed immediately.

Backend (from `src-tauri/`):

```
cargo check            # the local gate before any push
cargo test --lib       # unit tests (raw.rs etc.) — runs in CI on Linux
```

**CI is the real build.** `.github/workflows/check.yml` runs svelte-check +
frontend build + `cargo check`/`cargo test` on every push/PR.
`release.yml` builds installers for Windows/macOS/Linux on every `v*` tag and
stamps the tag's version into **both** `tauri.conf.json` and `Cargo.toml`
(the window title reads `CARGO_PKG_VERSION` at compile time).

### Main dev machine quirks (Windows 11 — see the workspace `CLAUDE.md` one level up)

- **No heavy local builds** — never `npm run tauri build` (rustc OOMs on LTO);
  installers come from CI on tag push.
- **Never hand off a local Windows-GNU installer without the runtime gate.**
  This machine's GNU build dynamically imports `WebView2Loader.dll`, which
  Tauri's NSIS bundle omitted on 2026-07-24 even though the build returned
  success. **Windows-GNU artifacts are non-distributable, full stop.** Run
  `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-windows-runtime.ps1 -ReleaseDir <target-release>`
  after any explicitly authorized local build; it deliberately rejects GNU.
  Use the Windows-MSVC GitHub Actions build for every handoff.
- Rust toolchain is **windows-gnu** + winlibs MinGW (`D:\dev-tools\mingw64\bin`
  on PATH provides `dlltool`/`gcc`); `CARGO_TARGET_DIR` must stay the
  space-free `D:\dev-tools\rust\target-shared` (windres chokes on the space in
  "Claude Code Projects").
- `cargo test` does **not** link on the local GNU toolchain (65k DLL
  export-ordinal limit) — tests are CI-only from this machine.
- The ffmpeg sidecar `src-tauri/binaries/ffmpeg-<target-triple>.exe` is
  gitignored; a stub file satisfies `cargo check` (CI stubs it too).

### Second dev machine: the MacBook (macOS, Apple Silicon)

The owner also works on a borrowed MacBook, so its defaults are someone
else's:

- **Git identity:** set it for this repo before the first commit:
  `git config user.name "Kumar Adarsh"` and
  `git config user.email 13621784+kumaradarsh1993@users.noreply.github.com`.
- **Push through gh** (the stored credential is the other account and 403s):
  `git -c credential.helper= -c credential.helper='!gh auth git-credential' push origin main`
  (same for tags). `gh auth status` must show `kumaradarsh1993`.
- **Here `cargo test --lib` links and runs** (unlike the Windows GNU box).
  The ignored real-media tests use Homebrew's ffmpeg via `FOXCULL_FFMPEG`.
- **Preview pane:** `.claude/launch.json` (`npm run dev`, port 1460).
- **Installing a nightly** (only when the owner asks, never while they're
  testing): `gh release download v1.5.2-nightly.N --repo kumaradarsh1993/FoxCull
  --pattern "*aarch64.dmg"`, then `hdiutil attach -nobrowse -readonly`. The
  binary is lowercase `foxcull`, so check that with `pgrep -x foxcull`, and
  quit it if the owner said to. Move the old `/Applications/FoxCull.app` to
  `~/.Trash`, `ditto` the new one in and detach. A download by `gh` carries
  no quarantine flag, and the app is ad-hoc signed (see the macOS section).

## Architecture in one screen

**Frontend** (`src/`):

- `routes/+page.svelte` — the library: folder tree, virtual grid/filmstrip,
  culling marks (rating/label/pick/reject), stacks ("related" grouping:
  suffix whitelist + stem-prefix re-rooting), filters (rating ≥/≤/=,
  multi-select labels), undo/redo (snapshot stack, marks only), selection +
  keyboard model, cast button. The big one (~2.7k lines).
- `lib/components/SettingsSheet.svelte` — Settings (gear / ⌘,): one sheet,
  sidebar of sections, row registry `ROWS` (also drives search); Excluded
  folders and Controller are pages inside it.
- `lib/components/EditStudio.svelte` — the Edit window's studio (its own OS
  window, hosted by `EditWindow.svelte`; clips come from the library). Rebuilt
  2026-12-24, read `docs/design/edit-from-the-ground-up.md` first. The film is
  data in `lib/edit/model.ts` (every change `Edit -> Edit`, undo, checked by
  `scripts/check-edit-model.mjs`), played by `lib/edit/player.ts`, planned for
  export by `lib/edit/export.ts`; the parts on screen are in `components/edit/`.
  Looks (`lib/edit/looks.ts`) mirror the ffmpeg filters in `commands.rs`.
  `MergeWindow.svelte` + `MergeDialog.svelte` (+ `SegPlayer`)
  are the Merge window; `ReelWindow.svelte` + `ReelBoard.svelte` the Reel
  window (rules in `lib/reel.ts`, beats from `beats.rs`). In/out segment rules
  live in `lib/segments.ts`. `+layout.svelte` picks the view by window label.
- `lib/components/` — Loupe (zoomable viewer), PhotoGrid (laid out by
  `lib/grid-layout.ts`, checked by `scripts/check-grid-layout.mjs`)/VirtualStrip
  (windowed rendering; the strip's wheel handling differs per OS on purpose),
  DetailsView, TrashPanel, ActivityBar (the job centre),
  ContextMenu, Thumb, TreeNode.
- `lib/api.ts` — every Tauri `invoke` goes through here (typed wrappers).
  `lib/cast.ts` — cast commands. `lib/types.ts` — shared types.
  `lib/settings.svelte.ts` / `persist.ts` — settings via plugin-store.
  `lib/thumbnail-loader.ts` — viewport-bounded thumb fetch queue.

**Backend** (`src-tauri/src/`), all commands registered in `lib.rs`:

- `commands.rs` — the bulk: folder walking (skips dotfiles/AppleDouble),
  thumbnails + bounded background warming (`warm_thumbnails`; `heavy` flag =
  Prepare (Settings → Speed & storage / folder menu) pre-builds RAW previews/video posters), loupe sources,
  file moves and copies (`move_media_files`: rename on one volume, chunked
  copy with progress across drives, the catalog follows into the destination
  drive's own catalog), job cancel registry (`cancel_job`), delete-to-trash, export pipeline
  (ffmpeg filtergraphs mirroring the preview math).
- `media.rs` — classification (Image/Raw/Video), EXIF orientation, ICC.
- `thumbs.rs` — decode/resize/cache (DCT-scaled JPEG decode is the perf core).
- `video.rs` — poster/scrub-strip/proxy generation via the ffmpeg sidecar.
- `raw.rs` — embedded-JPEG extraction from TIFF-based RAW (NEF/CR2/ARW/DNG)
  + bulk RAW→JPEG export (unit-tested).
- `cast.rs` — Chromecast: mDNS discovery, hand-rolled CASTV2 protobuf over
  `native-tls`, token-gated `tiny_http` Range server. Deliberately
  C-toolchain-free deps — don't swap in rustls/rust_cast.
- `catalog.rs` — SQLite catalog (marks) per drive. `config.rs`, `log.rs`.

**Performance doctrine** (hard-won — read the comments before "optimizing"):
background work must never starve the foreground. Warm pool is tiny
(1–2 threads), USB-SSD read queues stay shallow, viewport drives on-demand
loads, ffmpeg fan-out is throttled (probe queue = 4). The audit
(`docs/AUDIT-2026-07.md`) tunes for the two real machines: Alienware 15 R4
(GTX 1070) and XPS 13.

## Working conventions

- **Single-writer per repo** (workspace rule): one agent/machine on this repo
  at a time. `git fetch` + reconcile with `origin/main` before any work;
  commit code AND docs and push at session end.
- **Per-push change ledger (owner-mandated, 2026-07-20).** Every push adds
  `docs/changes/YYYY-MM-DD-<slug>.md` covering, at module level: *Intent* ·
  *Modules touched* (file → level: logic / architecture / UX / process — and
  what changed, one row each) · *Behavior changes* · *Risks/compat* ·
  *Verification actually run*. Release notes stay user-prose; the ledger is
  the L2 traceability layer that lets an independent agent see what moved
  without diffing. Exemplar: `docs/changes/2026-07-20-heic-delete-cast.md`.
- Work directly on `main` — pushing ships nothing (releases are tag-driven).
  Branches/PRs only for isolated independent lines (e.g. audit PR #1).
- **Release discipline:** nightly = tag `v*-nightly.N` → CI → prerelease
  draft; stable promotion ONLY on the user's explicit "ship it". One concern
  per nightly (fixes apart from big UX changes): the owner tests them
  separately. Windows and
  macOS artifacts must come from the same tagged commit. Release notes are
  user-friendly prose, not commit logs.
- Commit author email: `13621784+kumaradarsh1993@users.noreply.github.com` (GitHub's private
  address, set in this repo's git config). Never a real address: commits here are
  public.
- **Nothing personal in this repo**: no real names of family or friends, email
  addresses, home paths or folder names, in code, docs, commits or release notes.
  `scripts/check-private.mjs` looks for the usual slips; run it before a push.
- Tauri security baseline (workspace rule): strict CSP (never `"csp": null`),
  no unscoped `fs:` capabilities, secrets keyring-first (n/a here so far).
- Icons: the canonical app-icon source is **`assets/icon-fox-1024.png`** (the
  fox). `npx tauri icon assets/icon-fox-1024.png` regenerates the set.
  `assets/icon.svg` is the geometric motif used for favicon/docs art ONLY —
  regenerating app icons from it replaces the fox by mistake (this happened
  once).
