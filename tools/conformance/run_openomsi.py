#!/usr/bin/env python3
"""Drive the manoeuvres of docs/CONFORMANCE.md in openOMSI, offscreen, one trace per manoeuvre.

    run_openomsi.py --game <openomsi> --root <OMSI 2 folder> --out <folder> <file.bus>...

Writes <out>/<bus>/<manoeuvre>.csv and the game's log beside each.
"""

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import compare

# Standing with the brake on until the start-up is done and the brakes have air.
READY_S = 60
FULL = "1 0"
# The speed the plugin lets go of the throttle at (MANOEUVRES in plugin/src/lib.rs).
TOP_KMH = 55


def drive(args, bus, manoeuvre, place, phases, seconds):
    """One run: brake on until READY_S, then the phases [(seconds after that, pedals)]."""
    folder = args.out / Path(bus).stem
    folder.mkdir(parents=True, exist_ok=True)
    trace = folder / f"{manoeuvre}.csv"
    trace.unlink(missing_ok=True)
    profile = "/".join(["0 0 1"] + [f"{READY_S + t:.4f} {pedals}" for t, pedals in phases])
    with tempfile.TemporaryDirectory() as home:
        env = dict(
            os.environ,
            OMSI_USER_DIR=home,
            OMSI_NO_UPDATE="1",
            OMSI_SEED="1",
            OMSI_DRIVE_PROFILE=profile,
            OMSI_DRIVE_TRACE=str(trace.resolve()),
        )
        command = [
            str(args.game.resolve()), "--root", str(args.root), "--map", args.map, "--bus", bus,
            "--spawn", place, "--autostart", "--triggers", f"parking_brake_release@{READY_S - 5}",
            "--weather", args.weather, "--date", "1992-06-01", "--time", "12:00",
            "--drive", str(READY_S + seconds),
            "--offscreen", str(Path(home, "picture.png")), "--size", "320x180",
        ]  # fmt: skip
        with open(folder / f"{manoeuvre}.log", "w") as log:
            code = subprocess.run(command, env=env, stdout=log, stderr=log).returncode
    if code or not trace.is_file():
        sys.exit(f"{bus} {manoeuvre}: the game failed, see {folder / manoeuvre}.log")
    return compare.load(trace)


def run(args, bus):
    rows = drive(args, bus, "accelerate", args.straight, [(0, FULL)], 60)
    top = compare.crossing(rows, TOP_KMH)
    if not top:
        sys.exit(f"{bus}: {TOP_KMH} km/h not reached in a minute of full throttle")
    lift = top[1] - READY_S
    drive(args, bus, "brake", args.straight, [(0, FULL), (lift, "0 1")], lift + 20)
    drive(args, bus, "coast", args.straight, [(0, FULL), (lift, "0 0")], lift + 90)
    drive(args, bus, "turn", args.yard, [(0, "0 0 1 15")], 40)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("bus", nargs="+", help="relative to the root, e.g. Vehicles/MAN_SD200/MAN_SD80.bus")
    parser.add_argument("--game", type=Path, required=True)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--map", default="maps/Berlin-Spandau/global.cfg")
    parser.add_argument("--weather", default="Weather/#CAVOK.owt")
    parser.add_argument("--straight", default="889568.3,4197751.4,295.07", help="x,y,heading of a straight level road")
    parser.add_argument("--yard", default="892680,4193230,63", help="x,y,heading of a level place 40 m wide")
    args = parser.parse_args()
    for bus in args.bus:
        run(args, bus)
