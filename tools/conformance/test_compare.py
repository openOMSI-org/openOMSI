#!/usr/bin/env python3
"""Tests of compare.py on made-up traces: python3 tools/conformance/test_compare.py"""

import csv
import math
import tempfile
import unittest
from pathlib import Path

import compare

COLUMNS = "t speed_kmh x y heading throttle brake steering_deg gear rpm".split()


def trace(speed, seconds, dt=1 / 60, **columns):
    """A trace of `seconds`; `speed` and each column are functions of the time."""
    rows = []
    for i in range(round(seconds / dt) + 1):
        t = i * dt
        row = dict.fromkeys(COLUMNS, 0.0)
        row.update(t=t, speed_kmh=speed(t), gear=None, rpm=None)
        row.update({k: f(t) for k, f in columns.items()})
        rows.append(row)
    return rows


def record(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", newline="") as f:
        w = csv.DictWriter(f, COLUMNS)
        w.writeheader()
        w.writerows(rows)


def full(_):
    return 1.0


class CompareTests(unittest.TestCase):
    def test_time_to_50(self):
        # 1 m/s2 after two seconds standing
        rows = trace(lambda t: max(0.0, t - 2) * 3.6, 20, throttle=full)
        value, note = compare.accelerate(rows)
        self.assertAlmostEqual(value, 49 / 3.6, places=3)
        self.assertIsNone(note)

    def test_a_half_pressed_pedal_is_told(self):
        rows = trace(lambda t: t * 3.6, 20, throttle=lambda t: 0.5 if 5 < t < 6 else 1.0)
        self.assertEqual(compare.accelerate(rows)[1], "throttle down to 0.50")

    def test_50_not_reached(self):
        value, note = compare.accelerate(trace(lambda t: min(t, 40), 60, throttle=full))
        self.assertIsNone(value)
        self.assertIn("not reached", note)

    def test_braking_distance_at_two_frame_rates(self):
        # 55 km/h, then 5 m/s2 down to a stop: (v1^2 - v2^2) / 2a
        expected = ((50 / 3.6) ** 2 - (1 / 3.6) ** 2) / 10
        for dt in (1 / 60, 1 / 24):
            rows = trace(lambda t: max(0.0, 55 - max(0.0, t - 1) * 18), 6, dt, brake=full)
            self.assertAlmostEqual(compare.brake(rows)[0], expected, delta=0.01)

    def test_coast_down(self):
        rows = trace(lambda t: 55 - t, 30)
        value, note = compare.coast(rows)
        self.assertAlmostEqual(value, 20.0, places=3)
        self.assertIsNone(note)
        self.assertEqual(
            compare.coast(trace(lambda t: 55 - t, 30, brake=lambda t: 0.2))[1], "pedal at 0.20"
        )

    def test_turn_radius_either_way_round(self):
        # 5 m/s round a 10 m circle, the wheel at its lock after two seconds straight on
        for side in (1, -1):
            rows = trace(
                lambda t: 18.0,
                40,
                heading=lambda t: (side * math.degrees(max(0.0, t - 2) * 0.5)) % 360,
                steering_deg=lambda t: side * (40.0 if t >= 2 else 0.0),
            )
            self.assertAlmostEqual(compare.turn(rows)[0], 10.0, places=2)

    def test_a_straight_road_has_no_radius(self):
        self.assertIsNone(compare.turn(trace(lambda t: 18.0, 40))[0])

    def test_table(self):
        with tempfile.TemporaryDirectory() as folder:
            original, ours = Path(folder, "original"), Path(folder, "openomsi")
            for side, rate in ((original, 1.0), (ours, 1.1)):
                record(side / "BUS" / "coast.csv", trace(lambda t: 55 - t / rate, 30))
            text = compare.table(original, ours)
            row = next(l for l in text.splitlines() if "coast-down" in l)
            self.assertEqual(row.split()[-5:], ["(s)", "20.00", "22.00", "+10.0", "%"])
            alone = compare.table(Path(folder, "missing"), ours)
            row = next(l for l in alone.splitlines() if "coast-down" in l)
            self.assertEqual(row.split()[-3:], ["-", "22.00", "-"])

    def test_repeats_give_their_median_and_spread(self):
        with tempfile.TemporaryDirectory() as folder:
            for n, rate in enumerate((1.0, 1.1, 1.5), 1):
                record(Path(folder, "BUS", f"coast-{n}.csv"), trace(lambda t: 55 - t / rate, 40))
            value, notes = compare.measure(Path(folder), "BUS", "coast")
            self.assertAlmostEqual(value, 22.0, places=3)
            self.assertEqual(notes, ["coast: 3 recordings, 20.00 to 30.00 (45.5 % of the median)"])

    def test_turns_at_different_wheel_angles_are_told(self):
        def bend(angle):
            return trace(lambda t: 18.0, 40, heading=lambda t: t * 20 % 360, steering_deg=lambda t: angle)

        # (the second go of the original, then openOMSI's; a turn to the other side is the same)
        for second, ours, told in ((-40.5, 40.0, False), (30.0, 40.0, True), (40.0, 37.0, True)):
            with tempfile.TemporaryDirectory() as folder:
                original, openomsi = Path(folder, "original"), Path(folder, "openomsi")
                record(original / "BUS" / "turn-1.csv", bend(40.0))
                record(original / "BUS" / "turn-2.csv", bend(second))
                record(openomsi / "BUS" / "turn.csv", bend(ours))
                text = compare.table(original, openomsi)
                self.assertEqual("not of the same turn" in text, told, text)


if __name__ == "__main__":
    unittest.main()
