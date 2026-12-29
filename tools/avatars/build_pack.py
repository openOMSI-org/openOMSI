#!/usr/bin/env python3
"""Build openOMSI's passenger avatar pack from the Microsoft Rocketbox avatar library (MIT).

    python3 -I tools/avatars/build_pack.py <tree.json> <out dir> [work dir]

<tree.json> is the GitHub tree listing of microsoft/Microsoft-Rocketbox at master
(https://api.github.com/repos/microsoft/Microsoft-Rocketbox/git/trees/master?recursive=1).
Every avatar of Assets/Avatars that suits a city's street and bus is taken (see EXCLUDE),
one at a time: its `_facial.fbx` (the mesh with the facial blend shapes) as it is, its colour
textures as JPEG (the hair and eyelash texture as PNG at half size, it has alpha), its normal maps at
half size as `<colour texture>_normal.jpg`, which openOMSI's PBR lookup finds beside the
colour texture. The 2048x2048 TGAs (about 22 GB for the library) are fetched, converted and
deleted one avatar at a time. The motion clips of CLIPS (walking, standing, sitting) are taken
unchanged from Assets/Animations. Writes pack.json, LICENSE.md and CREDITS.md.
"""
import json, os, shutil, subprocess, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor
from PIL import Image

RAW = "https://raw.githubusercontent.com/microsoft/Microsoft-Rocketbox/master/"

# Pack V3, everyday filter: only casual adults, children and plausible commuting
# professions. Out: firefighters, soldiers, tactical police, surgeons, pilots, chefs,
# party dress, swimwear, referee kits, full burqa, regional traditional dress and
# doctors in lab coats / hospital scrubs (emergency paramedics stay), and
# near-duplicate construction overalls (four variants are kept).
EXCLUDE = {
    "Fire_Female_01", "Fire_Female_02", "Fire_Female_03",
    "Fire_Male_01", "Fire_Male_02", "Fire_Male_03", "Fire_Male_04", "Fire_Male_05", "Fire_Male_06", "Fire_Male_07",
    "Military_Female_01", "Military_Female_02",
    "Military_Male_01", "Military_Male_02", "Military_Male_03", "Military_Male_04", "Military_Male_05", "Military_Male_06",
    "Police_Female_01", "Police_Male_02",
    "Medical_Female_01", "Medical_Female_02", "Medical_Male_01", "Medical_Male_03",
    "Medical_Male_04", "Medical_Male_05",
    "Sports_Female_01", "Sports_Male_01",
    "Female_Adult_10", "Female_Adult_16", "Female_Party_01", "Female_Party_02",
    "Male_Adult_15", "Male_Adult_19", "Male_Adult_21",
    "Chef_Female_01",
    "Construction_Male_02", "Construction_Male_03", "Construction_Male_04",
    "Construction_Male_05", "Construction_Male_06",
    "Pilot_Female_01", "Pilot_Female_02", "Pilot_Male_01", "Pilot_Male_02", "Pilot_Male_03",
    "Police_Male_03", "Police_Male_04", "Police_Male_05", "Police_Male_06", "Police_Male_07",
    "Sports_Male_02", "Sports_Male_03",
}

CLIPS = {
    "walk": ["walk_neutral_01", "walk_neutral_02", "walk_neutral_03", "walk_slow_01", "walk_slow_02",
             "walk_stroll_01", "walk_stroll_02", "walk_fast_01", "walk_cool_01"],
    "stand": ["idle_neutral_01", "idle_neutral_02", "idle_neutral_03", "idle_look_around_01", "idle_waiting_01"],
    "sit": ["sit_chair_idle_neutral_01", "sit_chair_idle_neutral_02", "sit_chair_idle_waiting_01"],
}

COLOR_SIZE = 2048
# hair, eyelashes and the like (a PNG for its alpha: four times the bytes of a JPEG)
ALPHA_SIZE = 1024
NORMAL_SIZE = 1024


