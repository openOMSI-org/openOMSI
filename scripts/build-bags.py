#!/usr/bin/env python3
"""Makes the bags and suitcases passengers carry (assets/props): python3 scripts/build-bags.py [folder]

Everything on a bag - pockets, zips, straps, seams - is laid on the surface of its body, so
nothing floats beside it. Frame: x right, y forward, z up, in metres (docs/MODDING.md,
"Passenger prop models"); written as glTF, y up.
"""

import json
import math
import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Set while the light copy of a bag is made, the one drawn from a few metres away.
FAR = False

COLOURS = {
    "main": (0.26, 0.28, 0.32),
    "dark": (0.018, 0.018, 0.02),
    "lining": (0.05, 0.045, 0.04),
    "leather": (0.13, 0.05, 0.018),
    "webbing": (0.55, 0.47, 0.34),
    "chrome": (0.55, 0.56, 0.58),
    "brass": (0.48, 0.33, 0.12),
    "reflective": (0.62, 0.64, 0.66),
    "white": (0.85, 0.85, 0.85),
    "orange": (0.95, 0.23, 0.035),
}


def add(a, b, k=1.0):
    return tuple(p + q * k for p, q in zip(a, b))


def sub(a, b):
    return add(a, b, -1.0)


def dot(a, b):
    return sum(p * q for p, q in zip(a, b))


def cross(a, b):
    return (
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    )


def unit(a, other=(0.0, 0.0, 1.0)):
    n = math.sqrt(dot(a, a))
    return tuple(p / n for p in a) if n > 1e-9 else other


def curve(keys, steps=8):
    """A smooth way through `keys` (Catmull-Rom)."""
    if FAR:
        steps = 2 if len(keys) < 5 else 1
    out = []
    for i in range(len(keys) - 1):
        p0, p1 = keys[max(i - 1, 0)], keys[i]
        p2, p3 = keys[i + 1], keys[min(i + 2, len(keys) - 1)]
        for k in range(steps):
            t = k / steps
            out.append(
                tuple(
                    0.5
                    * (
                        2 * b
                        + (c - a) * t
                        + (2 * a - 5 * b + 4 * c - d) * t * t
                        + (3 * b - a - 3 * c + d) * t**3
                    )
                    for a, b, c, d in zip(p0, p1, p2, p3)
                )
            )
    return out + [tuple(keys[-1])]


def between(rows, z):
    """The values of `rows` (z first, rising) at `z`, eased from one row to the next."""
    if z <= rows[0][0]:
        return rows[0][1:]
    for low, high in zip(rows, rows[1:]):
        if z <= high[0]:
            t = (z - low[0]) / (high[0] - low[0])
            t = t * t * (3 - 2 * t)
            return tuple(a + (b - a) * t for a, b in zip(low[1:], high[1:]))
    return rows[-1][1:]


