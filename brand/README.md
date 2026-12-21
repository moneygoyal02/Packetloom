# The Packetloom mark

The identity decided by the owner on 2026-12-19 (`docs/roadmap.md`, D2 and D121): an original mark
in three colours, nothing of any other product's.

| | |
|---|---|
| Midnight navy | `#0A1B3D` — the tile behind the mark, and the tray's form on a light taskbar |
| Electric blue | `#2F6BFF` — the threads of the weave |
| Mint cyan | `#5FF2D6` — the one thread that runs through the weave and down into the arrow |

The mark is a loom: two horizontal threads and three vertical ones woven over and under, with the
middle thread, mint, carrying on below the weave and ending as the arrow of a download.

## Files

- `packetloom-mark-1024.png`: the master, 1024 by 1024, the tile with the mark. Every icon of the
  desktop program is made from it: `pnpm --filter @dlm/desktop exec tauri icon brand/packetloom-mark-1024.png --output <folder>`,
  of which the desktop files are copied into `apps/desktop/src-tauri/icons/` (the Android and iOS
  folders are not).
- `extension-{16,32,48,128}.png`: the tile at the sizes a browser extension's manifest names.
  The extension's packages carry copies of them, `apps/browser-extension/public/icons/icon-<size>.png`
  (subphase 7E): a file changed here is copied there.
- `tray-{16,24,32}-{white,navy}.png`: the tray's form, the arrow with two threads across it, bold
  enough for 16 pixels: white for a dark taskbar, navy for a light one. The shell embeds the
  32-pixel forms as raw pixels (`apps/desktop/src-tauri/icons/tray-32-*.rgba`) and chooses by the
  system's theme when the tray is made (`platform_services::taskbar`).
- `legibility-sheet.png`: both tray forms on both taskbars at the three sizes, and the tile at 16,
  32, 48 and 128, as checked on 2026-12-19.
- `mark.py`: the drawing, as geometry; it needs Python with Pillow and is not part of any build.
