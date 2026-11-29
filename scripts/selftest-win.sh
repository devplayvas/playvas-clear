#!/usr/bin/env bash
# Runs the automated self-test of a laboratory build on the Windows host. The
# application window stays hidden. Build first: PC_LAB=1 pnpm build:win --no-bundle
# Usage: scripts/selftest-win.sh [--ui] [directory to scan, Windows path]
#        Without an argument a small sample tree is created and scanned.
set -euo pipefail
cd "$(dirname "$0")/.."
exe=target/x86_64-pc-windows-msvc/release/playvas-clear.exe
[ -f "$exe" ] || { echo "missing $exe" >&2; exit 1; }
win_temp="$(cmd.exe /c 'echo %TEMP%' 2>/dev/null | tr -d '\r')"
run_dir="$(wslpath "$win_temp")/playvas-clear-selftest"
rm -rf "$run_dir"
mkdir -p "$run_dir/sample/photos" "$run_dir/sample/docs/deep" "$run_dir/sample/empty"
cp "$exe" "$run_dir/"
head -c 300000 /dev/zero > "$run_dir/sample/video.mp4"
head -c 120000 /dev/zero > "$run_dir/sample/archive.zip"
for i in $(seq 1 40); do head -c $((2000 + i * 300)) /dev/zero > "$run_dir/sample/photos/p$i.jpg"; done
head -c 50000 /dev/zero > "$run_dir/sample/docs/deep/note.pdf"
# One real duplicate, and one file of the same size with other content.
cp "$run_dir/sample/video.mp4" "$run_dir/sample/docs/video copy.mp4"
head -c 300000 /dev/urandom > "$run_dir/sample/docs/deep/other.mp4"
# With --ui the real screen is driven (the target must be a drive root such
# as 'C:\'); otherwise the commands are called directly.
ui=()
if [ "${1:-}" = "--ui" ]; then ui=(--selftest-ui); shift; fi
target="${1:-$win_temp\\playvas-clear-selftest\\sample}"
status=0
(cd "$run_dir" && ./playvas-clear.exe --selftest "$target" --selftest-out "$win_temp\\playvas-clear-selftest\\report.json" "${ui[@]}") || status=$?
if [ -f "$run_dir/report.json.beat" ]; then echo "--- heartbeat (last lines)"; tail -n 12 "$run_dir/report.json.beat"; echo "---"; fi
if [ -f "$run_dir/report.json" ]; then
  cat "$run_dir/report.json"
  echo
else
  echo "no report was written (exit code $status)" >&2
  status=1
fi
rm -rf "$run_dir"
exit $status
