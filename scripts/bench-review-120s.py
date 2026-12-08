#!/usr/bin/env python3
"""Real-GPU A/B runs for texture recovery and renderer regression reviews.

Requires a local, legitimately installed OMSI 2 and two matching game builds.
Uses the current user's graphics settings; do not change them between runs.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
from pathlib import Path

FLAGS = (
    "OMSI_SCENE_BRANCH_MODE", "OMSI_NO_ADAPTIVE_GPU_TIMERS",
    "OMSI_NO_MIRROR_OCCLUSION", "OMSI_GPU_TIMERS", "OMSI_GPU_TIMERS_SECTIONS",
    "OMSI_GPU_TIMERS_RAW", "OMSI_PROFILE_GPU", "OMSI_BENCH",
    "OMSI_TEXTURE_MEMORY", "OMSI_VIDEO_MEMORY",
)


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
               ("t=44 key .; t=45 keydown W" if a.suite == "texture" else "t=99999 key ."))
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
            "--size", a.size, "--exit-after", "135"]
    rows = []
    reference = None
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
            print(f"{label} run {run}: 135 s including warm-up", flush=True)
            with stem.with_suffix(".log").open("wb") as log:
                subprocess.run([str(binary), *args], cwd=binary.parent, env=run_env,
                               stdout=log, stderr=subprocess.STDOUT, check=True, timeout=600)
            data = json.loads(report.read_text(encoding="utf-8"))
            s = data["summary"]
            if data.get("schema_version") != 1 or data.get("warmup_seconds") != 15:
                raise RuntimeError(f"{report}: unexpected profile format")
            if s["measured_seconds"] < 118 or s["frames"] <= 0:
                raise RuntimeError(f"{report}: incomplete 120-second measurement")
            if a.backend.lower() not in str(data["adapter"]).lower():
                raise RuntimeError(f"{report}: wrong backend: {data['adapter']}")
            context = (data["adapter"], data["os"], data["architecture"], data["run"])
            if reference is None:
                reference = context
            elif context != reference:
                raise RuntimeError(f"{report}: actual adapter or run settings differ")
            rows.append((label, run, s["measured_seconds"], s["average_fps"],
                         s["p95_ms"], s["p99_ms"], s["worst_frame_ms"]))
            # Keep the full log: memory diagnostics are not fields in profile schema 1.
            table = ["| Case | Run | Measured s | FPS | p95 ms | p99 ms | Worst ms |",
                     "|---|---:|---:|---:|---:|---:|---:|"]
            table += [f"| {name} | {n} | {sec:.1f} | {fps:.2f} | {p95:.2f} | {p99:.2f} | {worst:.2f} |"
                      for name, n, sec, fps, p95, p99, worst in rows]
            (out / "report.md").write_text("\n".join(table) + "\n", encoding="utf-8")
    print((out / "report.md").read_text(encoding="utf-8"))


if __name__ == "__main__":
    main()
