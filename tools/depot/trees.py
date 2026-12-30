"""Run by Blender: pictures of Poly Haven's trees (CC0), for the woods round the depot.

    blender -b -P trees.py -- <work folder>

Writes <work folder>/raw/tex/tree_<k>.png, each one tree on nothing and cut to its size, and their
metres in tree_sizes.json.
"""
import json
import math
import os
import sys
import urllib.request

import bpy
from mathutils import Vector

WORK = sys.argv[sys.argv.index("--") + 1]
# (Poly Haven model, turn in degrees, which of its trees from the left)
TREES = [
    ("jacaranda_tree", 0, 0),
    ("jacaranda_tree", 100, 0),
    ("tree_small_02", 0, 0),
    ("tree_small_02", 120, 0),
    ("fir_sapling_medium", 0, 0),
    ("fir_sapling_medium", 0, 1),
    ("fir_sapling_medium", 0, 2),
    ("shrub_03", 0, 0),
]


def get(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "depot-asset-fetch/1.0"}), timeout=120).read()


def fetch(name):
    folder = f"{WORK}/raw/models/{name}"
    path = f"{folder}/{name}.gltf"
    if not os.path.exists(path):
        f = json.loads(get(f"https://api.polyhaven.com/files/{name}"))["gltf"]["1k"]["gltf"]
        for to, url in [(path, f["url"])] + [(f"{folder}/{k}", v["url"]) for k, v in f["include"].items()]:
            os.makedirs(os.path.dirname(to), exist_ok=True)
            with open(to + ".part", "wb") as out:
                out.write(get(url))
            os.replace(to + ".part", to)
    return path


def bounds(objects):
    pts = [o.matrix_world @ Vector(c) for o in objects for c in o.bound_box]
    return [min(p[i] for p in pts) for i in range(3)], [max(p[i] for p in pts) for i in range(3)]


sizes = []
for k, (name, turn, which) in enumerate(TREES):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    bpy.ops.import_scene.gltf(filepath=fetch(name))
    meshes = [o for o in scene.objects if o.type == "MESH"]
    roots = sorted({o.name.split("_LOD")[0] for o in meshes if not o.name.endswith(("LOD1", "LOD2", "LOD3"))})
    print("TREE", k, name, roots)
    keep = [o for o in meshes if o.name.split("_LOD")[0] == roots[which % len(roots)] and not o.name.endswith(("LOD1", "LOD2", "LOD3"))]
    for o in meshes:
        o.hide_render = o not in keep
    lo, hi = bounds(keep)
    high = hi[2] - lo[2]
    a = math.radians(turn)
    right = Vector((math.cos(a), math.sin(a), 0))
    # (the points themselves: a turned box is wider than its tree)
    along = [(o.matrix_world @ v.co).dot(right) for o in keep for v in list(o.data.vertices)[::7]]
    wide = max(along) - min(along)
    side = max(high, wide)
    middle = right * (max(along) + min(along)) / 2 + Vector((0, 0, lo[2] + high / 2))
    camera = bpy.data.cameras.new("c")
    camera.type = "ORTHO"
    camera.ortho_scale = side
    camera.clip_end = 1000
    eye = bpy.data.objects.new("c", camera)
    eye.location = middle + Vector((math.sin(a) * 100, -math.cos(a) * 100, 0))
    eye.rotation_euler = (math.pi / 2, 0, a)
    scene.collection.objects.link(eye)
    scene.camera = eye
    sun = bpy.data.lights.new("s", "SUN")
    sun.energy, sun.angle = 2.2, 0.6
    lamp = bpy.data.objects.new("s", sun)
    lamp.rotation_euler = (math.radians(35), 0, a + 0.5)
    scene.collection.objects.link(lamp)
    world = bpy.data.worlds.new("w")
    world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (1, 1, 1, 1)
    world.node_tree.nodes["Background"].inputs[1].default_value = 1.1
    scene.world = world
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 48
    scene.cycles.use_denoising = False
    scene.cycles.transparent_max_bounces = 32
    scene.render.film_transparent = True
    scene.view_settings.view_transform = "Standard"
    scene.render.resolution_x = round(768 * wide / side)
    scene.render.resolution_y = round(768 * high / side)
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.filepath = f"{WORK}/raw/tex/tree_{k}.png"
    bpy.ops.render.render(write_still=True)
    sizes.append((round(wide, 1), round(high, 1)))
    print("TREE", k, "metres", *sizes[-1])
with open(f"{WORK}/raw/tex/tree_sizes.json", "w") as f:
    json.dump(sizes, f)
