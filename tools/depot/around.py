"""What lies round the depot: the street's far ends, a business park, woods, fields and a town far off.

Plan as in build.py: x east, y north, the street runs along y = 226 before the gate.
"""
import math
import random

from kit import Mesh

UP = (0, 0, 1)
CLAD, DARK, BRICK, OFFICE, FLATS, DOCKS, GLASS = range(7)  # the rows of d_walls.jpg
STREET = 226.0
MIDDLE = (150.0, 150.0)
# the buildings: x0, y0, x1, y1
DEPOT_LORRIES = (-34, 264, 86, 308)
OFFICES = (108, 258, 166, 274)
GARAGE = (186, 256, 226, 276)
STORE = (252, 262, 326, 298)
FACTORY = (256, 96, 300, 188)
PLANT = (6, 92, 62, 190)

# parked cars: x, y, heading
CARS = [(110.5 + 2.7 * i, 243.2, 0) for i in (0, 1, 3, 4, 7, 9, 10, 13, 16)]
CARS += [(190.4 + 3.1 * i, 246.0, 180) for i in (0, 1, 2, 8, 9)]
CARS += [(229.4, 112 + 2.8 * i, 90) for i in (0, 2, 3, 6, 9, 14, 15, 19)]
CARS += [(79.4, 120 + 2.8 * i, 270) for i in (1, 2, 5, 11, 12)]
# trees of their own: beside the street, on the lawns, along the fence, in the meadow
AVENUE = [x for x in range(-26, 340, 24) if not (176 < x < 236 or 16 < x < 34 or 62 < x < 84 or 258 < x < 278)]
LAWN = [(100, 247), (173, 249), (240, 250), (253, 206), (224.5, 92), (224.5, 146), (85, 90), (86, 150), (30, 208), (14, 205), (52, 209)]
MEADOW = [(20, 60), (76, 62), (118, 36), (171, 41), (236, 38), (301, 45)]
# (x, y, heading, length, radius: right above nought) of the street's pieces
ROAD = [(-40, STREET, 90, 380, 0), (340, STREET, 90, 94.25, -60), (400, 286, 0, 180, 0), (-40, STREET, 270, 94.25, 60), (-100, 286, 0, 180, 0)]


def side(m, p, q, z, row, h=4.0, start=0.0, mat="walls"):
    """A strip of wall from p to q as seen from outside (left to right), `h` high at most 4 m."""
    d = math.hypot(q[0] - p[0], q[1] - p[1])
    n = ((q[1] - p[1]) / d, -(q[0] - p[0]) / d, 0)
    e = 2 / 2048
    v1, u0, u1 = (row + 1) / 8 - e, start / 16, (start + d) / 16
    v0 = v1 - (h / 4) * (1 / 8 - 2 * e)
    m.poly(mat, [(*p, z), (*q, z), (*q, z + h), (*p, z + h)], n, uv=[(u0, v1), (u1, v1), (u1, v0), (u0, v0)])


def block(m, rect, rows, z=0.0, last=4.0, roof="conc", rim="paint:dgrey", only=None):
    """A building: `rows` from the ground up, or {side: rows} with "" for the other sides."""
    x0, y0, x1, y1 = rect
    sides = {"s": ((x0, y0), (x1, y0)), "e": ((x1, y0), (x1, y1)), "n": ((x1, y1), (x0, y1)), "w": ((x0, y1), (x0, y0))}
    rows = rows if isinstance(rows, dict) else {"": rows}
    top = 0
    for key, (p, q) in sides.items():
        mine = rows.get(key, rows[""])
        for k, row in enumerate(mine):
            side(m, p, q, z + 4 * k, row, last if k == len(mine) - 1 else 4.0)
        top = z + 4 * (len(mine) - 1) + last
    m.poly(roof, [(x0, y0, top - 0.35), (x1, y0, top - 0.35), (x1, y1, top - 0.35), (x0, y1, top - 0.35)], UP)
    if rim:
        t, a, b = 0.3, top - 0.35, top + 0.12
        for r in ((x0 - 0.06, y0 - 0.06, x1 + 0.06, y0 + t), (x0 - 0.06, y1 - t, x1 + 0.06, y1 + 0.06), (x0 - 0.06, y0 + t, x0 + t, y1 - t), (x1 - t, y0 + t, x1 + 0.06, y1 - t)):
            m.box(r[0], r[1], a, r[2], r[3], b, rim, skip="d")
    return top


def cell(m, p, q, z0, z1, u0, v0, u1, v1):
    """A picture of the last row of d_walls.jpg (pixels) on a wall from p to q."""
    d = math.hypot(q[0] - p[0], q[1] - p[1])
    n = ((q[1] - p[1]) / d, -(q[0] - p[0]) / d, 0)
    m.poly("walls", [(*p, z0), (*q, z0), (*q, z1), (*p, z1)], n, uv=[(u0 / 1024, v1 / 2048), (u1 / 1024, v1 / 2048), (u1 / 1024, v0 / 2048), (u0 / 1024, v0 / 2048)])


LOGISTICS, SERVICE = (3, 1795, 509, 1917), (3, 1923, 509, 2045)
SHUTTER, SKYLIGHT, STOP, DOOR = (514, 1794, 766, 2046), (770, 1794, 894, 1918), (899, 1795, 1021, 1917), (770, 1922, 894, 2046)


