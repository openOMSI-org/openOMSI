"""Meshes from code: boxes, profiles, tubes and walls with openings, written as .o3d files.

Metres, x right, y forward, z up. Faces are given with the normal they show.
"""
import json
import math
import os
import struct

PALETTE = (
    "white light grey dgrey dark black orange yellow red blue green galv steel cream navy "
    "teal brown skin lime sky rubber amber glow warm mint"
).split()
# (pictures of the test track's splines, from an object's texture folder)
FIELDS = "..\\..\\..\\Splines\\openOMSI Test Track\\texture\\"
# material: (texture, metres per repeat); palette materials take a colour instead
TILED = {
    "asphalt": ("d_asphalt.jpg", 5.0),
    "conc": ("d_concrete.jpg", 3.0),
    "epoxy": ("d_epoxy.jpg", 4.0),
    "tile": ("d_tiles.jpg", 2.4),
    "wood": ("d_wood.jpg", 1.8),
    "tread": ("d_tread.jpg", 1.0),
    "solar": ("d_solarpanel.jpg", 1.0),
    "mesh": ("d_mesh.png", 1.0),
    "gravel": ("d_gravel.jpg", 3.0),
    "leaves": ("d_leaves.jpg", 11.0),
    "meadow": (FIELDS + "meadow.png", 40.0),
    "crop": (FIELDS + "rape.png", 40.0),
    "soil": (FIELDS + "forest_floor.png", 30.0),
}
SHEETS = {
    "decal": "d_decal.png",
    "sign": "d_sheet.jpg",
    "window": "d_windows.jpg",
    "prop": "d_props.jpg",
    "leaf": "d_leaf.png",
    "glass": "d_glass.png",
    "ice": "d_ice.png",
    "name": "d_name.png",
    "walls": "d_walls.jpg",
    "woods": "d_woods.png",
}
PAINTS = {"paint": "d_paint.png", "metal": "d_metal.png", "lamp": "d_lamp.png"}


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def add(a, b, k=1.0):
    return (a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(a):
    n = math.sqrt(dot(a, a)) or 1.0
    return (a[0] / n, a[1] / n, a[2] / n)


def texture(mat):
    name = mat.split(":")[0]
    if name in TILED:
        return TILED[name][0]
    return SHEETS.get(name) or PAINTS[name]


def minus(rect, holes):
    """The parts (a0, z0, a1, z1) of a rectangle that no hole covers."""
    a0, z0, a1, z1 = rect
    cuts = sorted({a0, a1, *(min(max(v, a0), a1) for h in holes for v in (h[0], h[2]))})
    out = []
    for lo, hi in zip(cuts, cuts[1:]):
        mid, z, free = (lo + hi) / 2, z0, []
        for h in sorted((h for h in holes if h[0] < mid < h[2]), key=lambda h: h[1]):
            if h[1] > z + 1e-6:
                free.append((z, min(h[1], z1)))
            z = max(z, h[3])
        if z < z1 - 1e-6:
            free.append((z, z1))
        for s in free:
            if out and out[-1][2] == lo and (out[-1][1], out[-1][3]) == s:
                out[-1] = (out[-1][0], s[0], hi, s[1])
            else:
                out.append((lo, s[0], hi, s[1]))
    # (two holes side by side leave strips in turn: join those of the same height)
    out.sort(key=lambda r: (r[1], r[3], r[0]))
    joined = []
    for r in out:
        p = joined[-1] if joined else None
        if p and p[2] == r[0] and (p[1], p[3]) == (r[1], r[3]):
            joined[-1] = (p[0], p[1], r[2], p[3])
        else:
            joined.append(r)
    return joined


class Mesh:
    def __init__(self):
        self.parts = {}
        self.stock = None  # the mesh that takes the models of props.json, when not this one
        self.at(0, 0, 0)

    def at(self, x=0, y=0, z=0, turn=0):
        """What follows is built at this place, turned counter-clockwise by `turn` degrees."""
        a = math.radians(turn)
        self.frame = (x, y, z, math.cos(a), math.sin(a))
        return self

    def _p(self, p):
        x, y, z, c, s = self.frame
        return (x + p[0] * c - p[1] * s, y + p[0] * s + p[1] * c, z + p[2])

    def _n(self, n):
        _, _, _, c, s = self.frame
        return (n[0] * c - n[1] * s, n[0] * s + n[1] * c, n[2])

    def poly(self, mat, pts, n=None, normals=None, uv=None):
        """A flat convex face; `n` says which side shows, `uv` is a sheet's or the face's own."""
        # (Newell's normal: right also where three points of the outline are in a line)
        own = (0.0, 0.0, 0.0)
        for a, b in zip(pts, pts[1:] + pts[:1]):
            own = add(own, cross(a, b))
        own = unit(own)
        if n and dot(own, n) < 0:
            pts, own = pts[::-1], (-own[0], -own[1], -own[2])
            normals = normals and normals[::-1]
            uv = uv and uv[::-1]
        name, _, colour = mat.partition(":")
        if uv is None:
            if name in PAINTS:
                k = PALETTE.index(colour)
                c = ((k % 8 + 0.5) / 8, (k // 8 + 0.5) / 8)
                uv = [c] * len(pts)
            elif name in TILED:
                s = TILED[name][1]
                ax = max(range(3), key=lambda i: abs(own[i]))
                pick = {0: (1, 2), 1: (0, 2), 2: (0, 1)}[ax]
                uv = [(p[pick[0]] / s, -p[pick[1]] / s) for p in pts]
            else:
                uv = [(0.5, 0.5)] * len(pts)
        tex = texture(mat)
        v, t = self.parts.setdefault(tex, ([], []))
        base = len(v)
        for i, p in enumerate(pts):
            v.append((*self._p(p), *self._n(normals[i] if normals else own), *uv[i]))
        t.extend((base, base + i, base + i + 1) for i in range(1, len(pts) - 1))

    def card(self, mat, pts, box, n=None):
        """A quad (lower left, lower right, upper right, upper left) showing part of a sheet:
        `box` is u0, v0, u1, v1 with v downwards."""
        u0, v0, u1, v1 = box
        self.poly(mat, pts, n, uv=[(u0, v1), (u1, v1), (u1, v0), (u0, v0)])

    def box(self, x0, y0, z0, x1, y1, z1, mat, b=0.0, skip=""):
        """A box; `b` rounds its edges; `skip` leaves out faces (w e s n d u)."""
        lo, hi = (x0, y0, z0), (x1, y1, z1)
        faces = {"w": (0, 0), "e": (0, 1), "s": (1, 0), "n": (1, 1), "d": (2, 0), "u": (2, 1)}
        b = min(b, *((hi[i] - lo[i]) / 2.01 for i in range(3)))
        inn = lambda i, s: hi[i] - b if s else lo[i] + b
        out = lambda i, s: hi[i] if s else lo[i]
        for key, (ax, side) in faces.items():
            if key in skip:
                continue
            u, w = [i for i in range(3) if i != ax]
            pts = []
            for su, sw in ((0, 0), (1, 0), (1, 1), (0, 1)):
                p = [0, 0, 0]
                p[ax], p[u], p[w] = out(ax, side), inn(u, su), inn(w, sw)
                pts.append(tuple(p))
            n = [0, 0, 0]
            n[ax] = 1 if side else -1
            self.poly(mat, pts, tuple(n))
        if b <= 0:
            return
        axis = lambda i, s: tuple((1.0 if s else -1.0) if j == i else 0.0 for j in range(3))
        for i, j in ((0, 1), (0, 2), (1, 2)):
            k = 3 - i - j
            for si in (0, 1):
                for sj in (0, 1):
                    pts, ns = [], []
                    for a, sk in ((0, 0), (0, 1), (1, 1), (1, 0)):
                        p = [0, 0, 0]
                        p[k] = inn(k, sk)
                        p[i] = out(i, si) if a == 0 else inn(i, si)
                        p[j] = inn(j, sj) if a == 0 else out(j, sj)
                        pts.append(tuple(p))
                        ns.append(axis(i, si) if a == 0 else axis(j, sj))
                    self.poly(mat, pts, add(axis(i, si), axis(j, sj)), ns)
        for sx in (0, 1):
            for sy in (0, 1):
                for sz in (0, 1):
                    s = (sx, sy, sz)
                    pts = [
                        tuple(out(i, s[i]) if i == a else inn(i, s[i]) for i in range(3))
                        for a in range(3)
                    ]
                    ns = [axis(a, s[a]) for a in range(3)]
                    self.poly(mat, pts, add(add(ns[0], ns[1]), ns[2]), ns)

    def beam(self, p, q, w, h, mat, up=(0, 0, 1)):
        """A bar from p to q, w wide and h high."""
        d = unit(sub(q, p))
        side = cross(d, up)
        side = unit(side) if dot(side, side) > 1e-6 else (1.0, 0.0, 0.0)
        top = unit(cross(side, d))
        c = lambda o, a, b: add(add(o, side, a * w / 2), top, b * h / 2)
        for n, a, b in (
            (side, (1, -1), (1, 1)),
            (top, (1, 1), (-1, 1)),
            (side, (-1, 1), (-1, -1)),
            (top, (-1, -1), (1, -1)),
        ):
            s = 1 if n is side and a[0] > 0 or n is top and a[1] > 0 else -1
            self.poly(mat, [c(p, *a), c(q, *a), c(q, *b), c(p, *b)], tuple(s * v for v in n))
        self.poly(mat, [c(p, -1, -1), c(p, 1, -1), c(p, 1, 1), c(p, -1, 1)], tuple(-v for v in d))
        self.poly(mat, [c(q, -1, -1), c(q, 1, -1), c(q, 1, 1), c(q, -1, 1)], d)

    def ibeam(self, p, q, w, h, mat, web=0.03):
        """An I-section from p to q (a steel column or girder)."""
        d = unit(sub(q, p))
        side = cross(d, (0, 0, 1))
        side = unit(side) if dot(side, side) > 1e-6 else (1.0, 0.0, 0.0)
        top = unit(cross(side, d))
        for s in (-1, 1):
            self.beam(add(p, top, s * (h / 2 - web / 2)), add(q, top, s * (h / 2 - web / 2)), w, web, mat, top)
        self.beam(p, q, web, h - 2 * web, mat, top)

    def tube(self, pts, r, mat, seg=10, caps=True):
        """A round pipe along points, smooth."""
        rings = []
        ref = None
        for i, p in enumerate(pts):
            a = unit(sub(p, pts[i - 1])) if i else None
            b = unit(sub(pts[i + 1], p)) if i + 1 < len(pts) else None
            d = unit(add(a, b)) if a and b else (a or b)
            if ref is None:
                ref = (0, 0, 1) if abs(d[2]) < 0.9 else (1, 0, 0)
            u = unit(cross(d, ref))
            v = cross(u, d)
            ref = v
            rings.append([
                (p, unit(add(tuple(c * math.cos(t) for c in u), v, math.sin(t))))
                for t in (2 * math.pi * k / seg for k in range(seg))
            ])
        r_at = r if callable(r) else lambda i: r
        for i in range(len(rings) - 1):
            for k in range(seg):
                quad = [(i, k), (i, (k + 1) % seg), (i + 1, (k + 1) % seg), (i + 1, k)]
                ps = [add(rings[a][b][0], rings[a][b][1], r_at(a)) for a, b in quad]
                ns = [rings[a][b][1] for a, b in quad]
                self.poly(mat, ps, add(ns[0], ns[1]), ns)
        if caps:
            for i, other in ((0, 1), (-1, -2)):
                j = i % len(rings)
                self.poly(mat, [add(p, n, r_at(j)) for p, n in rings[i]], unit(sub(pts[i], pts[other])))

    def cyl(self, x, y, z0, z1, r, mat, seg=14):
        self.tube([(x, y, z0), (x, y, z1)], r, mat, seg)

    def wall(self, axis, at, face, rect, mat, holes=(), rib=None):
        """A wall in the plane `axis` = `at` showing its side `face` (+1 or -1); with `rib` =
        (pitch, depth) of profiled sheet, ribs upright."""
        n = (face, 0, 0) if axis == "x" else (0, face, 0)
        pt = lambda a, z, d=0.0: (at + face * d, a, z) if axis == "x" else (a, at + face * d, z)
        for a0, z0, a1, z1 in minus(rect, holes):
            if not rib:
                self.poly(mat, [pt(a0, z0), pt(a1, z0), pt(a1, z1), pt(a0, z1)], n)
                continue
            pitch, depth = rib
            shape = [(0.0, depth), (0.4, depth), (0.5, 0.0), (0.9, 0.0), (1.0, depth)]
            cuts = [(a0, None)]
            k = math.floor(a0 / pitch)
            level = lambda a: next(
                d0 + (d1 - d0) * (f - f0) / (f1 - f0)
                for (f0, d0), (f1, d1) in zip(shape, shape[1:])
                for f in [min(max((a / pitch) % 1.0, 0.0), 1.0)]
                if f0 <= f <= f1
            )
            line = [(a0, level(a0))]
            while k * pitch < a1:
                line += [((k + f) * pitch, d) for f, d in shape[1:] if a0 + 1e-5 < (k + f) * pitch < a1 - 1e-5]
                k += 1
            line.append((a1, level(a1)))
            for (p, dp), (q, dq) in zip(line, line[1:]):
                self.poly(mat, [pt(p, z0, dp), pt(q, z0, dq), pt(q, z1, dq), pt(p, z1, dp)], n)

    def reveal(self, axis, a, b, holes, mat, floor=True):
        """The four sides of openings through a wall between the planes a and b."""
        lo, hi = min(a, b), max(a, b)
        pt = (lambda s, d, z: (d, s, z)) if axis == "x" else (lambda s, d, z: (s, d, z))
        for s0, z0, s1, z1 in holes:
            for s, k in ((s0, 1), (s1, -1)):
                n = (0, k, 0) if axis == "x" else (k, 0, 0)
                self.poly(mat, [pt(s, lo, z0), pt(s, hi, z0), pt(s, hi, z1), pt(s, lo, z1)], n)
            for z, k in ((z1, -1),) + (((z0, 1),) if floor else ()):
                self.poly(mat, [pt(s0, lo, z), pt(s1, lo, z), pt(s1, hi, z), pt(s0, hi, z)], (0, 0, k))

    def add_prop(self, prop, x, y, z, turn=0, scale=1.0):
        """A model of props.json: vertices with places in the props' sheet."""
        keep = self.frame
        x0, y0, z0, c, s = keep
        self.frame = (x0 + x * c - y * s, y0 + x * s + y * c, z0 + z, *self._turned(c, s, turn))
        to = (self.stock or self).parts
        v, t = to.setdefault(SHEETS[prop.get("sheet", "prop")], ([], []))
        base = len(v)
        for p in prop["v"]:
            v.append((*self._p(tuple(k * scale for k in p[:3])), *self._n(p[3:6]), p[6], p[7]))
        t.extend(tuple(base + i for i in tri) for tri in prop["t"])
        self.frame = keep

    @staticmethod
    def _turned(c, s, turn):
        a = math.radians(turn)
        return c * math.cos(a) - s * math.sin(a), s * math.cos(a) + c * math.sin(a)

    def triangles(self):
        return sum(len(t) for _, t in self.parts.values())

    def halves(self):
        """Two meshes with half of each part, for a file that would be too big."""
        out = Mesh(), Mesh()
        for tex, (v, t) in self.parts.items():
            for m, half in zip(out, (t[: len(t) // 2], t[len(t) // 2 :])):
                if half:
                    m.parts[tex] = (v, half)
        return out

    def sectors(self, file, middle, n):
        """The mesh in n sectors round `middle` for write(): the game skips those out of sight."""
        out = [Mesh() for _ in range(n)]
        for tex, (v, t) in self.parts.items():
            for tri in t:
                x, y = (sum(v[i][k] for i in tri) / 3 - middle[k] for k in (0, 1))
                out[math.floor(math.atan2(y, x) / (2 * math.pi) * n) % n].parts.setdefault(tex, (v, []))[1].append(tri)
        return [(f"{file}_{i + 1}", m, "") for i, m in enumerate(out)]

    def save(self, path):
        """Writes the .o3d (y up and z forward in the file); see-through sheets go last."""
        last = ["d_decal.png", "d_leaf.png", "d_woods.png", "d_mesh.png", "d_ice.png", "d_glass.png"]
        names = sorted(self.parts, key=lambda n: (last.index(n) + 1 if n in last else 0, n))
        verts, tris, seen = [], [], {}
        for m, n in enumerate(names):
            v, t = self.parts[n]
            place = {}
            for i in dict.fromkeys(i for tri in t for i in tri):
                p = v[i]
                q = (m, *(round(c, 4) for c in p))
                if q not in seen:
                    seen[q] = len(verts)
                    verts.append(q[1:])
                place[i] = seen[q]
            tris += [(place[a], place[c], place[b], m) for a, b, c in t]
        wide = len(verts) > 65535
        out = bytearray(b"\x84\x19\x03" + bytes([1 if wide else 0]))
        out += b"\x17" + struct.pack("<I", len(verts))
        for x, y, z, nx, ny, nz, u, v in verts:
            out += struct.pack("<8f", x, z, y, nx, nz, ny, u, v)
        out += b"\x49" + struct.pack("<I", len(tris))
        for a, b, c, m in tris:
            out += struct.pack("<IIIH" if wide else "<HHHH", a, b, c, m)
        out += b"\x26" + struct.pack("<H", len(names))
        for n in names:
            out += struct.pack("<11f", 1, 1, 1, 1, 0.1, 0.1, 0.1, 0, 0, 0, 8) + bytes([len(n)]) + n.encode()
        out += b"\x79" + struct.pack("<16f", 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(out)
        return names


def load_props(path):
    with open(path) as f:
        return json.load(f)
