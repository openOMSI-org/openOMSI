#!/usr/bin/env python3
"""Is a build's AI traffic clearly worse than the last release's? Exit status 1 when it is.

Runs scripts/traffic-compare.py with the same arguments, then takes every scene and seed
together: a figure fails when the 99 % interval of its paired differences lies wholly on the
bad side and its mean is over 10 % worse. (Scene by scene at 95 %, one figure or another would
fail by chance on most runs.) A run without a summary fails too.

    python3 scripts/traffic-gate.py --base <last release's openomsi> --new <openomsi> \\
        --root <OMSI 2> --out <new folder>

Runs already in --out are reused: give every build a new folder.
"""

from __future__ import annotations

import argparse
import csv
import importlib.util
import statistics
import subprocess
import sys
from pathlib import Path

COMPARE = Path(__file__).with_name("traffic-compare.py")
spec = importlib.util.spec_from_file_location("traffic_compare", COMPARE)
compare = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compare)

# (the road driven as well: without cars every other figure is perfect)
GATED = ("km/min", "stood>30s", "stood>60s", "in cycles", "emerg.brakes", "gave up", "overlaps", "red runs")
LEVEL = 0.99
WORSE_BY = 0.10


def failures(runs: Path) -> list[str]:
    sides: dict[tuple[str, str], dict[str, dict[str, str]]] = {}
    with open(runs, newline="") as f:
        for row in csv.DictReader(f):
            sides.setdefault((row["scene"], row["seed"]), {})[row["side"]] = row
    if not sides:
        return ["no runs"]
    out = [
        f"{scene} seed {seed}: the {side} build's run has no summary (see its log)"
        for (scene, seed), pair in sides.items()
        for side in ("base", "new")
        if not all(pair.get(side, {}).get(label) for label in GATED)
    ]
    if out:
        return out
    for _, label, higher_better in compare.FIGURES:
        if label not in GATED:
            continue
        base = [float(p["base"][label]) for p in sides.values()]
        new = [float(p["new"][label]) for p in sides.values()]
        # (how much worse, whichever way the figure goes)
        worse = [b - n if higher_better else n - b for b, n in zip(base, new)]
        low, _ = compare.interval(worse, level=LEVEL)
        if low > 0 and statistics.fmean(worse) > WORSE_BY * statistics.fmean(base):
            out.append(f"{label}: {statistics.fmean(base):.2f} -> {statistics.fmean(new):.2f}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(add_help=False)
    ap.add_argument("--out")
    out = ap.parse_known_args()[0].out
    status = subprocess.run([sys.executable, str(COMPARE), *sys.argv[1:]]).returncode
    if status or not out:
        return status
    bad = failures(Path(out) / "runs.csv")
    print("\ntraffic gate: " + ("FAILED\n  " + "\n  ".join(bad) if bad else "passed"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