def lights_on_roof(m, rect, z, n, k):
    """Roof lights and air conditioners in n x k."""
    x0, y0, x1, y1 = rect
    for i in range(n):
        for j in range(k):
            x, y = x0 + (x1 - x0) * (i + 0.5) / n, y0 + (y1 - y0) * (j + 0.5) / k
            if (i + 2 * j) % 5 == 4:
                m.box(x - 1.3, y - 0.9, z, x + 1.3, y + 0.9, z + 1.3, "paint:light", skip="d")
                continue
            m.box(x - 1.1, y - 1.1, z, x + 1.1, y + 1.1, z + 0.45, "paint:grey", skip="du")
            u0, v0, u1, v1 = SKYLIGHT
            m.poly("walls", [(x - 1.1, y - 1.1, z + 0.45), (x + 1.1, y - 1.1, z + 0.45), (x + 1.1, y + 1.1, z + 0.45), (x - 1.1, y + 1.1, z + 0.45)], UP,
                   uv=[(u0 / 1024, v1 / 2048), (u1 / 1024, v1 / 2048), (u1 / 1024, v0 / 2048), (u0 / 1024, v0 / 2048)])


def solid(hit, rect, z=6.0):
    hit.box(rect[0], rect[1], 0, rect[2], rect[3], z, "paint:grey", skip="ud")


def trailer(m, hit, x, y, colour):
    """A trailer backed up to a loading bay, its nose to the south."""
    m.box(x - 1.27, y - 13.4, 1.15, x + 1.27, y, 3.95, f"paint:{colour}")
    m.box(x - 1.1, y - 13.2, 0.95, x + 1.1, y - 0.2, 1.15, "paint:dark", skip="u")
    for a in (-4.6, -3.3, -2.0):
        for s in (-1, 1):
            m.tube([(x + s * 0.82, y + a, 0.52), (x + s * 1.2, y + a, 0.52)], 0.5, "paint:black", 9)
    for s in (-1, 1):
        m.box(x + s * 0.8 - 0.06, y - 10.6, 0.06, x + s * 0.8 + 0.06, y - 10.4, 1.0, "paint:dgrey", skip="du")
    solid(hit, (x - 1.3, y - 13.4, x + 1.3, y), 3)


def hedge(m, p, q, h=1.7):
    """A cut hedge: solid, as leaves with holes cost several times more."""
    d = math.hypot(q[0] - p[0], q[1] - p[1])
    n = max(1, round(d / 1.3))
    dx, dy = (q[0] - p[0]) / d, (q[1] - p[1]) / d

    def at(i, off, z):
        k = math.sin(i * 12.9898 + off * 78.233) * 43758.5453
        k -= math.floor(k)
        a, w = d * i / n, off * (0.42 if z else 0.5) * (0.85 + 0.3 * k)
        return (p[0] + dx * a - dy * w, p[1] + dy * a + dx * w, z and z * (0.93 + 0.14 * k))

    soft = lambda s: (-dy * s * 0.5, dx * s * 0.5, 0.86)
    for i in range(n):
        a, b = d * i / n / 3, d * (i + 1) / n / 3
        for s in (1, -1):
            m.poly("leaves", [at(i, s, 0), at(i + 1, s, 0), at(i + 1, s, h), at(i, s, h)], (-dy * s, dx * s, 0.1), [soft(s)] * 4, [(a, h / 3), (b, h / 3), (b, 0), (a, 0)])
        m.poly("leaves", [at(i, -1, h), at(i + 1, -1, h), at(i + 1, 1, h), at(i, 1, h)], UP, uv=[(a, 0), (b, 0), (b, 0.3), (a, 0.3)])
    for i, s in ((0, -1), (n, 1)):
        m.poly("leaves", [at(i, -1, 0), at(i, 1, 0), at(i, 1, h), at(i, -1, h)], (dx * s, dy * s, 0), uv=[(0, h / 3), (0.3, h / 3), (0.3, 0), (0, 0)])


