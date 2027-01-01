"""Builds the objects of the depot map.

    python3 build.py <props.json> <object folder>

Every place is in metres. The big objects are laid out round one point each, given in PLACES as
(object, x, y, z, turn): the map's generator puts them there.
"""
import json
import math
import os
import sys

import around
from kit import Mesh, load_props

PROPS = load_props(sys.argv[1])
OUT = sys.argv[2]
HALL = (146.0, 104.0)  # the middle of the workshop's front, which looks north
BAYS = [-32 + 8 * i for i in range(7)]
PITS = BAYS[:3]
PLACES = []
NORTH, SOUTH, EAST, WEST, UP, DOWN = (0, 1, 0), (0, -1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)

# (sheet, windows and walls name no night picture: the game takes the one in `night` by itself)
LOOKS = {
    "d_metal.png": "[matl_metallic]\n0.85\n\n[matl_roughness]\n0.42\n",
    "d_lamp.png": "[matl_nightmap]\nd_lamp.png\n\n[matl_emissive]\n1\n0.96\n0.88\n1.6\n",
    "d_windows.jpg": "[matl_roughness]\n0.12\n",
    "d_solarpanel.jpg": "[matl_roughness]\n0.15\n",
    "d_decal.png": "[matl_alpha]\n2\n\n[matl_noZwrite]\n",
    "d_glass.png": "[matl_alpha]\n2\n\n[matl_noZwrite]\n\n[matl_roughness]\n0.05\n",
    "d_ice.png": "[matl_alpha]\n2\n\n[matl_noZwrite]\n\n[matl_roughness]\n0.5\n",
    "d_name.png": "[useTextTexture]\n0\n\n[matl_alpha]\n2\n\n[matl_emissive]\n0.9\n0.9\n0.9\n1\n",
    "d_mesh.png": "[matl_alpha]\n1\n",
    "d_leaf.png": "[matl_alpha]\n1\n",
    "d_woods.png": "[matl_alpha]\n1\n",
}


def write(name, title, meshes, collision=None, extra="", mode=0, solid=True, shadow=True):
    """The .sco of an object and its models: meshes is a list of (file, Mesh, lines after it)."""
    text = f"[friendlyname]\n{title}\n\n[groups]\n1\nopenOMSI Depot\n\n"
    text += extra
    written = {}
    meshes = [m for part in meshes for m in _parted(*part)]
    for file, mesh, after in meshes:
        if id(mesh) not in written:
            written[id(mesh)] = (file, mesh.save(f"{OUT}/model/{file}.o3d"))
            print(f"  {file}: {mesh.triangles()} triangles, {os.path.getsize(f'{OUT}/model/{file}.o3d') // 1024} KB")
        file, textures = written[id(mesh)]
        text += f"[mesh]\n{file}.o3d\n\n" + after
        for t in textures:
            text += f"[matl]\n{t}\n0\n\n" + (LOOKS[t] + "\n" if t in LOOKS else "")
    if collision:
        collision.save(f"{OUT}/model/{name}_hit.o3d")
        text += f"[collision_mesh]\n{name}_hit.o3d\n\n"
    text += f"[NightMapMode]\n{mode}\n\n" + ("[shadow]\n\n" if shadow else "[openomsi_no_shadow]\n\n")
    text += "[fixed]\n\n"
    if not collision or not solid:
        text += "[nocollision]\n"
    with open(f"{OUT}/{name}.sco", "w", newline="\r\n") as f:
        f.write(text.rstrip("\n") + "\n")


def _parted(file, mesh, after):
    """The repository takes no file of a megabyte."""
    if mesh.triangles() < 17000:
        return [(file, mesh, after)]
    return [(f"{file}_{i + 1}", m, after) for i, m in enumerate(mesh.halves())]


def lights(places):
    return "".join("[maplight]\n" + "\n".join(str(v) for v in p) + "\n\n" for p in places)


def number(m, n, pts, normal):
    """A stencilled number, 1 to 40."""
    k = n - 1
    u, v = k % 8 / 8, k // 8 / 8
    m.card("decal", pts, (u, v, u + 1 / 8, v + 1 / 8), normal)


def sheet(i, w=1, h=1.0):
    """The place of sign i in the sheet of 4 x 4."""
    u, v = i % 4 / 4, i // 4 / 4
    return (u + 0.001, v + 0.001, u + w / 4 - 0.001, v + h / 4 - 0.001)


def front(m, x0, z0, x1, z1, y, box, mat="sign", side=1):
    """A picture on a wall that looks north (side 1) or south (-1)."""
    a, b = (x1, x0) if side > 0 else (x0, x1)
    m.card(mat, [(a, y, z0), (b, y, z0), (b, y, z1), (a, y, z1)], box, (0, side, 0))


def across(m, y0, z0, y1, z1, x, box, mat="sign", side=1):
    """A picture on a wall that looks east (side 1) or west (-1)."""
    a, b = (y0, y1) if side > 0 else (y1, y0)
    m.card(mat, [(x, a, z0), (x, b, z0), (x, b, z1), (x, a, z1)], box, (side, 0, 0))


def flat(m, x0, y0, x1, y1, z, box, turn=0):
    """A picture on the ground, its top to the north, or turned by quarter turns."""
    p = [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)]
    m.card("decal", p[turn:] + p[:turn], box, UP)


HAZARD = (0, 648 / 1024, 504 / 1024, 696 / 1024)
ARROW = (512 / 1024, 640 / 1024, 640 / 1024, 768 / 1024)
YELLOW_ARROW = (640 / 1024, 640 / 1024, 768 / 1024, 768 / 1024)
PERSON = (768 / 1024, 640 / 1024, 896 / 1024, 768 / 1024)
BOLT = (896 / 1024, 640 / 1024, 1, 768 / 1024)
STAIN = lambda k: (k / 4 + 0.002, 0.752, k / 4 + 0.248, 0.998)


# ---------------------------------------------------------------- the workshop and the offices
def hall():
    m, see, hit, inside, tools, racks, plants = (Mesh() for _ in range(7))
    inside.stock = tools
    doors = [(x - 2.5, 0, x + 2.5, 5.0) for x in BAYS]
    band = (-35.0, 5.75, 19.2, 7.35)
    rib = (0.3, 0.045)
    # front: plinth, dark profiled sheet, a band of windows, an orange line over the doors
    m.wall("y", 0, 1, (-36, 0, 20, 1.0), "conc", doors)
    m.wall("y", 0, 1, (-36, 1.0, 20, 9.2), "paint:dark", doors + [band, (-36, 5.35, 20, 5.6)], rib)
    m.box(-36.02, 0, 0.98, 20, 0.07, 1.04, "metal:steel")
    m.box(-36.05, -0.05, 5.35, 20, 0.12, 5.6, "paint:orange", 0.02)
    m.wall("y", -0.24, -1, (-36, 0, 20, 8.3), "paint:light", doors + [band])
    m.reveal("y", -0.24, 0.0, doors, "metal:galv", floor=False)
    m.reveal("y", -0.24, 0.0, [band], "metal:dgrey")
    for x in BAYS:
        for s in (-1, 1):
            m.box(x + s * 2.5 - 0.09, -0.02, 0, x + s * 2.5 + 0.09, 0.14, 5.0, "paint:orange", 0.015)
            m.cyl(x + s * 2.85, 0.75, 0, 1.05, 0.085, "paint:yellow")
            m.tube([(x + s * 2.85, 0.75, 1.05), (x + s * 2.85, 0.75, 1.09)], 0.06, "paint:yellow")
            for z in (0.35, 0.7):
                m.cyl(x + s * 2.85, 0.75, z, z + 0.12, 0.088, "paint:black")
        n = BAYS.index(x) + 1
        m.box(x - 0.62, 0.1, 5.75, x + 0.62, 0.17, 6.95, "paint:orange", 0.02)
        number(m, n, [(x + 0.55, 0.175, 5.8), (x - 0.55, 0.175, 5.8), (x - 0.55, 0.175, 6.9), (x + 0.55, 0.175, 6.9)], NORTH)
        # a lamp over each door
        m.box(x + 1.5, 0.1, 5.62, x + 2.3, 0.42, 5.72, "paint:dgrey", 0.02)
        m.box(x + 1.55, 0.14, 5.6, x + 2.25, 0.38, 5.62, "lamp:glow", skip="u")
    # the band's frames and glass
    k = 0
    while -35.0 + k * 1.355 <= 19.21:
        x = -35.0 + k * 1.355
        m.box(x - 0.035, -0.18, 5.75, x + 0.035, 0.04, 7.35, "paint:dgrey", skip="ud")
        k += 1
    for z in (5.78, 7.32):
        m.box(-35.0, -0.18, z - 0.035, 19.2, 0.04, z + 0.035, "paint:dgrey", 0.01)
    see.poly("ice", [(-35, -0.08, 5.75), (19.2, -0.08, 5.75), (19.2, -0.08, 7.35), (-35, -0.08, 7.35)], NORTH)
    see.poly("ice", [(-35, -0.1, 5.75), (19.2, -0.1, 5.75), (19.2, -0.1, 7.35), (-35, -0.1, 7.35)], SOUTH)
    # back and west side
    back = [(-35.0, 5.75, 19.2, 7.35), (-4.6, 0, -3.4, 2.15)]
    m.wall("y", -30, -1, (-36, 0, 38, 1.0), "conc", back[1:])
    m.wall("y", -30, -1, (-36, 1.0, 20, 9.2), "paint:dark", back, rib)
    m.wall("y", -29.76, 1, (-36, 0, 20, 8.3), "paint:light", back)
    m.reveal("y", -30, -29.76, back, "metal:dgrey")
    see.poly("ice", [(-35, -29.9, 5.75), (19.2, -29.9, 5.75), (19.2, -29.9, 7.35), (-35, -29.9, 7.35)], NORTH)
    see.poly("ice", [(-35, -29.92, 5.75), (19.2, -29.92, 5.75), (19.2, -29.92, 7.35), (-35, -29.92, 7.35)], SOUTH)
    m.box(-4.6, -29.95, 0, -3.4, -29.85, 2.15, "paint:orange", 0.01)
    m.wall("x", -36, -1, (-30, 0, 0, 1.0), "conc")
    m.wall("x", -36, -1, (-30, 1.0, 0, 9.2), "paint:dark", (), rib)
    m.wall("x", -35.76, 1, (-30, 0, 0, 8.3), "paint:light")
    across(m, -23, 5.2, -7, 9.0, -36.06, (0.5 - 0.5, 0.5 + 0.001, 0.5, 0.625), side=-1)
    gate = (-7.6, 0, -6.4, 2.15)
    m.wall("x", 19.88, -1, (-30, 0, 0, 8.3), "paint:light", [gate])
    # inside: a concrete foot, joints of the panels, columns, girders, the roof's sheet
    for y, f, holes in ((-0.24, -1, doors), (-29.76, 1, back[1:])):
        m.wall("y", y + f * 0.05, f, (-35.76, 0, 19.88, 1.1), "conc", holes)
        for a, _, b, _ in _strips(-35.76, 19.88, holes):
            m.poly("conc", [(a, y, 1.1), (b, y, 1.1), (b, y + f * 0.05, 1.1), (a, y + f * 0.05, 1.1)], UP)
    m.wall("x", -35.71, 1, (-29.76, 0, -0.24, 1.1), "conc")
    m.wall("x", 19.83, -1, (-29.76, 0, -0.24, 1.1), "conc", [gate])
    # (what stands under the roof is the fittings': no sun shadow is drawn of them)
    frames = [-35.55] + [-28 + 8 * i for i in range(6)] + [19.65]
    for x in frames:
        for y in (-0.45, -29.55):
            inside.ibeam((x, y, 0), (x, y, 7.1), 0.24, 0.26, "paint:grey", 0.02)
            inside.box(x - 0.2, y - 0.2, 0, x + 0.2, y + 0.2, 0.03, "metal:galv")
            inside.box(x - 0.135, y - 0.145, 0.03, x + 0.135, y + 0.145, 1.2, "paint:yellow", 0.01)
            for z in (0.3, 0.7):
                inside.box(x - 0.137, y - 0.147, z, x + 0.137, y + 0.147, z + 0.2, "paint:black")
        inside.ibeam((x, -0.35, 6.95), (x, -29.65, 6.95), 0.2, 0.2, "paint:grey", 0.02)
        inside.ibeam((x, -0.35, 8.05), (x, -29.65, 8.05), 0.2, 0.2, "paint:grey", 0.02)
        n = 12
        for i in range(n):
            y0, y1 = (-0.35 - 29.3 * (i + e) / n for e in (0, 1))
            z0, z1 = (7.0, 8.0) if i % 2 else (8.0, 7.0)
            inside.beam((x, y0, z0), (x, y1, z1), 0.07, 0.07, "paint:grey")
            inside.beam((x, y1, 7.0), (x, y1, 8.0), 0.05, 0.05, "paint:grey")
    skylights = [(x - 1.1, -26, x + 1.1, -4) for x in BAYS]
    for j in range(9):
        y = -1.2 - 3.45 * j
        inside.beam((-35.7, y, 8.22), (19.8, y, 8.22), 0.08, 0.14, "paint:grey")
    for x0, y0, x1, y1 in _around(-35.8, -29.8, 19.9, -0.2, skylights):
        k = math.floor(x0 / 0.5)
        xs = [x0] + [k * 0.5 + d for k in range(k, int(x1 / 0.5) + 2) for d in (0, 0.2, 0.25, 0.45) if x0 < k * 0.5 + d < x1] + [x1]
        lev = lambda x: 8.3 if (x % 0.5) < 0.22 else 8.37
        for a, b in zip(xs, xs[1:]):
            za, zb = lev(a + 1e-4), lev(b - 1e-4)
            inside.poly("paint:light", [(a, y0, za), (b, y0, zb), (b, y1, zb), (a, y1, za)], DOWN)
        m.poly("paint:grey", [(x0, y0, 8.6), (x1, y0, 8.6), (x1, y1, 8.6), (x0, y1, 8.6)], UP)
    for x0, y0, x1, y1 in skylights:
        for a, b, c, d, n in ((x0, y0, x1, y0, NORTH), (x0, y1, x1, y1, SOUTH), (x0, y0, x0, y1, EAST), (x1, y0, x1, y1, WEST)):
            m.poly("paint:white", [(a, b, 8.3), (c, d, 8.3), (c, d, 8.85), (a, b, 8.85)], n)
            m.poly("paint:light", [(a, b, 8.6), (c, d, 8.6), (c, d, 8.85), (a, b, 8.85)], tuple(-v for v in n))
        for i in range(12):
            y = y0 + (y1 - y0) * i / 11
            m.box(x0, y - 0.03, 8.83, x1, y + 0.03, 8.9, "metal:galv")
        see.poly("glass", [(x0, y0, 8.9), (x1, y0, 8.9), (x1, y1, 8.9), (x0, y1, 8.9)], UP)
    # the parapet and its cap, the roof's machines
    m.wall("y", -0.3, -1, (-36, 8.6, 20, 9.2), "paint:grey")
    m.wall("y", -29.7, 1, (-36, 8.6, 20, 9.2), "paint:grey")
    m.wall("x", -35.7, 1, (-30, 8.6, 0, 9.2), "paint:grey")
    for a in ((-36.08, -0.34, 20, 0.1), (-36.08, -30.1, 20, -29.66), (-36.08, -30.1, -35.66, 0.1)):
        m.box(a[0], a[1], 9.2, a[2], a[3], 9.27, "metal:dgrey", 0.015)
    for x, y in ((-28, -15), (-4, -21), (12, -9)):
        m.box(x - 1.1, y - 1.6, 8.6, x + 1.1, y + 1.6, 10.1, "paint:grey", 0.04)
        m.cyl(x - 0.45, y - 0.7, 10.1, 10.25, 0.4, "paint:dgrey", 18)
        m.cyl(x - 0.45, y + 0.7, 10.1, 10.25, 0.4, "paint:dgrey", 18)
        for i in range(8):
            m.box(x + 1.1, y - 1.4, 8.8 + i * 0.14, x + 1.14, y + 1.4, 8.88 + i * 0.14, "paint:dgrey")
    for bay in (-28, -12, 4):
        for i in range(8):
            for j in range(2):
                x, y = bay - 1.9 + j * 2.1, -5.2 - i * 2.6
                if abs(x + 28) < 3 and abs(y + 15) < 3 or bay == 4 and y < -20:
                    continue
                m.poly("solar", [(x, y - 0.95, 8.9), (x + 1.95, y - 0.95, 8.9), (x + 1.95, y + 0.95, 9.3), (x, y + 0.95, 9.3)], UP, uv=[(0, 1), (0, 0), (1, 0), (1, 1)])
                m.beam((x + 0.2, y + 0.9, 8.6), (x + 0.2, y + 0.9, 9.26), 0.04, 0.04, "metal:galv")
                m.beam((x + 1.75, y + 0.9, 8.6), (x + 1.75, y + 0.9, 9.26), 0.04, 0.04, "metal:galv")
    _workshop_fittings(inside, racks, hit)
    lobby = Mesh()
    lobby.stock = plants
    _offices(lobby, see, hit)
    # what one bumps into
    for h, rect, holes in ((0, (-36, 0, 20, 5), doors), (-30, (-36, 0, 38, 5), back[1:])):
        for a0, z0, a1, z1 in _blocks(rect, holes):
            hit.box(a0, h - 0.24 if h == 0 else h, z0, a1, h if h == 0 else h + 0.24, z1, "paint:grey", skip="ud")
    hit.box(-36, -30, 0, -35.76, 0, 5, "paint:grey", skip="ud")
    for x in frames:
        for y in (-0.45, -29.55):
            hit.box(x - 0.15, y - 0.15, 0, x + 0.15, y + 0.15, 5, "paint:grey", skip="ud")
    for x in BAYS:
        for s in (-1, 1):
            hit.box(x + s * 2.85 - 0.08, 0.67, 0, x + s * 2.85 + 0.08, 0.83, 1.05, "paint:grey", skip="ud")
    lamps = []
    for x in BAYS[::2]:
        lamps += [(x, -8, 6.2, 0.95, 0.93, 0.85, 7), (x, -21, 6.2, 0.95, 0.93, 0.85, 7)]
    for x in BAYS[1::2]:
        lamps.append((x, 1.5, 5.2, 0.9, 0.82, 0.62, 5))
    lamps += [(24, -4, 3.3, 1, 0.9, 0.74, 5), (33, -4, 3.3, 1, 0.9, 0.74, 5), (29, 5, 3.4, 1, 0.85, 0.65, 5)]
    write("workshop", "Workshop and offices", [("workshop", m, ""), ("offices", lobby, ""), ("workshop_glass", see, "")], hit, lights(lamps))
    write("workshop_fittings", "Workshop fittings", [("workshop_fittings", inside, ""), ("workshop_tools", tools, ""), ("workshop_racks", racks, ""), ("lobby_plants", plants, "")], solid=False, shadow=False)
    PLACES.append(("workshop", *HALL, 0.0, 0))
    PLACES.append(("workshop_fittings", *HALL, 0.0, 0))