class Bag:
    def __init__(self):
        self.parts = []
        self.wheels = []

    def grid(self, rows, material, closed, toward=None):
        """A sheet of `rows` of points; `closed`: each row goes round, and the solid's outside
        is the one seen. `toward`: else the side that faces that way."""
        points = [p for row in rows for p in row]
        n = len(rows[0])
        tris = []
        for i in range(len(rows) - 1):
            for k in range(n if closed else n - 1):
                a, b = i * n + k, i * n + (k + 1) % n
                c, d = a + n, b + n
                for t in ((a, b, d), (a, d, c)):
                    e = cross(sub(points[t[1]], points[t[0]]), sub(points[t[2]], points[t[0]]))
                    if dot(e, e) > 1e-16:
                        tris.append(t)
        side = 0.0
        for t in tris:
            a, b, c = (points[i] for i in t)
            e = cross(sub(b, a), sub(c, a))
            side += dot(a, e) if toward is None else dot(toward, e)
        if side < 0:
            tris = [(a, c, b) for a, b, c in tris]
        self.parts.append((points, tris, material))

    def sweep(self, path, wide, thick, material, out=None, square=2.0, sides=10):
        """A strap (or a cord) along `path`, `wide` and `thick` its half sizes; `out`: the way
        its flat side faces, one for all or one a point."""
        if FAR:
            sides = 8 if sides > 12 else 4
        rows = []
        last = len(path) - 1
        for i, p in enumerate(path):
            along = unit(sub(path[min(i + 1, last)], path[max(i - 1, 0)]))
            o = out[i] if isinstance(out, list) else (out or (0.31, 0.2, 0.93))
            o = unit(add(o, along, -dot(o, along)), (1.0, 0.0, 0.0))
            across = cross(along, o)
            row = []
            for k in range(sides):
                a = 2 * math.pi * k / sides
                c, s = math.cos(a), math.sin(a)
                x = math.copysign(abs(c) ** (2 / square), c) * wide
                y = math.copysign(abs(s) ** (2 / square), s) * thick
                row.append(add(add(p, across, x), o, y))
            rows.append(row)
        rows = [[path[0]] * sides] + rows + [[path[-1]] * sides]
        self.grid(rows, material, True)

    def write(self, file, materials, far=None):
        things = [(file.stem, None, self.parts)]
        things += [(name, axle, wheel.parts) for name, axle, wheel in self.wheels]
        if far:
            things.append(("far", (0.0, 0.0, 0.0), far.parts))
        used = [m for m in materials if any(p[2] == m for t in things for p in t[2])]
        blob, views, accessors, meshes = b"", [], [], []

        def store(data, count, kind, component, target, ends=None):
            nonlocal blob
            views.append(
                {
                    "buffer": 0,
                    "byteOffset": len(blob),
                    "byteLength": len(data),
                    "target": target,
                }
            )
            blob += data + b"\0" * (-len(data) % 4)
            accessor = {
                "bufferView": len(views) - 1,
                "componentType": component,
                "count": count,
                "type": kind,
            }
            accessors.append({**accessor, **(ends or {})})
            return len(accessors) - 1

        for _, _, parts in things:
            primitives = []
            for m, name in enumerate(used):
                if not any(p[2] == name for p in parts):
                    continue
                pos, nrm, idx = [], [], []
                for points, tris, material in parts:
                    if material == name:
                        shade(points, tris, pos, nrm, idx)
                pos = [(x, z, -y) for x, y, z in pos]
                nrm = [(x, z, -y) for x, y, z in nrm]
                ends = {
                    "min": [min(p[k] for p in pos) for k in range(3)],
                    "max": [max(p[k] for p in pos) for k in range(3)],
                }
                flat = [struct.pack("<3f", *p) for p in pos]
                ends = {
                    k: list(struct.unpack("<3f", struct.pack("<3f", *v))) for k, v in ends.items()
                }
                normals = [struct.pack("<3f", *n) for n in nrm]
                attributes = {
                    "POSITION": store(b"".join(flat), len(pos), "VEC3", 5126, 34962, ends),
                    "NORMAL": store(b"".join(normals), len(nrm), "VEC3", 5126, 34962),
                }
                data = struct.pack(f"<{len(idx)}H", *idx)
                indices = store(data, len(idx), "SCALAR", 5123, 34963)
                primitives.append({"attributes": attributes, "indices": indices, "material": m})
            meshes.append({"primitives": primitives})
        nodes = [{"name": file.stem, "mesh": 0}]
        for n, (name, (x, y, z), _) in enumerate(things[1:], 1):
            nodes.append({"name": name, "mesh": n, "translation": [x, z, -y]})
        if len(nodes) > 1:
            nodes[0]["children"] = list(range(1, len(nodes)))
        metal = {"chrome", "brass"}
        head = {
            "asset": {"version": "2.0", "generator": "openOMSI scripts/build-bags.py"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": nodes,
            "meshes": meshes,
            "materials": [
                {
                    "name": m,
                    "pbrMetallicRoughness": {
                        "baseColorFactor": [*COLOURS[m], 1.0],
                        "metallicFactor": 0.8 if m in metal else 0.0,
                        "roughnessFactor": 0.35 if m in metal else 0.85,
                    },
                }
                for m in used
            ],
            "buffers": [{"byteLength": len(blob)}],
            "bufferViews": views,
            "accessors": accessors,
        }
        text = json.dumps(head, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        size = 12 + 8 + len(text) + 8 + len(blob)
        file.write_bytes(
            struct.pack("<4sII", b"glTF", 2, size)
            + struct.pack("<I4s", len(text), b"JSON")
            + text
            + struct.pack("<I4s", len(blob), b"BIN\0")
            + blob
        )
        count = [sum(len(p[1]) for p in t[2]) for t in things]
        print(file.name, count, "triangles")


def shade(points, tris, pos, nrm, idx):
    """Smooth normals but for the edges sharper than 50 degrees."""
    key = [tuple(round(c * 2e5) for c in p) for p in points]
    face, around = [], {}
    for n, t in enumerate(tris):
        a, b, c = (points[i] for i in t)
        face.append(cross(sub(b, a), sub(c, a)))
        for i in t:
            around.setdefault(key[i], []).append(n)
    seen = {}
    for n, t in enumerate(tris):
        own = unit(face[n])
        for i in t:
            near = [face[f] for f in around[key[i]] if dot(unit(face[f]), own) > 0.64]
            normal = unit(tuple(map(sum, zip(*near))), own)
            v = (key[i], tuple(round(c, 3) for c in normal))
            if v not in seen:
                seen[v] = len(pos)
                pos.append(points[i])
                nrm.append(normal)
            idx.append(seen[v])


class Body:
    """A soft box: `rows` of (z, half size on x, half size on y, middle on y), its sections
    superellipses of power `n`, its edges rounded over `foot` and `head` (in, up)."""

    def __init__(self, rows, n=5.0, foot=(0.02, 0.02), head=(0.02, 0.02)):
        self.rows, self.n, self.foot, self.head = rows, n, foot, head
        self.low, self.high = rows[0][0], rows[-1][0]

    def at(self, z):
        a, b, mid = between(self.rows, z)
        for (wide, tall), far in ((self.foot, z - self.low), (self.head, self.high - z)):
            if tall > 0 and far < tall:
                t = 1 - max(far, 0.0) / tall
                lost = wide * (1 - math.sqrt(max(1 - t * t, 0.0)))
                a, b = a - lost, b - lost
        return max(a, 1e-4), max(b, 1e-4), mid

    def ring(self, z, less=0.0, count=48):
        a, b, mid = self.at(z)
        a, b = max(a - less, 1e-4), max(b - less, 1e-4)
        if FAR:
            count = 2  # (the outline is its 16 corners, not evenly spaced)
        dense = []
        for k in range(count * 8):
            t = 2 * math.pi * k / (count * 8)
            c, s = math.cos(t), math.sin(t)
            x = math.copysign(abs(c) ** (2 / self.n), c) * a
            y = math.copysign(abs(s) ** (2 / self.n), s) * b
            dense.append((x, y))
        if FAR:
            return [(x, mid + y, z) for x, y in dense]
        # (evenly spaced along the outline)
        far = [0.0]
        for p, q in zip(dense, dense[1:] + dense[:1]):
            far.append(far[-1] + math.dist(p, q))
        out, i = [], 0
        for k in range(count):
            want = far[-1] * k / count
            while far[i + 1] < want:
                i += 1
            p, q = dense[i], dense[(i + 1) % len(dense)]
            t = (want - far[i]) / max(far[i + 1] - far[i], 1e-12)
            out.append((p[0] + (q[0] - p[0]) * t, mid + p[1] + (q[1] - p[1]) * t, z))
        return out

    def heights(self, steps):
        n = 2 if FAR else 5
        steps = max(steps // 3, 2) if FAR else steps

        def edge(tall):
            return [tall * (1 - math.cos(math.pi / 2 * k / n)) for k in range(n + 1)] if tall else [0]

        low = [self.low + h for h in edge(self.foot[1])]
        high = [self.high - h for h in reversed(edge(self.head[1]))]
        return (
            low
            + [low[-1] + (high[0] - low[-1]) * k / steps for k in range(1, steps)]
            + high
        )

    def solid(self, bag, material="main", steps=10):
        rows = [self.ring(z) for z in self.heights(steps)]
        for end in (0, -1):
            x, y, z = (sum(c) / len(rows[end]) for c in zip(*rows[end]))
            middle = [(x, y, z)] * len(rows[end])
            rows.insert(0 if end == 0 else len(rows), middle)
        bag.grid(rows, material, True)

    def open(self, bag, deep, material="main", inside="lining", steps=10):
        """Open at the top: a hem, and the inside down to `deep` below it."""
        self.head = (0.0, 0.0)
        rows = [self.ring(z) for z in self.heights(steps)]
        rows.insert(0, [(0.0, self.at(self.low)[2], self.low)] * len(rows[0]))
        lip = self.ring(self.high, 0.004)
        rows += [[(x, y, z + 0.001) for x, y, z in self.ring(self.high, 0.002)], lip]
        rows.append(self.ring(self.high - 0.02, 0.005))
        bag.grid(rows, material, True)
        hole = [self.ring(self.high - 0.015 - deep * k / 3, 0.0052 + 0.002 * k) for k in range(4)]
        hole.append([(0.0, self.at(self.high)[2], self.high - deep - 0.02)] * len(lip))
        bag.grid(hole, inside, True)
        points, tris, material = bag.parts[-1]
        bag.parts[-1] = (points, [(a, c, b) for a, b, c in tris], material)

    def face(self, axis, sign, s, z):
        """The point of the side facing `sign` along `axis` ("x" or "y"), `s` across it."""
        a, b, mid = self.at(z)
        deep, half = (a, b) if axis == "x" else (b, a)
        t = min(abs(s) / half, 1.0)
        d = sign * deep * (1 - t**self.n) ** (1 / self.n)
        return (d, mid + s, z) if axis == "x" else (s, mid + d, z)

    def out(self, axis, sign, s, z, e=0.002):
        u = sub(self.face(axis, sign, s + e, z), self.face(axis, sign, s - e, z))
        v = sub(self.face(axis, sign, s, z + e), self.face(axis, sign, s, z - e))
        n = unit(cross(u, v))
        faces = n[0 if axis == "x" else 1] * sign
        return n if faces > 0 else tuple(-c for c in n)

    def on(self, axis, sign, s, z, off):
        return add(self.face(axis, sign, s, z), self.out(axis, sign, s, z), off)

    def line(self, bag, axis, sign, keys, r, material, off=0.0, wide=None, steps=8):
        """A zip, a seam or a sewn strap along `keys` (across, z) of a side."""
        way = curve(keys, steps)
        path = [self.on(axis, sign, s, z, off) for s, z in way]
        out = [self.out(axis, sign, s, z) for s, z in way]
        square = 4.0 if wide else 2.0
        bag.sweep(path, wide or r, r, material, out, square, 10 if wide else 6)

    def round(self, bag, z, r, material, wide=None):
        """A seam or a band all the way round at the height `z`."""
        path = self.ring(z, -0.6 * r - 0.0004, 96)
        mid = self.at(z)[2]
        path = [path[-1]] + path + path[:1]
        out = []
        for p, q in zip(path[:-2], path[2:]):
            n = unit((q[1] - p[1], p[0] - q[0], 0.0))
            out.append(n if n[0] * p[0] + n[1] * (p[1] - mid) > 0 else (-n[0], -n[1], 0.0))
        rows = [out[-1]] + out + [out[0]]
        bag.sweep(path[:-1], wide or r, r, material, rows[:-1], 4.0 if wide else 2.0, 6 if wide else 4)

    def girth(self, bag, axis, s, r, material, wide=None, off=0.0):
        """A seam or a strap over the top and under the foot, `s` across the sides of `axis`."""
        zs = self.heights(8)
        path = [self.face(axis, 1, s, z) for z in zs]
        path += [self.face(axis, -1, s, z) for z in reversed(zs)]
        flat = 1 if axis == "x" else 0
        out = []
        for p, q in zip(path[-1:] + path[:-1], path[1:] + path[:1]):
            d = sub(q, p)
            n = (d[2], 0.0, -d[0]) if flat else (0.0, d[2], -d[1])
            out.append(unit(n))
        path = [add(p, n, off) for p, n in zip(path, out)]
        square = 4.0 if wide else 2.0
        bag.sweep(path + path[:2], wide or r, r, material, out + out[:2], square, 8 if wide else 6)

    def caps(self, bag, material, reach, off=0.002):
        """Caps over the eight corners, `reach` along each edge."""
        rows = [(z, a + off, b + off, mid) for z, a, b, mid in self.rows]
        rows[0] = (rows[0][0] - off, *rows[0][1:])
        rows[-1] = (rows[-1][0] + off, *rows[-1][1:])
        over = Body(rows, self.n, self.foot, self.head)
        zs = over.heights(24)
        if FAR:
            zs = sorted([*zs, over.low + reach * 0.99, over.high - reach * 0.99])
        for end in ([z for z in zs if z < over.low + reach], [z for z in zs if z > over.high - reach]):
            for sx in (-1, 1):
                for sy in (-1, 1):
                    grid = []
                    for z in end:
                        a, b, mid = over.at(z)
                        side = [over.face("x", sx, sy * (b - reach * (1 - k / 6)), z) for k in range(6)]
                        front = [over.face("y", sy, sx * (a - reach * k / 6), z) for k in range(1, 7)]
                        grid.append(side + front)
                    bag.grid(grid, material, False, (sx, sy, 0.0))

    def pad(self, bag, axis, sign, at, half, high, material, edge=0.35, n=5.0, lean=0.0):
        """A pocket or a patch: `half` sizes about `at` (across, z), standing `high` off the
        side; `edge`: how much of it is its rounded edge; `lean`: fuller at its foot."""
        steps = [-1, -0.96, -0.87, -0.72, -0.4]
        if min(half) < 0.03:
            steps = [-1, -0.9, -0.6]
        if FAR:
            steps = [-1, -0.8]
        middle = [0] if not FAR or min(half) > 0.03 else []
        steps = steps + middle + [-s for s in reversed(steps)]
        rows = []
        for q in steps:
            row = []
            for p in steps:
                far = max(abs(p), abs(q))
                round_ = 1.0
                if far > 0:
                    c, s = abs(p) / far, abs(q) / far
                    round_ = (c**n + s**n) ** (-1 / n)
                t = max(far - (1 - edge), 0) / edge
                h = high * (1 + lean * -q) * math.sqrt(max(1 - t * t, 0)) - (far == 1) * 0.002
                s, z = at[0] + half[0] * p * round_, at[1] + half[1] * q * round_
                row.append(self.on(axis, sign, s, z, h))
            rows.append(row)
        bag.grid(rows, material, False, self.out(axis, sign, *at))


def logo_words():
    """The words of the game's logo (assets/icons/app/openomsi.svg): the closed lines of each,
    in the picture's own units, y down."""
    text = (ROOT / "assets/icons/app/openomsi.svg").read_text()
    words = []
    for x, y, w, h, box, d in re.findall(
        r'<svg x="([\d.]+)" y="([\d.]+)" width="([\d.]+)" height="([\d.]+)" viewBox="([^"]+)">'
        r'\s*<path d="([^"]+)"',
        text,
    ):
        _, _, bw, bh = map(float, box.split())
        k = min(float(w) / bw, float(h) / bh)
        dx = float(x) + (float(w) - bw * k) / 2
        dy = float(y) + (float(h) - bh * k) / 2
        loops, at = [], (0.0, 0.0)
        for op, args in re.findall(r"([MLHVCZ])([^MLHVCZ]*)", d):
            v = [float(n) for n in re.findall(r"-?[\d.]+", args)]
            if op == "M":
                loops.append([(v[0], v[1])])
                v = v[2:]
            line = loops[-1]
            if op == "H":
                line += [(n, line[-1][1]) for n in v]
            elif op == "V":
                line += [(line[-1][0], n) for n in v]
            elif op == "C":
                for i in range(0, len(v), 6):
                    p = [line[-1], *zip(v[i : i + 6 : 2], v[i + 1 : i + 6 : 2])]
                    for t in (0.25, 0.5, 0.75, 1.0):
                        u = 1 - t
                        f = (u**3, 3 * u * u * t, 3 * u * t * t, t**3)
                        line.append(tuple(sum(a * q[c] for a, q in zip(f, p)) for c in (0, 1)))
            else:
                line += list(zip(v[::2], v[1::2]))
        words.append([[(dx + a * k, dy + b * k) for a, b in line] for line in loops])
    return words


def printed(bag, body, side, middle, wide, colours):
    """The logo on the side of a bag, `wide` across, its middle at the height `middle`."""
    words = logo_words()
    xs = [x for w in words for line in w for x, _ in line]
    ys = [y for w in words for line in w for _, y in line]
    k = wide / (max(xs) - min(xs))
    cx, cy = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2
    for word, material in zip(words, colours):
        tops = sorted(y for line in word for _, y in line)
        # (cut into rows: each stretch of a row inside the letters is a four-sided piece)
        cuts = [tops[0]]
        step = (tops[-1] - tops[0]) / (9 if FAR else 26)
        for y in tops:
            if y - cuts[-1] > step * 0.5:
                cuts.append(y)
        cuts[-1] = tops[-1]
        edges = [e for line in word for e in zip(line, line[1:] + line[:1])]
        for top, foot in zip(cuts, cuts[1:]):
            y = (top + foot) / 2
            hits = []
            for (x0, y0), (x1, y1) in edges:
                if (y0 <= y) != (y1 <= y):
                    slope = (x1 - x0) / (y1 - y0)
                    ends = [
                        min(max(x0 + (v - y0) * slope, min(x0, x1)), max(x0, x1))
                        for v in (top, foot)
                    ]
                    hits.append((x0 + (y - y0) * slope, ends))
            hits.sort()
            for (_, a), (_, b) in zip(hits[::2], hits[1::2]):
                rows = [
                    [
                        body.on("x", side, side * (x - cx) * k, middle - (v - cy) * k, 0.0011)
                        for x in ends
                    ]
                    for v, ends in ((top, (a[0], b[0])), (foot, (a[1], b[1])))
                ]
                bag.grid(rows, material, False, (float(side), 0.0, 0.0))


def ring(bag, at, r, thick, material, axis=(1.0, 0.0, 0.0)):
    u = unit(cross(axis, (0.0, 0.31, 0.95)))
    v = cross(axis, u)
    n = 6 if FAR else 14
    turn = [2 * math.pi * k / n for k in range(n + 1)]
    path = [add(add(at, u, r * math.cos(t)), v, r * math.sin(t)) for t in turn]
    bag.sweep(path, thick, thick, material, axis, sides=6)


def grips(bag, body, foot, sewn, apart, size, material, top=0.0, air=0.03, rings=None):
    """Two handles, one a side: sewn on from `foot` up to `sewn` (z), `apart` from the middle,
    and up to the hand at the origin. `size`: half width and thickness."""
    for side in (-1, 1):
        ends = []
        for y in (-1, 1):
            low = [(apart * y, foot + (sewn - foot) * k / 4) for k in range(5)]
            ends.append([body.on("x", side, s, z, size[1] * 0.6) for s, z in low])
        x = side * 0.007
        width = body.at(sewn)[0]
        rise = top - size[1] - sewn
        up = lambda y: [
            (side * width * 0.86, apart * y * 0.98, sewn + rise * 0.3),
            (side * width * 0.5, apart * y * 0.8, sewn + rise * 0.7),
        ]
        over = [(x, -air, top - size[1] - 0.004), (x, 0.0, top - size[1]), (x, air, top - size[1] - 0.004)]
        keys = ends[0] + up(-1) + over + up(1)[::-1] + ends[1][::-1]
        way = curve(keys, 4)
        bag.sweep(way, size[0], size[1], material, (side, 0.0, 0.0), 3.0, 8)
        for y in (-1, 1) if rings else ():
            ring(bag, body.on("x", side, apart * y, sewn, 0.004), rings, 0.0016, "brass")


def shoppingbag():
    # a shop's reusable bag: a woven box with webbing round it
    bag = Bag()
    body = Body(
        [(-0.42, 0.07, 0.17, 0), (-0.3, 0.083, 0.182, 0), (-0.13, 0.066, 0.19, 0)],
        6.0,
        (0.012, 0.012),
    )
    body.open(bag, 0.12)
    grips(bag, body, -0.405, -0.145, 0.085, (0.0125, 0.0022), "dark")
    body.round(bag, -0.148, 0.0012, "dark", 0.009)
    return bag


def shoppingbag_cotton(webbing="webbing"):
    # a cotton tote: thin, full at the foot, its top drawn together by the handles
    bag = Bag()
    body = Body(
        [
            (-0.42, 0.035, 0.155, 0),
            (-0.35, 0.052, 0.172, 0),
            (-0.24, 0.042, 0.168, 0),
            (-0.13, 0.02, 0.165, 0),
        ],
        3.2,
        (0.03, 0.035),
    )
    body.open(bag, 0.05)
    grips(bag, body, -0.165, -0.14, 0.062, (0.011, 0.002), webbing)
    body.round(bag, -0.158, 0.0008, webbing)
    return bag, body


def shoppingbag_openomsi():
    bag, body = shoppingbag_cotton("orange")
    for side in (-1, 1):
        printed(bag, body, side, -0.275, 0.25, ("white", "orange"))
    return bag


def shoppingbag_paper():
    # a paper carrier: sharp edges, a folded rim and cords
    bag = Bag()
    body = Body(
        [(-0.42, 0.062, 0.15, 0), (-0.41, 0.064, 0.152, 0), (-0.12, 0.061, 0.152, 0)],
        22.0,
        (0.002, 0.002),
    )
    body.open(bag, 0.16, inside="webbing")
    body.round(bag, -0.165, 0.0008, "webbing")
    grips(bag, body, -0.165, -0.125, 0.055, (0.0032, 0.0032), "webbing", air=0.028)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.142), (0.075, 0.018), 0.0014, "main", 0.1, 20)
        # (the gusset's fold)
        body.line(bag, "y", side, [(0, -0.4), (0, -0.26), (0, -0.13)], 0.0009, "webbing")
    return bag


def handbag():
    # a leather bag with two handles, wider at the foot, a zip along its top
    bag = Bag()
    body = Body(
        [(-0.42, 0.062, 0.148, 0), (-0.34, 0.066, 0.146, 0), (-0.19, 0.026, 0.118, 0)],
        5.0,
        (0.016, 0.016),
        (0.012, 0.012),
    )
    body.solid(bag)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.335), (0.1, 0.052), 0.007, "main", 0.12, 8)
        body.pad(bag, "x", side, (0, -0.275), (0.016, 0.0065), 0.0125, "brass", 0.5, 5)
        for y in (-0.062, 0.062):
            body.pad(bag, "x", side, (y, -0.222), (0.0125, 0.024), 0.003, "main", 0.3, 4)
        for y in (-0.115, 0.115):
            bag.sweep([(side * 0.035, y, -0.424), (side * 0.035, y, -0.417)], 0.006, 0.006, "brass")
    bag.sweep(curve([(0, -0.1, -0.1895), (0, 0, -0.1885), (0, 0.1, -0.1895)]), 0.006, 0.0018, "dark", (0, 0, 1), 4)
    bag.sweep([(0, 0.1, -0.187), (0.004, 0.118, -0.192), (0.007, 0.124, -0.204)], 0.004, 0.0015, "brass", (1, 0, 0.2))
    body.round(bag, -0.4, 0.0011, "dark")
    grips(bag, body, -0.222, -0.205, 0.062, (0.0055, 0.0055), "main", rings=0.0095)
    return bag