def _card(m, p, q, z, h, k, turned=0):
    """Tree picture k upright from p to q, from both sides; lit as a round crown is."""
    u0, v0 = (k % 4) / 4 + 3 / 1024, (k // 4) / 2 + 3 / 512
    u1, v1 = u0 + 250 / 1024, v0 + 249 / 512
    if turned:
        u0, u1 = u1, u0
    d = math.hypot(q[0] - p[0], q[1] - p[1])
    n = ((q[1] - p[1]) / d, -(q[0] - p[0]) / d)
    for s in (1, -1):
        soft = (n[0] * s * 0.45, n[1] * s * 0.45, 0.893)
        m.poly("woods", [(*p, z), (*q, z), (*q, z + h), (*p, z + h)], (n[0] * s, n[1] * s, 0), [soft] * 4, [(u0, v1), (u1, v1), (u1, v0), (u0, v0)])


def tree(m, k, x, y, h, turn, sizes, cross=True, z=-0.1):
    w = h * sizes[k][0] / sizes[k][1] / 2
    for a in (turn, turn + 90) if cross else (turn,):
        c, s = math.cos(math.radians(a)) * w, math.sin(math.radians(a)) * w
        _card(m, (x - c, y - s), (x + c, y + s), z, h, k, int(turn) % 2)


def _car(m, hit, x, y, heading, k):
    """A parked car of some 250 triangles, its windows dark and not see-through."""
    colour = "paint:" + ("light", "navy", "dgrey", "red", "white", "black", "steel", "green", "blue", "cream")[k * 7 % 10]
    estate = k % 3 == 1
    m.at(x, y, 0.0, -heading)
    # (from the tail to the nose: y, half width, sill, shoulder, middle of the top)
    body = [(-2.12, 0.70, 0.34, 0.74, 0.78), (-2.02, 0.80, 0.24, 0.86, 0.92), (-1.3, 0.85, 0.2, 0.9, 0.95), (0.9, 0.85, 0.2, 0.88, 0.94),
            (1.75, 0.82, 0.22, 0.74, 0.82), (2.05, 0.72, 0.28, 0.62, 0.68), (2.14, 0.62, 0.34, 0.54, 0.56)]
    roof = [(-2.0 if estate else -1.75, 0.76, 0.88), (-1.72 if estate else -0.95, 0.60, 1.40), (0.05, 0.60, 1.43), (0.95, 0.74, 0.90)]
    ring = lambda s: [(-s[1] * 0.94, s[0], s[2]), (-s[1], s[0], (s[2] + s[3]) / 2), (-s[1] * 0.93, s[0], s[3]), (0, s[0], s[4]),
                      (s[1] * 0.93, s[0], s[3]), (s[1], s[0], (s[2] + s[3]) / 2), (s[1] * 0.94, s[0], s[2])]
    round_ = [(-0.8, 0, -0.6), (-1, 0, 0.1), (-0.5, 0, 0.85), (0, 0, 1), (0.5, 0, 0.85), (1, 0, 0.1), (0.8, 0, -0.6)]
    for a, b in zip(body, body[1:]):
        p, q = ring(a), ring(b)
        for i in range(6):
            n = tuple(round_[i][j] + round_[i + 1][j] for j in range(3))
            m.poly(colour, [p[i], q[i], q[i + 1], p[i + 1]], n, [round_[i], round_[i], round_[i + 1], round_[i + 1]])
    m.poly(colour, ring(body[0]), (0, -1, 0))
    m.poly(colour, ring(body[-1]), (0, 1, 0))
    for a, b in zip(roof, roof[1:]):
        flat = a[2] > 1.3 and b[2] > 1.3
        m.poly(colour if flat else "metal:black", [(-a[1], a[0], a[2]), (a[1], a[0], a[2]), (b[1], b[0], b[2]), (-b[1], b[0], b[2])], (0, b[0] - a[0] if flat else a[2] - b[2], 1))
    for s in (-1, 1):
        m.poly("metal:black", [(s * r[1], r[0], r[2]) for r in roof], (s, 0, 0.2))
        # (the pillars and the frame along the roof)
        for (a, b) in ((roof[0], roof[1]), (roof[2], roof[3]), ((-0.42, 0.75, 0.89), (-0.42, 0.61, 1.42)), (roof[1], roof[2])):
            w = (0, 0, 0.035) if a[2] == b[2] or min(a[2], b[2]) > 1.3 else (0, 0.035, 0)
            m.poly(colour, [(s * (r[1] + 0.012), r[0] + e * w[1], r[2] + e * w[2]) for r, e in ((a, -1), (b, -1), (b, 1), (a, 1))], (s, 0, 0.2))
        for w in (-1.32, 1.36):
            m.poly("paint:black", [(s * 0.862, w + 0.37 * math.cos(t), 0.31 + 0.37 * math.sin(t)) for t in (math.pi * i / 6 for i in range(7))], (s, 0, 0))
            m.tube([(s * 0.68, w, 0.31), (s * 0.872, w, 0.31)], 0.31, "paint:rubber", 9, caps=False)
            m.poly("paint:rubber", [(s * 0.872, w + 0.31 * math.cos(t), 0.31 + 0.31 * math.sin(t)) for t in (2 * math.pi * i / 9 for i in range(9))], (s, 0, 0))
            m.poly("paint:galv", [(s * 0.876, w + 0.2 * math.cos(t), 0.31 + 0.2 * math.sin(t)) for t in (2 * math.pi * i / 8 for i in range(8))], (s, 0, 0))
        m.box(s * 0.62 - 0.14, 2.0, 0.52, s * 0.62 + 0.06, 2.1, 0.64, "paint:white", skip="sd")
        m.box(s * 0.65 - 0.09, -2.125, 0.62, s * 0.65 + 0.09, -2.04, 0.74, "paint:red", skip="nd")
        m.box(s * 0.84 - 0.09, 0.58, 0.9, s * 0.84 + 0.09, 0.68, 1.01, colour)
    for a in (-2.15, 2.15):
        m.box(-0.26, a - 0.02, 0.4, 0.26, a + 0.02, 0.51, "paint:white", skip="d")
    m.poly("paint:black", [(a * 0.92, b * 2.2, 0.012) for a, b in ((-1, -0.94), (-0.9, -1), (0.9, -1), (1, -0.94), (1, 0.94), (0.9, 1), (-0.9, 1), (-1, 0.94))], UP)
    m.at()
    long = heading % 180 == 0
    solid(hit, (x - (0.87 if long else 2.14), y - (2.14 if long else 0.87), x + (0.87 if long else 2.14), y + (2.14 if long else 0.87)), 1.4)


def cars(write, places):
    hit, groups = Mesh(), [Mesh() for _ in range(3)]
    for k, (x, y, heading) in enumerate(CARS):
        _car(groups[0 if y > STREET else 1 if x > MIDDLE[0] else 2], hit, x, y, heading, k)
    write("cars", "Parked cars", [(f"cars_{i + 1}", m, "") for i, m in enumerate(groups)], hit, shadow=False)
    places.append(("cars", 0, 0, -0.04, 0))


def lots(write, places):
    """The ground of the plots, their ways across the pavement, the path through the meadow."""
    m, lines = Mesh(), Mesh()
    z = 0.06

    def field(mat, x0, y0, x1, y1, z=z, step=24):
        nx, ny = max(1, math.ceil((x1 - x0) / step)), max(1, math.ceil((y1 - y0) / step))
        for i in range(nx):
            for j in range(ny):
                a, b = x0 + (x1 - x0) * i / nx, x0 + (x1 - x0) * (i + 1) / nx
                c, d = y0 + (y1 - y0) * j / ny, y0 + (y1 - y0) * (j + 1) / ny
                m.poly(mat, [(a, c, z), (b, c, z), (b, d, z), (a, d, z)], UP)

    def way(x0, x1, north, to):
        """From the kerb over the pavement down to a plot's edge at y = `to`."""
        s = 1 if north else -1
        k = STREET + s * 4.5
        for (ya, za), (yb, zb) in zip(((k, 0.262), (k + s * 4, 0.262)), ((k + s * 4, 0.262), (to, z))):
            m.poly("conc", [(x0, ya, za), (x1, ya, za), (x1, yb, zb), (x0, yb, zb)], UP)

    field("asphalt", -40, 238, 92, DEPOT_LORRIES[1])
    way(18, 32, True, 238)
    field("asphalt", 106, 239.5, 168, 250.5)
    way(134, 141, True, 239.5)
    field("conc", 134, 250.5, 140, OFFICES[1])
    field("conc", 182, 238, 232, GARAGE[1])
    way(202, 212, True, 238)
    field("gravel", 246, 238, 332, STORE[1])
    field("asphalt", 262, 238, 274, STORE[1], z + 0.02)
    way(262, 274, True, 238)
    field("asphalt", 226, 88, FACTORY[0], 200)
    way(236, 246, False, 200)
    field("asphalt", PLANT[2], 86, 84, 204)
    field("asphalt", -4, 86, PLANT[2], PLANT[1])
    way(66, 76, False, 204)
    # the path: from the street round the depot's back, through the meadow
    pts = [(222.6, 217), (222.6, 78), (216, 66), (190, 56), (150, 52), (110, 54), (70, 49), (20, 51), (-60, 44)]
    for (ax, ay), (bx, by) in zip(pts, pts[1:]):
        d = math.hypot(bx - ax, by - ay)
        nx, ny = -(by - ay) / d * 1.1, (bx - ax) / d * 1.1
        ex, ey = (bx - ax) / d * 0.5, (by - ay) / d * 0.5
        m.poly("gravel", [(ax + nx - ex, ay + ny - ey, 0.045), (bx + nx + ex, by + ny + ey, 0.045), (bx - nx + ex, by - ny + ey, 0.045), (ax - nx - ex, ay - ny - ey, 0.045)], UP)
    # paint
    def line(x0, y0, x1, y1, z=z + 0.014):
        lines.poly("paint:white", [(x0, y0, z), (x1, y0, z), (x1, y1, z), (x0, y1, z)], UP)
    for i in range(20):
        line(109.1 + 2.7 * i, 240.4, 109.2 + 2.7 * i, 245.4)
    for i in range(23):
        line(226.8, 110.55 + 2.8 * i, 231.8, 110.65 + 2.8 * i)
    for i in range(16):
        line(77, 118.55 + 2.8 * i, 82, 118.65 + 2.8 * i)
    for i in range(13):
        line(188.8 + 3.1 * i, 243.2, 188.9 + 3.1 * i, 248.6)
    for i in range(15):
        line(-32.06 + 8 * i, 247, -31.94 + 8 * i, 263)
    write("lots", "Plots round the depot", [("lots", m, "")], None, "[rendertype]\nsurface\n\n[surface]\n\n", solid=False, shadow=False)
    write("lots_lines", "Markings on the plots", [("lots_lines", lines, "")], None, "[rendertype]\non_surface\n\n", solid=False, shadow=False)
    places += [("lots", 0, 0, -0.1, 0), ("lots_lines", 0, 0, -0.1, 0)]


def north(write, places, sizes):
    """Across the street: a haulier, offices, a garage opposite the gate, a builders' store; the bus stop."""
    m, green, hit = Mesh(), Mesh(), Mesh()
    x0, y0, x1, y1 = DEPOT_LORRIES
    top = block(m, DEPOT_LORRIES, {"": [CLAD, CLAD, DARK], "s": [DOCKS, CLAD, DARK]}, last=3.2)
    lights_on_roof(m, DEPOT_LORRIES, top - 0.35, 9, 3)
    cell(m, (x0 + 6, y0 - 0.12), (x0 + 24, y0 - 0.12), 5.6, 10.1, *LOGISTICS)
    solid(hit, DEPOT_LORRIES)
    for k, colour in ((2, "white"), (3, "blue"), (7, "light"), (8, "white"), (12, "red"), (20, "cream"), (24, "white")):
        trailer(m, hit, x0 + 2 + 4 * k, y0 - 0.2, colour)
    top = block(m, (x1, y0 + 8, x1 + 9, y1 - 6), [OFFICE, OFFICE], last=3.6)
    solid(hit, (x1, y0 + 8, x1 + 9, y1 - 6))

    x0, y0, x1, y1 = OFFICES
    top = block(m, OFFICES, {"": [OFFICE] * 4, "s": [GLASS] + [OFFICE] * 3}, last=3.7)
    block(m, (x0 + 20, y0 - 3.5, x0 + 38, y0 + 6), [GLASS, OFFICE, OFFICE, OFFICE, DARK], last=2.6)
    m.box(x0 + 24, y0 - 6.4, 3.3, x0 + 34, y0 - 3.4, 3.6, "paint:dark")
    for a in (24.4, 33.6):
        m.cyl(x0 + a, y0 - 6, 0, 3.3, 0.09, "metal:steel", 8)
    lights_on_roof(m, (x0, y0, x0 + 20, y1), top - 0.35, 3, 1)
    lights_on_roof(m, (x0 + 38, y0 + 4, x1, y1), top - 0.35, 3, 1)
    solid(hit, OFFICES)
    solid(hit, (x0 + 20, y0 - 3.5, x0 + 38, y0))

    x0, y0, x1, y1 = GARAGE
    top = block(m, (x0, y0, x0 + 17, y1), {"": [CLAD, DARK], "s": [GLASS, DARK], "w": [GLASS, DARK]}, last=1.6)
    block(m, (x0 + 17, y0 + 2, x1, y1), [CLAD, DARK], last=1.0)
    for k in range(4):
        a = x0 + 18.4 + 5.5 * k
        cell(m, (a, y0 + 1.96), (a + 4.4, y0 + 1.96), 0, 3.7, *SHUTTER)
    cell(m, (x0 + 21, y0 + 1.9), (x0 + 27.6, y0 + 1.9), 3.95, 4.95, *SERVICE)
    m.box(x0 - 0.5, y0 - 2.2, 3.95, x0 + 17.4, y0 + 0.2, 4.2, "paint:red")
    solid(hit, GARAGE)
    # (its sign by the road)
    m.box(183.2, 239.3, 0, 183.6, 241.9, 6.4, "paint:dark")
    for a, b, y in ((239.3, 241.9, 183.62), ):
        cell(m, (y, a + 0.1), (y, b - 0.1), 4.9, 5.55, *SERVICE)
    cell(m, (183.18, 241.8), (183.18, 239.4), 4.9, 5.55, *SERVICE)
    hit.box(183.2, 239.3, 0, 183.6, 241.9, 3, "paint:grey", skip="ud")

    x0, y0, x1, y1 = STORE
    top = block(m, STORE, [BRICK, BRICK], last=3.0)
    lights_on_roof(m, STORE, top - 0.35, 6, 2)
    for a in (8, 16, 46, 54):
        cell(m, (x0 + a, y0 - 0.05), (x0 + a + 5, y0 - 0.05), 0, 4.2, *SHUTTER)
    cell(m, (x0 + 30, y0 - 0.05), (x0 + 31.6, y0 - 0.05), 0, 2.2, *DOOR)
    for a in range(5):
        cell(m, (x0 + 24 + 4 * a, y0 - 0.05), (x0 + 26.6 + 4 * a, y0 - 0.05), 4.6, 5.9, *SKYLIGHT)
    solid(hit, STORE)
    # goods in the yard: pipes, boards, sacks
    for k, (a, b, c, w, d, h, colour) in enumerate(
        ((280, 252, 0, 5, 2.2, 1.5, "wood"), (287, 252, 0, 5, 2.2, 2.2, "wood"), (294, 252, 0, 5, 2.2, 1.0, "wood"), (303, 251, 0, 2.4, 2.4, 1.6, "paint:cream"),
         (307, 251, 0, 2.4, 2.4, 1.2, "paint:red"), (311, 251, 0, 2.4, 2.4, 1.6, "paint:light"), (318, 250, 0, 6, 2.44, 2.6, "paint:blue"), (318, 254, 0, 6, 2.44, 2.6, "paint:orange"))
    ):
        m.box(a, b, 0.1, a + w, b + d, 0.1 + h, colour)
        solid(hit, (a, b, a + w, b + d), 2)
    # fences and hedges along the pavement
    for a, b in ((-40, 18), (32, 92), (246, 262), (274, 332)):
        _fence(m, hit, (a, 237.2), (b, 237.2))
    for a, b in ((104, 133.4), (141.6, 170), (183, 201), (213, 232)):
        hedge(green, (a, 236.6), (b, 236.6), 1.2)
    # the bus stop on the depot's side
    x, y, z = 150.0, 219.0, 0.25
    m.box(x - 2.2, y - 0.75, z + 2.25, x + 2.2, y + 0.85, z + 2.37, "paint:dark")
    for a in (-2.1, 2.1):
        for b in (-0.65, 0.6):
            m.box(x + a - 0.04, y + b - 0.04, z, x + a + 0.04, y + b + 0.04, z + 2.25, "metal:steel", skip="du")
    m.box(x - 1.5, y - 0.55, z + 0.42, x + 0.9, y - 0.15, z + 0.47, "wood")
    for a in (-1.3, 0.7):
        m.box(x + a - 0.04, y - 0.5, z, x + a + 0.04, y - 0.2, z + 0.42, "paint:dark", skip="du")
    see = Mesh()
    for n in ((0, 1, 0), (0, -1, 0)):
        see.poly("glass", [(x - 2.1, y - 0.65, z + 0.15), (x + 2.1, y - 0.65, z + 0.15), (x + 2.1, y - 0.65, z + 2.2), (x - 2.1, y - 0.65, z + 2.2)], n)
    m.cyl(x - 4.4, y + 1.5, z, z + 3.0, 0.04, "metal:steel", 8)
    cell(m, (x - 4.4, y + 1.25), (x - 4.4, y + 1.75), z + 2.4, z + 2.9, *STOP)
    cell(m, (x - 4.42, y + 1.75), (x - 4.42, y + 1.25), z + 2.4, z + 2.9, *STOP)
    hit.box(x - 2.1, y - 0.7, 0, x + 2.1, y - 0.6, 2, "paint:grey", skip="ud")
    write("around_north", "Across the street", [("around_north", m, ""), ("around_north_glass", see, "")], hit, shadow=False)
    write("around_hedges", "Hedges", [("around_hedges", green, "")], None, solid=False, shadow=False)
    places += [("around_north", 0, 0, -0.1, 0), ("around_hedges", 0, 0, -0.1, 0)]


def _fence(m, hit, p, q):
    d = math.hypot(q[0] - p[0], q[1] - p[1])
    n = round(d / 2.5)
    nrm = ((q[1] - p[1]) / d, -(q[0] - p[0]) / d, 0)
    for i in range(n + 1):
        x, y = p[0] + (q[0] - p[0]) * i / n, p[1] + (q[1] - p[1]) * i / n
        m.box(x - 0.03, y - 0.03, 0, x + 0.03, y + 0.03, 1.85, "paint:dgrey", skip="d")
    for s in (1, -1):
        m.poly("mesh", [(*p, 0.05), (*q, 0.05), (*q, 1.8), (*p, 1.8)], tuple(s * v for v in nrm), uv=[(0, 0), (d, 0), (d, 1.75), (0, 1.75)])
    hit.box(min(p[0], q[0]) - 0.03, min(p[1], q[1]) - 0.03, 0, max(p[0], q[0]) + 0.03, max(p[1], q[1]) + 0.03, 2, "paint:grey", skip="ud")


def flanks(write, places):
    """Left and right of the yard: a brick factory with a saw-tooth roof, a works with its silos."""
    m, hit = Mesh(), Mesh()
    x0, y0, x1, y1 = FACTORY
    block(m, FACTORY, [BRICK, BRICK], last=2.6, rim=None)
    solid(hit, FACTORY)
    n, z = 8, 6.6
    for k in range(n):
        a, b = y0 + (y1 - y0) * k / n, y0 + (y1 - y0) * (k + 1) / n
        m.poly("paint:dgrey", [(x0, a, z), (x1, a, z), (x1, b, z + 3.4), (x0, b, z + 3.4)], (0, -0.3, 1))
        side(m, (x1, b), (x0, b), z, GLASS, 3.4)
        for x, s in ((x0, -1), (x1, 1)):
            m.poly("paint:brown", [(x, a, z), (x, b, z), (x, b, z + 3.4)], (s, 0, 0))
    for k in range(7):
        b = y0 + 7 + 12.4 * k
        if k in (2, 5):
            cell(m, (x0 - 0.05, b + 5), (x0 - 0.05, b), 0, 4.2, *SHUTTER)
        else:
            for j in range(2):
                cell(m, (x0 - 0.05, b + 2.4 + 3 * j), (x0 - 0.05, b + 3 * j), 1.4, 3.6, *SKYLIGHT)
    m.tube([(x1 - 8, y1 - 10, 0), (x1 - 8, y1 - 10, 27)], lambda i: (1.5, 1.05)[i], "paint:brown", 14)
    m.tube([(x1 - 8, y1 - 10, 25.4), (x1 - 8, y1 - 10, 26)], 1.2, "paint:light", 14)
    block(m, (238, 190, 254, 200), [FLATS, FLATS], last=3.6)
    solid(hit, (238, 190, 254, 200))
    write("around_east", "Factory", [("around_east", m, "")], hit, shadow=False)

    m, hit = Mesh(), Mesh()
    x0, y0, x1, y1 = PLANT
    top = block(m, (x0, y0, x1, y1 - 24), {"": [DARK, DARK], "e": [DARK, DARK]}, last=4.0, rim="paint:orange")
    lights_on_roof(m, (x0, y0, x1, y1 - 24), top - 0.35, 5, 5)
    for b in (8, 20, 44):
        cell(m, (x1 + 0.05, y0 + b), (x1 + 0.05, y0 + b + 5.4), 0, 4.6, *SHUTTER)
    top = block(m, (x0 + 14, y1 - 24, x1, y1), {"": [OFFICE] * 3, "n": [GLASS, OFFICE, OFFICE]}, last=3.7)
    lights_on_roof(m, (x0 + 14, y1 - 24, x1, y1), top - 0.35, 4, 2)
    solid(hit, PLANT)
    for k, (x, y) in enumerate(((x0 - 6, y0 + 10), (x0 - 6, y0 + 18.5), (x0 - 6, y0 + 27))):
        m.tube([(x, y, 0), (x, y, 15.5), (x, y, 17)], lambda i: (3.6, 3.6, 0.6)[i], "paint:light", 20)
        m.tube([(x, y, 13), (x, y, 13.7)], 3.64, "paint:orange", 20, caps=False)
        solid(hit, (x - 3.2, y - 3.2, x + 3.2, y + 3.2))
    write("around_west", "Works", [("around_west", m, "")], hit, shadow=False)
    places += [("around_east", 0, 0, -0.1, 0), ("around_west", 0, 0, -0.1, 0)]


def _clear(x, y):
    """Whether a wood may stand here: off the plots, the street and the path."""
    if -52 < x < 346 and 66 < y < 316:
        return False
    if y > 210 and (min(abs(x + 100), abs(x - 400)) < 13 and y < 468):
        return False
    if min(math.hypot(x + 40, y - 286), math.hypot(x - 340, y - 286)) < 74 and 212 < y < 290:
        return False
    return not (-70 < x < 340 and 34 < y < 68)


def _deep(x, y):
    """How far a spot lies inside the belt of woods, seen from the plots; None outside of it."""
    off = math.hypot(max(-58 - x, 0, x - 352), max(20 - y, 0, y - 322))
    deep = 34 + 15 * math.sin(x * 0.021 + 1) + 12 * math.sin(y * 0.027)
    return off if 0 < off < deep and _clear(x, y) else None


def _thicket(m, inside, step, x0, y0, nx, ny, high):
    """A mass of leaves without gaps over the cells `inside` (x, y) says: what stands behind it
    costs nothing, where rows of cut-out trees are all drawn one over the other."""
    cells = {(i, j) for i in range(nx) for j in range(ny) if inside(x0 + (i + 0.5) * step, y0 + (j + 0.5) * step)}

    def knot(i, j):
        whole = all((i - a, j - b) in cells for a in (0, 1) for b in (0, 1))
        t = math.sin(i * 12.9898 + j * 78.233) * 43758.5453
        t -= math.floor(t)
        return (x0 + (i + (t - 0.5) * 0.5) * step, y0 + (j + (t * 7 % 1 - 0.5) * 0.5) * step, high * (0.86 + 0.34 * t if whole else 0.55 + 0.25 * t))

    for i, j in cells:
        a, b, c, d = knot(i, j), knot(i + 1, j), knot(i + 1, j + 1), knot(i, j + 1)
        m.poly("leaves", [a, b, c], (0, 0, 1), uv=[(p[0] / 11, p[1] / 11) for p in (a, b, c)])
        m.poly("leaves", [a, c, d], (0, 0, 1), uv=[(p[0] / 11, p[1] / 11) for p in (a, c, d)])
        for near, p, q, n in (((i, j - 1), a, b, (0, -1)), ((i + 1, j), b, c, (1, 0)), ((i, j + 1), c, d, (0, 1)), ((i - 1, j), d, a, (-1, 0))):
            if near in cells:
                continue
            along = [t[0] / 11 if n[1] else t[1] / 11 for t in (p, q)]
            m.poly("leaves", [(*p[:2], -0.1), (*q[:2], -0.1), q, p], (*n, 0.5), uv=[(along[0], 0), (along[1], 0), (along[1], -q[2] / 11), (along[0], -p[2] / 11)])


def woods(write, places, sizes):
    """A belt of woods round it all, and behind it the country: fields, hedgerows, a town, hills."""
    rnd = random.Random(11)
    near = Mesh()
    bush = [None] * 7 + [(1.7, 1)]
    _thicket(near, lambda x, y: (_deep(x, y) or 0) > 7 and all(_deep(x + a, y + b) for a in (-6, 6) for b in (-6, 6)), 9.0, -130, -60, 63, 52, 9.5)
    step = 6.4
    floor = set()
    for i in range(-32, 78):
        for j in range(-26, 74):
            x, y = i * step + rnd.uniform(-2.6, 2.6), j * step + rnd.uniform(-2.6, 2.6)
            off = _deep(x, y)
            if off is None or rnd.random() < 0.18:
                continue
            floor |= {(i + a, j + b) for a in (0, 1) for b in (0, 1)}
            edge = off < 9 or not all(_clear(x + a, y + b) for a in (-9, 9) for b in (-9, 9))
            if not edge and rnd.random() < (0.55 if off < 22 else 0.8):
                continue
            fir = math.sin(x * 0.017) + math.sin(y * 0.023 + 2) + rnd.uniform(-0.8, 0.8) > 0.75
            k = rnd.choice((4, 5, 6)) if fir else rnd.choice((0, 1, 2, 3))
            h = rnd.uniform(11, 17) if fir else rnd.uniform(9, 14)
            if edge:
                # (one picture that looks at the plots: a cross of two costs twice as much and shows no more from there)
                turn = math.degrees(math.atan2(y - MIDDLE[1], x - MIDDLE[0])) + 90
                tree(near, k, x, y, h, turn + rnd.uniform(-28, 28), sizes, cross=False)
                tree(near, 7, x + rnd.uniform(-2, 2), y + rnd.uniform(-2, 2), rnd.uniform(2.2, 3.8), turn + rnd.uniform(-28, 28), bush, cross=False)
            else:
                # (its crown only, over the leaves)
                tree(near, k, x, y, h + 2, rnd.uniform(0, 180), sizes, cross=False)
    # (their floor: cells of the same net, so that no grass shows between the trunks)
    for i, j in floor:
        x, y = (i - 0.5) * step, (j - 0.5) * step
        near.poly("soil", [(x, y, 0.04), (x + step, y, 0.04), (x + step, y + step, 0.04), (x, y + step, 0.04)], UP)
    write("woods", "Woods", near.sectors("woods", MIDDLE, 8), None, solid=False, shadow=False)
    places.append(("woods", 0, 0, 0.0, 0))

    m = Mesh()
    cx, cy = MIDDLE
    size = 190.0
    kinds = ("meadow", "meadow", "crop", "soil", "meadow", "meadow")
    # (the game's own grass ends at some 450 m)
    for i in range(36):
        a, b = 2 * math.pi * i / 36, 2 * math.pi * (i + 1) / 36
        for r, q in ((430, 760), (760, 1165)):
            m.poly("meadow", [(cx + d * math.cos(t), cy + d * math.sin(t), 0.03) for t, d in ((a, r), (a, q), (b, q), (b, r))], UP)
    # (a net of crooked fields: its knots are moved at random)
    knots = {(i, j): (cx + i * size + rnd.uniform(-52, 52), cy + j * size + rnd.uniform(-52, 52)) for i in range(-6, 7) for j in range(-6, 7)}
    for i in range(-6, 6):
        for j in range(-6, 6):
            a = [knots[i, j], knots[i + 1, j], knots[i + 1, j + 1], knots[i, j + 1]]
            mx, my = sum(p[0] for p in a) / 4, sum(p[1] for p in a) / 4
            if math.hypot(mx - cx, my - cy) > 1080 or -270 < mx < 560 and -160 < my < 520:
                continue
            a = [(p[0] + (mx - p[0]) * 0.04, p[1] + (my - p[1]) * 0.04) for p in a]
            if rnd.random() < 0.8:
                m.poly(rnd.choice(kinds), [(*p, 0.12) for p in a], UP)
            for p, q in ((a[0], a[1]), (a[0], a[3])):
                if rnd.random() < 0.45:
                    continue
                for _ in range(rnd.randrange(3, 6)):
                    s = rnd.random()
                    tree(m, rnd.randrange(7), p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s, rnd.uniform(9, 15), rnd.uniform(0, 180), sizes, cross=False)
            if rnd.random() < 0.3:
                w = rnd.uniform(22, 44)
                _thicket(m, lambda u, v: math.hypot(u - mx, v - my) < w, 14.0, mx - 49, my - 49, 7, 7, 12)
    # the town: flats and towers in the north-east, a few in the west
    for x, y, w, d, n, row in (
        (560, 520, 16, 48, 8, FLATS), (610, 560, 48, 14, 6, FLATS), (640, 480, 18, 18, 15, OFFICE), (700, 610, 20, 20, 21, OFFICE), (745, 540, 16, 52, 9, FLATS),
        (780, 660, 22, 22, 17, OFFICE), (820, 560, 54, 14, 8, FLATS), (680, 720, 16, 50, 10, FLATS), (600, 690, 18, 18, 13, OFFICE), (860, 720, 24, 24, 25, OFFICE), (520, 640, 60, 14, 5, FLATS),
        (-430, 330, 16, 46, 8, FLATS), (-480, 260, 48, 14, 7, FLATS), (-520, 380, 18, 18, 14, OFFICE), (-460, 440, 16, 44, 6, FLATS), (-600, 300, 20, 20, 18, OFFICE),
        (420, -420, 46, 14, 5, FLATS), (480, -470, 14, 44, 6, FLATS), (-260, -430, 50, 24, 2, BRICK), (90, -520, 14, 40, 5, FLATS), (150, -560, 44, 14, 6, FLATS),
    ):
        block(m, (x, y, x + w, y + d), [row] * n, last=3.6, rim=None)
        if n > 12:
            m.box(x + 4, y + 4, 4 * n - 0.8, x + w - 4, y + d - 4, 4 * n + 2.6, "paint:grey", skip="d")
    # hills all round, higher behind the town
    n = 72
    ring = []
    for i in range(n):
        a = 2 * math.pi * i / n
        high = 34 + 20 * math.sin(3 * a + 1) + 13 * math.sin(7 * a) + 7 * math.sin(13 * a + 2)
        ring.append((a, max(high, 9)))
    for i in range(n):
        (a, h), (b, k) = ring[i], ring[(i + 1) % n]
        b = b if b > a else b + 2 * math.pi
        at = lambda t, r, z: (cx + r * math.cos(t), cy + r * math.sin(t), z)
        for (r0, f0), (r1, f1) in (((1100, 0.0), (1160, 0.55)), ((1160, 0.55), (1250, 1.0))):
            pts = [at(a, r0, h * f0 - 0.5), at(b, r0, k * f0 - 0.5), at(b, r1, k * f1 - 0.5), at(a, r1, h * f1 - 0.5)]
            m.poly("soil", pts, (-math.cos(a), -math.sin(a), 0.6), uv=[(p[0] / 40, p[1] / 40) for p in pts])
    write("country", "Fields, a town and hills", m.sectors("country", MIDDLE, 8), None, solid=False, shadow=False)
    places.append(("country", 0, 0, 0.0, 0))


def make(write, places, sizes):
    lots(write, places)
    cars(write, places)
    north(write, places, sizes)
    flanks(write, places)
    woods(write, places, sizes)