def _strips(a, b, holes):
    from kit import minus
    return minus((a, 0, b, 1), [(h[0], -1, h[2], 2) for h in holes])


def _blocks(rect, holes):
    from kit import minus
    return minus(rect, holes)


def _around(x0, y0, x1, y1, holes):
    from kit import minus
    return minus((x0, y0, x1, y1), holes)


def _workshop_fittings(m, racks, hit):
    # rails of the doors under the roof
    for x in BAYS:
        for s in (-1, 1):
            X = x + s * 2.6
            m.beam((X, -0.33, 0), (X, -0.33, 5.0), 0.05, 0.08, "metal:galv")
            pts = [(X, -0.33 - 0.45 * (1 - math.cos(t)), 5.0 + 0.45 * math.sin(t)) for t in (math.pi / 2 * i / 6 for i in range(7))]
            for p, q in zip(pts, pts[1:]):
                m.beam(p, q, 0.05, 0.06, "metal:galv")
            m.beam((X, -0.78, 5.45), (X, -5.6, 5.45), 0.05, 0.08, "metal:galv")
            m.beam((X, -5.5, 5.45), (X, -5.5, 6.9), 0.03, 0.03, "metal:galv")
            m.beam((X, -3.0, 5.45), (X, -3.0, 6.9), 0.03, 0.03, "metal:galv")
        m.tube([(x - 2.55, -0.45, 5.75), (x + 2.55, -0.45, 5.75)], 0.07, "metal:steel", 10)
        for s in (-1, 1):
            m.tube([(x + s * 1.8 - 0.3, -0.45, 5.75), (x + s * 1.8 + 0.3, -0.45, 5.75)], 0.12, "metal:black", 14)
    # lights: two rows of tubes in each bay and one over the back
    for x in BAYS:
        for X in (x - 2.4, x + 2.4):
            for y in (-5.5, -11.0, -16.5):
                m.box(X - 0.09, y - 0.8, 6.62, X + 0.09, y + 0.8, 6.7, "paint:white", 0.01)
                m.box(X - 0.07, y - 0.78, 6.59, X + 0.07, y + 0.78, 6.62, "lamp:warm", skip="u")
        m.box(x - 1.6, -24.1, 6.62, x + 1.6, -23.92, 6.7, "paint:white", 0.01)
        m.box(x - 1.58, -24.08, 6.59, x + 1.58, -23.94, 6.62, "lamp:warm", skip="u")
    # an air duct along the back, pipes, a cable tray
    m.tube([(-35, -20.4, 6.45), (19, -20.4, 6.45)], 0.34, "metal:galv", 18)
    for i in range(18):
        x = -34 + 3 * i
        m.tube([(x, -20.4, 6.45), (x + 0.06, -20.4, 6.45)], 0.365, "metal:steel", 18)
        if i % 3 == 1:
            m.box(x + 1.2, -20.2, 6.0, x + 2.0, -19.95, 6.35, "paint:dgrey", 0.02)
    for z, c in ((3.0, "blue"), (3.14, "yellow"), (3.28, "green")):
        m.tube([(-12, -29.6, z), (19.6, -29.6, z)], 0.045, f"paint:{c}", 10)
    m.box(-35.6, -1.05, 5.62, 19.7, -0.75, 5.66, "metal:galv")
    for y in (-1.05, -0.77):
        m.box(-35.6, y, 5.62, 19.7, y + 0.02, 5.72, "metal:galv")
    # each bay: an exhaust hose on its rail, a hose reel, a board with its number
    for i, x in enumerate(BAYS):
        m.beam((x + 2.9, -4, 6.4), (x + 2.9, -17, 6.4), 0.1, 0.16, "paint:yellow")
        m.box(x + 2.75, -15.4, 6.1, x + 3.05, -15.0, 6.32, "paint:dgrey", 0.02)
        hose = [(x + 2.9, -15.2, 6.1), (x + 2.9, -15.25, 5.2), (x + 2.85, -15.5, 4.2), (x + 2.8, -15.9, 3.2), (x + 2.8, -16.0, 2.5), (x + 2.82, -15.8, 2.15), (x + 2.9, -15.45, 2.1), (x + 2.95, -15.2, 2.3)]
        m.tube(hose, 0.085, "paint:black", 10)
        m.tube([hose[-1], (x + 2.98, -15.1, 2.55)], 0.11, "paint:orange", 10)
        m.box(x - 0.45, -20.75, 5.3, x + 0.45, -20.7, 6.05, "paint:orange", 0.01)
        number(m, i + 1, [(x + 0.35, -20.69, 5.33), (x - 0.35, -20.69, 5.33), (x - 0.35, -20.69, 6.03), (x + 0.35, -20.69, 6.03)], NORTH)
        if i:
            X = x - 4
            m.box(X + 0.14, -0.62, 1.7, X + 0.5, -0.36, 2.06, "paint:red", 0.04)
            m.tube([(X + 0.32, -0.75, 1.88), (X + 0.32, -0.45, 1.88)], 0.17, "paint:black", 16)
    # pits, tiled and lit
    for x in PITS:
        a, b, y0, y1 = x - 0.5, x + 0.5, -15, -3
        for X, n in ((a, EAST), (b, WEST)):
            m.poly("tile", [(X, y0 - 2.16, -1.5), (X, y1, -1.5), (X, y1, 0), (X, y0 - 2.16, 0)], n)
            s = n[0]
            for j in range(5):
                y = y1 - 1.6 - 2.3 * j
                m.box(min(X, X + s * 0.05), y - 0.5, -0.62, max(X, X + s * 0.05), y + 0.5, -0.46, "paint:grey")
                m.box(min(X + s * 0.05, X + s * 0.06), y - 0.47, -0.6, max(X + s * 0.05, X + s * 0.06), y + 0.47, -0.48, "lamp:glow")
        m.poly("tile", [(a, y1, -1.5), (b, y1, -1.5), (b, y1, 0), (a, y1, 0)], SOUTH)
        for X in (a, b):
            m.box(X - 0.05, y0 - 2.16, -0.06, X + 0.05, y1 + 0.05, 0.035, "metal:galv", 0.01)
        m.box(a, y1 - 0.05, -0.06, b, y1 + 0.05, 0.035, "metal:galv", 0.01)
        # (a jack that rolls on the rims, with tools in a tray)
        m.box(a - 0.04, -8.2, 0.035, b + 0.04, -7.7, 0.1, "paint:red", 0.01)
        m.cyl(x, -7.95, -0.9, 0.24, 0.09, "metal:steel")
        m.cyl(x, -7.95, -1.1, -0.5, 0.13, "paint:red")
    # lifting columns round two bays
    for x in BAYS[3:5]:
        for sx in (-1, 1):
            for y in (-4.6, -10.4):
                X = x + sx * 2.0
                m.box(X - 0.42, y - 0.5, 0.0, X + 0.42, y + 0.5, 0.12, "paint:dgrey", 0.03)
                m.box(X + sx * 0.05 - 0.17, y - 0.24, 0.12, X + sx * 0.05 + 0.17, y + 0.24, 2.55, "paint:orange", 0.03)
                m.box(X - sx * 0.15 - 0.03, y - 0.1, 0.12, X - sx * 0.15 + 0.03, y + 0.1, 2.5, "paint:black")
                m.box(X + sx * 0.05 - 0.13, y - 0.18, 2.55, X + sx * 0.05 + 0.13, y + 0.18, 2.8, "paint:dgrey", 0.04)
                m.box(X + sx * 0.23 - 0.03, y - 0.13, 1.2, X + sx * 0.23 + 0.05, y + 0.13, 1.55, "paint:light", 0.02)
                for d in (-0.28, 0.28):
                    m.box(min(X - sx * 0.18, X - sx * 0.62), y + d - 0.06, 0.14, max(X - sx * 0.18, X - sx * 0.62), y + d + 0.06, 0.24, "paint:yellow", 0.02)
                hit.box(X + sx * 0.05 - 0.2, y - 0.26, 0, X + sx * 0.05 + 0.2, y + 0.26, 2.6, "paint:grey", skip="ud")
    # a gallery over the store at the west end, with stairs
    x0, x1, y0, y1, z = -35.76, -12.0, -29.76, -24.5, 3.2
    m.poly("tread", [(x0, y0, z - 0.02), (x1, y0, z - 0.02), (x1, y1, z - 0.02), (x0, y1, z - 0.02)], UP)
    m.poly("paint:light", [(x0, y0, z - 0.2), (x1, y0, z - 0.2), (x1, y1, z - 0.2), (x0, y1, z - 0.2)], DOWN)
    m.ibeam((x0, y1, z - 0.13), (x1, y1, z - 0.13), 0.14, 0.24, "paint:orange", 0.02)
    m.ibeam((x1, y0, z - 0.13), (x1, y1, z - 0.13), 0.14, 0.24, "paint:orange", 0.02)
    for x in (-32, -26, -20, -12.1):
        m.ibeam((x, y1, 0), (x, y1, z - 0.24), 0.16, 0.16, "paint:grey", 0.015)
        hit.box(x - 0.1, y1 - 0.1, 0, x + 0.1, y1 + 0.1, 2.9, "paint:grey", skip="ud")
    sx1, n = -7.2, 17
    stair = (y1 - 1.4, y1 - 0.2)

    def rail(p, q, posts):
        for h in (1.05, 0.55):
            m.tube([(p[0], p[1], p[2] + h), (q[0], q[1], q[2] + h)], 0.022 if h > 1 else 0.016, "paint:yellow", 8)
        for i in range(posts + 1):
            t = i / posts
            a = tuple(p[k] + (q[k] - p[k]) * t for k in range(3))
            m.tube([a, (a[0], a[1], a[2] + 1.05)], 0.02, "paint:yellow", 8)
        m.beam((p[0], p[1], p[2] + 0.08), (q[0], q[1], q[2] + 0.08), 0.01, 0.12, "paint:yellow")

    rail((x0, y1, z), (x1, y1, z), 12)
    rail((x1, y1, z), (x1, stair[1], z), 1)
    rail((x1, stair[0], z), (x1, y0, z), 3)
    for y in stair:
        m.beam((x1, y, z - 0.12), (sx1, y, -0.02), 0.05, 0.26, "paint:orange")
        rail((x1, y, z), (sx1 - 0.2, y, 0.12), 5)
    for i in range(n):
        X, Z = x1 + (sx1 - x1) * i / n, z * (1 - (i + 1) / n)
        m.box(X, stair[0], Z - 0.04, X + (sx1 - x1) / n + 0.03, stair[1], Z - 0.004, "tread")
    # racks: up on the gallery and in the store under it
    tools, m.stock = m.stock, racks

    def rack(x, y, z, w, turn, shelves, seed):
        m.at(x, y, z, turn)
        for a in (-w / 2, w / 2):
            for b in (-0.4, 0.4):
                m.box(a - 0.035, b - 0.035, 0, a + 0.035, b + 0.035, shelves * 0.75 + 0.1, "paint:blue")
        for s in range(shelves):
            Z = 0.12 + s * 0.75
            for b in (-0.4, 0.4):
                m.box(-w / 2, b - 0.02, Z - 0.09, w / 2, b + 0.02, Z, "paint:orange")
            m.box(-w / 2, -0.4, Z - 0.02, w / 2, 0.4, Z, "metal:galv")
            X, k = -w / 2 + 0.35, seed + s * 3
            while X < w / 2 - 0.2:
                name, step, scale = (("carton", 0.5, 1), ("bin", 0.55, 0.85), ("crate", 0.6, 1), ("container", 0.98, 1), ("toolbox", 0.55, 1), ("carton", 0.62, 1.25), ("jerrycan", 0.45, 1))[k % 7]
                if X + step > w / 2 + 0.1:
                    break
                m.add_prop(PROPS[name + "_small"], X + step / 2 - 0.25, -0.05 + 0.03 * (k % 3), Z, (k * 37) % 9 - 4, scale)
                X += step
                k += 1
        m.at()

    for i, x in enumerate((-34, -31.2, -28.4, -25.6, -22.8, -20.0, -17.2)):
        rack(x, -29.25, z, 2.6, 0, 3, i * 2)
        rack(x, -29.25, 0, 2.6, 0, 3, i * 2 + 5)
        if i < 6:
            hit.box(x - 1.3, -29.7, 0, x + 1.3, -28.8, 2, "paint:grey", skip="ud")
        hit.box(x - 1.3, -29.7, z + 0.05, x + 1.3, -28.8, z + 2, "paint:grey", skip="ud")
    for i, x in enumerate((-33, -30.2)):
        rack(x, -26.2, 0, 2.6, 0, 3, i + 9)
        hit.box(x - 1.3, -26.6, 0, x + 1.3, -25.8, 2, "paint:grey", skip="ud")
    m.stock = tools
    # the store's cage and counter
    for a, b in ((-28, -26.2), (-24.2, -20), (-20, -16), (-16, -12.1)):
        m.poly("mesh", [(a, y1 + 0.02, 0), (b, y1 + 0.02, 0), (b, y1 + 0.02, 2.9), (a, y1 + 0.02, 2.9)], NORTH)
        m.poly("mesh", [(a, y1 + 0.01, 0), (b, y1 + 0.01, 0), (b, y1 + 0.01, 2.9), (a, y1 + 0.01, 2.9)], SOUTH)
        hit.box(a, y1, 0, b, y1 + 0.05, 2.5, "paint:grey", skip="ud")
        for X in (a, b):
            m.box(X - 0.03, y1 - 0.02, 0, X + 0.03, y1 + 0.05, 2.95, "paint:dgrey")
    m.box(-24.0, -24.9, 0, -20.2, -24.35, 1.0, "wood", 0.02)
    m.box(-24.1, -25.0, 1.0, -20.1, -24.2, 1.05, "paint:dgrey", 0.01)
    # work benches along the back wall
    for i, x in enumerate((-1.2, 1.6, 4.4)):
        m.box(x - 1.3, -29.6, 0.86, x + 1.3, -28.85, 0.92, "wood", 0.01)
        for a in (-1.25, 1.0):
            m.box(x + a, -29.55, 0, x + a + 0.25, -28.95, 0.86, "paint:dgrey", 0.02)
        m.box(x - 0.9, -29.5, 0.55, x + 0.9, -28.92, 0.86, "paint:orange", 0.015)
        for k in range(3):
            m.box(x - 0.85 + k * 0.6, -28.92, 0.6, x - 0.3 + k * 0.6, -28.9, 0.82, "paint:light", 0.005)
            m.box(x - 0.68 + k * 0.6, -28.9, 0.76, x - 0.47 + k * 0.6, -28.87, 0.78, "metal:steel")
        m.box(x - 1.3, -29.74, 1.05, x + 1.3, -29.7, 2.25, "paint:dgrey")
        front(m, x - 1.27, 1.08, x + 1.27, 2.22, -29.69, sheet(15))
        m.box(x - 1.0, -29.45, 2.35, x + 1.0, -29.3, 2.4, "paint:white", 0.01)
        m.box(x - 0.98, -29.43, 2.33, x + 0.98, -29.32, 2.35, "lamp:glow", skip="u")
        hit.box(x - 1.3, -29.7, 0, x + 1.3, -28.85, 1.0, "paint:grey", skip="ud")
    put = lambda n, x, y, z=0, t=0, s=1.0: m.add_prop(PROPS[n], x, y, z, t, s)
    # (a vice)
    m.box(0.6, -29.2, 0.92, 0.9, -28.95, 1.0, "paint:blue", 0.02)
    m.box(0.62, -28.98, 1.0, 0.88, -28.9, 1.13, "paint:blue", 0.02)
    m.box(0.62, -28.86, 0.94, 0.88, -28.78, 1.13, "paint:blue", 0.02)
    m.tube([(0.75, -28.8, 1.02), (0.75, -28.6, 1.02)], 0.018, "metal:steel")
    put("drill", -1.6, -29.1, 0.92, 30)
    put("spray", -0.7, -29.2, 0.92)
    put("spray", -0.6, -29.25, 0.92, 70)
    put("toolbox", 2.2, -29.2, 0.92, 175)
    put("toolbox", 4.0, -29.15, 0.92, 188)
    put("jerrycan", 5.2, -29.2, 0.92, 90)
    put("drill_press", 6.9, -29.1, 0.8, 180)
    m.box(6.5, -29.55, 0, 7.3, -28.7, 0.8, "paint:dgrey", 0.03)
    put("welder", 8.4, -28.9, 0, 20)
    put("gas", 9.2, -29.2, 0)
    put("first_aid", 5.95, -29.68, 1.7, 0)
    # tyres on their rack, and in piles
    m.at(14.2, -29.2, 0)
    for a in (-2.6, 0, 2.6):
        for b in (-0.3, 0.3):
            m.box(a - 0.04, b - 0.04, 0, a + 0.04, b + 0.04, 2.7, "paint:blue")
    for s in range(3):
        for b in (-0.3, 0.3):
            m.tube([(-2.6, b * 0.75, 0.3 + s * 0.98), (2.6, b * 0.75, 0.3 + s * 0.98)], 0.035, "paint:orange", 8)
        for k in range(14):
            m.add_prop(PROPS["tyre_small"], -2.4 + k * 0.365 + 0.1 * (k > 6), 0, 0.33 + s * 0.98, 90, 1.5)
    m.at()
    hit.box(11.5, -29.7, 0, 17, -28.8, 2.6, "paint:grey", skip="ud")
    for x, y, n in ((18.4, -27.8, 4), (18.3, -26.6, 3)):
        m.at(x, y, 0)
        for k in range(n):
            _tyre(m, 0.03 * (k % 2), 0.02 * k, 0.14 + 0.28 * k)
        m.at()
        hit.box(x - 0.45, y - 0.45, 0, x + 0.45, y + 0.45, 1.1, "paint:grey", skip="ud")
    # between the bays
    for name, x, y, t in (
        ("chest", -28.1, -1.35, 180), ("cart", -19.9, -13.2, 95), ("storage_cart", -12.1, -14.2, 88),
        ("cart", 4.0, -12.6, 85), ("generator", 11.9, -12.4, 10), ("hand_truck", -12.0, -1.7, 200),
        ("barrel_blue", 19.2, -2.0, 0), ("barrel_blue", 19.2, -2.65, 40), ("barrel_red", 18.6, -2.3, 80),
        ("barrel", 19.2, -3.4, 10), ("barrel", 18.55, -3.0, 60), ("wet_floor", 7.9, -19.2, 25),
        ("stool", 1.4, -28.2, 0), ("stool", 4.7, -28.1, 50), ("ladder", 10.1, -29.55, 0),
        ("wooden_crate", -15.2, -26.0, 5), ("wooden_crate", -13.6, -26.3, 92), ("carton", -13.6, -26.3, 0),
        ("gas", -20.1, -1.5, 0), ("gas", -19.6, -1.6, 0),
    ):
        put(name, x, y, 0.46 if (name, x) == ("carton", -13.6) else 0, t)
        if name not in ("wet_floor", "stool", "carton", "gas"):
            s = max(PROPS[name]["size"][:2]) * 0.4
            hit.box(x - s, y - s, 0, x + s, y + s, 0.9, "paint:grey", skip="ud")
    for x in (-20, -4, 12):
        put("extinguisher", x + 0.45, -0.62, 0.35, 180)
        front(m, x + 0.3, 1.25, x + 0.6, 1.55, -0.25, sheet(5), side=-1)
    for x in (-12, 4):
        put("fire_alarm", x + 0.4, -0.28, 1.35, 180)
        put("power_box", x - 0.55, -0.42, 1.35, 180)
    put("clock", 8.6, -29.72, 3.7, 0, 2.2)
    put("camera", -35.5, -1.3, 5.0, -45)
    put("camera", 19.5, -28.6, 5.0, 135)
    for i, x in enumerate((-10.4, -9.7, -9.0)):
        front(m, x, 1.6, x + 0.55, 2.15, -29.69, sheet((6, 7, 4)[i]))
    front(m, -4.4, 2.3, -3.6, 2.7, -29.69, sheet(4))
    # the board of the jobs under way
    m.box(9.4, -29.72, 1.7, 9.45, -29.7, 1.75, "paint:dark")
    across(m, -21.5, 2.6, -18.1, 4.5, 19.78, sheet(1, 1, 144 / 256), side=-1)
    m.box(19.8, -21.6, 2.5, 19.87, -18.0, 4.6, "paint:black", 0.01)
    across(m, -14.2, 4.6, -9.4, 5.8, 19.8, (0.001, 0.626, 0.499, 0.749), side=-1)