def handbag_tote():
    # an open leather tote with slim handles
    bag = Bag()
    body = Body(
        [(-0.42, 0.052, 0.125, 0), (-0.32, 0.058, 0.145, 0), (-0.17, 0.034, 0.17, 0)],
        4.5,
        (0.014, 0.014),
    )
    body.open(bag, 0.08)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.3), (0.02, 0.009), 0.0022, "brass", 0.4, 6)
        for y in (-0.075, 0.075):
            body.pad(bag, "x", side, (y, -0.213), (0.012, 0.015), 0.0045, "main", 0.4, 4)
    body.round(bag, -0.18, 0.0009, "dark")
    grips(bag, body, -0.215, -0.175, 0.075, (0.0065, 0.0035), "main")
    return bag


def flap(bag, body, half, low, high, n, material="main"):
    """A flap from the back over the top and down the front (+x) to `low`, round-cornered."""
    ways = []
    top = body.high
    steps, wide = (8, 4) if FAR else (26, 16)
    for k in range(steps + 1):
        t = k / steps
        if t < 0.25:
            z = high + (top - body.head[1] - high) * t / 0.25
            ways.append(lambda s, z=z: body.on("x", -1, s, z, 0.003))
        elif t < 0.5:
            a = math.pi * (1 - (t - 0.25) / 0.25)

            def over(s, a=a):
                p = body.face("x", 1, s, top - body.head[1])
                return (
                    (p[0] + 0.003) * math.cos(a),
                    p[1],
                    top - body.head[1] + (body.head[1] + 0.004) * math.sin(a),
                )

            ways.append(over)
        else:
            z = top - body.head[1] - (top - body.head[1] - low) * (t - 0.5) / 0.5
            ways.append(lambda s, z=z: body.on("x", 1, s, z, 0.004))
    rows = []
    for k, way in enumerate(ways):
        t = max((k / steps - 0.5) / 0.5, 0)
        w = half * (1 - t**n * 0.45)
        rows.append([way(w * (2 * j / wide - 1)) for j in range(wide + 1)])
    # (thick: its underside is the same sheet, a little further in)
    under = []
    for row in rows:
        under.append([add(p, unit(sub((0, p[1], (low + top) / 2), p)), 0.0035) for p in row])
    loop = [r + u[::-1] for r, u in zip(rows, under)]
    bag.grid(loop, material, True)
    for row, end in ((rows[0], under[0]), (rows[-1], under[-1])):
        bag.grid([row, end], material, False, (0.0, 0.0, -1.0))


