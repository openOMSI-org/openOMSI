#!/usr/bin/env bash
# The game's frame measured on a phone or a tablet attached by USB: the app installed there is
# started straight into a session (OMSI_AUTOSTART in openOMSI/env.txt) with OMSI_PROFILE, and
# its exit summary is pulled back as JSON for scripts/compare-performance.py.
#
#   scripts/bench-mobile.sh android|ios <out prefix> [seconds]
#
# The scene is scripts/bench-window.sh's: Berlin-Spandau at 08:00, the MAN EN92 started,
# traffic 30, the passengers and the timetable; the bus stands still (no input on a phone).
# The run ends after <seconds> (135 by default, the first 15 s of play are the warm-up).
# Writes <out prefix>.json and <out prefix>.log (logcat on Android; on iOS the game's log is
# in the app's data and not pulled).
#
# The phone keeps its own settings (the JSON's "run" records them) and needs the OMSI 2
# content copied on it already. The JSON's "device" says how hot the phone was when the
# measuring began and when it ended: compare only runs that began at the same thermal state
# (nominal / none). BENCH_COOL=<seconds> waits that long before the start (default 0).
#
# BENCH_ENV="OMSI_GPU_TIMERS=1 OMSI_FIXED_SCALE=1": more OMSI_* switches for the run.
# BENCH_INPUT="t=25 shot drive.png; t=27 key Escape": an input script (OMSI_INPUT); on a phone a
# relative shot path lands in the content folder.
# BENCH_DIR: the Android content folder (default /storage/emulated/0/openOMSI; the Google Play
# build uses /storage/emulated/0/Android/data/org.openomsi.game/files, which adb shell reaches
# only on a debuggable build or with run-as).
# BENCH_DEVICE: adb serial or devicectl device (default: the only one attached).
# BENCH_APP: the Android package (org.openomsi.game; a pull request's build has its own) or
# the iOS bundle id (org.openomsi.openomsi). BENCH_TRAFFIC, BENCH_TIME as bench-window.sh.
#
# BENCH_SETTINGS=<file> (iOS): the run uses this settings.cfg instead of the phone's own (an
# empty one gives the phone's defaults); the phone's own is put back afterwards.
#
# An env.txt already on the phone is put back afterwards. iOS needs Xcode 15 or later
# (xcrun devicectl) and a build signed for that device.
set -euo pipefail

[ -z "${BENCH_SETTINGS:-}" ] || [ -f "$BENCH_SETTINGS" ] || { echo "no settings file: $BENCH_SETTINGS" >&2; exit 2; }
[ $# -ge 2 ] || { sed -n '2,/^set -euo/p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 2; }
os="$1"; out="$2"; secs="${3:-135}"
name="bench-$$.json"
duty=$(printf '{"map":"maps/Berlin-Spandau/global.cfg","bus":"Vehicles/MAN_NL_NG/MAN_EN92_main.bus","time":"%s","traffic":%s,"passengers":true,"schedule":true,"autostart":true,"args":["--view","driver","--exit-after","%s"]}' \
  "${BENCH_TIME:-08:00}" "${BENCH_TRAFFIC:-30}" "$secs")
work="$(mktemp -d "${TMPDIR:-/tmp}/bench-mobile.XXXXXX")"
trap 'rm -rf "$work"' EXIT
printf 'OMSI_AUTOSTART=%s\nOMSI_PROFILE=1\nOMSI_PROFILE_JSON=%s\nOMSI_SEED=1\nOMSI_NO_UPDATE=1\n' "$duty" "$name" >"$work/env.txt"
for kv in ${BENCH_ENV:-}; do echo "$kv" >>"$work/env.txt"; done
[ -z "${BENCH_INPUT:-}" ] || echo "OMSI_INPUT=$BENCH_INPUT" >>"$work/env.txt"
deadline=$(( secs + 600 ))

case "$os" in
android)
  adb=(adb ${BENCH_DEVICE:+-s "$BENCH_DEVICE"})
  app="${BENCH_APP:-org.openomsi.game}"
  dir="${BENCH_DIR:-/storage/emulated/0/openOMSI}"
  had=0
  "${adb[@]}" shell test -f "$dir/env.txt" && { had=1; "${adb[@]}" pull "$dir/env.txt" "$work/env.prev" >/dev/null; }
  restore() {
    if [ "$had" = 1 ]; then "${adb[@]}" push "$work/env.prev" "$dir/env.txt" >/dev/null; else "${adb[@]}" shell rm -f "$dir/env.txt"; fi
    rm -rf "$work"
  }
  trap restore EXIT
  "${adb[@]}" shell am force-stop "$app"
  sleep "${BENCH_COOL:-0}"
  "${adb[@]}" push "$work/env.txt" "$dir/env.txt" >/dev/null
  "${adb[@]}" logcat -c
  "${adb[@]}" shell monkey -p "$app" -c android.intent.category.LAUNCHER 1 >/dev/null
  for ((t = 0; t < deadline; t += 5)); do
    "${adb[@]}" shell test -f "$dir/$name" && break
    sleep 5
  done
  "${adb[@]}" logcat -d -s openOMSI >"$out.log" || true
  # (the summary is written in one go at the session's end, but give it a moment)
  sleep 2
  "${adb[@]}" pull "$dir/$name" "$out.json" >/dev/null || { echo "no summary after ${deadline}s: see $out.log" >&2; exit 1; }
  "${adb[@]}" shell rm -f "$dir/$name"
  "${adb[@]}" shell am force-stop "$app"
  ;;