def _tyre(m, x, y, z):
    """A bus tyre lying flat."""
    seg = 22
    shape = [(0.29, -0.11), (0.44, -0.135), (0.49, -0.10), (0.50, 0.0), (0.49, 0.10), (0.44, 0.135), (0.29, 0.11)]
    for i in range(seg):
        a, b = (2 * math.pi * (i + e) / seg for e in (0, 1))
        for (r0, z0), (r1, z1) in zip(shape, shape[1:]):
            n = (z1 - z0, -(r1 - r0))
            p = lambda r, t, zz: (x + r * math.cos(t), y + r * math.sin(t), z + zz)
            k = math.hypot(*n)
            norm = lambda t: (n[0] / k * math.cos(t), n[0] / k * math.sin(t), n[1] / k)
            m.poly("paint:rubber", [p(r0, a, z0), p(r0, b, z0), p(r1, b, z1), p(r1, a, z1)], norm((a + b) / 2), [norm(a), norm(b), norm(b), norm(a)])


def _offices(m, see, hit):
    x0, x1, y0, y1, top = 20.0, 38.0, -30.0, 3.0, 11.8
    white, glass = "paint:white", "glass"
    lobby = -12.0
    # upper floors: white, with ribbon windows in dark frames
    ribbons = [(4.95, 6.95), (8.35, 10.35)]
    def side(axis, at, face, a0, a1, low):
        holes = [(a0 + 0.8, z0, a1 - 0.8, z1) for z0, z1 in ribbons]
        m.wall(axis, at, face, (a0, low, a1, top), white, holes)
        for a, z0, b, z1 in holes:
            d = at - face * 0.18
            n = max(1, round((b - a) / 1.5))
            for k in range(n):
                p, q = a + (b - a) * k / n, a + (b - a) * (k + 1) / n
                u0 = (k * 0.5 % 4) / 4
                box = (u0, 0.0, u0 + 0.125, 1.0)
                (front if axis == "y" else across)(m, p, z0, q, z1, d, box, "window", face)
                pt = (lambda s, e, z: (e, s, z)) if axis == "x" else (lambda s, e, z: (s, e, z))
                c, e = pt(p - 0.03, d, z0), pt(p + 0.03, at + face * 0.03, z1)
                m.box(*(min(i, j) for i, j in zip(c, e)), *(max(i, j) for i, j in zip(c, e)), "paint:dark", 0.01)
            m.reveal(axis, d, at, [(a, z0, b, z1)], "paint:dark")
            for z in (z0, z1):
                c, e = pt(a - 0.05, at - face * 0.02, z - 0.04), pt(b + 0.05, at + face * 0.05, z + 0.04)
                m.box(*(min(i, j) for i, j in zip(c, e)), *(max(i, j) for i, j in zip(c, e)), "paint:dark", 0.01)
    side("y", y1, 1, x0, x1, 3.95)
    side("x", x1, 1, y0, y1, 3.95)
    side("y", y0, -1, x0, x1, 1.0)
    m.wall("x", x0, -1, (y0, 9.2, y1, top), white)
    m.wall("x", x0, -1, (0, 0, y1, 9.2), white)
    m.wall("x", x1, 1, (y0, 1.0, lobby, 3.95), white, [(-28.5, 1.0, -13.5, 2.9)])
    m.wall("x", x1, 1, (y0, 0, lobby, 1.0), "conc")
    across(m, -28.5, 1.0, -13.5, 2.9, x1 - 0.15, (0, 0, 1, 1), "window")
    m.reveal("x", x1 - 0.15, x1, [(-28.5, 1.0, -13.5, 2.9)], "paint:dark")
    m.poly("paint:grey", [(x0, y0, top - 0.5), (x1, y0, top - 0.5), (x1, y1, top - 0.5), (x0, y1, top - 0.5)], UP)
    for a in ((x0 - 0.05, y1 - 0.4, x1 + 0.05, y1 + 0.06), (x0 - 0.05, y0 - 0.06, x1 + 0.05, y0 + 0.4), (x0 - 0.05, y0, x0 + 0.35, y1), (x1 - 0.35, y0, x1 + 0.05, y1)):
        m.box(a[0], a[1], top - 0.5, a[2], a[3], top + 0.08, "paint:dark", 0.015)
    # the tall orange fin that carries the depot's mark
    m.box(x0 - 0.7, 0.05, 0, x0 + 0.02, y1 + 0.35, 13.6, "paint:orange", 0.04)
    # ground floor: glass from floor to ceiling, with the doorway in the middle
    door = (27.9, 30.1)
    zc = 3.75
    for a, b in ((x0 + 0.1, door[0]), (door[1], x1 - 0.1)):
        n = max(1, round((b - a) / 1.45))
        for k in range(n + 1):
            X = a + (b - a) * k / n
            m.box(X - 0.035, y1 - 0.3, 0, X + 0.035, y1 - 0.12, zc, "paint:dark", 0.01)
        for z in (0.0, 2.62, zc - 0.07):
            m.box(a, y1 - 0.28, z, b, y1 - 0.14, z + 0.07, "paint:dark")
        for f, d in ((1, 0.0), (-1, 0.01)):
            see.poly(glass, [(a, y1 - 0.2 - d, 0), (b, y1 - 0.2 - d, 0), (b, y1 - 0.2 - d, zc), (a, y1 - 0.2 - d, zc)], (0, f, 0))
        hit.box(a, y1 - 0.28, 0, b, y1 - 0.14, zc, "paint:grey", skip="ud")
    n = 10
    for k in range(n + 1):
        Y = lobby + (y1 - 0.1 - lobby) * k / n
        m.box(x1 - 0.3, Y - 0.035, 0, x1 - 0.12, Y + 0.035, zc, "paint:dark", 0.01)
    for z in (0.0, 2.62, zc - 0.07):
        m.box(x1 - 0.28, lobby, z, x1 - 0.14, y1 - 0.1, z + 0.07, "paint:dark")
    for f, d in ((1, 0.0), (-1, 0.01)):
        see.poly(glass, [(x1 - 0.2 - d, lobby, 0), (x1 - 0.2 - d, y1 - 0.2, 0), (x1 - 0.2 - d, y1 - 0.2, zc), (x1 - 0.2 - d, lobby, zc)], (f, 0, 0))
    hit.box(x1 - 0.28, lobby, 0, x1 - 0.14, y1, zc, "paint:grey", skip="ud")
    m.box(x1 - 0.35, y1 - 0.35, 0, x1, y1, 3.95, "paint:dark", 0.02)
    m.box(x0, y1 - 0.3, zc, x1, y1, 3.95, "paint:dark")
    m.box(x1 - 0.3, lobby, zc, x1, y1, 3.95, "paint:dark")
    # over the doorway: a head for the sliding doors, a roof, the word
    m.box(door[0], y1 - 0.42, 2.55, door[1], y1 - 0.08, 2.85, "metal:galv", 0.02)
    see.poly(glass, [(door[0], y1 - 0.2, 2.85), (door[1], y1 - 0.2, 2.85), (door[1], y1 - 0.2, zc), (door[0], y1 - 0.2, zc)], NORTH)
    m.box(25.4, y1, 3.0, 32.6, y1 + 2.6, 3.22, "paint:dark", 0.03)
    m.box(25.5, y1 + 0.1, 2.985, 32.5, y1 + 2.5, 3.0, "wood", skip="u")
    for X in (26.6, 29, 31.4):
        m.tube([(X, y1 + 1.3, 2.97), (X, y1 + 1.3, 2.99)], 0.1, "lamp:glow", 14)
    for X in (25.7, 32.3):
        m.box(X - 0.07, y1 + 2.3, 0, X + 0.07, y1 + 2.44, 3.0, "paint:dark", 0.01)
        hit.box(X - 0.07, y1 + 2.3, 0, X + 0.07, y1 + 2.44, 3.0, "paint:grey", skip="ud")
    # ---- the lobby
    m.poly("paint:white", [(x0 + 0.1, lobby, zc), (x1 - 0.3, lobby, zc), (x1 - 0.3, y1 - 0.3, zc), (x0 + 0.1, y1 - 0.3, zc)], DOWN)
    for y in (-9.6, -6.2, -2.8, 0.6):
        m.box(21.2, y - 0.05, zc - 0.03, 36.8, y + 0.05, zc, "lamp:glow", skip="u")
    gate = (-7.6, 0, -6.4, 2.15)
    m.wall("x", x0 + 0.12, 1, (lobby, 0, y1, zc), "paint:white", [gate])
    m.reveal("x", 19.8, x0 + 0.12, [gate], "paint:dark", floor=False)
    for a in (gate[0], gate[2]):
        m.box(x0 + 0.1, a - 0.06, 0, x0 + 0.16, a + 0.06, 2.2, "paint:dark")
    m.box(x0 + 0.1, gate[0] - 0.06, 2.15, x0 + 0.16, gate[2] + 0.06, 2.25, "paint:dark")
    m.wall("y", lobby, 1, (x0 + 0.1, 0, x1 - 0.2, zc), "paint:white")
    for a0, z0, a1, z1 in _blocks((-12, 0, 0, 5), [gate]):
        hit.box(19.8, a0, z0, 20.12, a1, z1, "paint:grey", skip="ud")
    hit.box(19.8, -30, 0, 20.0, -12, 5, "paint:grey", skip="ud")
    hit.box(19.9, 0, 0, 20.12, y1, 5, "paint:grey", skip="ud")
    hit.box(20, lobby - 0.1, 0, 38, lobby + 0.02, 4, "paint:grey", skip="ud")
    hit.box(x1 - 0.2, y0, 0, x1, lobby, 4, "paint:grey", skip="ud")
    m.box(x0 + 0.12, lobby, 0, x1 - 0.3, lobby + 0.03, 0.1, "paint:dark")
    m.box(x0 + 0.12, gate[2] + 0.06, 0, x0 + 0.15, y1 - 0.3, 0.1, "paint:dark")
    # behind the desk: slats of wood, on them the board for the company's name (object name_lobby)
    k = 0
    while 25.0 + k * 0.12 < 33.0:
        X = 25.0 + k * 0.12
        m.box(X, lobby, 0.1, X + 0.07, lobby + 0.06, 3.5, "wood")
        k += 1
    m.box(25.6, lobby + 0.06, 1.58, 32.4, lobby + 0.085, 2.56, "paint:dark")
    m.box(24.9, lobby, 3.5, 33.1, lobby + 0.1, 3.58, "paint:dark")
    m.box(24.95, lobby + 0.08, 3.52, 33.05, lobby + 0.1, 3.54, "lamp:glow")
    # the desk
    m.box(26.2, -9.5, 0, 31.8, -8.8, 1.08, "wood", 0.015)
    m.box(26.1, -9.65, 1.08, 31.9, -8.7, 1.13, "paint:white", 0.012)
    m.box(26.2, -8.8, 0.1, 31.8, -8.78, 0.13, "lamp:amber")
    m.box(31.1, -11.0, 0, 31.8, -9.5, 0.76, "wood", 0.015)
    m.box(26.2, -9.9, 0.72, 31.1, -9.5, 0.76, "paint:light")
    hit.box(26.1, -9.7, 0, 31.9, -8.7, 1.1, "paint:grey", skip="ud")
    hit.box(31.1, -11.0, 0, 31.8, -9.5, 1.1, "paint:grey", skip="ud")
    for X in (27.6, 30.0):
        m.box(X - 0.3, -9.62, 0.95, X + 0.3, -9.59, 1.33, "paint:black", 0.008)
        front(m, X - 0.28, 0.97, X + 0.28, 1.31, -9.625, sheet(3, 1, 160 / 256), side=-1)
        m.box(X - 0.03, -9.6, 0.76, X + 0.03, -9.57, 0.98, "paint:black")
        m.box(X - 0.22, -9.86, 0.76, X + 0.22, -9.72, 0.78, "paint:dark")
        _chair(m, X, -10.45, 170 if X < 28 else 195)
    # screens: the departures by the workshop's door, the network's map
    m.box(x0 + 0.12, -5.6, 1.45, x0 + 0.18, -2.0, 3.45, "paint:black", 0.01)
    across(m, -5.55, 1.48, -2.05, 3.42, x0 + 0.185, sheet(0, 1, 144 / 256))
    m.box(x0 + 0.12, -1.4, 1.2, x0 + 0.16, 0.9, 3.4, "paint:dark", 0.01)
    across(m, -1.35, 1.25, 0.85, 3.35, x0 + 0.165, sheet(2))
    # keys and lockers for the drivers
    m.box(21.4, lobby, 1.0, 23.2, lobby + 0.12, 2.3, "paint:light", 0.01)
    front(m, 21.45, 1.05, 23.15, 2.25, lobby + 0.125, sheet(14))
    for i in range(3):
        X = 33.6 + i * 1.24
        m.box(X, lobby, 0.08, X + 1.2, lobby + 0.5, 2.0, "paint:dgrey", 0.01)
        front(m, X + 0.01, 0.1, X + 1.19, 1.98, lobby + 0.505, sheet(13))
    hit.box(33.6, lobby, 0, 37.4, lobby + 0.52, 2, "paint:grey", skip="ud")
    # a place to sit by the window
    _sofa(m, 36.2, -4.6, 90, 2.3)
    _sofa(m, 33.8, -7.1, 0, 1.9)
    hit.box(35.7, -5.8, 0, 36.7, -3.4, 0.8, "paint:grey", skip="ud")
    hit.box(32.8, -7.6, 0, 34.8, -6.6, 0.8, "paint:grey", skip="ud")
    m.add_prop(PROPS["armchair"], 34.0, -2.3, 0, 200)
    m.tube([(34.3, -4.6, 0), (34.3, -4.6, 0.02)], 0.28, "paint:black", 20)
    m.cyl(34.3, -4.6, 0.02, 0.4, 0.03, "paint:black")
    m.tube([(34.3, -4.6, 0.4), (34.3, -4.6, 0.43)], 0.5, "wood", 28)
    m.box(32.4, -6.1, 0.003, 36.8, -2.0, 0.014, "paint:dgrey", 0.005)
    for x, y in ((21.0, 1.9), (36.9, 1.9), (36.9, -11.0 + 1.2)):
        m.box(x - 0.32, y - 0.32, 0, x + 0.32, y + 0.32, 0.55, "paint:dark", 0.03)
        m.box(x - 0.28, y - 0.28, 0.5, x + 0.28, y + 0.28, 0.52, "paint:brown")
        m.add_prop(PROPS["tree"], x, y, 0.5, x * 40 % 360, 1.15)
        hit.box(x - 0.32, y - 0.32, 0, x + 0.32, y + 0.32, 1.2, "paint:grey", skip="ud")
    # coffee
    m.box(x0 + 0.14, -10.9, 0, x0 + 0.75, -9.3, 0.92, "paint:white", 0.012)
    m.box(x0 + 0.12, -10.95, 0.92, x0 + 0.8, -9.25, 0.96, "wood", 0.01)
    m.box(x0 + 0.2, -10.7, 0.96, x0 + 0.62, -10.25, 1.45, "paint:black", 0.03)
    m.box(x0 + 0.62, -10.6, 1.22, x0 + 0.66, -10.35, 1.4, "lamp:sky")
    m.box(x0 + 0.62, -10.55, 0.97, x0 + 0.74, -10.4, 0.99, "metal:steel")
    for k in range(4):
        m.tube([(x0 + 0.35, -9.95 + k * 0.12, 0.96), (x0 + 0.35, -9.95 + k * 0.12, 1.05)], 0.04, "paint:white" if k % 2 else "paint:orange", 12)
    hit.box(x0 + 0.1, -10.95, 0, x0 + 0.8, -9.25, 1, "paint:grey", skip="ud")
    m.add_prop(PROPS["extinguisher"], x0 + 0.35, -8.3, 0, 90)
    # lamps over the desk
    for X in (27.4, 29.0, 30.6):
        m.tube([(X, -9.2, zc), (X, -9.2, 2.6)], 0.006, "paint:black", 6)
        m.tube([(X, -9.2, 2.6), (X, -9.2, 2.45), (X, -9.2, 2.3)], lambda i: (0.05, 0.14, 0.2)[i], "paint:orange", 18, caps=False)
        m.tube([(X, -9.2, 2.38), (X, -9.2, 2.34)], 0.07, "lamp:glow", 12)