def handbag_saddle():
    # a saddle bag, its flap closed by a turn lock, on a short strap
    bag = Bag()
    body = Body(
        [(-0.42, 0.036, 0.105, 0), (-0.35, 0.04, 0.128, 0), (-0.225, 0.03, 0.118, 0)],
        3.6,
        (0.02, 0.035),
        (0.018, 0.018),
    )
    body.solid(bag)
    flap(bag, body, 0.112, -0.365, -0.3, 3)
    body.pad(bag, "x", 1, (0, -0.338), (0.013, 0.013), 0.0085, "brass", 0.3, 2.4)
    for side in (-1, 1):
        ring(bag, (0, side * 0.121, -0.236), 0.011, 0.0018, "brass")
    keys = [(0, -0.121, -0.228), (0, -0.104, -0.13), (0, -0.045, -0.02), (0, 0, -0.004)]
    keys += [(0, -y, z) for _, y, z in keys[-2::-1]]
    bag.sweep(curve(keys), 0.0085, 0.0028, "main", (1, 0, 0), 4)
    return bag


def case_handle(bag, foot, half, material, metal):
    keys = [(0, -half, foot), (0, -half * 0.96, -0.02), (0, -half * 0.72, -0.0095), (0, 0, -0.0085)]
    keys += [(0, -y, z) for _, y, z in keys[-2::-1]]
    bag.sweep(curve(keys), 0.0095, 0.0085, material, (1, 0, 0), 2.6)
    for y in (-half, half):
        bag.sweep([(0, y, foot - 0.006), (0, y, foot + 0.007)], 0.012, 0.012, metal, (1, 0, 0), 4)


