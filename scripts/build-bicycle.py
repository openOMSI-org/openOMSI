#!/usr/bin/env python3
"""Makes the built-in cyclists' bicycle from "Classic Bicycle | LowPoly | Game ready" by by__Rx.

python3 scripts/build-bicycle.py <classic_bicycle.glb>   (needs numpy, Pillow, fast-simplification)

https://sketchfab.com/3d-models/da6507928c0c4a5c8776008cdb9f747e (CC BY 4.0), "glb" download.
"""
import colorsys
import io
import json
import struct
import sys
from pathlib import Path

import fast_simplification
import numpy as np
from PIL import Image

OUT = (
    Path(__file__).resolve().parent.parent
    / "crates/omsi-cfg/src/builtin/Vehicles/openOMSI_Bicycle"
)
SCALE = 0.285
MIDDLE = 0.259
# the model's nodes, by their place in the file
TYRES = {"wheel_f": [5, 6], "wheel_r": [7, 8]}
PARTS = {
    "wheel_f": [5, 6, 16, 19],
    "wheel_r": [7, 8, 17, 18, 22, 65],
    "crank": [11, 12, 13, 50, 51],
    "pedal_l": [40, 41, 42, 43],
    "pedal_r": [44, 45, 46, 47],
    "front": [3, 9, 15, 20, 21, 23, 24, 25, 26, 27, 28, 29],
}
HUBS = {"wheel_f": 16, "wheel_r": 17}
AXLES = {"wheel_f": 16, "wheel_r": 17, "crank": 11, "pedal_l": 43, "pedal_r": 44, "front": 3}
# triangles kept of the parts whose detail nobody sees from a bus
KEEP = {50: 0.35, 51: 0.35, 56: 0.35, 38: 0.4, 14: 0.5, 15: 0.6, 57: 0.3, 58: 0.3, 20: 0.6}
FAR = {**dict.fromkeys([0, 1, 3, 9, 12, 13, 14, 15, 20, 40, 47], 0.18), 2: 0.6, 5: 0.3, 6: 0.15, 7: 0.15, 8: 0.3, 21: 0.4, 39: 0.6}
# the middle and the size of the lamps' housings; their light is in model.cfg
LAMPS = {"front": ((0, 0.615, 0.8), (0.06, 0.05, 0.06)), "frame": ((0, -0.415, 0.8), (0.06, 0.06, 0.04))}
PAINTS = {"green": None, "blue": (0.58, 0.55, 0.9), "red": (0.0, 0.65, 1.1), "black": (0.6, 0.05, 0.42)}
TYPES = {5123: np.uint16, 5125: np.uint32, 5126: np.float32}
SIZES = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def read(path):
    raw = Path(path).read_bytes()
    size = struct.unpack("<I", raw[12:16])[0]
    g, blob = json.loads(raw[20 : 20 + size]), raw[28 + size :]

    def get(i):
        a = g["accessors"][i]
        v = g["bufferViews"][a["bufferView"]]
        t, n = np.dtype(TYPES[a["componentType"]]), SIZES[a["type"]]
        at = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        step = v.get("byteStride") or n * t.itemsize
        return np.ndarray((a["count"], n), t, blob, at, (step, t.itemsize)).copy()

    parts = []

    def walk(i, m):
        node = g["nodes"][i]
        if "matrix" in node:
            m = m @ np.array(node["matrix"]).reshape(4, 4).T
        if "mesh" in node:
            p = g["meshes"][node["mesh"]]["primitives"][0]
            at = p["attributes"]
            v = get(at["POSITION"]) @ m[:3, :3].T + m[:3, 3]
            n = get(at["NORMAL"]) @ np.linalg.inv(m[:3, :3])
            n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-9)
            f = get(p["indices"]).reshape(-1, 3).astype(int)
            if np.linalg.det(m[:3, :3]) < 0:
                f = f[:, ::-1]
            parts.append([v.astype(float), n, get(at["TEXCOORD_0"]).astype(float), f])
        for c in node.get("children", []):
            walk(c, m)

    for r in g["scenes"][0]["nodes"]:
        walk(r, np.eye(4))
    view = g["bufferViews"][g["images"][0]["bufferView"]]
    picture = Image.open(io.BytesIO(blob[view["byteOffset"] :][: view["byteLength"]]))
    return parts, picture.convert("RGB")