ios)
  app="${BENCH_APP:-org.openomsi.openomsi}"
  dev=(--device "${BENCH_DEVICE:?set BENCH_DEVICE to the devicectl device (xcrun devicectl list devices)}")
  box=(--domain-type appDataContainer --domain-identifier "$app")
  had=0
  xcrun devicectl device copy from "${dev[@]}" "${box[@]}" --source Documents/env.txt --destination "$work/env.prev" >/dev/null 2>&1 && had=1
  cfg="Library/Application Support/openOMSI/.openomsi/settings.cfg"
  if [ -n "${BENCH_SETTINGS:-}" ]; then
    # (a device that never saved its settings has none: it gets an empty one back, the defaults)
    xcrun devicectl device copy from "${dev[@]}" "${box[@]}" --source "$cfg" --destination "$work/settings.prev" >/dev/null 2>&1 \
      || : >"$work/settings.none"
    xcrun devicectl device copy to "${dev[@]}" "${box[@]}" --source "$BENCH_SETTINGS" --destination "$cfg" >/dev/null
  fi
  restore() {
    [ -s "$work/settings.prev" ] && xcrun devicectl device copy to "${dev[@]}" "${box[@]}" --source "$work/settings.prev" --destination "$cfg" >/dev/null
    [ -e "$work/settings.none" ] && xcrun devicectl device copy to "${dev[@]}" "${box[@]}" --source "$work/settings.none" --destination "$cfg" >/dev/null
    if [ "$had" = 1 ]; then
      xcrun devicectl device copy to "${dev[@]}" "${box[@]}" --source "$work/env.prev" --destination Documents/env.txt >/dev/null
    else
      : >"$work/empty"
      xcrun devicectl device copy to "${dev[@]}" "${box[@]}" --source "$work/empty" --destination Documents/env.txt >/dev/null
    fi
    rm -rf "$work"
  }
  trap restore EXIT
  sleep "${BENCH_COOL:-0}"
  xcrun devicectl device copy to "${dev[@]}" "${box[@]}" --source "$work/env.txt" --destination Documents/env.txt >/dev/null
  # (a locked phone refuses the launch; Low Power Mode locks it after 30 s: wait for it to be unlocked)
  for ((t = 0; ; t += 5)); do
    err=$(xcrun devicectl device process launch "${dev[@]}" --terminate-existing "$app" 2>&1 >/dev/null) && break
    grep -q Locked <<<"$err" && ((t < 600)) || { echo "$err" >&2; exit 1; }
    ((t == 0)) && echo "the phone is locked: unlock it to start the run" >&2
    sleep 5
  done
  for ((t = 0; t < deadline; t += 10)); do
    xcrun devicectl device copy from "${dev[@]}" "${box[@]}" --source "Documents/$name" --destination "$out.json" >/dev/null 2>&1 && break
    sleep 10
  done
  [ -s "$out.json" ] || { echo "no summary after ${deadline}s" >&2; exit 1; }
  ;;
*)
  echo "android or ios, not $os" >&2; exit 2 ;;
esac

python3 - "$out.json" <<'EOF'
import json, sys
r = json.load(open(sys.argv[1]))
s, d = r["summary"], r.get("device") or {}
start, end = d.get("at_warmup_end") or {}, d.get("at_end") or {}
print(f'{start.get("model", r["adapter"])}: {s.get("average_fps", 0):.1f} fps, p95 {s.get("p95_ms", 0):.1f} ms, '
      f'thermal {start.get("thermal")} -> {end.get("thermal")}, power saver {start.get("power_saver")}')
if start.get("thermal") not in ("nominal", "none"):
    print("warning: the phone was already warm when the measuring began; this run compares with no other", file=sys.stderr)
EOF