def briefcase():
    # a soft case for a laptop: two compartments, a front pocket, zips
    bag = Bag()
    body = Body(
        [(-0.34, 0.044, 0.2, 0), (-0.2, 0.05, 0.203, 0), (-0.055, 0.04, 0.196, 0)],
        7.0,
        (0.018, 0.018),
        (0.018, 0.018),
    )
    body.solid(bag)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.215), (0.172, 0.098), 0.012, "main", 0.12, 9)
        body.line(bag, "x", side, [(-0.145, -0.138), (0, -0.138), (0.145, -0.138)], 0.0022, "dark", 0.0125)
        body.pad(bag, "x", side, (0.118, -0.292), (0.022, 0.007), 0.0145, "dark", 0.2, 6)
    half = 0.17
    for x in (-0.013, 0.013):
        bag.sweep(curve([(x, -half, -0.0565), (x, 0, -0.0535), (x, half, -0.0565)]), 0.0035, 0.0022, "dark", (0, 0, 1), 4)
    bag.sweep([(0.013, half, -0.053), (0.013, half + 0.018, -0.06), (0.014, half + 0.024, -0.075)], 0.003, 0.0014, "chrome", (1, 0, 0.2))
    grips(bag, body, -0.16, -0.075, 0.072, (0.011, 0.0032), "dark", air=0.045)
    for side in (-1, 1):
        ring(bag, (0, side * 0.2, -0.085), 0.011, 0.0018, "chrome")
    return bag