def _chair(m, x, y, turn):
    m.at(x, y, 0, turn)
    for k in range(5):
        a = 2 * math.pi * k / 5
        m.beam((0, 0, 0.09), (0.3 * math.cos(a), 0.3 * math.sin(a), 0.06), 0.045, 0.03, "paint:black")
    m.cyl(0, 0, 0.08, 0.44, 0.03, "metal:steel")
    m.box(-0.25, -0.24, 0.44, 0.25, 0.26, 0.53, "paint:dark", 0.035)
    m.box(-0.23, -0.3, 0.62, 0.23, -0.22, 1.12, "paint:dark", 0.035)
    m.box(-0.03, -0.3, 0.46, 0.03, -0.26, 0.7, "paint:black")
    for s in (-1, 1):
        m.box(s * 0.29 - 0.03, -0.14, 0.68, s * 0.29 + 0.03, 0.14, 0.71, "paint:black", 0.01)
        m.box(s * 0.29 - 0.015, -0.02, 0.48, s * 0.29 + 0.015, 0.02, 0.68, "paint:black")
    m.at()


def _sofa(m, x, y, turn, w):
    m.at(x, y, 0, turn)
    h = w / 2
    for a in (-h + 0.1, h - 0.1):
        for b in (-0.33, 0.33):
            m.box(a - 0.025, b - 0.025, 0, a + 0.025, b + 0.025, 0.14, "paint:black")
    m.box(-h, -0.45, 0.14, h, 0.42, 0.3, "paint:dgrey", 0.03)
    m.box(-h, -0.45, 0.3, h, -0.24, 0.8, "paint:dgrey", 0.06)
    for s in (-1, 1):
        m.box(min(s * h, s * (h - 0.18)), -0.45, 0.3, max(s * h, s * (h - 0.18)), 0.42, 0.6, "paint:dgrey", 0.05)
    n = 3 if w > 2 else 2
    s = (w - 0.4) / n
    for k in range(n):
        a = -h + 0.2 + k * s
        m.box(a + 0.01, -0.24, 0.3, a + s - 0.01, 0.42, 0.45, "paint:grey", 0.04)
    m.box(-h + 0.24, -0.22, 0.46, -h + 0.66, -0.08, 0.82, "paint:orange", 0.05)
    m.at()


