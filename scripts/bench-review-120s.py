#!/usr/bin/env python3
"""Real-GPU A/B runs for texture recovery and renderer regression reviews.

Requires a local, legitimately installed OMSI 2 and two matching game builds.
Uses the current user's graphics settings; do not change them between runs.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
from pathlib import Path

FLAGS = (
    "OMSI_SCENE_BRANCH_MODE", "OMSI_NO_ADAPTIVE_GPU_TIMERS",
    "OMSI_NO_MIRROR_OCCLUSION", "OMSI_GPU_TIMERS", "OMSI_GPU_TIMERS_SECTIONS",
    "OMSI_GPU_TIMERS_RAW", "OMSI_PROFILE_GPU", "OMSI_BENCH",
    "OMSI_TEXTURE_MEMORY", "OMSI_VIDEO_MEMORY",
)


READY = re.compile(r"map ready after ([\d.]+) s")
STATUS = re.compile(r"status: .*?GPU memory: textures (\d+) MB, meshes (\d+) MB(?:, RAM: game (\d+) MB)?")
OOM = ("Out of Memory", "ran out of memory", "device lost")


def log_memory(log: Path) -> dict:
    """The last minute's status line (the game logs one a minute) and the VRAM failures."""
    text = log.read_text(encoding="utf-8", errors="replace")
    last = None
    for m in STATUS.finditer(text):
        last = m
    return {
        "textures_mb": int(last[1]) if last else None,
        "meshes_mb": int(last[2]) if last else None,
        "ram_mb": int(last[3]) if last and last[3] else None,
        "vram_failures": sum(line.count(k) for line in text.splitlines() for k in OOM),
    }


def mean(xs):
    xs = [x for x in xs if x is not None]
    return sum(xs) / len(xs) if xs else None


def cell(x, fmt="{:.2f}"):
    return "n/a" if x is None else fmt.format(x)


