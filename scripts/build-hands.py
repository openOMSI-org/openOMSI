#!/usr/bin/env python3
"""Makes the hands of the driver's own view (assets/hands) from the CC0 hands of Godot XR Tools.

python3 scripts/build-hands.py <folder>   (needs numpy and Pillow)

<folder> holds, from addons/godot-xr-tools/hands of https://github.com/GodotVR/godot-xr-tools:
Hand_Nails_L.gltf, caucasian_realistic_baseColor.png, hands_normal.png and
hands_occlusionRoughnessMetallic.png.
"""
import base64
import json
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "assets" / "hands"
FINGERS = ["Index", "Middle", "Ring", "Little"]
BONES = ["Hand", "Forearm", "Thumb0", "Thumb1", "Thumb2"] + [
    f"{f}{k}" for f in FINGERS for k in range(3)
]
# the skin goes on this far behind the wrist, inside the sleeve (m)
STUB = [0.015, 0.04, 0.09]
WRIST_Z = 0.0272


def bone_of(name):
    part = name.rsplit("_", 1)[0]
    if part.startswith("Thumb"):
        k = ["Metacarpal", "Proximal", "Distal", "Tip"].index(part.split("_")[1])
        return BONES.index(f"Thumb{min(k, 2)}")
    for f in FINGERS:
        if part.startswith(f) and not part.endswith("Metacarpal"):
            k = ["Proximal", "Intermediate", "Distal", "Tip"].index(part.split("_")[1])
            return BONES.index(f"{f}{min(k, 2)}")
    return 0


def read(path):
    g = json.loads(path.read_text())
    blob = base64.b64decode(g["buffers"][0]["uri"].split(",")[1])
    types = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
    sizes = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}

    def get(i):
        a = g["accessors"][i]
        v = g["bufferViews"][a["bufferView"]]
        at = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        n = sizes[a["type"]]
        return np.frombuffer(blob, types[a["componentType"]], a["count"] * n, at).reshape(-1, n)

    p = g["meshes"][0]["primitives"][0]
    at = p["attributes"]
    skin = g["skins"][0]
    names = [g["nodes"][j]["name"] for j in skin["joints"]]
    rest = {
        n: np.linalg.inv(m.reshape(4, 4).T)[:3, 3]
        for n, m in zip(names, get(skin["inverseBindMatrices"]))
    }
    weights = np.zeros((len(get(at["POSITION"])), len(BONES)))
    js, ws = get(at["JOINTS_0"]), get(at["WEIGHTS_0"]).astype(float)
    for c in range(4):
        for v in range(len(weights)):
            weights[v, bone_of(names[js[v, c]])] += ws[v, c]
    return (
        get(at["POSITION"]).astype(float),
        get(at["NORMAL"]).astype(float),
        get(at["TEXCOORD_0"]).astype(float),
        get(p["indices"]).reshape(-1, 3).astype(int),
        weights / weights.sum(1, keepdims=True),
        rest,
    )


def lengthen(pos, nor, uv, tri, w):
    """The open end at the wrist drawn out into a stub of forearm, with a bone of its own."""
    cap = (nor[:, 2] > 0.95) & (pos[:, 2] > 0.02)
    tri = tri[~cap[tri].all(1)]
    # (one point may be several vertices, on a seam of the texture)
    _, one = np.unique(np.round(pos, 6), axis=0, return_inverse=True)
    one = one.reshape(-1)
    count = {}
    for t in tri:
        for a, b in ((0, 1), (1, 2), (2, 0)):
            e = (one[t[a]], one[t[b]])
            count[tuple(sorted(e))] = count.get(tuple(sorted(e)), 0) + 1
    edges = [
        (t[a], t[b])
        for t in tri
        for a, b in ((0, 1), (1, 2), (2, 0))
        if count[tuple(sorted((one[t[a]], one[t[b]])))] == 1 and min(pos[t[a], 2], pos[t[b], 2]) > 0
    ]
    ring = sorted({v for e in edges for v in e})
    print(f"{len(ring)} vertices round the wrist")
    fore = BONES.index("Forearm")
    s = np.clip((pos[:, 2] + 0.012) / (WRIST_Z + 0.012), 0, 1)
    s = s * s * (3 - 2 * s) * 0.75
    w = w * (1 - s)[:, None]
    w[:, fore] += s
    middle = pos[ring].mean(0)
    last = {v: v for v in ring}
    pos, nor, uv, tri, w = list(pos), list(nor), list(uv), list(tri), list(w)
    for k, z in enumerate(STUB):
        new = {}
        for v in ring:
            p = pos[v].copy()
            p[:2] = middle[:2] + (p[:2] - middle[:2]) * (0.94 - 0.04 * k)
            p[2] = pos[v][2] + z
            new[v] = len(pos)
            n = nor[v] * [1, 1, 0]
            pos.append(p)
            nor.append(n / np.linalg.norm(n))
            uv.append(uv[v])
            w.append(np.eye(len(BONES))[fore])
        for a, b in edges:
            tri += [[last[b], last[a], new[a]], [last[b], new[a], new[b]]]
        last = new
    return map(np.array, (pos, nor, uv, tri, w))


