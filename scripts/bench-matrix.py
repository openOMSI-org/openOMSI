#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import os
import statistics
import subprocess
import sys
from pathlib import Path

USAGE = """Measure several openOMSI builds in several scenes and print one table.

    python3 scripts/bench-matrix.py OUT_DIR LABEL=BINARY [LABEL=BINARY ...]
        [--scenarios clear,rain,snow,night] [--runs 2] [--seconds 75] [--report-only | --pr-table]

Every run goes through scripts/bench-window.sh (Berlin-Spandau, still camera, sound off,
the same seed), so the original OMSI 2 install is needed ($OMSI_ROOT). Each run's summary
is OUT_DIR/<label>-<scenario>-<run>.json; --report-only prints the table from them again, and
--pr-table the one for the pull request, with the first scenario's runs and the tiles from the
"fly" runs. Each build has a cache folder of its own, which a first run that does not count fills
(<label>-<scenario>-warmup.json).
The first LABEL is the reference the others are compared with. Compare builds of one
machine only, and close everything else while it runs."""

SCENARIOS = {
    "clear": ["--weather", "Weather/#CAVOK.owt"],
    "rain": ["--weather", "Weather/Schmuddelwetter.owt"],
    "snow": ["--weather", "Weather/Starker Schneefall.owt"],
    "night": ["--weather", "Weather/#CAVOK.owt"],
    "natural": [],
    "fly": [],
}
TIMES = {"night": "22:00"}


