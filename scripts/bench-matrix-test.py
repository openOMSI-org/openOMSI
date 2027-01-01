#!/usr/bin/env python3
"""The pull request's table of scripts/bench-matrix.py on made-up runs: python3 scripts/bench-matrix-test.py"""

import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("bench_matrix", Path(__file__).with_name("bench-matrix.py"))
matrix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(matrix)


def run(fps, load=None, old=False, cached=True):
    s = {"average_fps": fps, "p99_ms": 12.0, "frames_over_50_ms": 2, "frames_over_100_ms": 1}
    if not old:
        s |= {
            "p99_9_ms": 30.0, "frames_over_250_ms": 0, "load": {"start_to_play_s": load, "texture_cache_hits": 600 if cached else 80, "texture_cache_misses": 2 if cached else 590},
            "memory": {k: {"peak": 900 + fps, "after_warmup": 800.0, "end": 850.0} for k in ("ram_mb", "video_mb")},
            "tiles": {"p50_s": 0.5, "worst_s": 2.25},
        }
    return {"adapter": "card", "os": "linux", "architecture": "x86_64", "run": {"map": "m", "bus": "b", "graphics": "vanilla", "scene": [1280, 720]}, "summary": s}


class PrTable(unittest.TestCase):
    def test_averages_old_versions_and_missing_runs(self):
        with tempfile.TemporaryDirectory() as d:
            files = {"branch-natural-warmup": run(10, 40.0, cached=False), "branch-natural-1": run(100, 20.0), "branch-natural-2": run(120, 22.0),
                     "branch-fly-1": run(60, 20.0), "0.2.30-natural-1": run(80, old=True),
                     "nocache-natural-1": run(90, 41.0, cached=False)}
            for name, value in files.items():
                (Path(d) / f"{name}.json").write_text(json.dumps(value))
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                matrix.main([d, "branch=-", "0.2.30=-", "nocache=-", "--scenarios", "natural", "--pr-table"])
        rows = dict(line.strip("| ").split(" | ", 1) for line in out.getvalue().splitlines() if line.startswith("| A") or " | " in line[3:] and line.startswith("| "))
        self.assertEqual(rows["Average FPS"], "110.0 | 80.0 | 90.0")
        self.assertEqual(rows["Frames over 50 / 100 / 250 ms"], "2.0 / 1.0 / 0.0 | 2.0 / 1.0 / ? | 2.0 / 1.0 / 0.0")
        self.assertEqual(rows["Highest RAM (MB)"], "1020 | not reported | 990")
        self.assertEqual(rows["RAM, change from 15 s to the end (MB)"], "+50 | not reported | +50")
        self.assertEqual(rows["First start, empty cache (s)"], "40.0 | not measured | 41.0")
        self.assertEqual(rows["Later starts (s)"], "21.0 | not reported | not measured")
        self.assertEqual(rows["New tile ready after, median / worst (s)"], "0.50 / 2.25 | not measured | not measured")
        self.assertIn("card, linux x86_64, m, b, vanilla, 1280x720", out.getvalue())


if __name__ == "__main__":
    unittest.main()