# ---------------------------------------------------------------- doors and other moving things
def door():
    """A sectional door: ten boards that run up and in along the rails; origin on the sill."""
    plain, glazed, foot, box = Mesh(), Mesh(), Mesh(), Mesh()
    for m, windows in ((plain, False), (glazed, True)):
        m.box(-2.56, -0.045, 0.005, 2.56, 0.0, 0.495, "paint:orange", 0.012, skip="ns" if windows else "")
        if not windows:
            for z in (0.17, 0.33):
                for y0, y1 in ((0.0, 0.004), (-0.049, -0.045)):
                    m.box(-2.52, y0, z - 0.008, 2.52, y1, z + 0.008, "paint:amber")
        else:
            panes = [(-2.45 + k * 0.99, 0.07, -2.45 + k * 0.99 + 0.92, 0.43) for k in range(5)]
            for y, f in ((0.0, 1), (-0.045, -1)):
                m.wall("y", y, f, (-2.55, 0.01, 2.55, 0.49), "paint:orange", panes)
            m.reveal("y", -0.045, 0.0, panes, "paint:dark")
            for a, z0, b, z1 in panes:
                m.poly("glass", [(a, -0.02, z0), (b, -0.02, z0), (b, -0.02, z1), (a, -0.02, z1)], NORTH)
                m.poly("glass", [(a, -0.025, z0), (b, -0.025, z0), (b, -0.025, z1), (a, -0.025, z1)], SOUTH)
        for x in (-2.58, 2.58):
            m.tube([(x - 0.03, -0.02, 0.06), (x + 0.03, -0.02, 0.06)], 0.03, "metal:steel", 8)
    foot.box(-2.55, -0.05, -0.03, 2.55, 0.005, 0.03, "paint:rubber")
    # the buttons beside it, outside and inside
    for y, side in ((0.42, 1), (-0.36, -1)):
        x = 3.35
        box.box(x - 0.12, min(y, y - side * 0.12), 1.05, x + 0.12, max(y, y - side * 0.12), 1.55, "paint:light", 0.015)
        front(box, x - 0.1, 1.08, x + 0.1, 1.52, y + side * 0.003, (0.0275 + 0, 0.75 + 0.02, 0.2225, 0.75 + 0.23), side=side)
    box.box(3.3, 0.0, 0.0, 3.4, 0.3, 1.05, "paint:dgrey", 0.01)
    box.box(3.3, 0.0, 1.05, 3.4, 0.3, 1.3, "paint:dgrey", 0.01)
    lamps = {}
    for key, z, c in (("red", 2.55, "red"), ("green", 2.25, "lime")):
        lamps[key] = Mesh()
        for y, s in ((0.24, 1), (-0.36, -1)):
            lamps[key].tube([(3.35, y, z), (3.35, y + s * 0.035, z)], 0.1, f"lamp:{c}", 16)
    for y0, y1 in ((0.05, 0.24), (-0.36, -0.24)):
        box.box(3.2, y0, 2.08, 3.5, y1, 2.72, "paint:black", 0.02)
    hit = Mesh()
    hit.box(-2.5, -0.2, 0, 2.5, -0.1, 4.9, "paint:grey", skip="ud")
    click = "[mouseevent]\nDepot door\n\n"
    boards = [("door_glazed", glazed, click) if i in (3, 4) else ("door_board", plain, click) for i in range(10)]
    write(
        "workshop_door", "Workshop door",
        boards + [("door_foot", foot, ""), ("door_buttons", box, click), ("door_red", lamps["red"], ""), ("door_green", lamps["green"], "")],
        hit, "[lua_script]\nworkshop_door.lua\n\n[lua_range]\n120\n\n",
    )
    for i, x in enumerate(BAYS):
        PLACES.append(("workshop_door", HALL[0] + x, HALL[1] - 0.24, 0.0, 0))


def sliding_door():
    """The glass doors of the lobby: they part for whoever comes."""
    leaf = Mesh()
    for x0, x1 in ((0.0, 0.05), (1.05, 1.1)):
        leaf.box(x0, -0.03, 0.02, x1, 0.03, 2.55, "paint:dark", 0.006)
    for z0, z1 in ((0.02, 0.12), (2.47, 2.55)):
        leaf.box(0.05, -0.03, z0, 1.05, 0.03, z1, "paint:dark", 0.006)
    leaf.box(0.05, -0.012, 1.15, 1.05, 0.012, 1.2, "paint:orange")
    for y, n in ((0.006, NORTH), (-0.006, SOUTH)):
        leaf.poly("glass", [(0.05, y, 0.12), (1.05, y, 0.12), (1.05, y, 2.47), (0.05, y, 2.47)], n)
    other = Mesh()
    for tex, (v, t) in leaf.parts.items():
        other.parts[tex] = ([(p[0] - 1.1, *p[1:]) for p in v], list(t))
    hit = Mesh()
    hit.box(-1.1, -0.05, 0, 1.1, 0.05, 2.5, "paint:grey", skip="ud")
    write("lobby_door", "Sliding doors", [("lobby_door_r", leaf, ""), ("lobby_door_l", other, "")], hit, "[lua_script]\nlobby_door.lua\n\n[lua_range]\n60\n\n")
    PLACES.append(("lobby_door", HALL[0] + 29, HALL[1] + 2.72, 0.0, 0))


def hinged_door():
    """The door between the lobby and the workshop, on its hinge at the origin."""
    leaf = Mesh()
    leaf.box(0, -0.025, 0.01, 1.16, 0.025, 2.13, "paint:orange", 0.008)
    for y, s in ((0.025, 1), (-0.025, -1)):
        leaf.box(0.36, min(y, y + s * 0.006), 1.2, 0.8, max(y, y + s * 0.006), 1.9, "paint:dark")
        front(leaf, 0.42, 0.5, 0.74, 0.82, y + s * 0.002, sheet(7), side=s)
        leaf.box(1.02, min(y, y + s * 0.07), 1.02, 1.05, max(y, y + s * 0.07), 1.05, "metal:steel")
        leaf.box(0.92, min(y + s * 0.05, y + s * 0.07), 1.02, 1.05, max(y + s * 0.05, y + s * 0.07), 1.05, "metal:steel")
    hit = Mesh()
    hit.box(0, -0.05, 0, 1.16, 0.05, 2.1, "paint:grey", skip="ud")
    write("inner_door", "Door to the workshop", [("inner_door", leaf, "[mouseevent]\nDepot door\n\n")], hit, "[lua_script]\ninner_door.lua\n\n[lua_range]\n50\n\n")
    PLACES.append(("inner_door", HALL[0] + 19.94, HALL[1] - 7.58, 0.0, 90))


def coffee():
    """A cup under the machine in the lobby, while somebody has one made."""
    cup = Mesh()
    cup.tube([(0, 0, 0.99), (0, 0, 1.07)], lambda i: (0.028, 0.038)[i], "paint:white", 16, caps=False)
    cup.cyl(0, 0, 0.99, 0.993, 0.028, "paint:white")
    drink = Mesh()
    drink.cyl(0, 0, 0.0, 0.002, 0.034, "paint:brown")
    write("coffee", "Coffee machine", [("coffee_cup", cup, ""), ("coffee_drink", drink, "")], None, "[lua_script]\ncoffee.lua\n\n[lua_range]\n30\n\n[openomsi_use]\nTake a coffee\n1.6\n-\n\n")
    PLACES.append(("coffee", HALL[0] + 20.68, HALL[1] - 10.475, 0.0, 0))


