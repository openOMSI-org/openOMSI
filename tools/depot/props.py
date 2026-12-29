"""Run by Blender: fetches the Poly Haven models (CC0), thins them out and packs their pictures.

    blender -b -P props.py -- <work folder>

Writes props.json (vertices with places in the sheet) and the pictures d_props*.jpg, d_leaf.png.
"""
import json
import math
import os
import sys
import urllib.request

import bpy
import numpy as np

WORK = sys.argv[sys.argv.index("--") + 1]
# name: (Poly Haven model, triangles, side of its picture in the sheet, which objects of it)
PROPS = {
    "chest": ("metal_tool_chest", 900, 512, None),
    "cart": ("tool_cart", 1100, 512, None),
    "drill_press": ("drill_press_01", 1200, 256, None),
    "welder": ("portable_welding_cart", 1400, 512, None),
    "storage_cart": ("industrial_storage_cart", 900, 256, None),
    "barrel_red": ("Barrel_01", 300, 256, None),
    "barrel_blue": ("Barrel_02", 300, 256, None),
    "barrel": ("barrel_03", 300, 256, None),
    "tyre": ("old_tyre", 400, 256, None),
    "extinguisher": ("korean_fire_extinguisher_01", 450, 256, None),
    "hand_truck": ("hand_truck", 700, 256, None),
    "ladder": ("ladder_sectioned_01", 600, 256, None),
    "toolbox": ("metal_toolbox", 350, 256, None),
    "carton": ("cardboard_box_01", 260, 256, None),
    "crate": ("plastic_crate_02", 500, 256, None),
    "bin": ("industrial_pastic_container", 400, 256, None),
    "container": ("plastic_container", 300, 256, None),
    "wooden_crate": ("wooden_crate_02", 300, 256, None),
    "power_box": ("power_box_01", 500, 256, None),
    "camera": ("security_camera_01", 300, 256, None),
    "clock": ("wall_clock", 250, 256, None),
    "spray": ("lubricant_spray", 250, 256, None),
    "drill": ("Drill_01", 300, 256, None),
    "first_aid": ("medical_box", 300, 256, None),
    "fire_alarm": ("fire_alarm", 200, 256, None),
    "generator": ("portable_generator", 900, 256, None),
    "wet_floor": ("WetFloorSign_01", 228, 256, None),
    "stool": ("metal_stool_01", 400, 256, None),
    "gas": ("small_lpg_tank", 300, 256, None),
    "jerrycan": ("metal_jerrycan_green", 500, 256, None),
    "aircon": ("exterior_aircon_unit", 900, 256, 0),
    "utility_box": ("utility_box_02", 700, 256, None),
    "armchair": ("modern_arm_chair_01", 1000, 512, None),
    "tree": ("pachira_aquatica_01", 3200, 512, -1),
    "bush": ("anthurium_botany_01", 1100, 512, 0),
}
LEAVES = {"tree", "bush"}
# thinner ones of the same picture, for the racks
SMALL = {"carton": 48, "bin": 90, "crate": 140, "container": 70, "toolbox": 90, "jerrycan": 110, "tyre": 190}
SIDE = {"prop": 2048, "leaf": 1024}


def get(url):
    ask = urllib.request.Request(url, headers={"User-Agent": "depot-props/1.0"})
    return urllib.request.urlopen(ask, timeout=60).read()


def fetch(name):
    folder = f"{WORK}/raw/models/{name}"
    path = f"{folder}/{name}.gltf"
    if not os.path.exists(path):
        f = json.loads(get(f"https://api.polyhaven.com/files/{name}"))["gltf"]["1k"]["gltf"]
        files = {f"{name}.gltf": f, **f["include"]}
        for k, v in sorted(files.items(), key=lambda i: i[0].endswith(".gltf")):
            os.makedirs(os.path.dirname(f"{folder}/{k}"), exist_ok=True)
            with open(f"{folder}/{k}", "wb") as out:
                out.write(get(v["url"]))
    return path


def pixels(image, side):
    im = image.copy()
    im.scale(side, side)
    a = np.empty(side * side * 4, np.float32)
    im.pixels.foreach_get(a)
    bpy.data.images.remove(im)
    return a.reshape(side, side, 4)


def image_of(mat, sockets):
    """The picture that feeds one of the shader's inputs."""
    shader = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
    todo = [shader.inputs[s] for s in sockets if shader and s in shader.inputs]
    while todo:
        s = todo.pop(0)
        for link in s.links:
            if link.from_node.type == "TEX_IMAGE":
                return link.from_node.image
            todo += list(link.from_node.inputs)
    return None


def leaf_mask(model, mat):
    """The cut-out of leaves, which the glTF leaves out; None for bark."""
    files = json.loads(get(f"https://api.polyhaven.com/files/{model}"))
    kind = mat.name[len(model) :].strip("_").split(".")[0]
    mask = files.get(f"{kind}_alpha" if kind else "Alpha")
    if not mask:
        return None
    path = f"{WORK}/raw/models/{model}/{mat.name}_alpha.jpg"
    with open(path, "wb") as out:
        out.write(get(mask["1k"]["jpg"]["url"]))
    return bpy.data.images.load(path)