def fetch(path, dest):
    url = RAW + urllib.request.quote(path)
    for attempt in range(4):
        try:
            with urllib.request.urlopen(url, timeout=120) as r, open(dest, "wb") as f:
                shutil.copyfileobj(r, f, 1 << 20)
            return
        except Exception as e:  # noqa: BLE001 - retried
            if attempt == 3:
                raise RuntimeError(f"{url}: {e}")


def convert(src, out_dir, name):
    """One texture: colour -> jpg (or png with alpha), normal -> <colour>_normal.jpg."""
    stem = os.path.splitext(name)[0]
    low = stem.lower()
    im = Image.open(src)
    if "_normal" in low:
        if "wrinkle" in low or " - wr" in low:
            return None
        # f001_body_normal -> f001_body_color_normal (beside f001_body_color)
        colour = stem.replace("_normal", "_color", 1)
        im = im.convert("RGB").resize((NORMAL_SIZE, NORMAL_SIZE), Image.LANCZOS)
        out = os.path.join(out_dir, colour + "_normal.jpg")
        im.save(out, quality=92)
        return out
    if "_specular" in low:
        return None
    if im.mode in ("RGBA", "LA") and im.getextrema()[-1][0] < 255:
        im = im.convert("RGBA")
        if im.size[0] > ALPHA_SIZE:
            im = im.resize((ALPHA_SIZE, ALPHA_SIZE), Image.LANCZOS)
        out = os.path.join(out_dir, stem + ".png")
        im.save(out, optimize=True)
        return out
    im = im.convert("RGB")
    if im.size[0] > COLOR_SIZE:
        im = im.resize((COLOR_SIZE, COLOR_SIZE), Image.LANCZOS)
    out = os.path.join(out_dir, stem + ".jpg")
    im.save(out, quality=90, optimize=True)
    return out

# The library has only four children, so each gets two recoloured texture variants
# (`_b`/`_c`): same FBX, rig and blend shapes, clothing/hair colours changed by
# hue masks over the diffuse textures, shading preserved. Needs numpy.
# Ops: ("shift", centre_deg, width_deg, new_deg, sat_min, sat_mul, val_mul, vmax, region),
# ("skin", value_mul, warmth), ("denim", value_mul, sat_mul). Region is (x0, x1, y0, y1)
# in texture fractions, or None.
CHILD_VARIANTS = {
    "Female_Child_01": {
        "b": {"body": [("shift", 300, 55, 185, 0.25, 0.85, 1.0, 1.0, None), ("denim", 0.55, 1.8), ("skin", 0.94, 0.03)],
              "head": [("shift", 44, 20, 28, 0.18, 1.1, 0.55, 1.0, None), ("skin", 0.94, 0.03)]},
        "c": {"body": [("shift", 300, 55, 12, 0.25, 0.8, 1.05, 1.0, None), ("denim", 0.38, 0.25), ("skin", 1.03, -0.02)],
              "head": [("shift", 44, 20, 18, 0.18, 1.25, 0.72, 1.0, None), ("skin", 1.03, -0.02)]},
    },
    "Female_Child_02": {
        "b": {"body": [("shift", 100, 60, 222, 0.06, 1.9, 0.8, 1.0, None), ("skin", 0.93, 0.02)],
              "head": [("shift", 340, 34, 178, 0.25, 0.95, 0.95, 1.0, None), ("skin", 0.93, 0.02)]},
        "c": {"body": [("shift", 100, 60, 305, 0.06, 1.7, 0.75, 1.0, None), ("skin", 1.06, 0.02)],
              "head": [("shift", 340, 34, 228, 0.25, 1.0, 0.8, 1.0, None), ("skin", 1.06, 0.02)]},
    },
    "Male_Child_01": {
        "b": {"body": [("shift", 212, 45, 140, 0.25, 0.62, 0.88, 1.0, None), ("denim", 0.45, 0.3), ("skin", 0.95, 0.03)],
              "head": [("shift", 25, 35, 25, 0.08, 0.6, 0.45, 0.42, None), ("skin", 0.95, 0.03)]},
        "c": {"body": [("shift", 212, 45, 350, 0.25, 0.75, 0.8, 1.0, None), ("denim", 1.25, 0.45), ("skin", 0.92, 0.04)],
              "head": [("shift", 25, 35, 25, 0.08, 1.2, 1.7, 0.42, None), ("skin", 0.92, 0.04)]},
    },
    "Male_Child_02": {
        # the shirt has nearly the hue of the skin and more of it (saturation 0.67, the skin
        # 0.5): its column and its sleeves; the shorts end at 0.23, the bare leg begins there
        "b": {"body": [("shift", 22, 32, 222, 0.52, 0.72, 0.92, 1.0, (0.315, 0.685, 0, 0.9)),
                       ("shift", 22, 32, 222, 0.52, 0.72, 0.92, 1.0, (0, 0.31, 0.425, 0.625)),
                       ("shift", 22, 32, 222, 0.52, 0.72, 0.92, 1.0, (0.69, 1, 0.425, 0.625)),
                       ("shift", 45, 60, 45, 0.03, 1.6, 0.95, 1.0, (0, 0.31, 0, 0.23)),
                       ("shift", 45, 60, 45, 0.03, 1.6, 0.95, 1.0, (0.69, 1, 0, 0.23))], "head": []},
        "c": {"body": [("shift", 22, 32, 145, 0.52, 0.68, 0.9, 1.0, (0.315, 0.685, 0, 0.9)),
                       ("shift", 22, 32, 145, 0.52, 0.68, 0.9, 1.0, (0, 0.31, 0.425, 0.625)),
                       ("shift", 22, 32, 145, 0.52, 0.68, 0.9, 1.0, (0.69, 1, 0.425, 0.625)),
                       ("shift", 45, 60, 225, 0.03, 0.0, 0.7, 1.0, (0, 0.31, 0, 0.23)),
                       ("shift", 45, 60, 225, 0.03, 0.0, 0.7, 1.0, (0.69, 1, 0, 0.23))], "head": []},
    },
}