def shift_board():
    """The screen beside the departures, where a shift is taken."""
    m = Mesh()
    m.box(0, -0.27, 1.2, 0.05, 0.27, 1.56, "paint:black", 0.01)
    across(m, -0.24, 1.23, 0.24, 1.53, 0.052, sheet(3, 1, 160 / 256))
    m.box(0, -0.06, 1.08, 0.04, 0.06, 1.17, "paint:orange", 0.008)
    write("shift_board", "Screen of the shifts", [("shift_board", m, "")], None, "[lua_script]\nshift_board.lua\n\n[lua_range]\n30\n\n[openomsi_use]\nSee your shifts\n1.5\nshifts\n\n")
    PLACES.append(("shift_board", HALL[0] + 20.12, HALL[1] - 5.97, 0.0, 0))


def crane():
    """The bridge crane over the bays: it travels, its trolley and its hook move."""
    bridge, trolley, hook, rope = Mesh(), Mesh(), Mesh(), Mesh()
    for x in (-0.55, 0.55):
        bridge.box(x - 0.13, -14.1, -0.3, x + 0.13, 14.1, 0.25, "paint:yellow", 0.02)
    for y in (-14.0, 14.0):
        bridge.box(-1.3, y - 0.14, -0.32, 1.3, y + 0.14, 0.05, "paint:yellow", 0.03)
        for x in (-1.0, 1.0):
            bridge.tube([(x, y - 0.08, -0.32), (x, y + 0.08, -0.32)], 0.13, "metal:steel", 14)
    for y in (-9, 0, 9):
        for x in (-0.685, 0.685):
            s = 1 if x > 0 else -1
            across(bridge, y - 1.0, -0.2, y + 1.0, 0.15, x, HAZARD, "decal", s)
    trolley.box(-0.75, -0.5, 0.2, 0.75, 0.5, 0.33, "paint:dgrey", 0.02)
    trolley.tube([(-0.35, 0, 0.0), (0.35, 0, 0.0)], 0.2, "metal:steel", 18)
    trolley.box(0.36, -0.2, -0.2, 0.42, 0.2, 0.25, "paint:orange", 0.01)
    trolley.box(-0.42, -0.2, -0.2, -0.36, 0.2, 0.25, "paint:orange", 0.01)
    for x in (-0.09, 0.09):
        rope.tube([(x, 0, -1.0), (x, 0, 0.0)], 0.012, "metal:steel", 6)
    hook.box(-0.16, -0.09, -0.02, 0.16, 0.09, 0.3, "paint:yellow", 0.03)
    pts = [(0, 0, -0.02), (0, 0, -0.12), (0.07, 0, -0.17), (0.1, 0, -0.25), (0.05, 0, -0.33), (-0.03, 0, -0.35), (-0.09, 0, -0.29)]
    hook.tube(pts, 0.025, "metal:steel", 8)
    rails = Mesh()
    for y in (-14.0, 14.0):
        rails.ibeam((-26.4, y, -0.62), (28.2, y, -0.62), 0.16, 0.3, "paint:orange", 0.02)
        for i in range(7):
            X = -20.9 + 8 * i
            s = 1 if y > 0 else -1
            rails.beam((X, y, -0.86), (X, y + s * 0.75, -0.86), 0.16, 0.18, "paint:grey")
    write(
        "crane", "Workshop crane",
        [("crane_rails", rails, ""), ("crane_bridge", bridge, ""), ("crane_trolley", trolley, ""), ("crane_rope", rope, ""), ("crane_hook", hook, "")],
        None, "[lua_script]\ncrane.lua\n\n[lua_range]\n90\n\n",
    )
    PLACES.append(("crane", HALL[0] - 9.0, HALL[1] - 15.0, 6.15, 0))


# ---------------------------------------------------------------- the yard
def ground():
    """What one walks and drives on: the yard, the floors, pits and stairs."""
    m, lines, cut = Mesh(), Mesh(), Mesh()
    hx, hy = HALL
    pits = [(hx + x - 0.5, hy - 17.16, hx + x + 0.5, hy - 3) for x in PITS]
    inside = (hx - 36, hy - 30, hx + 20, hy)
    office = (hx + 20, hy - 12, hx + 38, hy + 2.8)
    apron = (hx - 36, hy, hx + 20, hy + 6)
    walk = (hx + 20, hy + 2.8, 216, hy + 6)
    def field(mat, rect, holes=(), z=0.0, step=20):
        for x0, y0, x1, y1 in _around(*rect, holes):
            nx, ny = max(1, math.ceil((x1 - x0) / step)), max(1, math.ceil((y1 - y0) / step))
            for i in range(nx):
                for j in range(ny):
                    a, b = x0 + (x1 - x0) * i / nx, x0 + (x1 - x0) * (i + 1) / nx
                    c, d = y0 + (y1 - y0) * j / ny, y0 + (y1 - y0) * (j + 1) / ny
                    m.poly(mat, [(a, c, z), (b, c, z), (b, d, z), (a, d, z)], UP)
    canopy = (92, 172, 176, 189)
    field("asphalt", (198.8, 200, 213.2, 216.9))
    for (ya, za), (yb, zb) in zip(((216.9, 0.0), (217.5, 0.155), (221.45, 0.155)), ((217.5, 0.155), (221.45, 0.155), (221.75, 0.003))):
        m.poly("asphalt", [(198.8, ya, za), (213.2, ya, za), (213.2, yb, zb), (198.8, yb, zb)], UP)
    long = (92, 122, 112.6, 166)
    field("asphalt", (90, 74, 216, 200), [inside, office, apron, walk, (hx + 20, hy - 30, hx + 38, hy - 12), canopy, long])
    field("conc", apron)
    field("conc", walk)
    field("conc", canopy)
    field("conc", long)
    field("epoxy", inside, pits)
    field("tile", office)
    for x in PITS:
        a, b = hx + x - 0.5, hx + x + 0.5
        y0, y1 = hy - 15, hy - 3
        m.poly("epoxy", [(a, y0, -1.5), (b, y0, -1.5), (b, y1, -1.5), (a, y1, -1.5)], UP)
        for i in range(8):
            Y, Z = y0 - 0.27 * i, -1.5 + 0.1875 * i
            m.poly("conc", [(a, Y, Z), (b, Y, Z), (b, Y, Z + 0.1875), (a, Y, Z + 0.1875)], NORTH)
            if i < 7:
                m.poly("tread", [(a, Y - 0.27, Z + 0.1875), (b, Y - 0.27, Z + 0.1875), (b, Y, Z + 0.1875), (a, Y, Z + 0.1875)], UP)
        # (its rim under the grass, which lies 0.1 m below the yard: over it nothing is cut)
        cut.box(a - 0.1, y0 - 2.26, -1.7, b + 0.1, y1 + 0.1, -0.12, "conc", skip="u")
    # the gallery and its stairs
    z = 3.2
    m.poly("tread", [(hx - 35.8, hy - 29.8, z), (hx - 12, hy - 29.8, z), (hx - 12, hy - 24.5, z), (hx - 35.8, hy - 24.5, z)], UP)
    n = 17
    for i in range(n):
        X, w, Z = hx - 12 + 4.8 * i / n, 4.8 / n, z * (1 - (i + 1) / n)
        m.poly("tread", [(X, hy - 25.9, Z), (X + w, hy - 25.9, Z), (X + w, hy - 24.7, Z), (X, hy - 24.7, Z)], UP)
    # ---- paint
    L = 0.012
    def line(x0, y0, x1, y1, c="white", z=L):
        lines.poly(f"paint:{c}", [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)], UP)
    for i, x in enumerate(BAYS):
        X = hx + x
        for s in (-1, 1):
            line(X + s * 2.35 - 0.05, hy - 16.5, X + s * 2.35 + 0.05, hy - 0.5, "yellow")
            for y0, y1 in ((-15.2, -2.8),) if x in PITS else ():
                a, b = (X + s * 0.56, X + s * 0.74) if s > 0 else (X - 0.74, X - 0.56)
                for k in range(6):
                    c, d = hy + y0 + (y1 - y0) * k / 6, hy + y0 + (y1 - y0) * (k + 1) / 6
                    lines.card("decal", [(b, c, L), (b, d, L), (a, d, L), (a, c, L)], HAZARD, UP)
        line(X - 2.4, hy - 16.6, X + 2.4, hy - 16.5, "yellow")
        flat(lines, X - 1.1, hy + 2.2, X + 1.1, hy + 4.4, L, ((i % 8) / 8, 0, (i % 8 + 1) / 8, 1 / 8), 2)
        flat(lines, X - 1.7, hy - 11, X + 1.7, hy - 3, L + 0.004, STAIN(i % 2 + (2 if i % 3 == 0 else 0)))
        flat(lines, X - 1.9, hy + 5, X + 1.9, hy + 15, L, STAIN(2 + i % 2))
    line(hx - 35.6, hy - 18.0, hx + 19.7, hy - 17.88, "green")
    line(hx - 35.6, hy - 19.6, hx + 19.7, hy - 19.48, "green")
    for k in range(7):
        x = hx - 32 + k * 8
        flat(lines, x + 3.4, hy - 19.4, x + 4.8, hy - 18.0, L, PERSON)
    # the yard: bays, a way for people, arrows round the workshop
    for i in range(20):
        x = 94 + 4.2 * i
        line(x - 0.05, 173, x + 0.05, 188.4)
        if i < 19:
            k = i + 1
            u, v = (k - 1) % 8 / 8, (k - 1) // 8 / 8
            flat(lines, x + 1.3, 170.2, x + 2.9, 171.8, L, (u, v, u + 1 / 8, v + 1 / 8))
            flat(lines, x + 0.3, 174, x + 3.9, 184, L + 0.004, STAIN((i * 7) % 4))
    for i in range(10):
        y = 122.2 + 4.8 * i
        line(92.4, y - 0.05, 112.2, y + 0.05)
        if i < 9:
            k = 20 + i
            u, v = (k - 1) % 8 / 8, (k - 1) // 8 / 8
            flat(lines, 113.2, y + 1.6, 114.8, y + 3.2, L, (u, v, u + 1 / 8, v + 1 / 8), 3)
    x0, x1 = 184.6, 187.4
    for k in range(int((172 - (hy + 6)) / 1.0)):
        y = hy + 6.3 + k
        if k % 2 == 0:
            line(x0, y, x1, y + 0.5)
    # tyre marks along the ways, oil, seams of tar, covers of the drains
    import random
    rnd = random.Random(4)
    for y, xs in ((118, range(118, 186, 13)), (128, range(118, 186, 13)), (155, range(98, 180, 13)), (194, range(98, 190, 13))):
        for x in xs:
            flat(lines, x, y + rnd.uniform(-1.5, 1.5), x + rnd.uniform(11, 17), y + 3.6, L, STAIN(2 + rnd.randrange(2)), 1)
    for x, ys in ((192.3, range(112, 196, 13)), (204.5, range(112, 196, 13)), (201.4, (186, 203)), (208.4, (186, 203)), (178, (128, 140))):
        for y in ys:
            flat(lines, x + rnd.uniform(-1, 1), y, x + 3.6, y + rnd.uniform(11, 16), L + 0.002, STAIN(2 + rnd.randrange(2)))
    for k in range(16):
        x, y, r = rnd.uniform(116, 212), rnd.uniform(112, 170), rnd.uniform(0.8, 2.2)
        flat(lines, x - r, y - r, x + r, y + r, L + 0.003, STAIN(k % 2))
    for x in (120, 141, 163, 183):
        y = 111.0
        while y < 171:
            nx, ny = x + rnd.uniform(-0.12, 0.12), y + rnd.uniform(2, 4)
            lines.poly("paint:black", [(x - 0.025, y, L), (x + 0.025, y, L), (nx + 0.025, ny, L), (nx - 0.025, ny, L)], UP)
            x, y = nx, ny
    for x, y in ((131, 142), (152, 142), (174, 142), (199, 128), (199, 170)):
        lines.box(x - 0.45, y - 0.3, -0.02, x + 0.45, y + 0.3, L, "metal:dgrey", skip="d")
        for i in range(6):
            line(x - 0.38, y - 0.24 + i * 0.09, x + 0.38, y - 0.2 + i * 0.09, "black", L + 0.002)
    for x, y, t in ((125, 158, 1), (165, 158, 1), (125, 126, 3), (165, 126, 3), (206, 150, 0), (206, 184, 0), (194, 184, 2), (194, 160, 2)):
        flat(lines, x - 1.1, y - 1.6, x + 1.1, y + 1.6, L, ARROW, t)
    text = "[rendertype]\nsurface\n\n[surface]\n\n[terrainhole]\ndepot_cut.o3d\n\n"
    cut.save(f"{OUT}/model/depot_cut.o3d")
    write("depot_ground", "Depot ground", [("depot_ground", m, "")], None, text, solid=False)
    write("depot_lines", "Depot floor markings", [("depot_lines", lines, "")], None, "[rendertype]\non_surface\n\n", solid=False)
    PLACES.append(("depot_ground", 0, 0, 0.0, 0))
    PLACES.append(("depot_lines", 0, 0, 0.0, 0))