def write_report(out: Path, context: dict, rows: list) -> None:
    head = [f"- {k}: {v}" for k, v in context.items()]
    head.append("- Draw calls and triangles: n/a (profile schema 1 does not record them)")
    head.append("- Memory: the game's own count in the last status line (textures, meshes) and "
                "the process RAM; not the driver's total VRAM")
    table = ["", "| Case | Build | Run | Measured s | Frames | FPS | p50 ms | p95 ms | p99 ms | Worst ms "
             "| RAM MB | Textures MB | Meshes MB | VRAM failures |",
             "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for r in rows:
        table.append(f"| {r['case']} | {r['build']} | {r['run']} | {r['seconds']:.1f} | {r['frames']} "
                     f"| {r['fps']:.2f} | {r['p50']:.2f} | {r['p95']:.2f} | {r['p99']:.2f} | {r['worst']:.2f} "
                     f"| {cell(r['ram_mb'], '{:.0f}')} | {cell(r['textures_mb'], '{:.0f}')} "
                     f"| {cell(r['meshes_mb'], '{:.0f}')} | {r['vram_failures']} |")
    cases = list(dict.fromkeys(r["case"] for r in rows))
    by = {c: [r for r in rows if r["case"] == c] for c in cases}
    base = by.get("main")
    summary = ["", "Mean of the runs (delta against main; negative frame time is faster):", "",
               "| Case | Runs | FPS | dFPS | p50 ms | p99 ms | dp99 | Worst ms | RAM MB | Textures MB |",
               "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for c in cases:
        rs = by[c]
        fps, p50, p99 = (mean([r[k] for r in rs]) for k in ("fps", "p50", "p99"))
        delta = lambda v, k: (None if not base or c == "main"
                              else (v / mean([r[k] for r in base]) - 1) * 100)
        summary.append(f"| {c} | {len(rs)} | {fps:.2f} | {cell(delta(fps, 'fps'), '{:+.1f}%')} | {p50:.2f} "
                       f"| {p99:.2f} | {cell(delta(p99, 'p99'), '{:+.1f}%')} | {mean([r['worst'] for r in rs]):.2f} "
                       f"| {cell(mean([r['ram_mb'] for r in rs]), '{:.0f}')} "
                       f"| {cell(mean([r['textures_mb'] for r in rs]), '{:.0f}')} |")
    (out / "report.md").write_text("\n".join(head + table + summary) + "\n", encoding="utf-8")
    (out / "results.json").write_text(json.dumps({"context": context, "runs": rows}, indent=2),
                                      encoding="utf-8")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--suite", choices=("texture", "renderer"), required=True)
    p.add_argument("--root", type=Path, required=True)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--candidate", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--backend", choices=("vulkan", "dx12", "metal", "gl"), required=True)
    p.add_argument("--graphics", choices=("vanilla", "vanilla_plus", "enhanced"), default="enhanced")
    p.add_argument("--size", default="1280x720")
    p.add_argument("--map", default="maps/Berlin-Spandau/global.cfg")
    p.add_argument("--bus", default="Vehicles/MAN_NL_NG/MAN_EN92_main.bus")
    p.add_argument("--entry", type=int, default=0)
    p.add_argument("--view", choices=("driver", "outside"), default="driver")
    p.add_argument("--weather", default="Weather/#CAVOK.owt")
    p.add_argument("--time", default="08:00")
    p.add_argument("--texture-mb", type=int, default=512)
    p.add_argument("--video-mb", type=int)
    p.add_argument("--runs", type=int, default=2)
    p.add_argument("--load-seconds", type=float, default=120,
                   help="first guess of the map's loading time; later runs use the measured one")
    p.add_argument("--gpu-timers", action="store_true")
    p.add_argument("--input", help="Override the deterministic scripted input; use the same route in both builds")
    a = p.parse_args()
    if a.runs < 1 or a.texture_mb < 1 or (a.video_mb is not None and a.video_mb < 1):
        p.error("runs and memory limits must be positive")
    root, base, candidate, out = (x.resolve() for x in (a.root, a.base, a.candidate, a.out))
    for path in (root / a.map, root / a.bus, root / a.weather, base, candidate):
        if not path.is_file():
            p.error(f"missing file: {path}")
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        p.error("use a new empty output directory")
    env = os.environ.copy()
    for key in FLAGS:
        env.pop(key, None)
    env.update(OMSI_BACKEND=a.backend, OMSI_GRAPHICS=a.graphics, OMSI_SEED="1",
               OMSI_HIDDEN_WINDOW="1", OMSI_NO_UPDATE="1", OMSI_MAX_FPS="1000",
               OMSI_PROFILE="1", OMSI_INPUT=a.input or
               ("t=44 key .; t=45 keydown W; t=48.5 keyup W; t=48.5 keydown S" if a.suite == "texture" else "t=99999 key ."))
    if a.gpu_timers:
        env.update(OMSI_GPU_TIMERS="1", OMSI_GPU_TIMERS_SECTIONS="1")
    if a.suite == "texture":
        env["OMSI_TEXTURE_MEMORY"] = str(a.texture_mb)
        if a.video_mb is not None:
            env["OMSI_VIDEO_MEMORY"] = str(a.video_mb)
        cases = [("main", base, {}), ("candidate", candidate, {})]
    else:
        cases = [
            ("main", base, {}),
            ("optimized", candidate, {"OMSI_SCENE_BRANCH_MODE": "optimized"}),
            ("conservative", candidate, {"OMSI_SCENE_BRANCH_MODE": "conservative"}),
            ("no-adaptive", candidate, {"OMSI_SCENE_BRANCH_MODE": "optimized",
                                      "OMSI_NO_ADAPTIVE_GPU_TIMERS": "1"}),
            ("no-queries", candidate, {"OMSI_SCENE_BRANCH_MODE": "optimized",
                                     "OMSI_NO_MIRROR_OCCLUSION": "1"}),
        ]
    if a.gpu_timers and a.suite == "renderer":
        # Explicit profiling overrides the automatic timer toggle; don't mislabel this comparison.
        cases = [case for case in cases if case[0] != "no-adaptive"]
    args = ["--root", str(root), "--no-menu", "--map", a.map, "--bus", a.bus,
            "--entry", str(a.entry), "--autostart", "--view", a.view, "--traffic", "30",
            "--passengers", "--schedule", "--time", a.time, "--weather", a.weather,
            "--size", a.size]
    rows = []
    reference = None
    context = {}
    # --exit-after counts from the start of the process, loading included: each build's run
    # lasts its measured loading time + the 15 s warm-up + 120 s, and is repeated if short.
    loading = {label: a.load_seconds for label, _, _ in cases}
    for run in range(1, a.runs + 1):
        for label, binary, overrides in (cases if run % 2 else list(reversed(cases))):
            stem = out / f"{label}-{run}"
            report = stem.with_suffix(".json")
            run_env = dict(env, **overrides, OMSI_PROFILE_JSON=str(report))
            # Record requested settings separately from the game's actual adapter/settings.
            stem.with_suffix(".meta.json").write_text(json.dumps({
                "binary": str(binary), "args": args, "environment": {
                    k: v for k, v in run_env.items() if k.startswith("OMSI_")
                }
            }, indent=2), encoding="utf-8")
            for attempt in range(3):
                exit_after = loading[label] + 15 + 120 + 10
                print(f"{label} run {run}: {exit_after:.0f} s ({loading[label]:.0f} s loading, "
                      "15 s warm-up, 120 s measured)", flush=True)
                report.unlink(missing_ok=True)
                with stem.with_suffix(".log").open("wb") as log:
                    subprocess.run([str(binary), *args, "--exit-after", f"{exit_after:.0f}"],
                                   cwd=binary.parent, env=run_env, stdout=log,
                                   stderr=subprocess.STDOUT, check=True, timeout=exit_after + 300)
                ready = READY.search(stem.with_suffix(".log").read_text(encoding="utf-8", errors="replace"))
                if not ready:
                    raise RuntimeError(f"{stem.with_suffix('.log')}: the map did not finish loading")
                loading[label] = float(ready[1])
                data = json.loads(report.read_text(encoding="utf-8"))
                s = data["summary"]
                if s["measured_seconds"] >= 120 and s["frames"] > 0:
                    break
                print(f"  measured {s['measured_seconds']:.1f} s only: again", flush=True)
            else:
                raise RuntimeError(f"{report}: no 120-second measurement in three attempts")
            if data.get("schema_version") != 1 or data.get("warmup_seconds") != 15:
                raise RuntimeError(f"{report}: unexpected profile format")
            if a.backend.lower() not in str(data["adapter"]).lower():
                raise RuntimeError(f"{report}: wrong backend: {data['adapter']}")
            # (run.seconds is each run's own --exit-after)
            settings = {k: v for k, v in data["run"].items() if k != "seconds"}
            identity = (data["adapter"], data["os"], data["architecture"], settings)
            if reference is None:
                reference = identity
            elif identity != reference:
                raise RuntimeError(f"{report}: actual adapter or run settings differ")
            if not context:
                run_info = data["run"]
                context = {
                    "GPU (backend)": data["adapter"], "OS": f"{data['os']} {data['architecture']}",
                    "Suite": a.suite, "Graphics": run_info.get("graphics"),
                    "Window / scene": f"{run_info.get('window')} / {run_info.get('scene')}",
                    "MSAA / SSAO / shadows": f"{run_info.get('msaa')} / {run_info.get('ssao')} / "
                                             f"{run_info.get('shadow_size')}",
                    "Mirrors / reflections": f"{run_info.get('mirrors')} / {run_info.get('reflections')}",
                    "Map / bus": f"{a.map} / {a.bus}",
                    "Texture / video budget MB": f"{a.texture_mb if a.suite == 'texture' else 'settings'}"
                                                 f" / {a.video_mb if a.video_mb else 'settings'}",
                    "Warm-up / measured": "15 s / 120 s",
                }
            rows.append(dict(
                case=label, run=run, build=f"{data.get('version')} {data.get('build')}",
                seconds=s["measured_seconds"], frames=s["frames"], fps=s["average_fps"],
                p50=s["p50_ms"], p95=s["p95_ms"], p99=s["p99_ms"], worst=s["worst_frame_ms"],
                **log_memory(stem.with_suffix(".log"))))
            write_report(out, context, rows)
    print((out / "report.md").read_text(encoding="utf-8"))


if __name__ == "__main__":
    main()
