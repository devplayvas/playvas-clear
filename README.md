<div align="center">

<img src="assets/icon.svg" width="96" alt="PlayvasClear icon">

# PlayvasClear

**See what takes up space. Decide what goes.**

A free and open-source disk analyzer and PC cleanup tool for Windows 10 and 11.

[![Pre-release](https://img.shields.io/github/v/release/devplayvas/playvas-clear?include_prereleases&label=pre-release&color=6D5BFF)](https://github.com/devplayvas/playvas-clear/releases)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-FF6B6B)](LICENSE)
![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011%20%2864--bit%29-252c55)

[**Download**](https://github.com/devplayvas/playvas-clear/releases) · [Website](https://devplayvas.github.io/#/playvas-clear)

<img src="docs/images/map.png" width="820" alt="Treemap of a drive, coloured by file kind">

</div>

## Why PlayvasClear

- **Everything in view.** A drive becomes a map: large folders are large, and every kind of file has its own colour.
- **Every decision is yours.** Findings are listed down to individual files. Only what you select and confirm is removed.
- **One tool for the whole PC.** Disk usage, caches, folders, programs, startup entries and performance settings in one window.
- **Free and private.** No advertising, no account, no telemetry. File names and scan results stay on your PC. The only connection it makes is a check on GitHub for a newer version number, once a day, which can be turned off in Settings.

## Features

| Feature | What it does |
|---|---|
| **Disk usage** | Treemap, table and file-kind views of any drive, coloured by kind or age, with the growth since the previous scan. Kept up to date after every removal. Lists can be saved as CSV |
| **Large files** | The largest files below any folder, ranked by size or age and filtered by type |
| **Duplicate files** | Duplicates found by content. Keep the oldest, the newest or the copies in a preferred folder; at least one always stays |
| **Cache cleanup** | Browser, Steam and application caches, temporary files and the Recycle Bin, each with what it contains and what changes after removal |
| **Folder organizer** | Two panes side by side, each with its own tabs: drag and drop, rectangle selection, move, copy, rename, new folders, removal to the Recycle Bin after a confirmation, and multi-level undo that also brings removed items back. Moving to another drive copies first, compares the copy, then sends the original to the Recycle Bin. Files can be dragged in from File Explorer and out to it as copies. Favorite folders, the first nine reached with the number keys, opening the current folder in File Explorer, thumbnails of pictures and videos, and hidden files and file extensions shown or hidden |
| **Installed programs** | Search and sort by name, publisher, date or size. A side panel shows the share of the total, the install folder, how the program is removed and the startup entries that come with it |
| **Recommended removals** | Banking and certificate helpers that are installed again when a site needs them, gathered in one list with what each is for. Check several and remove them one after another |
| **Startup programs** | Choose what starts with Windows with a single switch. A side panel shows the command, where it is registered, the digital signature of the file and the program it belongs to |
| **PC optimization** | One scan lists what slows the computer down: startup programs, animations, the power plan and drives not optimized for a week. Safe changes are checked in advance and applied in one run, and the whole run can be taken back. Memory, free space and cache at a glance |
| **History** | Every removal and change in one list. Take back files sent to the Recycle Bin, folder operations, startup switches and settings, also after a restart |
| **Updates** | A mark in the title bar when a newer version is published |

Available in English and Korean, with two themes in light and dark and four zoom levels. Settings choose the first screen, the default view of the folder organizer and how it handles names already in use.

<div align="center">

<img src="docs/images/caches.png" width="410" alt="Cache cleanup"> <img src="docs/images/startup.png" width="410" alt="Startup programs">
<img src="docs/images/optimize.png" width="410" alt="PC optimization"> <img src="docs/images/programs.png" width="410" alt="Installed programs with the side panel">

</div>

## Keyboard shortcuts

| Where | Keys |
|---|---|
| Everywhere | <kbd>Esc</kbd> closes a dialog or menu; <kbd>Alt</kbd>+<kbd>←</kbd> or the mouse back button goes back |
| Side menu | <kbd>Tab</kbd>, <kbd>↑</kbd> <kbd>↓</kbd>, <kbd>Enter</kbd> or <kbd>Space</kbd> |
| Tabs | <kbd>←</kbd> <kbd>→</kbd> |
| Lists and tables | <kbd>↑</kbd> <kbd>↓</kbd>, <kbd>Home</kbd> <kbd>End</kbd>, <kbd>Space</kbd> selects, <kbd>Enter</kbd> opens, <kbd>→</kbd> <kbd>←</kbd> expand and collapse, the menu key or <kbd>Shift</kbd>+<kbd>F10</kbd> opens the context menu, <kbd>Delete</kbd> opens the confirmation of the selected items |
| Folder organizer | <kbd>F2</kbd> rename, <kbd>Delete</kbd> send to the Recycle Bin after a confirmation, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> new folder, <kbd>Ctrl</kbd>+<kbd>A</kbd> select all, <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>C</kbd> / <kbd>V</kbd> cut, copy and paste, <kbd>Ctrl</kbd>+<kbd>Z</kbd> undo, <kbd>Backspace</kbd> parent folder, <kbd>1</kbd>–<kbd>9</kbd> move the selection to a favorite folder, <kbd>Ctrl</kbd>+<kbd>T</kbd> new tab, <kbd>Ctrl</kbd>+<kbd>W</kbd> close tab, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> next and previous tab, middle click opens a folder in a new tab or closes a tab |

Nothing is removed without the confirmation dialog.

## Safety first

PlayvasClear never deletes or moves anything on its own.

1. **Scan** – read-only.
2. **Review** – every finding is listed down to individual files.
3. **Select** – you choose what to remove.
4. **Confirm** – a summary shows items, file count, size and removal method.
5. **Execute and log** – each file is checked again immediately before removal, and the operation is recorded.

| Level | Meaning | Removal |
|---|---|---|
| Safe | Regenerated automatically (caches, temporary files) | Permanent deletion |
| Review | May be user data (large files, duplicates) | Moved to the Recycle Bin |
| Protected | Required by Windows or applications, or personal data | Never |

- **Built-in protection.** The Windows directory, program directories, browser passwords and bookmarks, certificates and keys, messenger data, mail archives, game saves and virtual disks are protected. The protection cannot be turned off.
- **Your own protected folders.** Folders added in the settings are never removed, moved or uninstalled from, and what came from them stays in the Recycle Bin.
- **A second confirmation** for documents, files in cloud-synchronized folders, programs that keep personal data, such as messengers and browsers, and Recycle Bin items that the history could still restore.
- **Clean uninstalling.** A program is removed by its own uninstaller, after the command has been shown and confirmed. Nothing is forced.
- **Reversible changes.** Files sent to the Recycle Bin, folder operations, startup switches and settings can be taken back from the history. Each is checked first, and nothing is overwritten.
- **Windows stays safe.** Parts of Windows and its own security programs are locked, and administrator rights are requested only for the change that needs them.

## Installation

1. Download the installer from [Releases](https://github.com/devplayvas/playvas-clear/releases).
2. Run it. Administrator rights are required, because the program is installed for all users.

The current builds are pre-releases. The installer is not digitally signed, so Windows may show a SmartScreen warning; its SHA-256 checksum is published with each release. Known limitations are listed in the release notes.

## Architecture

| Component | Privilege | Responsibility |
|---|---|---|
| User interface (React) | Standard user | Presentation only; has no direct file system access |
| Core (Rust) | Standard user | Scanning, rule evaluation, protected-path enforcement, removal engine, operation log |
| Elevated helper (Rust) | Administrator, on demand | The same executable, started for a single change of startup entries or services of all users; exits when the change is made |
| Windows Drive Optimizer | Administrator, on demand | Started by PC optimization for the checked drives after the Windows permission prompt; completion is confirmed from the Windows event log |

All removal requests pass through a single engine that validates every path against the protected list.

## Tech stack

| Component | Version | License |
|---|---|---|
| [Tauri](https://tauri.app/) | 2.12 | MIT / Apache-2.0 |
| [Rust](https://www.rust-lang.org/) | 1.100 (edition 2024) | MIT / Apache-2.0 |
| [React](https://react.dev/) | 19.3 | MIT |
| [TypeScript](https://www.typescriptlang.org/) | 6.0 | Apache-2.0 |
| [Vite](https://vite.dev/) | 8.4 | MIT |
| [rayon](https://github.com/rayon-rs/rayon) | 1.12 | MIT / Apache-2.0 |
| [trash](https://github.com/ArturKovacs/trash) | 5.4 | MIT |
| [serde](https://serde.rs/) | 1 | MIT / Apache-2.0 |
| [toml](https://github.com/toml-rs/toml) | 0.8 | MIT / Apache-2.0 |
| [BLAKE3](https://github.com/BLAKE3-team/BLAKE3) | 1.8 | CC0-1.0 / Apache-2.0 |
| [windows](https://github.com/microsoft/windows-rs) | 0.62 | MIT / Apache-2.0 |
| [drag](https://crates.io/crates/drag) | 2.1 (laboratory builds only) | MIT / Apache-2.0 |

## Building from source

Requirements: Node.js 24, pnpm, Rust (stable).

```bash
pnpm install
pnpm tauri dev      # run in development mode (Windows)
pnpm tauri build    # build the installer (Windows)
```

Cross-building from Linux or WSL additionally requires `cargo-xwin`, `clang`, `lld` and the `x86_64-pc-windows-msvc` Rust target.

```bash
pnpm build:win
```

Checks:

```bash
pnpm typecheck
pnpm test:core      # core library tests on the host platform
pnpm test:win       # core library tests on Windows, started from WSL
```

### Laboratory builds

Setting `PC_LAB=1` builds an edition with experimental screens and an automated self-test. It is intended for development only.

```bash
PC_LAB=1 pnpm build:win --no-bundle
bash scripts/selftest-win.sh          # runs the application with a hidden window and prints a report
bash scripts/selftest-win.sh --clean  # drives the cache cleanup screen through a removal in a made-up profile
```

## Repository layout

| Path | Contents |
|---|---|
| `src/` | User interface (React, TypeScript) |
| `src-tauri/` | Application shell (Tauri, Rust) |
| `crates/core/` | Scanning, treemap layout, large files, duplicate detection, folder organizer, protected list, cleanup rules, and removal by rule or of files picked from a list; independent of the user interface |
| `crates/core/rules.toml` | Built-in cleanup rules |
| `crates/probe/` | Command-line tool for measuring scan performance |
| `scripts/` | Build and test scripts |
| `docs/images/` | Screenshots used in this document |
| `docs/licenses/` | License texts of third-party components that are not part of their packages |

## License

PlayvasClear is licensed under the [GNU General Public License v3.0 or later](LICENSE).

Copyright (C) 2026 Playvas