def canopy():
    """The roof over the bays: steel trees, solar panels, light strips, chargers."""
    m, hit = Mesh(), Mesh()
    n, w = 19, 4.2
    x0, x1 = -1.0, n * w + 1.0
    for i in range(0, n + 1, 1):
        x = i * w
        m.beam((x, -8.2, 5.1), (x, 8.4, 5.75), 0.12, 0.22, "paint:white")
    trees = list(range(0, n + 1, 3)) + ([n] if n % 3 else [])
    for i in trees:
        x = i * w
        m.cyl(x, 7.6, 0, 4.4, 0.16, "paint:white", 18)
        m.cyl(x, 7.6, 0, 0.5, 0.24, "conc", 18)
        for dy, z in ((-7.5, 4.98), (-2.2, 5.2)):
            m.tube([(x, 7.6, 3.2 if dy < -5 else 3.9), (x, 7.6 + dy, z)], 0.075, "paint:white", 12)
        hit.box(x - 0.2, 7.4, 0, x + 0.2, 7.8, 4, "paint:grey", skip="ud")
    slope = lambda y: 5.2 + (y + 8.4) * (0.65 / 16.6)
    for k in range(8):
        y = -8.2 + k * 2.37
        m.beam((x0, y, slope(y) + 0.12), (x1, y, slope(y) + 0.12), 0.08, 0.12, "metal:galv")
    m.poly("paint:light", [(x0, -8.5, slope(-8.5) + 0.19), (x1, -8.5, slope(-8.5) + 0.19), (x1, 8.6, slope(8.6) + 0.19), (x0, 8.6, slope(8.6) + 0.19)], DOWN)
    cols, rows = 78, 8
    dx, dy = (x1 - x0) / cols, 17.1 / rows
    for i in range(0, cols):
        for j in range(rows):
            a, b, c, d = x0 + i * dx, x0 + (i + 1) * dx, -8.5 + j * dy, -8.5 + (j + 1) * dy
            m.poly("solar", [(a, c, slope(c) + 0.24), (b, c, slope(c) + 0.24), (b, d, slope(d) + 0.24), (a, d, slope(d) + 0.24)], UP, uv=[(0, 1), (1, 1), (1, 0), (0, 0)])
    for y, s in ((-8.55, -1), (8.65, 1)):
        m.box(x0 - 0.05, y - 0.05, slope(y) + 0.02, x1 + 0.05, y + 0.05, slope(y) + 0.3, "paint:orange" if s < 0 else "paint:white", 0.015)
    for x in (x0 - 0.05, x1 + 0.05):
        m.beam((x, -8.55, slope(-8.55) + 0.16), (x, 8.65, slope(8.65) + 0.16), 0.1, 0.28, "paint:white")
    for i in range(n):
        x = (i + 0.5) * w
        m.box(x - 0.05, -6.5, slope(-6.5) + 0.02, x + 0.05, -6.5, slope(-6.5) + 0.02, "paint:white")
        m.beam((x, -7.0, slope(-7) + 0.1), (x, -1.0, slope(-1) + 0.1), 0.12, 0.06, "paint:white")
        m.beam((x, -6.9, slope(-6.9) + 0.06), (x, -1.1, slope(-1.1) + 0.06), 0.08, 0.02, "lamp:warm")
        # number and charger at the head of the bay
        k = i + 1
        m.box(x - 0.42, -8.68, 4.35, x + 0.42, -8.62, 5.19, "paint:dark", 0.01)
        number(m, k, [(x - 0.38, -8.685, 4.4), (x + 0.38, -8.685, 4.4), (x + 0.38, -8.685, 5.14), (x - 0.38, -8.685, 5.14)], SOUTH)
        if i % 2 == 0 and i < n - 1:
            X = x + w / 2
            m.box(X - 0.42, 7.0, 0.0, X + 0.42, 8.0, 0.12, "conc", 0.02)
            m.box(X - 0.3, 7.3, 0.12, X + 0.3, 7.75, 1.95, "paint:white", 0.04)
            m.box(X - 0.27, 7.27, 1.25, X + 0.27, 7.3, 1.7, "paint:black", 0.01)
            m.box(X - 0.2, 7.262, 1.34, X + 0.2, 7.27, 1.62, "lamp:mint")
            m.box(X - 0.301, 7.4, 1.8, X + 0.301, 7.65, 1.9, "lamp:lime")
            m.card("decal", [(X - 0.16, 7.295, 0.7), (X + 0.16, 7.295, 0.7), (X + 0.16, 7.295, 1.02), (X - 0.16, 7.295, 1.02)], BOLT, SOUTH)
            for s in (-1, 1):
                m.box(X + s * 0.34 - 0.05, 7.4, 1.05, X + s * 0.34 + 0.05, 7.55, 1.25, "paint:dark", 0.02)
                loop = [(X + s * 0.36, 7.45, 1.1), (X + s * 0.42, 7.3, 0.7), (X + s * 0.5, 7.25, 0.3), (X + s * 0.55, 7.3, 0.16), (X + s * 0.5, 7.5, 0.2), (X + s * 0.42, 7.62, 0.5), (X + s * 0.32, 7.62, 0.9)]
                m.tube(loop, 0.024, "paint:black", 8)
            for s in (-1, 1):
                m.cyl(X + s * 0.6, 6.85, 0, 0.95, 0.06, "paint:yellow")
            hit.box(X - 0.45, 6.9, 0, X + 0.45, 8, 1.9, "paint:grey", skip="ud")
        m.box(x - 1.1, 6.2, 0.0, x + 1.1, 6.4, 0.13, "paint:yellow", 0.03)
    lamps = [(x * w * 3, -3, 4.8, 0.9, 0.86, 0.74, 5) for x in range(1, 7)]
    write("bus_port", "Bus port", [("bus_port", m, "")], hit, lights(lamps))
    PLACES.append(("bus_port", 94.0, 180.2, 0.0, 0))


def wash():
    """The bus wash one drives through; its gantry with the brushes is an object of its own."""
    m, see, hit = Mesh(), Mesh(), Mesh()
    L, W, H = 11.0, 3.3, 5.6
    for s in (-1, 1):
        x = s * W
        m.box(min(x, x + s * 0.2), -L, 0, max(x, x + s * 0.2), L, 0.7, "conc", 0.01)
        for k in range(12):
            y = -L + 2 * L * k / 11
            m.box(min(x, x + s * 0.2), y - 0.07, 0.7, max(x, x + s * 0.2), y + 0.07, H, "paint:blue", 0.01)
        for z in (0.7, 3.0, H - 0.15):
            m.box(min(x, x + s * 0.2) + 0.03, -L, z, max(x, x + s * 0.2) - 0.03, L, z + 0.12, "paint:blue")
        for f, d in ((1, 0.11), (-1, 0.09)):
            see.poly("ice", [(x + s * d, -L, 0.7), (x + s * d, L, 0.7), (x + s * d, L, H), (x + s * d, -L, H)], (f, 0, 0))
        hit.box(min(x, x + s * 0.2), -L, 0, max(x, x + s * 0.2), L, H, "paint:grey", skip="ud")
        m.box(min(s * 2.75, s * 2.85), -L + 0.5, 0.0, max(s * 2.75, s * 2.85), L - 0.5, 0.12, "metal:galv", 0.01)
        for e in (-1, 1):
            m.cyl(s * 2.6, e * (L + 0.9), 0, 1.1, 0.09, "paint:yellow")
            m.cyl(s * 2.6, e * (L + 0.9), 0.4, 0.6, 0.093, "paint:black")
    for k in range(12):
        y = -L + 2 * L * k / 11
        m.beam((-W - 0.1, y, H + 0.05), (W + 0.1, y, H + 0.05), 0.12, 0.2, "paint:blue")
    m.poly("paint:light", [(-W - 0.2, -L, H + 0.16), (W + 0.2, -L, H + 0.16), (W + 0.2, L, H + 0.16), (-W - 0.2, L, H + 0.16)], DOWN)
    m.box(-W - 0.35, -L - 0.2, H + 0.16, W + 0.35, L + 0.2, H + 0.34, "paint:white", 0.03)
    for s in (-1, 1):
        y = s * (L + 0.2)
        m.box(-W - 0.35, min(y, y - s * 0.25), 4.6, W + 0.35, max(y, y - s * 0.25), H + 0.9, "paint:blue", 0.03)
        front(m, -2.3, 5.35, 2.3, 6.45, y + s * 0.01, (0.501, 0.501, 0.999, 0.624), side=s)
        front(m, -0.8, 4.68, 0.8, 5.08, y + s * 0.01, (0.501, 0.626, 0.999, 0.749), side=s)
        for x in (-2.5, 2.5):
            m.box(x - 0.14, min(y, y + s * 0.09), 3.7, x + 0.14, max(y, y + s * 0.09), 4.5, "paint:black", 0.02)
            m.tube([(x, y + s * 0.09, 4.1), (x, y + s * 0.12, 4.1)], 0.1, "lamp:lime", 16)
    for y in (-7.5, -2.5, 2.5, 7.5):
        for x in (-2.7, 2.7):
            m.box(x - 0.08, y - 0.9, H - 0.02, x + 0.08, y + 0.9, H + 0.06, "lamp:glow", skip="u")
    # arches of nozzles, the drain, the machine room with its tanks
    for y in (-9.6, 9.6):
        m.tube([(-2.95, y, 0.2), (-2.95, y, 4.9), (2.95, y, 4.9), (2.95, y, 0.2)], 0.05, "metal:steel", 10)
        for k in range(7):
            for s in (-1, 1):
                m.tube([(s * 2.95, y, 0.7 + k * 0.6), (s * 2.8, y, 0.7 + k * 0.6)], 0.025, "paint:orange", 8)
    m.box(-0.25, -L + 0.4, 0.003, 0.25, L - 0.4, 0.016, "metal:dgrey")
    for k in range(70):
        y = -L + 0.5 + k * 0.3
        m.box(-0.22, y, 0.016, 0.22, y + 0.12, 0.024, "metal:galv")
    m.box(W + 0.2, -5, 0, W + 3.2, 5, 3.4, "paint:dark", 0.03)
    m.box(W + 0.15, -5.1, 3.4, W + 3.3, 5.1, 3.55, "paint:white", 0.03)
    across(m, -0.55, 0.05, 0.55, 2.2, W + 3.21, (0, 0, 0.001, 0.001), "window")
    m.box(W + 3.2, -0.55, 0, W + 3.24, 0.55, 2.15, "paint:orange", 0.01)
    for y in (2.4, 3.7):
        m.cyl(W + 3.95, y, 0, 2.3, 0.55, "paint:light", 24)
        m.cyl(W + 3.95, y, 2.3, 2.4, 0.2, "paint:blue", 14)
        m.tube([(W + 3.95, y - 0.0, 0.3), (W + 3.2, y, 0.3)], 0.05, "paint:blue", 8)
    hit.box(W + 0.2, -5, 0, W + 4.5, 5, 3, "paint:grey", skip="ud")
    # fuel, water and AdBlue on the other side
    m.box(-W - 3.6, -4.5, 0, -W - 2.4, 4.5, 0.15, "conc", 0.03)
    for y, c in ((-3.0, "blue"), (0.0, "orange"), (3.0, "green")):
        X = -W - 3.0
        m.box(X - 0.28, y - 0.45, 0.15, X + 0.28, y + 0.45, 1.75, "paint:white", 0.03)
        m.box(X - 0.285, y - 0.45, 1.45, X + 0.285, y + 0.45, 1.75, f"paint:{c}", 0.03)
        for s in (-1, 1):
            m.box(min(X + s * 0.28, X + s * 0.292), y - 0.3, 1.0, max(X + s * 0.28, X + s * 0.292), y + 0.3, 1.35, "paint:black", 0.004)
            m.box(min(X + s * 0.29, X + s * 0.297), y - 0.24, 1.16, max(X + s * 0.29, X + s * 0.297), y + 0.24, 1.3, "lamp:mint")
            m.tube([(X + s * 0.26, y + 0.47, 1.3), (X + s * 0.3, y + 0.62, 0.8), (X + s * 0.32, y + 0.66, 0.35), (X + s * 0.32, y + 0.58, 0.25), (X + s * 0.3, y + 0.52, 0.5), (X + s * 0.28, y + 0.5, 0.95)], 0.022, "paint:black", 8)
        for s in (-1, 1):
            m.cyl(X, y + s * 0.0 + (1.0 if s > 0 else -1.0), 0.15, 0.16, 0.05, "paint:yellow")
    for y in (-4.1, 4.1):
        m.cyl(-W - 3.0, y, 0.15, 5.0, 0.11, "paint:white", 16)
        hit.box(-W - 3.1, y - 0.1, 0, -W - 2.9, y + 0.1, 4, "paint:grey", skip="ud")
    m.box(-W - 5.6, -5.4, 5.0, -W - 0.5, 5.4, 5.35, "paint:white", 0.05)
    m.box(-W - 5.62, -5.42, 5.08, -W - 0.48, 5.42, 5.16, "paint:orange")
    for y in (-2.8, 2.8):
        for x in (-W - 4.6, -W - 1.6):
            m.box(x - 0.2, y - 0.6, 4.985, x + 0.2, y + 0.6, 5.0, "lamp:glow", skip="u")
    hit.box(-W - 3.3, -3.5, 0, -W - 2.7, 3.5, 1.7, "paint:grey", skip="ud")
    write("wash_hall", "Bus wash and fuel", [("wash_hall", m, ""), ("wash_hall_glass", see, "")], hit,
          "[petrolstation]\n\n" + lights([(0, -6, 5, 0.85, 0.93, 1, 5), (0, 6, 5, 0.85, 0.93, 1, 5), (-W - 3, 0, 4.7, 1, 0.92, 0.78, 6)]))
    PLACES.append(("wash_hall", 203.0, 128.0, 0.0, 0))
    # ---- the gantry
    frame, side, top = Mesh(), Mesh(), Mesh()
    for s in (-1, 1):
        frame.box(s * 2.8 - 0.1, -0.5, 0.14, s * 2.8 + 0.1, 0.5, 4.95, "paint:orange", 0.03)
        for y in (-0.35, 0.35):
            frame.tube([(s * 2.8 - 0.06, y, 0.14), (s * 2.8 + 0.06, y, 0.14)], 0.1, "metal:steel", 14)
    frame.box(-2.9, -0.5, 4.75, 2.9, 0.5, 5.15, "paint:orange", 0.03)
    frame.box(-0.5, -0.45, 5.15, 0.5, 0.45, 5.35, "paint:dgrey", 0.03)
    for s in (-1, 1):
        front(frame, -2.6, 4.82, 2.6, 5.08, s * 0.505, HAZARD, "decal", s)
    _brush(side, 0.55, 3.9, 0.52)
    _brush(top, -2.2, 2.2, 0.48, flat=True)
    write("wash_gantry", "Brushes of the bus wash",
          [("gantry", frame, ""), ("brush_side", side, ""), ("brush_side", side, ""), ("brush_top", top, "")],
          None, "[lua_script]\nwash_gantry.lua\n\n[lua_range]\n90\n\n")
    PLACES.append(("wash_gantry", 203.0, 128.0, 0.0, 0))


