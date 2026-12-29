# FoxCull

A small, fast app for sorting years of photos and videos. Go through them with the keyboard, keep the good ones, let the rest go.
Your files stay where they are. No account, nothing uploaded.

**[Download](https://github.com/kumaradarsh1993/FoxCull/releases/latest)** ·
[The page with pictures](https://kumaradarsh1993.github.io/FoxCull/) ·
[What's new](https://github.com/kumaradarsh1993/FoxCull/releases)

![A wall of photos in FoxCull](docs/images/grid.webp)

## What it does

| | |
|---|---|
| **Sort** | Grid, Details and Focus. Pick, reject, stars, colours, tags. Bursts and RAW + JPEG pairs fold into one stack. Filters you switch on and off |
| **Albums** | One album can reach across folders, and a trip can hold an album for each day. FoxCull suggests the trips it finds in your dates |
| **People** | An extra download finds faces and asks "Is this …?". It runs on your computer and nowhere else |
| **Develop** | Auto, 24 looks, crop, light and colour, for photos and RAWs. The original is never changed. JPEGs for one photo or five hundred |
| **Edit** | Trim, crop, join, text, music, cut to the beat, and the shapes phones want. A plain cut loses no quality |
| **Two screens** | The photo on one, the grid on the other. Or send films to a television |
| **Safe** | Moved or renamed files are found again with their marks. Every drive has a Trash of its own, with Undo |
| **Private** | Put things away behind a PIN, or give a guest a few folders. This hides, it doesn't encrypt |

## Installing

| | |
|---|---|
| **Windows** | `…_x64-setup.exe`, or the portable zip. Windows asks once: **More info**, then **Run anyway** |
| **macOS** (Apple silicon) | `…_aarch64.dmg`. Click **Done**, then **System Settings**, **Privacy & Security**, **Open Anyway**. Or in Terminal: `xattr -dr com.apple.quarantine "/Applications/FoxCull.app"` |
| **Linux** | `.AppImage` or `.deb` |

They ask because FoxCull isn't signed with a paid certificate. Updates come from inside the app.

## The keys worth knowing

| Key | |
|---|---|
| Arrows, Enter | Move, look at one photo |
| **P**, **X** | Pick, reject |
| 1 to 5 | Stars |
| Space | Play |
| G, D | Grid, Details |
| ? | All keys. You can change them there |

## Where things are kept

Each drive gets one folder, `_FoxCull`: marks and albums (`catalog.sqlite`), small previews that can be made again at any time, and the
Trash. Plug the drive into another computer and everything is there.

## What it is built with

This place holds the installers and the product page; the source isn't public. FoxCull is free to use. It comes with an unchanged [FFmpeg](https://ffmpeg.org) under the GPL, built by [BtbN](https://github.com/BtbN/FFmpeg-Builds) and [Martin Riedl](https://ffmpeg.martin-riedl.de); its source is at those places.