class Sheet:
    def __init__(self, side):
        self.side = side
        self.maps = {
            "diff": np.zeros((side, side, 4), np.float32),
            "nn": np.tile(np.array([0.5, 0.5, 1, 1], np.float32), (side, side, 1)),
            "arm": np.tile(np.array([1, 0.6, 0, 1], np.float32), (side, side, 1)),
        }
        self.used = np.zeros((side // 256, side // 256), bool)

    def place(self, size):
        k = size // 256
        n = len(self.used)
        for y in range(0, n - k + 1):
            for x in range(0, n - k + 1):
                if not self.used[y : y + k, x : x + k].any():
                    self.used[y : y + k, x : x + k] = True
                    return x * 256, y * 256
        raise SystemExit("the sheet is full")

    def add(self, mat, size, mask=None):
        x, y = self.place(size)
        for key, sockets in (
            ("diff", ["Base Color"]),
            ("nn", ["Normal"]),
            ("arm", ["Roughness", "Metallic"]),
        ):
            im = image_of(mat, sockets)
            if not im:
                continue
            a = pixels(im, size)
            if key == "diff":
                a[..., 3] = pixels(mask, size)[..., 0] if mask else 1
            if key == "nn":
                a[..., 1] = 1 - a[..., 1]
            self.maps[key][y : y + size, x : x + size] = a
        return x / self.side, y / self.side, size / self.side

    def save(self, key, name, side, quality=84):
        im = bpy.data.images.new(name, self.side, self.side, alpha=True)
        im.alpha_mode = "CHANNEL_PACKED"
        im.pixels.foreach_set(self.maps[key].ravel())
        if side != self.side:
            im.scale(side, side)
        im.filepath_raw = f"{WORK}/{name}"
        im.file_format = "PNG" if name.endswith("png") else "JPEG"
        im.save(quality=quality)


def main():
    sheets = {k: Sheet(v) for k, v in SIDE.items()}
    out = {}
    todo = [(n, *p) for n, p in PROPS.items()]
    todo += [(f"{n}_small", PROPS[n][0], k, PROPS[n][2], None) for n, k in SMALL.items()]
    placed = {}
    for name, model, budget, size, which in todo:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=fetch(model))
        objects = sorted((o for o in bpy.data.objects if o.type == "MESH"), key=lambda o: o.name)
        if which is not None:
            objects = [objects[which]]
        kind = "leaf" if name in LEAVES else "prop"
        total = sum(len(p.vertices) - 2 for o in objects for p in o.data.polygons)
        verts, tris, seen = [], [], {}
        mats = placed.setdefault(model, {})
        for o in objects:
            m = o.modifiers.new("thin", "DECIMATE")
            m.ratio = min(1.0, budget / total)
            m.use_collapse_triangulate = True
            mesh = bpy.data.meshes.new_from_object(o.evaluated_get(bpy.context.evaluated_depsgraph_get()))
            mesh.transform(o.matrix_world)
            for p in mesh.polygons:
                p.use_smooth = True
            mesh.set_sharp_from_angle(angle=math.radians(180 if kind == "leaf" else 42))
            mesh.calc_loop_triangles()
            uv = mesh.uv_layers.active.data
            for t in mesh.loop_triangles:
                mat = o.material_slots[t.material_index].material
                if mat.name not in mats:
                    mask = leaf_mask(model, mat) if kind == "leaf" else None
                    mats[mat.name] = sheets[kind].add(mat, size, mask)
                x, y, s = mats[mat.name]
                uvs = [uv[l].uv for l in t.loops]
                fu, fv = (math.floor(sum(c[i] for c in uvs) / 3) for i in (0, 1))
                tri = []
                for l, v, c in zip(t.loops, t.vertices, uvs):
                    u = min(max(c[0] - fu, 0.004), 0.996)
                    w = min(max(c[1] - fv, 0.004), 0.996)
                    n = mesh.corner_normals[l].vector
                    key = (*(round(k, 4) for k in mesh.vertices[v].co), *(round(k, 3) for k in n),
                           round(x + u * s, 5), round(1 - (y + w * s), 5))
                    if key not in seen:
                        seen[key] = len(verts)
                        verts.append(key)
                    tri.append(seen[key])
                tris.append(tri)
        lo, hi = ([f(v[i] for v in verts) for i in range(3)] for f in (min, max))
        mid = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, lo[2]]
        verts = [[round(v[i] - mid[i], 4) for i in range(3)] + list(v[3:]) for v in verts]
        out[name] = {"sheet": kind, "size": [round(h - l, 3) for l, h in zip(lo, hi)], "v": verts, "t": tris}
        print("prop", name, out[name]["size"], len(tris), "triangles", len(mats), "materials")
    s = sheets["prop"]
    s.save("diff", "d_props.jpg", 2048)
    s.save("nn", "d_props_nn.jpg", 1024)
    s.save("arm", "d_props_arm.jpg", 1024)
    sheets["leaf"].save("diff", "d_leaf.png", 512)
    with open(f"{WORK}/props.json", "w") as f:
        json.dump(out, f, separators=(",", ":"))


main()