def _brush(m, a, b, r, flat=False):
    """A round brush in rings of bristles, on the z axis (or the x axis when flat)."""
    p = (lambda x, y, z: (z, x, y)) if flat else (lambda x, y, z: (x, y, z))
    m.tube([p(0, 0, a - 0.15), p(0, 0, b + 0.2)], 0.07, "metal:steel", 10)
    n, blades = int((b - a) / 0.24), 14
    for i in range(n):
        z = a + (b - a) * i / n
        h = (b - a) / n
        col = "paint:blue" if i % 3 else "paint:orange"
        for k in range(blades):
            t = 2 * math.pi * (k + (i % 2) * 0.5) / blades
            t2 = t + 0.16
            c = [(0.06, t, z), (r, t2, z - 0.05), (r, t2, z + h * 0.8), (0.06, t, z + h)]
            pts = [p(q * math.cos(s), q * math.sin(s), zz) for q, s, zz in c]
            nrm = p(-math.sin(t), math.cos(t), 0)
            m.poly(col, pts, nrm)
            m.poly(col, pts, tuple(-v for v in nrm))


def gate():
    """The way in: the porter's lodge on its island, a sign, two barriers."""
    m, see, hit = Mesh(), Mesh(), Mesh()
    m.box(-1.6, -6, 0, 1.6, 6, 0.15, "conc", 0.04)
    for e in (-1, 1):
        for k in range(3):
            m.cyl(-0.9 + k * 0.9, e * 6.6, 0, 1.0, 0.08, "paint:yellow")
            m.cyl(-0.9 + k * 0.9, e * 6.6, 0.45, 0.62, 0.083, "paint:black")
        hit.box(-1.0, e * 6.6 - 0.08, 0, 1.0, e * 6.6 + 0.08, 1, "paint:grey", skip="ud")
    hit.box(-1.3, -3, 0, 1.3, 3, 3, "paint:grey", skip="ud")
    x, y, z0, z1 = 1.25, 2.9, 0.15, 2.95
    m.box(-x, -y, z0, x, y, 1.05, "paint:dark", 0.02)
    m.box(-x - 0.5, -y - 0.6, z1, x + 0.5, y + 0.6, z1 + 0.22, "paint:white", 0.03)
    m.box(-x - 0.51, -y - 0.61, z1 + 0.05, x + 0.51, y + 0.61, z1 + 0.13, "paint:orange")
    for a in (-x, x):
        for b in (-y, -y / 3, y / 3, y):
            m.box(a - 0.05, b - 0.05, 1.05, a + 0.05, b + 0.05, z1, "paint:dark", 0.01)
        see.poly("glass", [(a, -y, 1.05), (a, y, 1.05), (a, y, z1), (a, -y, z1)], (1 if a > 0 else -1, 0, 0))
    for b in (-y, y):
        see.poly("glass", [(-x, b, 1.05), (x, b, 1.05), (x, b, z1), (-x, b, z1)], (0, 1 if b > 0 else -1, 0))
    m.poly("epoxy", [(-x, -y, 1.0), (x, -y, 1.0), (x, y, 1.0), (-x, y, 1.0)], UP)
    m.poly("paint:light", [(-x, -y, z1 - 0.01), (x, -y, z1 - 0.01), (x, y, z1 - 0.01), (-x, y, z1 - 0.01)], DOWN)
    m.box(-0.1, -1.6, z1 - 0.05, 0.1, 1.6, z1 - 0.01, "lamp:glow", skip="u")
    m.box(-0.9, -1.8, 1.1, 0.9, -1.1, 1.14, "wood")
    for b in (-0.4, 0.4):
        m.box(b - 0.26, -1.55, 1.2, b + 0.26, -1.52, 1.56, "paint:black", 0.006)
        front(m, b - 0.24, 1.22, b + 0.24, 1.54, -1.515, sheet(3, 1, 160 / 256))
    m.add_prop(PROPS["camera"], 0, y + 0.3, z1 + 0.2, 0)
    # the sign by the road
    m.at(9.6, 9.0, 0)
    m.box(-0.35, -1.7, 0, 0.35, 1.7, 0.3, "conc", 0.03)
    m.box(-0.22, -1.5, 0.3, 0.22, 1.5, 5.4, "paint:dark", 0.03)
    m.box(-0.24, -1.5, 5.0, 0.24, 1.5, 5.4, "paint:orange", 0.03)
    for s in (-1, 1):
        across(m, -1.4, 1.4, 1.4, 2.1, s * 0.225, (0.001, 0.501, 0.499, 0.624), side=s)
    m.at()
    hit.box(9.2, 7.3, 0, 10.0, 10.7, 3, "paint:grey", skip="ud")
    write("gate_lodge", "Porter's lodge", [("gate_lodge", m, ""), ("gate_lodge_glass", see, "")], hit, lights([(0, 0, 3.6, 1, 0.88, 0.68, 6)]))
    PLACES.append(("gate_lodge", 206.0, 199.0, 0.0, 0))
    # ---- a barrier: its arm points along +x from the post
    post, arm = Mesh(), Mesh()
    post.box(-0.2, -0.2, 0, 0.2, 0.2, 1.05, "paint:orange", 0.03)
    post.box(-0.22, -0.22, 1.05, 0.22, 0.22, 1.1, "paint:dark", 0.015)
    post.tube([(0, 0, 1.1), (0, 0, 1.22)], 0.06, "lamp:amber", 14)
    post.box(4.55, -0.05, 0, 4.65, 0.05, 0.82, "paint:dark", 0.01)
    post.box(4.5, -0.09, 0.82, 4.7, 0.09, 0.86, "paint:dark")
    arm.box(-0.45, 0.2, 0.84, 0.35, 0.3, 1.0, "paint:dark", 0.02)
    arm.box(0.3, 0.215, 0.87, 4.7, 0.285, 0.97, "paint:white", 0.012)
    for k in range(5):
        arm.box(0.55 + k * 0.86, 0.212, 0.867, 0.98 + k * 0.86, 0.288, 0.973, "paint:red")
    for k in range(9):
        arm.box(0.6 + k * 0.48, 0.24, 0.35, 0.62 + k * 0.48, 0.26, 0.87, "paint:white")
    hits = Mesh()
    hits.box(0.4, 0.2, 0.3, 4.6, 0.3, 1.0, "paint:grey", skip="ud")
    write("barrier", "Barrier", [("barrier_post", post, ""), ("barrier_arm", arm, "")], hits, "[lua_script]\nbarrier.lua\n\n[lua_range]\n120\n\n")
    PLACES.append(("barrier", 208.0, 197.0, 0.0, 0))
    PLACES.append(("barrier", 204.0, 201.0, 0.0, 180))


def names():
    """The player's company on the front, in the lobby and on the sign by the road: the game draws
    its name where `openomsi_company` stands."""
    for file, w, h, places in (
        ("name_front", 22.0, 2.0, [(HALL[0] - 8, HALL[1] + 0.13, 7.0, 0)]),
        ("name_lobby", 6.4, 0.8, [(HALL[0] + 29, HALL[1] - 11.9, 1.68, 0)]),
        ("name_sign", 2.8, 0.7, [(215.6 + 0.24, 208.0, 2.5, -90), (215.6 - 0.24, 208.0, 2.5, 90)]),
    ):
        m = Mesh()
        m.card("name", [(w / 2, 0, 0), (-w / 2, 0, 0), (-w / 2, 0, h), (w / 2, 0, h)], (0, 0, 1, 1), NORTH)
        text = f"[texttexture]\nopenomsi_company\n\n1024\n{int(1024 * h / w)}\n0\n255\n255\n255\n\n"
        write(file, "The company's name", [(file, m, "")], None, text, mode=0, solid=False)
        PLACES.extend((file, *at) for at in places)


def fence():
    """Panels of steel mesh round the yard, and a hedge along the street."""
    m, hit = Mesh(), Mesh()
    runs = [((88.5, 201.5), (199.0, 201.5)), ((213.0, 201.5), (219, 201.5)), ((219, 201.5), (219, 72.5)), ((219, 72.5), (88.5, 72.5)), ((88.5, 72.5), (88.5, 201.5))]
    for (xa, ya), (xb, yb) in runs:
        d = math.hypot(xb - xa, yb - ya)
        n = round(d / 2.5)
        at = lambda t: (xa + (xb - xa) * t, ya + (yb - ya) * t)
        for i in range(n + 1):
            x, y = at(i / n)
            m.box(x - 0.035, y - 0.035, 0, x + 0.035, y + 0.035, 2.1, "paint:dgrey", skip="d")
        nrm = ((yb - ya) / d, -(xb - xa) / d, 0)
        for i in range(n):
            (a, b), (c, e) = at(i / n), at((i + 1) / n)
            for s in (1, -1):
                o = 0.004 * s
                p = [(a + nrm[0] * o, b + nrm[1] * o), (c + nrm[0] * o, e + nrm[1] * o)]
                m.poly("mesh", [(*p[0], 0.05), (*p[1], 0.05), (*p[1], 2.0), (*p[0], 2.0)], tuple(s * v for v in nrm), uv=[(0, 0), (2.5, 0), (2.5, 1.95), (0, 1.95)] if s > 0 else [(2.5, 0), (0, 0), (0, 1.95), (2.5, 1.95)])
        hit.box(min(xa, xb) - 0.03, min(ya, yb) - 0.03, 0, max(xa, xb) + 0.03, max(ya, yb) + 0.03, 2, "paint:grey", skip="ud")
    write("yard_fence", "Depot fence", [("yard_fence", m, "")], hit)
    PLACES.append(("yard_fence", 0, 0, 0.0, 0))


def corner():
    """Outside: planters and benches before the offices, bicycles under their roof."""
    m, hit = Mesh(), Mesh()
    for x in (-7.2, -4.4, 4.4, 7.2):
        m.box(x - 1.0, -0.45, 0, x + 1.0, 0.45, 0.55, "paint:dark", 0.03)
        m.box(x - 0.95, -0.4, 0.5, x + 0.95, 0.4, 0.52, "paint:brown")
        for k in range(2):
            m.add_prop(PROPS["bush"], x - 0.45 + 0.9 * k, 0.05 * (k % 2), 0.5, 70 * k + x * 10, 0.95)
        hit.box(x - 1, -0.45, 0, x + 1, 0.45, 1, "paint:grey", skip="ud")
    for x in (10.5, 13.5):
        for a in (-0.7, 0.7):
            m.box(x + a - 0.04, -0.2, 0, x + a + 0.04, 0.2, 0.42, "paint:dark", 0.01)
        for k in range(4):
            m.box(x - 0.95, -0.24 + k * 0.125, 0.42, x + 0.95, -0.14 + k * 0.125, 0.46, "wood", 0.008)
        hit.box(x - 0.95, -0.24, 0, x + 0.95, 0.26, 0.9, "paint:grey", skip="ud")
    write("planters", "Planters and benches", [("planters", m, "")], hit)
    PLACES.append(("planters", HALL[0] + 29, HALL[1] + 6.8, 0.0, 0))


def main():
    os.makedirs(f"{OUT}/model", exist_ok=True)
    for make in (hall, door, sliding_door, hinged_door, crane, ground, canopy, wash, gate, names, fence, corner):
        make()
    with open(f"{os.path.dirname(sys.argv[1])}/raw/tex/tree_sizes.json") as f:
        around.make(write, PLACES, json.load(f))
    coffee()
    shift_board()
    with open(f"{OUT}/places.json", "w") as f:
        json.dump(PLACES, f)


main()
