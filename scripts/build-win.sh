#!/usr/bin/env bash
# Cross-builds the Windows binary from Linux/WSL using cargo-xwin.
# Usage: [PC_LAB=1] pnpm build:win [extra `tauri build` arguments, e.g. --no-bundle]
set -euo pipefail
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
cd "$(dirname "$0")/.."
# PC_LAB=1 builds the development laboratory edition (experimental screens and
# the automated self-test). It is not meant for release.
extra=()
if [ "${PC_LAB:-}" = 1 ]; then
  export VITE_PC_LAB=1
  extra+=(--features lab)
else
  unset VITE_PC_LAB
fi
# Keep the paths of the build machine out of the binary.
root="$(pwd)"
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build --remap-path-prefix=$root=/playvas-clear"
XWIN_ACCEPT_LICENSE=1 exec pnpm exec tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc "${extra[@]}" "$@"
