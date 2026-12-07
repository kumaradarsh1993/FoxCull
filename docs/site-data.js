window.PRODUCT_SITE = {
  name: "FoxCull",
  mark: "FC",
  kicker: "Photo and video culling, with a quick edit lane · v1.5.2",
  headline: "Cull the shoot, then shape the clips worth sharing.",
  subhead: "FoxCull keeps the speed of a media culling app and adds Edit, Merge and music-synced Reels in their own windows: trims, crops, timeline assembly, screenshots and social-ready exports.",
  repoUrl: "https://github.com/kumaradarsh1993/FoxCull",
  scene: "edit",
  theme: {
    bg: "#f4f1ea",
    ink: "#172124",
    accent: "#8ec5d9",
    accent2: "#d0a65f",
    accent3: "#66a77f"
  },
  downloads: [
    {
      label: "Download for Windows",
      note: "Stable v1.5.2 installer",
      href: "https://github.com/kumaradarsh1993/FoxCull/releases/download/v1.5.2/FoxCull_1.5.2_x64-setup.exe"
    },
    {
      label: "Download for macOS",
      note: "Apple silicon DMG",
      href: "https://github.com/kumaradarsh1993/FoxCull/releases/download/v1.5.2/FoxCull_1.5.2_aarch64.dmg"
    },
    {
      label: "Download for Linux",
      note: "AppImage",
      href: "https://github.com/kumaradarsh1993/FoxCull/releases/download/v1.5.2/FoxCull_1.5.2_amd64.AppImage"
    },
    {
      label: "Portable Windows",
      note: "Zip build",
      href: "https://github.com/kumaradarsh1993/FoxCull/releases/download/v1.5.2/foxcull_1.5.2_x64_portable.zip"
    }
  ],
  secondary: [
    { label: "Latest release", href: "https://github.com/kumaradarsh1993/FoxCull/releases/latest" },
    { label: "All releases", href: "https://github.com/kumaradarsh1993/FoxCull/releases" },
    { label: "View source", href: "https://github.com/kumaradarsh1993/FoxCull" }
  ],
  stage: {
    title: "Cull-to-edit lane",
    status: "Stable v1.5.2",
    rail: [["Cull", "Choose media"], ["Edit", "Crop segments"], ["Export", "Share-ready"]],
    surfaceTitle: "Segment board",
    tiles: ["clip", "crop", "timeline", "preset", "audio", "look", "nvenc", "export", "folder"],
    note: "Prepare warms full previews for serious culling passes; Live Scrub stays optional for video hover previews."
  },
  storyTitle: "From folder chaos to usable cuts",
  storyIntro: "Browse on the drive, mark what matters, then send only the selected clips into a compact edit workflow.",
  chapters: [
    {
      title: "Review and organize",
      body: "Use grid, details, focus, nested grouping, related stacks, range selection, tags, and drag-to-folder moves."
    },
    {
      title: "Prepare only when useful",
      body: "Grid thumbnails warm automatically. Prepare builds full Focus previews on demand; Live Scrub generates video strips only when enabled."
    },
    {
      title: "Edit in its own window",
      body: "Drag clips from the library into Edit, or press E. Ranges you marked in Focus arrive as segments, and Edit sits beside the library or side by side."
    },
    {
      title: "Cut a reel to the beat",
      body: "Select clips, drop a song, and FoxCull finds its beats and bars. Choose the part of the song to use; the cuts land on the beat."
    },
    {
      title: "Export with intent",
      body: "Stream-copy simple trims. Re-encode when crops, color, audio, or social presets require it."
    }
  ],
  downloadTitle: "Latest stable downloads",
  downloadIntro: "FoxCull v1.5.2 is the current stable release: a redesigned library, Settings in one searchable window, Edit and Merge in their own windows, and reels cut to the beat of a song.",
  panels: [
    {
      title: "Originals stay put",
      body: "FoxCull browses folders and drives in place. Nothing is imported or copied unless you move it yourself."
    },
    {
      title: "Keeps itself current",
      body: "Settings → About & updates checks for the newest stable or nightly build and installs it."
    },
    {
      title: "Cache clarity",
      body: "Generated previews live in the per-drive _FoxCull library and can be regenerated if deleted."
    }
  ],
  setupTitle: "Use it like a media workbench",
  setupIntro: "Install the app, open a media folder, cull in place, and enter Edit only when a clip needs output prep.",
  setup: [
    { title: "Install the app", body: "Use the stable installer or portable build for your machine." },
    { title: "Open a folder", body: "Review media in place while FoxCull keeps catalog/cache data in the per-drive library." },
    { title: "Prepare if needed", body: "Press Prepare before a focused culling pass, or leave it alone for lighter browsing." },
    { title: "Export intentionally", body: "Use stream-copy for simple cuts or re-encode when crop, color, or music changes are needed." }
  ],
  footer: "FoxCull desktop media culling and lightweight editing."
};
