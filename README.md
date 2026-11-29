# PlayvasClear

PlayvasClear is a free and open-source disk usage analyzer and cleanup utility for Windows 10 and Windows 11 (64-bit).

> **Status:** early development. No release is available yet. The table below shows what is implemented so far.

## Features

| Area | Description | Status |
|---|---|---|
| Disk usage analysis | Treemap, folder, file-type and file-age views of any drive; comparison with the previous scan | In progress: scan; treemap coloured by file kind or age, table and file-kind views; advice per entry; cleanup findings per folder; home overview with largest folders and growth since the previous scan |
| Disk cleanup | Browser caches, temporary files, Windows Update leftovers, application caches, Recycle Bin | In progress: rules for browser caches, application caches and temporary files, and for old downloads; selection per rule and location, confirmation, removal and history. Windows Update leftovers and the Recycle Bin are not covered yet |
| Large files | Files ranked by size, filtered by type, ordered by size or age | Implemented: list, selection, confirmation and removal to the Recycle Bin |
| Duplicate files | Content-based duplicate detection; at least one copy in every group is always kept | In progress: detection, selection with a choice of which copy to keep, confirmation and removal to the Recycle Bin; matching of whole folders and previews are not included yet |
| Folder organizer | Dual-pane file manager with drag and drop, rename, quick-move targets and multi-level undo | In progress: two panes, folder tree, selection, drag and drop within a drive, cut and paste, rename, new folder, undo and undo all |
| Installed programs | Size and last-used date; removal through each program's own uninstaller | Planned |
| Startup programs | Enable or disable startup entries; every change can be reverted | Planned |

## Safety model

PlayvasClear never deletes or moves anything on its own.

1. **Scan** – read-only.
2. **Review** – every finding is listed down to individual files.
3. **Select** – the user chooses what to remove.
4. **Confirm** – a summary shows items, file count, size and removal method.
5. **Execute and log** – each file is re-checked immediately before removal, and the operation is recorded.

Findings are classified into three levels.

| Level | Meaning | Removal |
|---|---|---|
| Safe | Regenerated automatically (caches, temporary files) | Permanent deletion |
| Review | May be user data (downloads, large files, duplicates) | Moved to the Recycle Bin |
| Protected | Required by Windows or applications, or personal data | Not removable |

The protected list is built into the application and cannot be disabled. It covers the Windows directory, program installation directories, system files, browser passwords and bookmarks, certificates and keys, messenger data, mail archives, game saves, virtual disks and cloud-synchronized folders.

The following are intentionally not included: registry cleaning, memory "boosters", one-click cleanup, forced uninstallation, and manual modification of the Windows component store.

PlayvasClear collects no telemetry, runs no background service, and does not transmit file names or scan results.

## Architecture (planned)

| Component | Privilege | Responsibility |
|---|---|---|
| User interface (React) | Standard user | Presentation only; has no direct file system access |
| Core (Rust) | Standard user | Scanning, rule evaluation, protected-path enforcement, removal engine, operation log |
| Elevated helper (Rust) | Administrator, on demand | Windows servicing commands; exits when the task completes |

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
bash scripts/selftest-win.sh --clean  # drives the disk cleanup screen through a removal in a made-up profile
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

## License

PlayvasClear is licensed under the [GNU General Public License v3.0 or later](LICENSE).

Copyright (C) 2026 Playvas