def write(path, pos, nor, uv, tri, w, joints):
    order = np.argsort(-w, 1)[:, :4]
    ws = np.take_along_axis(w, order, 1)
    ws = (ws / ws.sum(1, keepdims=True)).astype("<f4")
    order = np.where(ws > 0, order, 0)
    ibm = np.tile(np.eye(4), (len(BONES), 1, 1))
    ibm[:, 3, :3] = [-joints[b] for b in BONES]
    parts = [
        (pos.astype("<f4"), "VEC3", 5126),
        (nor.astype("<f4"), "VEC3", 5126),
        (uv.astype("<f4"), "VEC2", 5126),
        (order.astype("u1"), "VEC4", 5121),
        (ws, "VEC4", 5126),
        (tri.astype("<u2").reshape(-1, 1), "SCALAR", 5123),
        (ibm.astype("<f4").reshape(-1, 16), "MAT4", 5126),
    ]
    blob, views, accessors = b"", [], []
    for a, kind, code in parts:
        raw = a.tobytes()
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(raw)})
        accessors.append(
            {"bufferView": len(views) - 1, "componentType": code, "count": len(a), "type": kind}
        )
        blob += raw + b"\0" * (-len(raw) % 4)
    accessors[0]["min"], accessors[0]["max"] = pos.min(0).tolist(), pos.max(0).tolist()
    names = ["POSITION", "NORMAL", "TEXCOORD_0", "JOINTS_0", "WEIGHTS_0"]
    g = {
        "asset": {"version": "2.0", "generator": "scripts/build-hands.py"},
        "scene": 0,
        "scenes": [{"nodes": [0] + [i + 1 for i in range(len(BONES))]}],
        "nodes": [{"mesh": 0, "skin": 0, "name": "hand"}]
        + [{"name": b, "translation": joints[b].tolist()} for b in BONES],
        "meshes": [
            {
                "primitives": [
                    {
                        "attributes": {n: i for i, n in enumerate(names)},
                        "indices": 5,
                        "material": 0,
                    }
                ]
            }
        ],
        "materials": [{"name": "skin"}],
        "skins": [{"joints": [i + 1 for i in range(len(BONES))], "inverseBindMatrices": 6}],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    js = json.dumps(g, separators=(",", ":")).encode()
    js += b" " * (-len(js) % 4)
    path.write_bytes(
        struct.pack("<4sII", b"glTF", 2, 28 + len(js) + len(blob))
        + struct.pack("<I4s", len(js), b"JSON")
        + js
        + struct.pack("<I4s", len(blob), b"BIN\0")
        + blob
    )
    print(f"{path}: {len(pos)} vertices, {len(tri)} triangles, {path.stat().st_size} bytes")


def paint(folder, path):
    """The skin's colour with its creases and shaded folds painted in: the game's materials
    have no normal or occlusion map."""
    load = lambda n: np.asarray(Image.open(folder / n).convert("RGB")).astype(float) / 255
    colour = load("caucasian_realistic_baseColor.png")
    normal = load("hands_normal.png") * 2 - 1
    shade = load("hands_occlusionRoughnessMetallic.png")[..., 0]
    relief = 1 + 0.22 * (normal[..., 1] - 0.5 * normal[..., 0])
    grey = colour.mean(2, keepdims=True)
    colour = grey + (colour - grey) * 0.62
    out = np.clip(colour * np.clip(relief, 0.7, 1.25)[..., None] * (0.35 + 0.65 * shade[..., None]), 0, 1)
    Image.fromarray((out * 255).astype("u1")).save(path, quality=88)
    print(f"{path}: {path.stat().st_size} bytes")


def main():
    folder = Path(sys.argv[1])
    OUT.mkdir(parents=True, exist_ok=True)
    pos, nor, uv, tri, w, rest = read(folder / "Hand_Nails_L.gltf")
    joints = {"Hand": np.zeros(3), "Forearm": np.array([0, 0, WRIST_Z])}
    for k, n in enumerate(["Metacarpal", "Proximal", "Distal"]):
        joints[f"Thumb{k}"] = rest[f"Thumb_{n}_L"]
    for f in FINGERS:
        for k, n in enumerate(["Proximal", "Intermediate", "Distal"]):
            joints[f"{f}{k}"] = rest[f"{f}_{n}_L"]
    write(OUT / "hand.glb", *lengthen(pos, nor, uv, tri, w), joints)
    paint(folder, OUT / "skin.jpg")


main()