def _hsv(rgb):
    import numpy as np
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    mx, mn = rgb.max(-1), rgb.min(-1)
    d = mx - mn
    h = np.zeros_like(mx)
    for cond, val in ((mx == r, ((g - b) / np.maximum(d, 1e-9)) % 6),
                      (mx == g, (b - r) / np.maximum(d, 1e-9) + 2),
                      (mx == b, (r - g) / np.maximum(d, 1e-9) + 4)):
        h = np.where(cond & (d > 1e-9), val, h)
    s = np.where(mx > 1e-9, d / np.maximum(mx, 1e-9), 0)
    return h / 6.0, s, mx


def _rgb(h, s, v):
    import numpy as np
    i = np.floor(h * 6).astype(int) % 6
    f = h * 6 - np.floor(h * 6)
    p, q, t = v * (1 - s), v * (1 - f * s), v * (1 - (1 - f) * s)
    out = np.zeros(h.shape + (3,))
    for k, vals in enumerate(((v, t, p), (q, v, p), (p, v, t), (p, q, v), (t, p, v), (v, p, q))):
        for c in range(3):
            out[..., c] = np.where(i == k, vals[c], out[..., c])
    return out


def _recolor(rgb, ops):
    import numpy as np
    for op in ops:
        h, s, v = _hsv(rgb)
        if op[0] == "skin":
            dist = np.minimum(np.abs(h * 360 - 22) % 360, 360 - np.abs(h * 360 - 22) % 360)
            w = np.clip(1 - dist / 28, 0, 1) * np.clip((s - 0.12) / 0.15, 0, 1)
            w *= np.clip((0.75 - s) / 0.2, 0, 1) * np.clip((v - 0.15) / 0.15, 0, 1)
            rgb = np.clip(rgb * (1 + (op[1] - 1) * w)[..., None], 0, 1)
            rgb[..., 0] = np.clip(rgb[..., 0] * (1 + op[2] * w), 0, 1)
            rgb[..., 2] = np.clip(rgb[..., 2] * (1 - op[2] * w), 0, 1)
            continue
        if op[0] == "denim":
            op = ("shift", 215, 45, 215, 0.05, op[2], op[1], 1.0, None)
        _, centre, width, new, sat_min, sat_mul, val_mul, vmax, region = op
        dist = np.minimum(np.abs(h * 360 - centre) % 360, 360 - np.abs(h * 360 - centre) % 360)
        w = np.clip(1 - (dist - width * 0.6) / (width * 0.4 + 1e-9), 0, 1)
        w *= np.clip((s - sat_min) / 0.15, 0, 1) * np.clip((vmax - v) / 0.12, 0, 1)
        if region is not None:
            yy, xx = np.mgrid[0:rgb.shape[0], 0:rgb.shape[1]]
            xx, yy = xx / rgb.shape[1], yy / rgb.shape[0]
            w *= ((xx >= region[0]) & (xx <= region[1]) & (yy >= region[2]) & (yy <= region[3]))
        off = ((h * 360 - centre + 180) % 360) - 180
        nh = ((new + off * 0.6) % 360) / 360.0
        ns = np.full_like(s, 0.35) if sat_mul == 0.0 else np.clip(s * sat_mul, 0, 1)
        new_rgb = _rgb(nh, ns, np.clip(v * val_mul, 0, 1))
        rgb = rgb * (1 - w[..., None]) + new_rgb * w[..., None]
    return rgb


