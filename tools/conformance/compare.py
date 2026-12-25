#!/usr/bin/env python3
"""Compare the manoeuvres recorded in the original OMSI 2 with openOMSI's (docs/CONFORMANCE.md).

    compare.py <original folder> <openomsi folder>

Both folders hold <bus>/<manoeuvre>.csv, or <manoeuvre>-1.csv, -2.csv... for one played several
times, whose median counts. A manoeuvre one side lacks is shown as "-".
"""

import argparse
import csv
import math
import statistics
from pathlib import Path

# The pedal a manoeuvre is measured under: anything less is another manoeuvre.
FULL = 0.95
# Wheel angles further apart than this draw circles that cannot be compared.
SAME_ANGLE = 1.03


def load(path):
    """The rows of a trace as dicts of floats; an empty cell (a variable the bus lacks) is None."""
    with open(path, newline="") as f:
        return [{k: float(v) if v else None for k, v in row.items()} for row in csv.DictReader(f)]


def crossing(rows, kmh, start=0, falling=False):
    """(index of the first row past `kmh`, time of the crossing between two rows), or None."""
    for i in range(max(start, 1), len(rows)):
        a, b = rows[i - 1], rows[i]
        if falling:
            hit = a["speed_kmh"] > kmh >= b["speed_kmh"]
        else:
            hit = a["speed_kmh"] < kmh <= b["speed_kmh"]
        if hit:
            part = (kmh - a["speed_kmh"]) / (b["speed_kmh"] - a["speed_kmh"])
            return i, a["t"] + part * (b["t"] - a["t"])
    return None


def between(rows, start, end):
    """The rows between two crossings."""
    return rows[start[0] : end[0]]


def distance(rows, t0, t1):
    """Metres driven from t0 to t1, from the speed (trapezoids, cut at both ends)."""
    total = 0.0
    for a, b in zip(rows, rows[1:]):
        lo, hi = max(a["t"], t0), min(b["t"], t1)
        if hi <= lo:
            continue
        slope = (b["speed_kmh"] - a["speed_kmh"]) / (b["t"] - a["t"])
        middle = a["speed_kmh"] + slope * ((lo + hi) / 2 - a["t"])
        total += middle / 3.6 * (hi - lo)
    return total


def pedal_note(rows, pedal):
    values = [r[pedal] for r in rows if r[pedal] is not None]
    if values and min(values) < FULL:
        return f"{pedal} down to {min(values):.2f}"
    return None


def accelerate(rows):
    start = crossing(rows, 1.0)
    end = start and crossing(rows, 50.0, start[0])
    if not end:
        return None, "50 km/h not reached from standstill"
    return end[1] - start[1], pedal_note(between(rows, start, end), "throttle")


def brake(rows):
    start = crossing(rows, 50.0, falling=True)
    end = start and crossing(rows, 1.0, start[0], falling=True)
    if not end:
        return None, "no stop from 50 km/h"
    return distance(rows, start[1], end[1]), pedal_note(between(rows, start, end), "brake")


def coast(rows):
    start = crossing(rows, 50.0, falling=True)
    end = start and crossing(rows, 30.0, start[0], falling=True)
    if not end:
        return None, "30 km/h not reached from 50"
    pressed = max(r[p] or 0.0 for r in between(rows, start, end) for p in ("throttle", "brake"))
    return end[1] - start[1], f"pedal at {pressed:.2f}" if pressed > 1 - FULL else None


def steady_bend(rows):
    """The rows with the wheel within 2 % of its furthest and the bus rolling."""
    furthest = max((abs(r["steering_deg"] or 0.0) for r in rows), default=0.0)
    if furthest < 1.0:
        return []
    return [
        r
        for r in rows
        if abs(r["steering_deg"] or 0.0) >= 0.98 * furthest and r["speed_kmh"] > 5.0
    ]


