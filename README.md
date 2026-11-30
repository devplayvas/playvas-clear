# PlayvasClear

PlayvasClear is a free and open-source disk usage analyzer and cleanup utility for Windows 10 and Windows 11 (64-bit).

> **Status:** early development. Pre-release builds are available from [Releases](https://github.com/devplayvas/playvas-clear/releases). The table below shows what is implemented so far.

The installer is not digitally signed; Windows may show a SmartScreen warning when it is started. Its SHA-256 checksum is published with each release.

## Features

| Area | Description | Status |
|---|---|---|
| Disk usage analysis | Treemap, folder, file-type and file-age views of any drive; comparison with the previous scan | In progress: one screen per drive with tabs for the map, large files and duplicates; treemap coloured by file kind or age, table and file-kind views; advice per entry; growth since the previous scan |
| Cache cleanup | Browser caches, temporary files, Windows Update leftovers, application caches, Recycle Bin | In progress: rules for browser caches, application caches and temporary files; selection per rule and location, confirmation, removal and history. Windows Update leftovers and the Recycle Bin are not covered yet |
| Large files | Files ranked by size, filtered by type, ordered by size or age | Implemented as a tab of the disk usage screen: the largest files below the folder that is shown, selection, confirmation and removal to the Recycle Bin |
| Duplicate files | Content-based duplicate detection; at least one copy in every group is always kept | In progress, as a tab of the disk usage screen: detection, selection with a choice of which copy to keep, confirmation and removal to the Recycle Bin; matching of whole folders and previews are not included yet |
| Folder organizer | Dual-pane file manager with drag and drop, rename, quick-move targets and multi-level undo | In progress: two panes, folder tree, selection, drag and drop within a drive, cut and paste, rename, new folder, undo and undo all |
| Installed programs | List of installed programs; removal through each program's own uninstaller | In progress: the programs Windows lists, with publisher, date and size as registered; search and sorting; removal, one at a time, after a confirmation that shows the command. Runtimes, drivers, parts of Windows, security programs and programs whose uninstaller cannot be judged are shown but locked. Store apps and leftovers are not included yet |
| Recommended removals | Programs that are installed again by what needs them, such as certificate and keyboard helpers of banking sites | In progress: a list of examined products; removal through their own uninstallers. Antivirus and anti-cheat programs are never listed |
| PC optimization | Windows settings that affect responsiveness | In progress: window and control animation, window content while dragging and the power plan, with reverting; other settings are opened in Windows |
| Startup programs | Enable or disable startup entries; every change can be reverted | In progress: entries of the `Run` keys and the startup folders with their publisher; switching the way Task Manager does it, and reverting. Entries for all users can be switched if they start an installed program, and services if they are among the examined ones, with administrator rights requested for that change alone; parts of Windows, the security programs of Windows and whatever cannot be judged are shown but locked. Start-up impact, signatures and scheduled tasks are not included yet |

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

The protected list is built into the application and cannot be disabled. It covers the Windows directory, program installation directories, system files, browser passwords and bookmarks, certificates and keys, messenger data, mail archives, game saves and virtual disks.

Files in the per-user application data directories are only ever removed by cleanup rules, which name what is regenerated; they cannot be picked from the lists of large files and duplicates, because messenger and mail stores, device backups and saved games are kept there.

Two kinds of files are removable but need a confirmation of their own in addition to the summary: files in cloud-synchronized folders, because removing them removes them on every device, and documents, because they may hold personal information. Such files are never selected in bulk and never covered by a cleanup rule. Synchronization folders are recognised by their registration with Windows, wherever they are located.

Turning a startup program off removes nothing: only the record Windows itself keeps of whether a registered program starts is written, and it is written back exactly as it was when a change is reverted.

Removing a program starts the uninstaller that program registered and nothing else. The application itself deletes neither its files nor its registration, and there is no forced removal. Programs of a kind that keeps personal data, such as messengers, mail programs and browsers, need a separate confirmation. A removal is refused if the registration is not the one the confirmation showed.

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
| `docs/licenses/` | License texts of third-party components that are not part of their packages |

## License

PlayvasClear is licensed under the [GNU General Public License v3.0 or later](LICENSE).

Copyright (C) 2026 Playvas
