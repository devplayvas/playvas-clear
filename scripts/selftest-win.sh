#!/usr/bin/env bash
# Runs the automated self-test of a laboratory build on the Windows host. The
# application window stays hidden. Build first: PC_LAB=1 pnpm build:win --no-bundle
# Usage: scripts/selftest-win.sh [--ui | --clean] [directory to scan, Windows path]
#        Without an argument a small sample tree is created and scanned.
#        Removal is only ever exercised on that sample tree and on a made-up
#        user profile, both inside the temporary directory of this run.
set -euo pipefail
cd "$(dirname "$0")/.."
exe=target/x86_64-pc-windows-msvc/release/playvas-clear.exe
[ -f "$exe" ] || { echo "missing $exe" >&2; exit 1; }
# Anything but a laboratory build would open a real window and work on the
# real profile; an older one would test what is no longer there.
if ! grep -a -q PLAYVAS-CLEAR-LAB-BUILD-MARK "$exe"; then
  echo "not a laboratory build: run PC_LAB=1 pnpm build:win --no-bundle and look at its outcome" >&2
  exit 2
fi
if [ -n "$(find src src-tauri/src src-tauri/Cargo.toml src-tauri/tauri.conf.json crates Cargo.toml Cargo.lock index.html vite.config.ts package.json -name target -prune -o -type f -newer "$exe" -print -quit)" ]; then
  echo "the build is older than the sources: build again" >&2
  exit 2
fi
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
# A made-up user profile for cache cleanup: caches to remove, old and recent
# temporary files and downloads, and files that must survive.
profile="$run_dir/profile"
me="$profile/Users/me"
local_data="$me/AppData/Local"
mkdir -p "$profile/Windows" "$local_data/D3DSCache" "$local_data/CrashDumps" "$local_data/Temp/old-job" "$local_data/Temp/new-job" \
  "$local_data/Google/Chrome/User Data/Default/Cache/Cache_Data" "$me/Downloads" "$me/Documents"
for i in $(seq 1 30); do head -c $((4000 + i * 100)) /dev/urandom > "$local_data/D3DSCache/shader$i.bin"; done
head -c 90000 /dev/urandom > "$local_data/CrashDumps/app.dmp"
for i in $(seq 1 20); do head -c 3000 /dev/urandom > "$local_data/Google/Chrome/User Data/Default/Cache/Cache_Data/f_$i"; done
echo secret > "$local_data/Google/Chrome/User Data/Default/Login Data"
echo secret > "$local_data/Google/Chrome/User Data/Default/Cookies"
head -c 20000 /dev/urandom > "$local_data/Temp/old.tmp"
head -c 20000 /dev/urandom > "$local_data/Temp/old-job/part.tmp"
head -c 20000 /dev/urandom > "$local_data/Temp/new.tmp"
head -c 20000 /dev/urandom > "$local_data/Temp/new-job/part.tmp"
head -c 70000 /dev/urandom > "$me/Downloads/old-setup.exe"
head -c 70000 /dev/urandom > "$me/Downloads/recent.zip"
echo thesis > "$me/Documents/thesis.docx"
mkdir -p "$me/OneDrive/Videos"
head -c 150000 /dev/urandom > "$me/OneDrive/Videos/family.mp4"
# Cleanup rules with an age limit look at both the creation and the
# modification time; only Windows itself can set the former.
win_profile="$win_temp\\playvas-clear-selftest\\profile"
powershell.exe -NoProfile -Command "\$old = (Get-Date).AddDays(-200); foreach (\$path in '$win_profile\\Users\\me\\AppData\\Local\\Temp\\old.tmp', '$win_profile\\Users\\me\\AppData\\Local\\Temp\\old-job\\part.tmp', '$win_profile\\Users\\me\\Downloads\\old-setup.exe') { \$item = Get-Item -LiteralPath \$path; \$item.CreationTime = \$old; \$item.LastWriteTime = \$old }" </dev/null

# With --ui the real screen is driven (the target must be a drive root such
# as 'C:\') and nothing is removed. With --clean the cache cleanup screen is
# driven through a removal in the made-up profile. Otherwise the commands
# are called directly, including removal in the sample tree and the profile.
mode=()
sandboxed=1
case "${1:-}" in
  --ui) mode=(--selftest-ui); sandboxed=0; shift ;;
  --clean) mode=(--selftest-clean); shift ;;
