#!/usr/bin/env bash
# Runs the automated self-test of a laboratory build on the Windows host. The
# application window stays hidden. Build first: PC_LAB=1 pnpm build:win --no-bundle
# Usage: scripts/selftest-win.sh [directory to scan, Windows path]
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
target="${1:-$win_temp\\playvas-clear-selftest\\sample}"
status=0
(cd "$run_dir" && ./playvas-clear.exe --selftest "$target" --selftest-out "$win_temp\\playvas-clear-selftest\\report.json") || status=$?
if [ -f "$run_dir/report.json" ]; then
  cat "$run_dir/report.json"
  echo
else
  echo "no report was written (exit code $status)" >&2
  status=1
fi
rm -rf "$run_dir"
exit $status
