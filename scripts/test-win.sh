#!/usr/bin/env bash
# Builds the test binaries for Windows with cargo-xwin and runs them on the
# Windows host through WSL interop. The binaries are copied to the Windows
# temporary directory first so that they run from a local Windows path.
# Usage: scripts/test-win.sh [-p <package>] [-- <test binary arguments>]
set -euo pipefail
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
cd "$(dirname "$0")/.."
cargo_args=()
while [ $# -gt 0 ] && [ "$1" != "--" ]; do cargo_args+=("$1"); shift; done
[ "${1:-}" = "--" ] && shift
[ ${#cargo_args[@]} -eq 0 ] && cargo_args=(-p playvas-clear-core)

win_temp="$(cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')"
run_dir="$(wslpath "$win_temp")/playvas-clear-tests"
rm -rf "$run_dir"
mkdir -p "$run_dir"

# A directory inside the WSL file system has no Recycle Bin when seen from
# Windows. The tests use it to prove that such items are never destroyed.
no_recycle_dir="$(mktemp -d)"
export PLAYVAS_NO_RECYCLE_DIR="$(wslpath -w "$no_recycle_dir")"
export WSLENV="PLAYVAS_NO_RECYCLE_DIR${WSLENV:+:$WSLENV}"

mapfile -t binaries < <(
  XWIN_ACCEPT_LICENSE=1 cargo xwin test --no-run --message-format=json \
    --target x86_64-pc-windows-msvc "${cargo_args[@]}" |
    jq -r 'select(.profile.test == true and .executable != null) | .executable'
)
[ ${#binaries[@]} -gt 0 ] || { echo "no test binaries were built" >&2; exit 1; }

status=0
for binary in "${binaries[@]}"; do
  name="$(basename "$binary")"
  cp "$binary" "$run_dir/$name"
  echo "== $name"
  (cd "$run_dir" && "./$name" "$@") || status=1
done
rm -rf "$run_dir" "$no_recycle_dir"
exit $status