def briefcase_attache():
    # a hard case: two shells on a metal frame, two latches
    bag = Bag()
    body = Body(
        [(-0.34, 0.046, 0.208, 0), (-0.05, 0.046, 0.208, 0)], 9.0, (0.008, 0.01), (0.008, 0.01)
    )
    body.solid(bag)
    z = [-0.05, -0.34]
    band = [(0, -0.2085, -0.33), (0, -0.2085, -0.06), (0, -0.2, -0.0495), (0, 0, -0.0492), (0, 0.2, -0.0495)]
    band += [(0, 0.2085, -0.06), (0, 0.2085, -0.33), (0, 0.2, -0.3405), (0, 0, -0.3408), (0, -0.2, -0.3405)]
    band.append(band[0])
    out = [unit((0, y / 0.2085, (z_ + 0.195) / 0.145)) for _, y, z_ in band]
    bag.sweep(band, 0.0062, 0.0022, "chrome", out, 4)
    for y in (-0.135, 0.135):
        body.pad(bag, "x", 1, (y, z[0] - 0.026), (0.021, 0.013), 0.004, "chrome", 0.3, 7)
        body.pad(bag, "x", 1, (y, z[0] - 0.023), (0.008, 0.006), 0.007, "dark", 0.4, 4)
    for y in (-0.196, 0.196):
        for low in (-0.33, -0.06):
            for side in (-1, 1):
                body.pad(bag, "x", side, (y, low), (0.011, 0.0095), 0.002, "chrome", 0.4, 3)
    case_handle(bag, -0.047, 0.06, "dark", "chrome")
    return bag


def briefcase_satchel():
    # a leather satchel: a long flap held by two straps
    bag = Bag()
    body = Body(
        [(-0.34, 0.046, 0.185, 0), (-0.22, 0.05, 0.188, 0), (-0.062, 0.036, 0.18, 0)],
        6.0,
        (0.012, 0.012),
        (0.024, 0.024),
    )
    body.solid(bag)
    body.pad(bag, "x", 1, (0, -0.268), (0.155, 0.05), 0.012, "main", 0.12, 9)
    flap(bag, body, 0.172, -0.235, -0.14, 5)
    for y in (-0.095, 0.095):
        body.line(bag, "x", 1, [(y, -0.09), (y, -0.18), (y, -0.232)], 0.002, "leather", 0.0085, 0.011)
        body.line(bag, "x", 1, [(y, -0.235), (y, -0.262), (y, -0.298)], 0.002, "leather", 0.013, 0.011)
        body.pad(bag, "x", 1, (y, -0.246), (0.015, 0.013), 0.0175, "brass", 0.25, 6)
        body.pad(bag, "x", 1, (y, -0.246), (0.009, 0.007), 0.019, "leather", 0.25, 6)
    case_handle(bag, -0.057, 0.055, "leather", "brass")
    return bag


def shoulder_straps(bag, wide=0.027):
    """As they hang when the pack is on a lap; the game fits its own to whoever wears it."""
    for side in (-1, 1):
        keys = [
            (side * 0.06, -0.012, 0.105),
            (side * 0.066, 0.03, 0.098),
            (side * 0.078, 0.052, 0.03),
            (side * 0.092, 0.046, -0.07),
            (side * 0.108, 0.022, -0.17),
            (side * 0.12, -0.012, -0.24),
        ]
        way = curve(keys, 6)
        out = [unit((0.0, 1.0, 0.7 - 1.2 * k / len(way))) for k in range(len(way))]
        bag.sweep(way, wide, 0.0055, "dark", out, 3.2)


def backpack():
    # a day pack: a domed top, a round zip, a front pocket, bottle pockets
    bag = Bag()
    body = Body(
        [
            (-0.295, 0.135, 0.075, -0.076),
            (-0.18, 0.148, 0.09, -0.09),
            (0.0, 0.14, 0.076, -0.077),
            (0.145, 0.118, 0.05, -0.054),
        ],
        3.6,
        (0.03, 0.03),
        (0.045, 0.075),
    )
    body.solid(bag, steps=14)
    body.pad(bag, "y", -1, (0, -0.17), (0.104, 0.09), 0.03, "main", 0.35, 4.5, 0.25)
    arch = [(-0.09, -0.125), (-0.078, -0.098), (0, -0.09), (0.078, -0.098), (0.09, -0.125)]
    body.line(bag, "y", -1, arch, 0.0026, "dark", 0.0255)
    around = [(-0.119, -0.09), (-0.119, 0.02), (-0.088, 0.088), (0, 0.108), (0.088, 0.088), (0.119, 0.02), (0.119, -0.09)]
    body.line(bag, "y", -1, around, 0.003, "dark", 0.0005)
    body.line(bag, "y", -1, [(0.119, -0.088), (0.118, -0.1), (0.116, -0.118)], 0.0018, "reflective", 0.004, 0.004)
    body.pad(bag, "y", -1, (0, 0.012), (0.026, 0.01), 0.003, "dark", 0.3, 6)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.205), (0.056, 0.072), 0.011, "dark", 0.3, 5, 0.2)
    bag.sweep(curve([(-0.03, -0.03, 0.128), (-0.02, -0.028, 0.155), (0.02, -0.028, 0.155), (0.03, -0.03, 0.128)]), 0.008, 0.003, "dark", (0, 1, 0.2), 4)
    shoulder_straps(bag)
    return bag