def wheel_angle(rows):
    """The mean angle over the steady bend."""
    bend = steady_bend(rows)
    return sum(abs(r["steering_deg"]) for r in bend) / len(bend)


def turn(rows):
    bend = steady_bend(rows)
    metres = turned = 0.0
    for a, b in zip(bend, bend[1:]):
        dt = b["t"] - a["t"]
        if dt > 0.5:  # the wheel was let go in between
            continue
        metres += (a["speed_kmh"] + b["speed_kmh"]) / 7.2 * dt
        turned += (b["heading"] - a["heading"] + 540.0) % 360.0 - 180.0
    if abs(turned) < 90.0:
        return None, "less than a quarter turn at a steady wheel"
    speed = sum(r["speed_kmh"] for r in bend) / len(bend)
    return metres / math.radians(abs(turned)), f"wheels at {wheel_angle(rows):.1f} deg, {speed:.1f} km/h"


MANOEUVRES = {
    "accelerate": ("time 1-50 km/h (s)", accelerate),
    "brake": ("braking distance 50-1 km/h (m)", brake),
    "coast": ("coast-down 50-30 km/h (s)", coast),
    "turn": ("turn radius (m)", turn),
}


def recordings(folder, bus, manoeuvre):
    """(name, rows) of each recording of a manoeuvre."""
    paths = sorted((folder / bus).glob("*.csv"))
    return [(p.stem, load(p)) for p in paths if p.stem.split("-")[0] == manoeuvre]


def measure(folder, bus, manoeuvre):
    """The median over the recordings (None without any), and what there is to say of them."""
    values, notes = [], []
    for name, rows in recordings(folder, bus, manoeuvre):
        value, note = MANOEUVRES[manoeuvre][1](rows)
        if value is not None:
            values.append(value)
        if note:
            notes.append(f"{name}: {note}")
    median = statistics.median(values) if values else None
    if len(values) > 1:
        low, high = min(values), max(values)
        spread = (high - low) / median * 100
        notes.append(
            f"{manoeuvre}: {len(values)} recordings, {low:.2f} to {high:.2f} ({spread:.1f} % of the median)"
        )
    return median, notes


def angle_note(original, ours, bus):
    """What to say when the turns of a bus, on either side, were driven at different wheel angles."""
    turns = [rows for f in (original, ours) for _, rows in recordings(f, bus, "turn")]
    angles = [wheel_angle(rows) for rows in turns if turn(rows)[0] is not None]
    if angles and max(angles) > SAME_ANGLE * min(angles):
        return f"turn: wheels at {min(angles):.1f} to {max(angles):.1f} deg, the radii are not of the same turn"
    return None


def buses(folder):
    return {p.name for p in folder.iterdir() if p.is_dir()} if folder.is_dir() else set()


def table(original, ours):
    line = "{:<22} {:<31} {:>9} {:>9} {:>8}".format
    out = [line("bus", "manoeuvre", "original", "openOMSI", "gap")]
    notes = []
    for bus in sorted(buses(original) | buses(ours)):
        for name, (label, _) in MANOEUVRES.items():
            sides = [measure(f, bus, name) for f in (original, ours)]
            a, b = (value for value, _ in sides)
            gap = "-" if a is None or b is None else f"{(b - a) / a * 100:+.1f} %"
            shown = ["-" if v is None else f"{v:.2f}" for v in (a, b)]
            out.append(line(bus, label, *shown, gap))
            for side, (_, said) in zip(("original", "openOMSI"), sides):
                notes += [f"  {bus}, {side}, {note}" for note in said]
        if note := angle_note(original, ours, bus):
            notes.append(f"  {bus}, {note}")
    if notes:
        out += ["", "Notes:", *notes]
    return "\n".join(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("original", type=Path)
    parser.add_argument("openomsi", type=Path)
    args = parser.parse_args()
    if not buses(args.original) and not buses(args.openomsi):
        parser.error("neither folder holds a <bus> folder")
    print(table(args.original, args.openomsi))