def middle(part):
    return (part[0].min(0) + part[0].max(0)) / 2


def thin(part, keep):
    v, n, uv, f = part
    want = max(int(len(f) * keep), 8)
    if want >= len(f):
        return part
    # (the picture's seams are doubled points: joined to be thinned, then looked up again)
    joined, back = np.unique(np.round(v, 5), axis=0, return_inverse=True)
    pos, tri = fast_simplification.simplify(
        joined.astype(np.float32), back.ravel()[f].astype(np.int32), 1 - want / len(f)
    )
    if len(tri) == 0:
        return part
    faces = v[f].mean(1)
    out_v, out_n, out_uv = [], [], []
    for t in tri:
        c = pos[t]
        face = np.cross(c[1] - c[0], c[2] - c[0])
        face /= max(np.linalg.norm(face), 1e-12)
        near = f[np.argsort(((faces - c.mean(0)) ** 2).sum(1))[:6]].ravel()
        for q in c:
            k = near[(((v[near] - q) ** 2).sum(1) - 1e-4 * (n[near] @ face)).argmin()]
            out_v.append(q)
            out_n.append(n[k])
            out_uv.append(uv[k])
    return [np.array(out_v), np.array(out_n), np.array(out_uv), np.arange(len(out_v)).reshape(-1, 3)]


def join(parts):
    at, faces = 0, []
    for p in parts:
        faces.append(p[3] + at)
        at += len(p[0])
    return [np.vstack([p[k] for p in parts]) for k in range(3)] + [np.vstack(faces)]