def run(script: Path, binary: str, out: Path, scenario: str, seconds: int, cache: Path) -> None:
    env = dict(os.environ, BENCH_STILL="0" if scenario == "fly" else "1", BENCH_FLY="1" if scenario == "fly" else "0", BENCH_TIME=TIMES.get(scenario, "08:00"))
    env["OMSI_CACHE_DIR"] = str(cache.resolve())
    out.with_suffix(".json").unlink(missing_ok=True)
    cmd = [str(script), binary, str(out), "plain", str(seconds), *SCENARIOS[scenario]]
    subprocess.run(cmd, env=env, check=False, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def summary(path: Path) -> dict | None:
    try:
        return json.loads(path.read_text())["summary"]
    except (OSError, ValueError, KeyError):
        return None


def mean(values: list[float]) -> float:
    return statistics.fmean(values) if values else float("nan")


def collect(out_dir: Path, label: str, scenario: str) -> list[dict]:
    """The counted runs: the warm-up is not one."""
    found = [summary(p) for p in sorted(out_dir.glob(f"{label}-{scenario}-*.json")) if not p.stem.endswith("-warmup")]
    return [s for s in found if s]


def dig(value: object, *path: str) -> float | None:
    for key in path:
        value = value.get(key) if isinstance(value, dict) else None
    return value if isinstance(value, (int, float)) else None


def empty_cache(run: dict) -> bool:
    """Most textures had to be compressed: a first start, whatever the file is called."""
    return (dig(run, "load", "texture_cache_misses") or 0) > (dig(run, "load", "texture_cache_hits") or 0)


def pr_table(out_dir: Path, labels: list[str], scenario: str) -> None:
    runs = {label: collect(out_dir, label, scenario) for label in labels}
    flights = {label: collect(out_dir, label, "fly") for label in labels}
    starts = {label: runs[label] + [s for s in [summary(out_dir / f"{label}-{scenario}-warmup.json")] if s] for label in labels}
    first = {label: [s for s in starts[label] if empty_cache(s)] for label in labels}
    later = {label: [s for s in runs[label] if not empty_cache(s)] for label in labels}

    def cell(rows: list[dict], *paths: tuple[str, ...], digits: int = 1, pick=mean) -> str:
        values = [[v for r in rows if (v := dig(r, *path)) is not None] for path in paths]
        if not rows:
            return "not measured"
        return " / ".join(f"{pick(v):.{digits}f}" if v else "?" for v in values) if any(values) else "not reported"

    def change(rows: list[dict], kind: str) -> str:
        pairs = [(dig(r, "memory", kind, "after_warmup"), dig(r, "memory", kind, "end")) for r in rows]
        known = [b - a for a, b in pairs if a is not None and b is not None]
        return f"{mean(known):+.0f}" if known else "not reported" if rows else "not measured"

    over = [("frames_over_50_ms",), ("frames_over_100_ms",), ("frames_over_250_ms",)]
    table = {
        "Average FPS": lambda b: cell(runs[b], ("average_fps",)),
        "Slowest 1 % of frames (p99, ms)": lambda b: cell(runs[b], ("p99_ms",)),
        "Slowest 0.1 % of frames (p99.9, ms)": lambda b: cell(runs[b], ("p99_9_ms",)),
        "Frames over 50 / 100 / 250 ms": lambda b: cell(runs[b], *over),
        "Highest RAM (MB)": lambda b: cell(runs[b], ("memory", "ram_mb", "peak"), digits=0, pick=max),
        "Highest video memory (MB)": lambda b: cell(runs[b], ("memory", "video_mb", "peak"), digits=0, pick=max),
        "RAM, change from 15 s to the end (MB)": lambda b: change(runs[b], "ram_mb"),
        "Video memory, change from 15 s to the end (MB)": lambda b: change(runs[b], "video_mb"),
        "First start, empty cache (s)": lambda b: cell(first[b], ("load", "start_to_play_s")),
        "Later starts (s)": lambda b: cell(later[b], ("load", "start_to_play_s")),
        "New tile ready after, median / worst (s)": lambda b: cell(flights[b], ("tiles", "p50_s"), ("tiles", "worst_s"), digits=2),
        "Flight: frames over 50 / 100 / 250 ms": lambda b: cell(flights[b], *over),
    }
    print("| | " + " | ".join(labels) + " |")
    print("|---" * (len(labels) + 1) + "|")
    for name, value in table.items():
        print(f"| {name} | " + " | ".join(value(b) for b in labels) + " |")
    print()
    print("Machine, map and settings: " + setup(out_dir, labels, scenario))
    print("Runs: " + ", ".join(f"{b} {len(runs[b])} (flight {len(flights[b])})" for b in labels))


def setup(out_dir: Path, labels: list[str], scenario: str) -> str:
    seen = []
    for path in (p for b in labels for p in sorted(out_dir.glob(f"{b}-{scenario}-*.json"))):
        try:
            v = json.loads(path.read_text())
        except (OSError, ValueError):
            continue
        r = v.get("run", {})
        size = "x".join(str(n) for n in r.get("scene", []))
        text = f"{v.get('adapter')}, {v.get('os')} {v.get('architecture')}, {r.get('map')}, {r.get('bus')}, {r.get('graphics')}, {size}"
        if text not in seen:
            seen.append(text)
    if len(seen) > 1:
        print("warning: the runs were not made with the same machine or settings", file=sys.stderr)
    return "; ".join(seen)


def report(out_dir: Path, labels: list[str], scenarios: list[str]) -> None:
    print("| scene | build | runs | fps | p50 ms | p95 ms | p99 ms | main thread ms | most changed stages (ms/frame vs first build) |")
    print("| --- | --- | --- | --- | --- | --- | --- | --- | --- |")
    for scenario in scenarios:
        base_stages: dict[str, float] = {}
        for i, label in enumerate(labels):
            runs = collect(out_dir, label, scenario)
            if not runs:
                print(f"| {scenario} | {label} | 0 | - | - | - | - | - | |")
                continue
            stages: dict[str, float] = {}
            for name in {k for r in runs for k in r.get("stage_average_ms", {})}:
                stages[name] = mean([r.get("stage_average_ms", {}).get(name, 0.0) for r in runs])
            if i == 0:
                base_stages = stages
                changed = ""
            else:
                deltas = sorted(((stages.get(k, 0.0) - base_stages.get(k, 0.0), k) for k in set(stages) | set(base_stages)), key=lambda d: -abs(d[0]))
                changed = ", ".join(f"{k} {d:+.2f}" for d, k in deltas[:4] if abs(d) >= 0.05)
            cells = [mean([r.get(m, float("nan")) for r in runs]) for m in ("average_fps", "p50_ms", "p95_ms", "p99_ms", "main_thread_cpu_ms_per_frame")]
            print(f"| {scenario} | {label} | {len(runs)} | {cells[0]:.1f} | {cells[1]:.1f} | {cells[2]:.1f} | {cells[3]:.1f} | {cells[4]:.2f} | {changed} |")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(usage=USAGE)
    parser.add_argument("out_dir", type=Path)
    parser.add_argument("builds", nargs="+")
    parser.add_argument("--scenarios", default="clear,rain,snow,night")
    parser.add_argument("--runs", type=int, default=2)
    parser.add_argument("--seconds", type=int, default=75)
    parser.add_argument("--report-only", action="store_true")
    parser.add_argument("--pr-table", action="store_true")
    args = parser.parse_args(argv)
    builds = [b.split("=", 1) for b in args.builds]
    if any(len(b) != 2 for b in builds):
        parser.error("each build is LABEL=BINARY")
    scenarios = args.scenarios.split(",")
    unknown = [s for s in scenarios if s not in SCENARIOS]
    if unknown:
        parser.error(f"unknown scenario {unknown[0]} (known: {', '.join(SCENARIOS)})")
    args.out_dir.mkdir(parents=True, exist_ok=True)
    script = Path(__file__).resolve().parent / "bench-window.sh"
    if args.pr_table:
        pr_table(args.out_dir, [label for label, _ in builds], scenarios[0])
        return 0
    if not args.report_only:
        for n in ["warmup", *range(1, args.runs + 1)]:
            for scenario in scenarios:
                for label, binary in builds:
                    out = args.out_dir / f"{label}-{scenario}-{n}"
                    print(f"run {n}/{args.runs}: {label} {scenario}", file=sys.stderr, flush=True)
                    run(script, binary, out, scenario, args.seconds, args.out_dir / f"cache-{label}")
    report(args.out_dir, [label for label, _ in builds], scenarios)
    return 0


if __name__ == "__main__":
    sys.exit(main())