def backpack_school():
    # a school bag: square, a dark foot, two pockets, a reflective band
    bag = Bag()
    body = Body(
        [
            (-0.295, 0.14, 0.08, -0.081),
            (-0.1, 0.148, 0.086, -0.087),
            (0.145, 0.134, 0.066, -0.068),
        ],
        5.5,
        (0.022, 0.022),
        (0.034, 0.045),
    )
    body.solid(bag, steps=14)
    body.pad(bag, "y", -1, (0, -0.19), (0.118, 0.078), 0.028, "main", 0.25, 6)
    body.pad(bag, "y", -1, (0, -0.02), (0.108, 0.07), 0.014, "main", 0.25, 6)
    body.line(bag, "y", -1, [(-0.09, -0.142), (0, -0.142), (0.09, -0.142)], 0.0026, "dark", 0.0265)
    body.line(bag, "y", -1, [(-0.082, 0.022), (0, 0.022), (0.082, 0.022)], 0.0026, "dark", 0.0125)
    body.line(bag, "y", -1, [(-0.094, -0.2), (0, -0.2), (0.094, -0.2)], 0.0012, "reflective", 0.0275, 0.009)
    around = [(-0.128, -0.1), (-0.126, 0.05), (-0.1, 0.098), (0, 0.108), (0.1, 0.098), (0.126, 0.05), (0.128, -0.1)]
    body.line(bag, "y", -1, around, 0.003, "dark", 0.0005)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.2), (0.056, 0.07), 0.012, "dark", 0.3, 6)
    bag.sweep(curve([(-0.032, -0.03, 0.13), (-0.022, -0.028, 0.156), (0.022, -0.028, 0.156), (0.032, -0.03, 0.13)]), 0.009, 0.0035, "dark", (0, 1, 0.2), 4)
    shoulder_straps(bag, 0.029)
    return bag


def backpack_hiking():
    # a walker's pack: a lid buckled down over a tall sack, side pockets
    bag = Bag()
    body = Body(
        [
            (-0.295, 0.13, 0.078, -0.079),
            (-0.15, 0.142, 0.088, -0.089),
            (0.09, 0.13, 0.078, -0.079),
        ],
        3.8,
        (0.03, 0.035),
        (0.02, 0.02),
    )
    body.solid(bag, steps=12)
    lid = Body(
        [(0.066, 0.139, 0.09, -0.091), (0.1, 0.142, 0.094, -0.095), (0.15, 0.13, 0.082, -0.085)],
        3.8,
        (0.012, 0.012),
        (0.045, 0.034),
    )
    lid.solid(bag, steps=5)
    lid.line(bag, "y", -1, [(-0.095, 0.098), (0, 0.098), (0.095, 0.098)], 0.0026, "dark", 0.0005)
    body.pad(bag, "y", -1, (0, -0.165), (0.088, 0.088), 0.024, "main", 0.3, 4.5, 0.2)
    body.line(bag, "y", -1, [(-0.07, -0.105), (0, -0.1), (0.07, -0.105)], 0.0024, "dark", 0.0215)
    for x in (-0.065, 0.065):
        body.line(bag, "y", -1, [(x, 0.074), (x, 0.0), (x, -0.075)], 0.0016, "dark", 0.002, 0.0085)
        body.pad(bag, "y", -1, (x, -0.03), (0.015, 0.014), 0.007, "dark", 0.3, 6)
    for side in (-1, 1):
        body.pad(bag, "x", side, (0, -0.2), (0.056, 0.075), 0.013, "dark", 0.3, 5, 0.2)
        body.line(bag, "x", side, [(-0.066, -0.03), (0, -0.03), (0.066, -0.03)], 0.0016, "dark", 0.001, 0.007)
    bag.sweep(curve([(-0.03, -0.03, 0.13), (-0.02, -0.026, 0.1545), (0.02, -0.026, 0.1545), (0.03, -0.03, 0.13)]), 0.008, 0.003, "dark", (0, 1, 0.2), 4)
    shoulder_straps(bag, 0.03)
    return bag


def pulled_out(bag, body, y=-0.02):
    """A suitcase's handle, out: its grip where the hand is, 0.96 m up."""
    top = body.high
    bag.sweep([(-0.128, y, top - 0.004), (0.128, y, top - 0.004)], 0.014, 0.011, "dark", (0, 0, 1), 3.0, 12)
    for x in (-0.1, 0.1):
        bag.sweep([(x, y, top - 0.03), (x, y, top + 0.17)], 0.0085, 0.0085, "chrome", (0, 1, 0), 2.6)
        bag.sweep([(x, y, top + 0.15), (x, y, 0.947)], 0.0068, 0.0068, "chrome", (0, 1, 0), 2.6)
    way = curve([(-0.118, y, 0.93), (-0.108, y, 0.944), (0, y + 0.004, 0.948), (0.108, y, 0.944), (0.118, y, 0.93)])
    bag.sweep(way, 0.0145, 0.0125, "dark", (0, 0, 1), 2.6, 12)


def carry_handle(bag, at, along, out, half, material="dark"):
    """A flat handle to lift it by, sewn on at both ends."""
    lift = ((-1, 0.0), (-0.86, 0.008), (-0.5, 0.017), (0, 0.02), (0.5, 0.017), (0.86, 0.008), (1, 0.0))
    way = curve([add(add(at, along, half * s), out, h) for s, h in lift], 4)
    bag.sweep(way, 0.0115, 0.0038, material, out, 3.0)
    for s in (-1, 1):
        ends = [add(add(at, along, half * s - 0.014), out, 0.001), add(add(at, along, half * s + 0.014), out, 0.001)]
        bag.sweep(ends, 0.0135, 0.0045, material, out, 4.0)


def casters(bag, foot):
    """Four double wheels that turn every way, the near ones under the handle."""
    for x in (-0.15, 0.15):
        for y in (-0.036, -0.196):
            bag.sweep([(x, y, foot + 0.012), (x, y, foot - 0.004)], 0.026, 0.026, "dark", (0, 1, 0), sides=14)
            bag.sweep([(x, y, foot), (x, y - 0.006, 0.026)], 0.0085, 0.013, "dark", (0, 1, 0), 3.0)
            for side in (-1, 1):
                a, b = x + side * 0.007, x + side * 0.021
                bag.sweep([(a, y - 0.006, 0.026), (b, y - 0.006, 0.026)], 0.026, 0.026, "dark", (0, 0, 1), sides=18)
                bag.sweep([(b, y - 0.006, 0.026), (b + side * 0.0012, y - 0.006, 0.026)], 0.012, 0.012, "chrome", (0, 0, 1))