def write(name, part, picture="bicycle_green.jpg"):
    v, n, uv, f = (np.asarray(a) for a in part)
    rows, back = np.unique(np.round(np.hstack([v, n, uv]), 5), axis=0, return_inverse=True)
    f = back.ravel()[f].astype(np.uint16)
    chunks = [rows[:, :3], rows[:, 3:6], rows[:, 6:8]]
    blob, views, accessors = b"", [], []
    for data, kind, target in [
        (chunks[0].astype("<f4"), "VEC3", 34962),
        (chunks[1].astype("<f4"), "VEC3", 34962),
        (chunks[2].astype("<f4"), "VEC2", 34962),
        (f.reshape(-1, 1), "SCALAR", 34963),
    ]:
        raw = data.tobytes()
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(raw), "target": target})
        a = {
            "bufferView": len(accessors),
            "componentType": 5126 if target == 34962 else 5123,
            "count": len(data),
            "type": kind,
        }
        if not accessors:
            a["min"], a["max"] = data.min(0).tolist(), data.max(0).tolist()
        accessors.append(a)
        blob += raw + b"\0" * (-len(raw) % 4)
    g = {
        "asset": {"version": "2.0", "copyright": "by__Rx, CC BY 4.0, changed for openOMSI"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": name}],
        "meshes": [
            {
                "primitives": [
                    {
                        "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2},
                        "indices": 3,
                        "material": 0,
                    }
                ]
            }
        ],
        "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}],
        "textures": [{"source": 0}],
        "images": [{"uri": picture}],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    head = json.dumps(g, separators=(",", ":")).encode()
    head += b" " * (-len(head) % 4)
    size = 28 + len(head) + len(blob)
    (OUT / "Model" / f"{name}.glb").write_bytes(
        struct.pack("<4sII", b"glTF", 2, size)
        + struct.pack("<I4s", len(head), b"JSON")
        + head
        + struct.pack("<I4s", len(blob), b"BIN\0")
        + blob
    )
    return len(f)


def paints(picture):
    hsv = np.asarray(picture.convert("HSV")).astype(float) / 255
    green = (abs(hsv[..., 0] - 0.4) < 0.13) & (hsv[..., 1] > 0.16)
    for name, look in PAINTS.items():
        out = hsv.copy()
        if look:
            hue, sat, light = look
            out[..., 0][green] = hue
            out[..., 1][green] = np.clip(out[..., 1][green] * sat / 0.4, 0, 1)
            out[..., 2][green] = np.clip(out[..., 2][green] * light, 0, 1)
        img = Image.fromarray((out * 255).astype(np.uint8), "HSV").convert("RGB").resize((512, 512), Image.LANCZOS)
        img.save(OUT / "Texture" / f"bicycle_{name}.jpg", quality=85)


def ground_shadow():
    """The dark spot under each tyre, as OMSI's cars have one: the sun's shadow starts a few cm off."""
    wide, long = 0.3, 1.0
    x, y = np.meshgrid(np.linspace(-wide, wide, 64), np.linspace(-long, long, 256))
    spot = lambda a, b, at: np.exp(-((x / a) ** 2) - ((abs(y) - at) / b) ** 2)
    dark = 0.6 * spot(0.065, 0.19, 0.5645) + 0.3 * spot(0.16, 0.33, 0.5)
    rim = np.clip((1 - abs(x) / wide) * 4, 0, 1) * np.clip((1 - abs(y) / long) * 8, 0, 1)
    rgba = np.zeros((*x.shape, 4), np.uint8)
    rgba[..., 3] = np.clip(dark * rim, 0, 1) * 255
    Image.fromarray(rgba, "RGBA").save(OUT / "Texture" / "bicycle_shadow.png", optimize=True)
    v = [[-wide, 0, long], [wide, 0, long], [wide, 0, -long], [-wide, 0, -long]]
    uv = [[0, 0], [1, 0], [1, 1], [0, 1]]
    write("shadow", [v, [[0, 1, 0]] * 4, uv, [[0, 1, 2], [0, 2, 3]]], "bicycle_shadow.png")


def lamp(at, size, dark):
    """The housing of a lamp, `at` and `size` in the game's frame; `dark`: a black spot of the picture."""
    c, h = np.array([at[0], at[2], -at[1]]), np.array([size[0], size[2], size[1]]) / 2
    v, n = [], []
    for axis in range(3):
        for side in (-1, 1):
            out = np.eye(3)[axis] * side
            a = np.eye(3)[(axis + 1) % 3]
            b = np.cross(out, a)
            for i, j in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                v.append(c + (out + i * a + j * b) * h)
                n.append(out)
    f = [[k + i for i in t] for k in range(0, 24, 4) for t in ((0, 1, 2), (0, 2, 3))]
    return [np.array(v), np.array(n), np.tile(dark, (24, 1)), np.array(f)]


def main():
    parts, picture = read(sys.argv[1])
    for wheel, hub in HUBS.items():
        for k in TYRES[wheel]:
            move = middle(parts[hub]) - middle(parts[k])
            parts[k][0] += [0, move[1], move[2]]
    low = parts[5][0][:, 1].min()
    centre = (middle(parts[16])[2] + middle(parts[17])[2]) / 2
    for p in parts:
        v, n = p[0], p[1]
        # the file's frame: x to the right, y up, the front towards -z
        p[0] = np.c_[MIDDLE - v[:, 0], v[:, 1] - low, centre - v[:, 2]] * SCALE
        p[1] = np.c_[-n[:, 0], n[:, 1], -n[:, 2]]
    far = join([thin(parts[k], keep) for k, keep in FAR.items()])
    axles = {name: middle(parts[k]) * [name not in ("crank", "wheel_f", "wheel_r", "front"), 1, 1] for name, k in AXLES.items()}
    used = {k for ks in PARTS.values() for k in ks}
    groups = {**PARTS, "frame": [k for k in range(len(parts)) if k not in used]}
    tyre = parts[5][2][0]
    lamps = {name: [lamp(at, size, tyre)] for name, (at, size) in LAMPS.items()}
    total = 0
    for name, ks in groups.items():
        total += write(name, join([thin(parts[k], KEEP.get(k, 1.0)) for k in ks] + lamps.get(name, [])))
    print("triangles", total, "far", write("far", far))
    game = lambda p: tuple(round(float(c), 4) for c in (p[0], -p[2], p[1]))
    for name, p in axles.items():
        print(name, game(p))
    print("saddle", game(middle(parts[39])), "top", round(parts[39][0][:, 1].max(), 3))
    grips = parts[21][0]
    for side in (-1, 1):
        g = grips[np.sign(grips[:, 0]) == side]
        print("grip", game((g.min(0) + g.max(0)) / 2), "size", np.round(np.ptp(g, axis=0), 3))
    stem = parts[3][0]
    lo, hi = stem[stem[:, 1] < stem[:, 1].min() + 0.02].mean(0), stem[stem[:, 1] > stem[:, 1].max() - 0.02].mean(0)
    print("steering axis", game(lo), game(hi))
    paints(picture)
    ground_shadow()


main()