esac
target="${1:-$win_temp\\playvas-clear-selftest\\sample}"
status=0
if [ "$sandboxed" = 1 ] && [ $# -gt 0 ]; then
  echo "only --ui takes a location; the other modes move and remove files and run on the sample tree" >&2
  rm -rf "$run_dir"
  exit 2
fi
if [ "${#mode[@]}" = 0 ]; then
  # Two files of the made-up profile in the Recycle Bin, one of them a
  # document, for the run to empty. Nothing else there is ever shown to it.
  mkdir -p "$me/Desktop"
  echo letter > "$me/Desktop/letter.txt"
  echo log > "$me/Desktop/notes.log"
  powershell.exe -NoProfile -Command "Add-Type -AssemblyName Microsoft.VisualBasic; foreach (\$name in 'letter.txt', 'notes.log') { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('$win_profile\\Users\\me\\Desktop\\' + \$name, 'OnlyErrorDialogs', 'SendToRecycleBin') }" </dev/null
fi
if [ "$sandboxed" = 1 ]; then
  export PLAYVAS_CLEAR_SANDBOX="$win_profile"
  export WSLENV="PLAYVAS_CLEAR_SANDBOX${WSLENV:+:$WSLENV}"
fi
(cd "$run_dir" && ./playvas-clear.exe --selftest "$target" --selftest-out "$win_temp\\playvas-clear-selftest\\report.json" "${mode[@]}") || status=$?
if [ -f "$run_dir/report.json.beat" ]; then echo "--- heartbeat (last lines)"; tail -n 12 "$run_dir/report.json.beat"; echo "---"; fi
if [ -f "$run_dir/report.json" ]; then
  cat "$run_dir/report.json"
  echo
else
  echo "no report was written (exit code $status)" >&2
  status=1
fi
if [ "$sandboxed" = 1 ]; then
  # What the removal must have taken and what it must have left, read from
  # the file system itself rather than from the report.
  echo "--- files after the run"
  check() { # check <gone|kept> <path>
    if [ -e "$2" ]; then state=kept; else state=gone; fi
    if [ "$state" = "$1" ]; then echo "ok    $1  ${2#"$run_dir"/}"; else echo "WRONG $state (expected $1)  ${2#"$run_dir"/}"; status=1; fi
  }
  check gone "$local_data/D3DSCache/shader1.bin"
  check gone "$local_data/CrashDumps/app.dmp"
  check gone "$local_data/Temp/old.tmp"
  check gone "$local_data/Temp/old-job/part.tmp"
  check kept "$local_data/Temp/new.tmp"
  check kept "$local_data/Temp/new-job/part.tmp"
  check kept "$local_data/D3DSCache"
  check kept "$local_data/Google/Chrome/User Data/Default/Login Data"
  check kept "$local_data/Google/Chrome/User Data/Default/Cookies"
  check kept "$me/Downloads/recent.zip"
  check kept "$me/Documents/thesis.docx"
  # Removed after a separate confirmation in the command run, then taken back out.
  check kept "$me/OneDrive/Videos/family.mp4"
  # Moved to the Recycle Bin by the run and taken back out at its end.
  check kept "$me/Downloads/old-setup.exe"
  if [ "${#mode[@]}" = 0 ]; then
    check kept "$run_dir/sample/video.mp4"
    check kept "$run_dir/sample/docs/video copy.mp4"
    check kept "$run_dir/sample/docs/deep/other.mp4"
    check kept "$run_dir/sample/docs/deep/note.pdf"
  fi
  if [ "${#mode[@]}" = 0 ]; then
    if jq -e '.scanAfterRemoval | .changed == [[$dir]] and .removed > 0 and .summaryLess == .removed and .rootLess == .removed and (.stillInFolder | not)' --arg dir "$target" "$run_dir/report.json" > /dev/null; then
      echo "ok    the stored scan shows what is left after a removal"
    else
      echo "WRONG the stored scan after a removal"; status=1
    fi
    if jq -e '.organizeRemoval | .first.removed == ["\\archive.zip"] and .first.refused == ["unconfirmed", "protected"] and .second == ["\\docs"]
      and .deleted == 2 and .gone and .steps == ["recycle 1", "recycle 1"] and .restored == 2 and .notRestored == [] and .sameAsBefore
      and (.plan[0] | test("^docs files=3 document=true refused=-$")) and (.plan[2] | test("refused=protected$"))' "$run_dir/report.json" > /dev/null; then
      echo "ok    the folder organizer removed only what was confirmed, and undid it"
    else
      echo "WRONG outcome of removing in the folder organizer"; jq -c .organizeRemoval "$run_dir/report.json"; status=1
    fi
    if jq -e '.revert | .plan == ["recycled other.mp4 ready"] and .restored == 1 and .not == [] and .back and .again == 0 and .summary == {open: 0, restored: 1, given_up: 0}' "$run_dir/report.json" > /dev/null; then
      echo "ok    a removal was taken back from the history"
    else
      echo "WRONG outcome of taking a removal back"; status=1
    fi
  fi
  if [ "${#mode[@]}" = 0 ]; then
    if jq -e '.programs | .refused == {runtime: "locked", shell: "locked", missingFile: "file", unknown: "missing", otherList: "changed", unconfirmed: "unconfirmed"}
      and .twice == "busy" and .oneGone and .cloudGone and .personalUnconfirmed == "unconfirmed" and .personalGone and .bothRefused == ["unconfirmed", "unconfirmed", "unconfirmed"] and .bothGone
      and .personal == ["Sample Cloud Messenger", "Sample Messenger"] and (.staysGone | not) and .changed == "changed"
      and .left == ["Sample Missing", "Sample Runtime", "Sample Shell", "Sample Stays"]' "$run_dir/report.json" > /dev/null; then
      echo "ok    programs were removed and refused as expected"
    else
      echo "WRONG outcome of the programs test"; status=1
    fi
    if jq -e '.startupAdmin.admin == ["machine/run/Sample Driver/system", "machine/run32/SmartCert/-", "machine/service/nossvc/-"]
      and .startupAdmin.certOff == false and .startupAdmin.serviceOff == false and .startupAdmin.serviceOn == true and .startupAdmin.serviceOffAgain == false
      and .startupAdmin.unknownService == "missing" and .startupAdminReverted
      and (.startupMany | (.changed | length) == 3 and (.done | length) == 4 and (.failed | length) == 1 and (.failed[0] | test("Sample Guard"))
        and .declined == [] and (.changed - .offAfter) == [] and (.done | any(test("Sample Updater"))) and (.changed | any(test("Sample Updater")) | not)
        and .back == .changed and .backFailed == [] and .backDeclined == [] and .sameAsBefore)
      and .tune == {off: "off*", high: "high*", unsuitable: "unsuitable", unknown: "missing", openRefused: "locked", reverted: "on balanced 0"}
      and .programs.recommended == ["AnySign4PC Sample/certificate/-"] and .programs.recommendedGone' "$run_dir/report.json" > /dev/null; then
      echo "ok    entries of all users, services, several at once, settings and recommended programs"
    else
      echo "WRONG outcome for entries of all users, services, settings or recommended programs"; status=1
    fi
  fi
  if [ "${#mode[@]}" = 0 ]; then
    if jq -e '.binBefore.restorable > 0 and .binBefore.historyUnconfirmed == "unconfirmed"
      and .bin.found == "items=2 drives=C: documents=1 restorable=0" and .bin.unconfirmed == "unconfirmed"
      and .bin.result == ["recycle.bin delete removed=2 failed=0 refused=0 missing=0"] and .bin.after == false and .bin.history' "$run_dir/report.json" > /dev/null; then
      echo "ok    the Recycle Bin was emptied only once confirmed"
    else
      echo "WRONG outcome of emptying the Recycle Bin"; status=1
    fi
  fi
  if [ "${mode[0]:-}" = --selftest-clean ]; then
    if jq -e '.binPreset == false and (.binConfirm.cautions | length) == 1 and (.binConfirm.cautions[0] | test("기록 1|History 1")) and .binConfirm.blocked and (.binConfirm.assure | not)' "$run_dir/report.json" > /dev/null; then
      echo "ok    emptying the Recycle Bin asked first and was cancelled"
    else
      echo "WRONG confirmation of emptying the Recycle Bin"; status=1
    fi
  fi
  # Nothing of the made-up profile may stay in the Recycle Bin.
  binned="$(powershell.exe -NoProfile -Command "@((New-Object -ComObject Shell.Application).Namespace(10).Items() | Where-Object { \$_.ExtendedProperty('System.Recycle.DeletedFrom') -like '*playvas-clear-selftest*' }).Count" </dev/null 2>/dev/null | tr -d '\r')"
  if [ "$binned" = 0 ]; then echo "ok    gone  items of the run in the Recycle Bin"; else echo "WRONG kept $binned (expected gone)  items of the run in the Recycle Bin"; status=1; fi
  # The startup and programs tests work below a registry key of their own and remove it.
  left="$(powershell.exe -NoProfile -Command "Test-Path 'HKCU:\\Software\\PlayvasClear'" </dev/null 2>/dev/null | tr -d '\r')"
  if [ "$left" = "False" ]; then echo "ok    gone  registry keys of the startup and programs tests"; else echo "WRONG kept (expected gone)  registry keys of the startup and programs tests"; status=1; fi
  echo "--- history written by the run"
  cat "$profile/history.jsonl" 2>/dev/null | cut -c1-400 || true
fi
if [ "${mode[0]:-}" = --selftest-ui ]; then
  # Nothing real may have been changed, and what asked for it was refused.
  if jq -e '.tuneScreen.changeRefused == "locked" and .tuneScreen.rightsRefused == "locked" and .tuneScreen.unchanged and .programsScreen.runRefused == "locked"' "$run_dir/report.json" > /dev/null; then
    echo "ok    changes to the real computer were refused"
  else
    echo "WRONG changes to the real computer were not refused"; status=1
  fi
  # What the optimization reads of the computer: memory, the fixed drives,
  # and the size of a startup program's file. Nothing is run.
  if jq -e '.recommendedScreen.catalog == 6 and .tuneScreen.memory and (.tuneScreen.drives | length) > 0 and (.tuneScreen.facts | startswith("size ")) and (.tuneScreen.rows | length) > 0 and (.tuneScreen.overflowing | not) and (.recommendedScreen.overflowing | not)' "$run_dir/report.json" > /dev/null; then
    echo "ok    the optimization read the computer"
  else
    echo "WRONG the optimization did not read the computer"; jq -c '{recommendedScreen, tuneScreen}' "$run_dir/report.json"; status=1
  fi
fi
rm -rf "$run_dir"
exit $status
