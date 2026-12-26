#!/usr/bin/env python3
"""scripts/traffic-gate.py on made-up runs: python3 scripts/traffic-gate-test.py"""

import csv
import importlib.util
import random
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("traffic_gate", Path(__file__).with_name("traffic-gate.py"))
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)

USUAL = {"km/min": 20, "stood>30s": 5, "stood>60s": 2, "in cycles": 1, "emerg.brakes": 30, "gave up": 4, "overlaps": 0, "red runs": 0}


class Gate(unittest.TestCase):
    def failures(self, change=lambda scene, seed, row: None):
        """The gate's verdict on 5 scenes of 8 seeds with noise, the new build's rows changed."""
        rng = random.Random(1)
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "runs.csv"
            with open(path, "w", newline="") as f:
                w = csv.DictWriter(f, ["scene", "seed", "side", *USUAL])
                w.writeheader()
                for scene in range(5):
                    for seed in range(8):
                        for side in ("base", "new"):
                            row = {k: v * rng.uniform(0.7, 1.3) for k, v in USUAL.items()}
                            if side == "new":
                                change(scene, seed, row)
                            w.writerow({"scene": scene, "seed": seed, "side": side, **row})
            return gate.failures(path)

    def test_the_same_traffic_passes(self):
        self.assertEqual(self.failures(), [])

    def test_better_traffic_passes(self):
        self.assertEqual(self.failures(lambda scene, seed, row: row.update({"gave up": 0, "km/min": 40})), [])

    def test_more_cars_giving_up_fails(self):
        bad = self.failures(lambda scene, seed, row: row.update({"gave up": row["gave up"] * 1.5}))
        self.assertEqual([b.split(":")[0] for b in bad], ["gave up"])

    def test_sure_but_small_passes(self):
        self.assertEqual(self.failures(lambda scene, seed, row: row.update({"gave up": 4.2})), [])

    def test_one_overlap_passes_and_one_a_run_fails(self):
        self.assertEqual(self.failures(lambda scene, seed, row: row.update({"overlaps": int(scene == seed == 0)})), [])
        self.assertEqual(self.failures(lambda scene, seed, row: row.update({"overlaps": 1})), ["overlaps: 0.00 -> 1.00"])

    def test_no_cars_fails(self):
        bad = self.failures(lambda scene, seed, row: row.update(dict.fromkeys(USUAL, 0)))
        self.assertEqual([b.split(":")[0] for b in bad], ["km/min"])

    def test_a_run_without_a_summary_fails(self):
        def crash(scene, seed, row):
            if scene == seed == 3:
                row.update(dict.fromkeys(USUAL, ""))

        self.assertEqual(self.failures(crash), ["3 seed 3: the new build's run has no summary (see its log)"])


if __name__ == "__main__":
    unittest.main()
