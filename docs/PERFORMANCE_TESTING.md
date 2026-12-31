# Performance testing

How to find out whether a change makes openOMSI faster, slower or hungrier for memory, and how to
report it in a pull request. It is written for contributors and for the AI agents they use. The
rule it serves: **no repeatable FPS loss is merged, however small.**

You need the original OMSI 2 install, a computer nobody else is using, and release builds.
Without them, do not estimate: write "not measured" in the pull request and ask for a measurement.

## Choose the test

| Your change | Test |
| --- | --- |
| Launcher, texts, documents, CI | None. Say so in the pull request |
| Anything that runs in a frame (simulation, scripts, traffic, people, sound, interface) | [Quick comparison](#quick-comparison) in Vanilla |
| Rendering, shaders, lights, weather | Quick comparison in every graphics mode it touches, Vanilla included |
| A new option | Quick comparison with it off (must cost nothing), then [off against on](#compare-an-option) |
| Loading, textures, caches, anything kept in memory | Quick comparison and [memory](#memory) |
| Phones and tablets | [On a phone](#on-a-phone) |

## Prepare

1. **Build both versions in release**, each into its own target folder. In a shared one, cargo can
   take old code for new. Compare with the commit your branch started from (or with `main` after
   you merged it into your branch), so that only your change differs.

   ```bash
   base=$(git merge-base origin/main HEAD)
   git worktree add ../openomsi-base "$base"
   CARGO_TARGET_DIR=/tmp/target-branch cargo build --release -p omsi-app
   (cd ../openomsi-base && CARGO_TARGET_DIR=/tmp/target-base cargo build --release -p omsi-app)
   ```

2. **Copy the Steam library beside each program** on macOS (`libsteam_api.dylib`) and Linux x86-64
   (`libsteam_api.so`), from `assets/steam_redist/`. The program does not start without it.
3. **Quiet the computer**: close other programs, stop builds, plug a laptop in, turn power saving
   off, and run one game at a time.

## Quick comparison

`scripts/bench-window.sh` runs the game in a hidden window on Berlin-Spandau with traffic,
passengers and timetable, always with the same settings and random seed. This runs both versions
three times and swaps the order each time, so that a computer that warms up does not favour one:

```bash
export OMSI_ROOT="/path/to/OMSI 2" OMSI_FIXED_SCALE=1
base=/tmp/target-base/release/openomsi
branch=/tmp/target-branch/release/openomsi
out=/tmp/bench; mkdir -p "$out"

run() { OMSI_CACHE_DIR="$out/cache-$1" scripts/bench-window.sh "$2" "$out/$1-natural-$3" plain 75; }

run base "$base" warmup; run branch "$branch" warmup
rm "$out"/*-warmup.json

run base "$base" 1;     run branch "$branch" 1
run branch "$branch" 2; run base "$base" 2
run base "$base" 3;     run branch "$branch" 3
```

- The script gives each run an empty home folder. `OMSI_CACHE_DIR` keeps the compiled shaders and
  textures between runs; the warm-up runs fill it and are not counted.
- For Enhanced graphics, put `enhanced` in the place of `plain` and use another `out` folder.
- For other weather, add `--weather "Weather/Schmuddelwetter.owt"` after `75`.

Then compare, first each pair, then the averages:

```bash
for n in 1 2 3; do
  python3 scripts/compare-performance.py "$out/base-natural-$n.json" "$out/branch-natural-$n.json"
done
python3 scripts/bench-matrix.py "$out" base=- branch=- --scenarios natural --report-only
```

### Is the comparison valid?

Throw the runs away and start again if one of these is not true:

- `compare-performance.py` gives no "Comparison warnings".
- `grep "scene drawn at" "$out"/*.log` shows the same size in every run.
- The first line of each log names the build you meant to test.
- Two runs of the *same* version are close together. If they differ more than the two versions do,
  something else is using the computer.

### Read the result

| Figure | Meaning |
| --- | --- |
| `average_fps` | Overall speed |
| `p50_ms` | A normal frame |
| `p99_ms`, `worst_frame_ms` | Stutter: the slowest 1 % of frames, and the slowest one |
| `main_thread_cpu_ms_per_frame` | The processor's work in the frame's own thread; steadier than FPS |
| `stage_average_ms` | Time per part of the frame. `a.b` is a part of `a`: do not add them up |

- **Not slower in most pairs:** done. Report it.
- **Slower in at least two of three pairs:** run six more pairs. Slower again in most of them is a
  real loss, even at 0.5 %.
- Give the difference in milliseconds as well as in per cent. Going from 1000 to 900 FPS costs
  0.11 ms, from 60 to 54 FPS costs 1.85 ms.
- Report every valid run. Never pick the best one, and never call a loss "noise" without the extra
  pairs.

## Find the cause of a loss

1. In the comparison, look at the stages with the largest `Delta ms`.
2. If no processor stage grew, the graphics card is the limit: run both again with
   `OMSI_GPU_TIMERS=1` and compare `gpu_pass_ms` in the JSON files. Do not use the FPS of these
   runs, since the timers cost time themselves.
3. For stutter, `stages_by_frame_time` in the JSON sets the slowest 5 % of frames against the
   fastest half: the stage that grows there is the cause.
4. Usual causes: memory allocated in every frame, work repeated although nothing changed, a search
   through a whole list, a file read or a lock on the drawing thread, more draw calls, a texture
   uploaded again and again.
5. Change one thing, then measure again with the same steps. Drop an "optimisation" that shows no
   gain.

## Compare an option

`bench-window.sh` writes its own settings, so start the game directly to test a setting. Make two
settings folders whose `settings.cfg` differ only in that option, and use the same program for both:

```
version=8
min_fps=0
vsync=0
windy_trees=0
volume=0
```

```bash
OMSI_USER_DIR=/tmp/bench/option-off OMSI_FIXED_SCALE=1 OMSI_SEED=1 OMSI_HIDDEN_WINDOW=1 \
OMSI_NO_UPDATE=1 OMSI_MAX_FPS=1000 OMSI_PROFILE=1 OMSI_PROFILE_JSON=/tmp/bench/off-1.json \
  "$branch" --root "$OMSI_ROOT" --no-menu --map maps/Berlin-Spandau/global.cfg \
  --bus Vehicles/MAN_NL_NG/MAN_EN92_main.bus --autostart --view driver --traffic 30 \
  --passengers --schedule --time 08:00 --size 1280x720 --exit-after 75
```

Warm up, swap the order and read the result as above. The place must show the feature: test rain
in the rain, and street lamps at night.

### Windows without a Unix shell

The same direct start works in PowerShell, for two versions as well as for an option. Give each
version its own `OMSI_USER_DIR` with the same `settings.cfg`:

```powershell
$env:OMSI_USER_DIR = "C:\bench\base"; $env:OMSI_FIXED_SCALE = "1"; $env:OMSI_SEED = "1"
$env:OMSI_HIDDEN_WINDOW = "1"; $env:OMSI_NO_UPDATE = "1"; $env:OMSI_MAX_FPS = "1000"
$env:OMSI_PROFILE = "1"; $env:OMSI_PROFILE_JSON = "C:\bench\base-natural-1.json"
.\openomsi.exe --root "C:\path\to\OMSI 2" --no-menu --map maps/Berlin-Spandau/global.cfg `
  --bus Vehicles/MAN_NL_NG/MAN_EN92_main.bus --autostart --view driver --traffic 30 `
  --passengers --schedule --time 08:00 --size 1280x720 --exit-after 75 | Out-Default
```

## Memory

- **After 2 minutes** (the figure in the pull request's table): use `--exit-after 150` and read the
  game's memory at 120 s. Windows: Task Manager, *Memory* column. macOS: Activity Monitor. Linux:
  `RssAnon` in `/proc/<pid>/status`.
- **Video memory:** with `OMSI_PROFILE=1` the log has the graphics memory by kind every ten seconds.
- **Leaks:** one figure does not show a leak. Note the memory at 2, 5 and 10 minutes, then change the
  bus, change the map, and go back to the menu. It must stop growing, and come back down after
  a change.
- If your branch uses more, find out what holds it. Do not report it as normal variation.

## On a phone

```bash
BENCH_ENV="OMSI_FIXED_SCALE=1" BENCH_COOL=120 scripts/bench-mobile.sh android /tmp/bench/base-1
```

Use `ios` for an iPhone or iPad. The app and the OMSI 2 content must be on the device already. A
phone slows down as it heats up, so let it cool before each run; the comparison warns when two runs
began at a different temperature.

## Report it

Fill in the *Performance* table of the pull request:

- Same machine and scene for all three columns: your branch, the current release and 0.2.30. The two
  releases come from the [Releases](https://github.com/openOMSI-org/openOMSI/releases) page.
- Give the averages and the number of runs, then the processor, graphics card, memory, system, map,
  bus, graphics mode and picture size.
- For a fix or a refactor, a line is enough: "Vanilla, 3 pairs: 142.1 → 142.6 FPS, p99 9.8 → 9.7 ms".
- Say what you did not measure.
- Never commit result files, logs or pictures, and remove personal paths from what you paste.

Then clean up: `git worktree remove ../openomsi-base` and delete the target folders.

See also [Refactor checks](REFACTOR_CHECKS.md) (does the picture or sound change?) and
[Environment variables](DEBUG_FLAGS.md) (every `OMSI_*` switch).
