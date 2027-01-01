"""Writes the depot map round the objects of build.py: python3 map.py <places.json>   (from the repository's root)"""
import json
import math
import random
import re
import sys

import around

MAPS = "crates/omsi-cfg/src/builtin/maps/"
TRACK, OUT = MAPS + "openOMSI Test Track/", MAPS + "openOMSI Depot/"
Z = 0.1  # the yard's height
HALL = (146.0, 104.0)
random.seed(7)


def num(v):
    return ("%.6f" % v).rstrip("0").rstrip(".") or "0"


ids = 0
objects, splines, entries = [], [], []


def new_id():
    global ids
    ids += 1
    return ids


def sunny(x, y, turn):
    """The plan has the workshop's front to the north; on the map it looks south, into the sun."""
    return 300 - x, 300 - y, (turn + 180) % 360


def obj(path, x, y, z=0.0, turn=0.0):
    x, y, turn = sunny(x, y, turn)
    objects.append(
        ["[object]", "0", path, str(new_id()), num(x), num(y), num(z), num(turn), "0", "0", "0", "", f"Object Nr. {len(objects) + 1}"]
    )


def spline(path, x, y, z, turn, length, radius):
    x, y, turn = sunny(x, y, turn)
    splines.append(
        ["[spline]", "0", path, str(new_id()), "0", "0", num(x), num(z), num(y), num(turn), num(length), num(radius), *["0"] * 7, ""]
    )


track = "".join(open(TRACK + f"tile_-2_{t}.map", encoding="latin-1").read() for t in ("0", "-2", "-1"))


def stock(name):
    return re.search(r"^(.*\\" + name + r")$", track, re.M | re.I)[1]


for x, y, turn, length, radius in around.ROAD:
    spline("Splines\\openOMSI Test Track\\street.sli", x, y, 0, turn, length, radius)
# (placed last, so that the numbers of the older objects stay)
LATER = ("coffee", "shift_board")
places = json.load(open(sys.argv[1]))


def place(later):
    for name, x, y, z, turn in places:
        if (name in LATER) == later:
            # (a map's headings go clockwise)
            obj(f"Sceneryobjects\\openOMSI Depot\\{name}.sco", x, y, Z + z, -turn % 360)


place(False)

LAMP = stock("sodiumlight_4L_break_L.sco")
for x, y in ((116, 158), (146, 142), (176, 158), (128, 118), (214, 160), (214, 96)):
    obj(LAMP, x, y, Z)
for x in (190.5, 193.5, 196.5):
    obj("Sceneryobjects\\openOMSI Test Track\\flag.sco", x, 204.5, 0)

trees = [stock(f"tree_{t}.sco") for t in ("medium_01", "medium_02", "medium_05", "large_01")]
for i, (x, y) in enumerate(around.LAWN + around.MEADOW):
    obj(trees[i % 4], x, y, 0, random.uniform(0, 360))
# a row along the fence, seen from the yard
for i in range(6):
    obj(trees[i % 3], 95 + i * 14.4 + random.uniform(-2, 2), 208.5, 0, random.uniform(0, 360))
for x in around.AVENUE:
    obj(stock("tree_avenue_01.sco"), x, 236.2, 0, random.uniform(0, 360))
for x in range(-20, 340, 40):
    obj(stock("sodiumlight_L_whip_L.sco"), x, 218.2, 0.25, 180)

obj(stock("entrypoint_bus.sco"), 176, 132, Z, 218)
START = sunny(176, 132, 218)
half = math.radians(START[2]) / 2
entries.append(
    [str(len(objects) - 1), objects[-1][3], "0", num(START[0]), num(Z), num(START[1]), "0", num(math.sin(half)), "0", num(math.cos(half)), "0", "Depot yard"]
)
place(True)

port = [(94 + 4.2 * (i + 0.5), 179.6, 180, 13.5, 0) for i in range(19)]
port.sort(key=lambda b: abs(b[0] - 150))
long = [(102.0, 124.6 + 4.8 * i, 90, 19.5, 0) for i in range(9)]
shop = [(HALL[0] - 32 + 8 * i, HALL[1] - 7.9, 0, 13.5, 1) for i in range(7)]
bays = [(*sunny(x, y, turn), *rest) for x, y, turn, *rest in port + long[::-1] + shop]

old = open(TRACK + "global.cfg", encoding="latin-1").read()
ground = re.findall(r"\[groundtex\]\n.*?\n(?=\n)", old, re.S)[0]
seasons = "".join(s + "\n" for s in re.findall(r"\[addseason\]\n.*?\n(?=\n)", old, re.S))
with open(OUT + "tile_0_0.map", "w", newline="") as f:
    head = ["Made by tools/depot/map.py.", "", "[version]", "14", "", "[terrain]", ""]
    f.write("\n".join(head + ["\n".join(s) for s in splines] + [""] + ["\n".join(o) + "\n" for o in objects]) + "\n")
for name in ("parklist_p.txt", "timezone.txt"):
    with open(OUT + name, "w", newline="") as f:
        f.write(open(TRACK + name, encoding="latin-1", newline="").read())
with open(OUT + "flat.map", "w", newline="") as f:
    f.write("[version]\n14\n")
with open(OUT + "global.cfg", "w", newline="") as f:
    f.write(
        f"""openOMSI's own bus depot, where your buses stand in their bays.

[name]
openOMSI Depot

[friendlyname]
openOMSI Depot

[description]
Your own depot, to walk about in: your buses stand under the roof, and those out of order in the workshop. Doors, barriers, the crane and the bus wash move. No timetable.
[end]

[version]
14

[NextIDCode]
{ids + 1}

[mapcam]
0
0
{num(START[0])}
{num(Z + 1.6)}
{num(START[1])}
{START[2]}
0
0

[moneysystem]
Money\\DM\\DM.cfg

[ticketpack]
TicketPacks\\Berlin_1\\Berlin_1.otp

{ground}
{seasons}[entrypoints]
{len(entries)}
"""
        + "\n".join("\n".join(e) for e in entries)
        + f"\n\n[openomsi_bays]\n{len(bays)}\n"
        + "\n".join(f"{num(x)}\n{num(y)}\n{num(Z)}\n{turn}\n{num(length)}\n{kind}" for x, y, turn, length, kind in bays)
        + "\n\n[openomsi_exit]\n" + "\n".join(map(num, (*sunny(206, 213, 0)[:2], 10)))
        + "\n\n[map]\n0\n0\ntile_0_0.map\n\n[openomsi_flat]\n4\nflat.map\n"
    )
print(len(objects), "objects", len(bays), "bays")