def child_variants(out, pack):
    """Append the recoloured child variants (see CHILD_VARIANTS) to the pack."""
    import numpy as np
    entries = []
    for base, variants in CHILD_VARIANTS.items():
        orig = next((a for a in pack["avatars"] if a["id"] == base), None)
        if orig is None:
            continue
        for suffix, recipe in variants.items():
            vid = f"{base}_{suffix}"
            dest = os.path.join(out, vid)
            os.makedirs(dest, exist_ok=True)
            for name in os.listdir(os.path.join(out, base)):
                src = os.path.join(out, base, name)
                if name.endswith("_color.jpg") and "_normal" not in name:
                    kind = "head" if "_head_" in name else "body"
                    rgb = np.asarray(Image.open(src).convert("RGB")).astype(np.float64) / 255.0
                    rgb = _recolor(rgb, recipe[kind])
                    Image.fromarray((np.clip(rgb, 0, 1) * 255 + 0.5).astype(np.uint8)).save(
                        os.path.join(dest, name), quality=90, optimize=True)
                elif name.endswith(".fbx"):
                    shutil.copyfile(src, os.path.join(dest, vid + ".fbx"))
                else:
                    shutil.copyfile(src, os.path.join(dest, name))
            entry = dict(orig, id=vid, file=f"{vid}/{vid}.fbx",
                         bytes=sum(os.path.getsize(os.path.join(dest, x)) for x in os.listdir(dest)))
            entries.append((base, entry))
            print(f"{vid}: recoloured variant of {base}", flush=True)
    avatars = []
    for a in pack["avatars"]:
        avatars.append(a)
        avatars += [e for base, e in entries if base == a["id"]]
    pack["avatars"] = avatars


