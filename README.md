# File Rexplorer

**A native Windows 11 File Explorer, written 100% in Rust.**

File Rexplorer looks and behaves like the File Explorer that ships with Windows 11, but it is built from scratch in Rust: the interface is drawn on the GPU with [GPUI](https://www.gpui.rs) (the UI framework behind the Zed editor), and everything else talks straight to the real Windows Shell through Win32 and COM. There is no web view, no JavaScript and no Electron — just one small `.exe`.

- **Pure Rust** — GPU-rendered interface (Direct3D 11) and Win32 / COM Shell integration via `windows-rs`.
- **Fast** — a window appears in about a quarter of a second; every next window opens in the running process in about 50 ms.
- **Quiet** — no polling loops or idle timers: nothing is redrawn unless something changes, and the process exits with its last window.
- **Familiar** — Windows 11 Explorer layout, sizes, colors and animations, in dark and light themes.

## Features

**Real Windows integration**
- Native Shell context menus with all third-party entries (WinRAR, Git, Visual Studio, …), Shift+right-click extended verbs, `Send to`, `Give access to`. Menu handlers are loaded in the background so the first right-click opens instantly.
- OLE drag and drop to and from Explorer, the desktop and other apps.
- Quick access pin / unpin kept in sync with Windows, and a taskbar Jump List with your pinned folders.
- Shell icons, thumbnails, InfoTips and Properties.
- Rounded corners, your Windows accent color, and dark or light mode — following Windows by default.

**Explorer you already know**
- Tabs (drag files onto a tab to switch to it), multiple windows, Back / Forward / Up, breadcrumbs with folder dropdowns, search.
- Home (Quick access, Favorites), Gallery, This PC with drive usage bars.
- Built-in **Recycle Bin**: Original Location, Date Deleted, restore selected or all items, empty.
- Eight views: Extra large, Large, Medium, Small icons, List, Details, Tiles, Content — with grouping, sorting and filters remembered **per folder**.
- Details and Preview panes, inline rename with Undo / Redo, rubber-band selection, type-to-select.
- Navigation pane with *Show libraries*, *Show all folders* and *Expand to current folder*.

**Details view columns**
- Any of the ~300 Windows properties can be a column (Authors, Tags, Length, Dimensions, …).
- Right-click a column header for *Size Column to Fit* and *More…* (Choose Details); drag headers to reorder, drag edges to resize.

**Keyboard**
- The usual Windows 11 File Explorer shortcuts for tabs, navigation, file operations, views and panes.

**Settings**
- `… → Options`: start page (Home or This PC) and app theme (system, dark or light).
- Everything — panes, columns, per-folder views, favorites, window state — is stored in the registry under `HKCU\Software\File Rexplorer`.

## Download

Get `file-rexplorer.exe` from the [Releases](../../releases) page and run it. No installer, no runtime to install.

Requirements: Windows 11 x64 with a Direct3D 11 GPU (any machine that runs Windows 11). Windows 10 is not tested.

## Build from source

Install the stable Rust toolchain for `x86_64-pc-windows-msvc` with [rustup](https://rustup.rs) and the Visual Studio C++ build tools, then:

```powershell
git clone https://github.com/bangtony/file-rexplorer.git
cd file-rexplorer
cargo build --release
```

The result is a single self-contained `target\release\file-rexplorer.exe`; `build.rs` links in the icon and version info.

## Project layout

| Path | What it does |
|---|---|
| `src/main.rs` | Entry point |
| `src/ui/` | The GPUI interface: windows and tabs, title bar, toolbar, command bar and menus, navigation pane, file views, Home and This PC, panes, dialogs, search, theme, settings, animations |
| `src/win32/` | Windows integration: directory listing, Shell context menus, drag and drop, icons and thumbnails, Recycle Bin, property columns, Jump List, registry settings |
| `scripts/stress-hidden.ps1` | Window stress test on a hidden desktop (open, second window in the same process, close all, process exits) |

## Status

Version 0.1.0 — first release of the native Rust + GPUI edition. It is used daily on Windows 11, but expect rough edges.