def suitcase():
    # a hard shell: grooved, a zip round the middle, four double wheels
    bag = Bag()
    body = Body([(0.062, 0.198, 0.112, -0.114), (0.632, 0.198, 0.112, -0.114)], 6.5, (0.04, 0.04), (0.04, 0.04))
    body.solid(bag, steps=8)
    body.girth(bag, "x", 0.0, 0.0022, "dark", 0.0075, 0.0004)
    for side in (-1, 1):
        for k in range(7):
            s = (k - 3) * 0.045
            low, high = 0.125, 0.569
            if side > 0 and abs(s) > 0.07:
                continue
            body.line(bag, "y", side, [(s, low), (s, (low + high) / 2), (s, high)], 0.0042, "main", 0.0, 0.0085, 5)
    body.pad(bag, "y", -1, (0, 0.6), (0.03, 0.0085), 0.0035, "chrome", 0.3, 6)
    body.pad(bag, "x", 1, (0, 0.455), (0.017, 0.036), 0.009, "dark", 0.3, 5)
    carry_handle(bag, (0, -0.118, 0.632), (1.0, 0, 0), (0, 0, 1.0), 0.07)
    carry_handle(bag, (0.199, -0.114, 0.33), (0, 0, 1.0), (1.0, 0, 0), 0.07)
    pulled_out(bag, body)
    casters(bag, 0.062)
    return bag


def suitcase_cloth():
    # a cloth case: two front pockets with zips, piping along its edges
    bag = Bag()
    body = Body(
        [(0.062, 0.196, 0.1, -0.102), (0.34, 0.2, 0.104, -0.106), (0.632, 0.194, 0.098, -0.1)],
        5.5,
        (0.03, 0.03),
        (0.034, 0.034),
    )
    body.solid(bag, steps=8)
    for y in (-0.074, 0.074):
        body.girth(bag, "x", y, 0.0032, "dark")
    body.girth(bag, "x", -0.045, 0.0018, "dark", 0.0055, 0.0004)
    body.pad(bag, "y", -1, (0, 0.232), (0.155, 0.125), 0.028, "main", 0.22, 7)
    body.pad(bag, "y", -1, (0, 0.478), (0.155, 0.1), 0.018, "main", 0.2, 7)
    for z, off in ((0.325, 0.0275), (0.552, 0.0175)):
        body.line(bag, "y", -1, [(-0.115, z), (0, z), (0.115, z)], 0.0022, "dark", off, 0.006)
        body.line(bag, "y", -1, [(0.107, z), (0.109, z - 0.013), (0.11, z - 0.026)], 0.0016, "chrome", off + 0.003, 0.0035)
    body.pad(bag, "y", -1, (0, 0.44), (0.032, 0.011), 0.0205, "dark", 0.2, 6)
    carry_handle(bag, (0, -0.106, 0.632), (1.0, 0, 0), (0, 0, 1.0), 0.07)
    carry_handle(bag, (0.2, -0.106, 0.34), (0, 0, 1.0), (1.0, 0, 0), 0.07)
    pulled_out(bag, body)
    casters(bag, 0.062)
    return bag


def suitcase_vintage():
    # an old trunk on two wheels: leather corners, two belts, brass locks
    bag = Bag()
    body = Body([(0.05, 0.196, 0.1, -0.102), (0.632, 0.196, 0.1, -0.102)], 11.0, (0.012, 0.012), (0.012, 0.012))
    body.solid(bag, steps=6)
    body.caps(bag, "leather", 0.055)
    body.girth(bag, "x", 0.0, 0.0016, "brass", 0.005, 0.0004)
    for x in (-0.092, 0.092):
        body.girth(bag, "y", x, 0.0022, "leather", 0.013, 0.0012)
        body.pad(bag, "y", -1, (x, 0.43), (0.019, 0.015), 0.0062, "brass", 0.25, 6)
        body.pad(bag, "y", -1, (x, 0.43), (0.012, 0.0085), 0.0074, "leather", 0.25, 6)
    for z in (0.21, 0.49):
        body.pad(bag, "x", 1, (0, z), (0.017, 0.022), 0.005, "brass", 0.3, 6)
    carry_handle(bag, (0, -0.102, 0.634), (1.0, 0, 0), (0, 0, 1.0), 0.062, "leather")
    pulled_out(bag, body)
    for side, name in ((-1, "wheel_left"), (1, "wheel_right")):
        x, y, r = side * 0.166, -0.024, 0.05
        bag.sweep([(side * 0.14, y, r), (side * 0.151, y, r)], 0.02, 0.02, "dark", (0, 0, 1), 3.0)
        bag.sweep([(side * 0.145, y, r), (side * 0.145, y - 0.012, 0.085)], 0.013, 0.006, "dark", (1, 0, 0), 4.0)
        wheel = Bag()
        wheel.sweep([(-0.0125, 0, 0), (0.0125, 0, 0)], r, r, "dark", (0, 0, 1), sides=24)
        for end in (-1, 1):
            hub = [(end * 0.0125, 0, 0), (end * 0.0145, 0, 0)]
            wheel.sweep(hub, 0.031, 0.031, "brass", (0, 0, 1), sides=6)
        bag.wheels.append((name, (x, y, r), wheel))
        bag.sweep([(side * 0.15, -0.178, 0.056), (side * 0.15, -0.178, 0.0)], 0.013, 0.013, "dark", (0, 1, 0))
    return bag


BAGS = {
    "shoppingbag": shoppingbag,
    "shoppingbag__reutilizavel": lambda: shoppingbag_cotton()[0],
    "shoppingbag__openomsi": shoppingbag_openomsi,
    "shoppingbag__feira": shoppingbag_paper,
    "handbag": handbag,
    "handbag__tote": handbag_tote,
    "handbag__transversal": handbag_saddle,
    "briefcase": briefcase,
    "briefcase__executiva": briefcase_attache,
    "briefcase__mochila-pasta": briefcase_satchel,
    "backpack": backpack,
    "backpack__escolar": backpack_school,
    "backpack__trekking": backpack_hiking,
    "suitcase": suitcase,
    "suitcase__tecido": suitcase_cloth,
    "suitcase__vintage": suitcase_vintage,
}

if __name__ == "__main__":
    here = ROOT / "assets" / "props"
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else here
    for name, make in BAGS.items():
        FAR = False
        near = make()
        FAR = True
        near.write(folder / f"{name}.glb", list(COLOURS), make())