def main():
    tree = json.load(open(sys.argv[1]))["tree"]
    out = sys.argv[2]
    work = sys.argv[3] if len(sys.argv) > 3 else os.path.join(out, "..", "avatars-work")
    os.makedirs(out, exist_ok=True)
    os.makedirs(work, exist_ok=True)
    avatars = {}
    for t in tree:
        p = t["path"]
        if t["type"] != "blob" or not p.startswith("Assets/Avatars/"):
            continue
        parts = p.split("/")
        if len(parts) < 5:
            continue
        avatars.setdefault((parts[2], parts[3]), []).append(p)
    pack = {"version": 3, "source": "https://github.com/microsoft/Microsoft-Rocketbox", "license": "MIT", "avatars": []}
    old = {}
    if os.path.exists(os.path.join(out, "pack.json")):
        old = {a["id"]: a for a in json.load(open(os.path.join(out, "pack.json")))["avatars"]}
    for (group, name), files in sorted(avatars.items()):
        fbx = [f for f in files if f.endswith("_facial.fbx")]
        # (Female_Party_01/02 are listed under Professions too, with the same model)
        if name in EXCLUDE or not fbx or any(a["id"] == name for a in pack["avatars"]):
            continue
        dest = os.path.join(out, name)
        if name in old and os.path.isdir(dest):
            pack["avatars"].append(old[name])
            continue
        os.makedirs(dest, exist_ok=True)
        tmp = os.path.join(work, name)
        os.makedirs(tmp, exist_ok=True)
        fetch(fbx[0], os.path.join(dest, name + ".fbx"))
        textures = [f for f in files if "/Textures/" in f and f.lower().endswith(".tga")]

        def one(f):
            local = os.path.join(tmp, os.path.basename(f))
            fetch(f, local)
            try:
                return convert(local, dest, os.path.basename(f))
            finally:
                os.remove(local)

        with ThreadPoolExecutor(4) as ex:
            made = [m for m in ex.map(one, textures) if m]
        shutil.rmtree(tmp, ignore_errors=True)
        kind = name.split("_")[0]
        entry = {
            "id": name,
            "group": group,
            "file": f"{name}/{name}.fbx",
            "female": "_Female_" in f"_{name}_" or name.startswith("Female"),
            "child": group == "Children",
            "kind": kind,
            "bytes": sum(os.path.getsize(os.path.join(dest, x)) for x in os.listdir(dest)),
        }
        pack["avatars"].append(entry)
        print(f"{name}: {len(made)} textures, {entry['bytes'] >> 20} MB", flush=True)
        json.dump(pack, open(os.path.join(out, "pack.json"), "w"), indent=1)
    child_variants(out, pack)
    clip_files = {p.split("/")[-1][:-len(".max.fbx")]: p for p in (t["path"] for t in tree)
                  if p.startswith("Assets/Animations/all_animations_max_motextr_") and p.endswith(".max.fbx")
                  and "motextr_xyz/" not in p}
    pack["clips"] = []
    os.makedirs(os.path.join(out, "clips"), exist_ok=True)
    for kind, names in CLIPS.items():
        for sex in ("f", "m"):
            for name in names:
                cid = f"{sex}_{name}"
                if cid not in clip_files:
                    continue
                file = f"clips/{cid}.fbx"
                if not os.path.exists(os.path.join(out, file)):
                    fetch(clip_files[cid], os.path.join(out, file))
                pack["clips"].append({"id": cid, "file": file, "kind": kind, "female": sex == "f"})
    print(f"{len(pack['clips'])} clips, {sum(os.path.getsize(os.path.join(out, c['file'])) for c in pack['clips']) >> 20} MB")
    json.dump(pack, open(os.path.join(out, "pack.json"), "w"), indent=1)
    lic = urllib.request.urlopen(RAW + "LICENSE.md", timeout=60).read()
    open(os.path.join(out, "LICENSE.md"), "wb").write(lic)
    with open(os.path.join(out, "CREDITS.md"), "w") as f:
        f.write("# Passenger avatars\n\nThe Microsoft Rocketbox Avatar Library, (c) Microsoft Corporation,\n"
                "MIT License (LICENSE.md), https://github.com/microsoft/Microsoft-Rocketbox.\n"
                "Gonzalez-Franco et al., \"The Rocketbox library and the utility of freely available rigged avatars\",\n"
                "Frontiers in Virtual Reality, 2020, doi:10.3389/frvir.2020.561558.\n\n"
                "Taken unchanged: the `_facial.fbx` meshes with their blend shapes (ARKit blend shapes by Fang Ma and\n"
                "Matias Volonte). The textures are converted from TGA (colour as JPEG / PNG, normal maps at half size).\n"
                "The four children each have two recoloured texture variants (`_b`/`_c`, same mesh and rig,\n"
                "clothing/hair colours changed for openOMSI from the MIT textures).\n\n"
                f"{len(pack['avatars'])} avatars: " + ", ".join(a["id"] for a in pack["avatars"]) + ".\n\n"
                f"{len(pack['clips'])} motion clips from Assets/Animations, taken unchanged: " + ", ".join(c["id"] for c in pack["clips"]) + ".\n")
    print(f"{len(pack['avatars'])} avatars, {sum(a['bytes'] for a in pack['avatars']) >> 20} MB")


if __name__ == "__main__":
    main()
