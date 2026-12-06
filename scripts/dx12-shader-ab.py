#!/usr/bin/env python3
"""Prepare one-build DX12 shader A/Bs; never changes settings or shader caches.

python scripts/dx12-shader-ab.py --output target/dx12-ab
Set OMSI_SHADER_HOT to one emitted absolute directory and restart the game.
Use the SAME build, scene, camera, settings and compiler for each comparison.
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"Expected exactly one shader fragment: {old[:70]!r}")
    return text.replace(old, new, 1)


def late_visibility(text):
    early = """    // Every vertex of a hidden slot is clipped; do not fetch its model or shade it.
    if (pr.y < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
"""
    if text.count(early) != 2:
        raise ValueError("Expected main and depth early-visibility branches")
    text = text.replace(early, "")
    for start, end in [("fn scene_vertex(", "\n@vertex\nfn vs_main("),
                       ("fn vs_depth(", "\nstruct VehicleBox")]:
        a, b = text.index(start), text.index(end)
        part = text[a:b]
        part = replace_once(part, "    return out;", """    if (pr.y < 0.5) {
        out.clip = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    return out;""")
        text = text[:a] + part + text[b:]
    return text


def variants(src):
    packed = (src / "shaders/scene/03_vertex.wgsl").read_text(encoding="utf-8")
    candidate = (src / "shaders/scene/03_vertex_dx12.wgsl").read_text(encoding="utf-8")
    marker = "// Direct3D's D3DTSS_TCI_SPHEREMAP"
    # Replace only the inter-stage ABI. Keep current vertex arithmetic, early
    # visibility, lighting specialization and common helpers byte-for-byte.
    header = candidate[:candidate.index(marker)]
    bridge = """alias EnhancedVertexOut = VsOut;
fn pack_scene_varyings(v: FsIn) -> VsOut {
    return VsOut(v.clip, v.world, v.normal, v.uv, v.params, v.params2,
        v.spec_sun, v.spec_sky, v.env_uv, v.wipe_uv, v.spot_diffuse, v.spot_ambient, v.local);
}
fn pack_enhanced_varyings(v: FsIn) -> VsOut { return pack_scene_varyings(v); }

"""
    unpacked = header + bridge + packed[packed.index(marker):]
    # Keep packed varyings and arithmetic; inline only the common vertex helper.
    # This isolates helper-return/precise-position lowering from the varying ABI.
    signature = "fn scene_vertex(in: VsIn, classic_lighting: bool) -> FsIn {"
    a = packed.index(signature)
    b = packed.index("\n@vertex\nfn vs_main(", a)
    body = packed[a + len(signature):b].rsplit("}", 1)[0]
    direct = packed[:a] + packed[b:]
    for classic, pack in [("true", "pack_scene_varyings"), ("false", "pack_enhanced_varyings")]:
        replacement = body.replace("classic_lighting", classic).replace("return out;", f"return {pack}(out);")
        direct = replace_once(direct, f"    return {pack}(scene_vertex(in, {classic}));", replacement.strip("\n"))
    return {"candidate": candidate, "affected": packed, "packed-direct": direct,
            "packed-late": late_visibility(packed),
            "unpacked": unpacked, "unpacked-late": late_visibility(unpacked)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--test", action="store_true", help="Run isolated WARP pixel tests (Windows only)")
    parser.add_argument("--dxc", type=Path, help="Also test DXC using this dxcompiler.dll")
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[1]
    src = repo / "crates/omsi-render/src"
    output = args.output.resolve()
    cases = variants(src)
    failed = []
    for name, vertex in cases.items():
        root = output / name
        root.mkdir(parents=True, exist_ok=True)
        for file in src.rglob("*.wgsl"):
            dest = root / file.relative_to(src)
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, dest)
        # Break the exact compiled-source match in scene_shader_dx12; otherwise
        # the 'affected' hot override would silently become the candidate again.
        vertex = replace_once(vertex, "struct VsIn {", f"struct VsIn {{ // DX12_AB={name}")
        (root / "shaders/scene/03_vertex.wgsl").write_text(vertex, encoding="utf-8")
        print(f"{name}: OMSI_SHADER_HOT={root}", flush=True)
        if args.test:
            env = dict(os.environ, OMSI_SHADER_HOT=str(root), OMSI_DX12_TEST_IMAGES=str(root / "images"))
            compilers = [("fxc", None)]
            if args.dxc:
                compilers.append(("dxc", str(args.dxc.resolve())))
            for compiler, dxc in compilers:
                env.pop("OMSI_DX12_TEST_DXC", None)
                if dxc:
                    env["OMSI_DX12_TEST_DXC"] = dxc
                env["OMSI_DX12_TEST_IMAGES"] = str(root / "images" / compiler)
                print(f"Pixel test: {name}, {compiler}", flush=True)
                result = subprocess.run(["cargo", "test", "--locked", "-p", "omsi-render", "dx12_scene_pixels",
                                         "--", "--ignored", "--nocapture", "--test-threads=1"], cwd=repo, env=env)
                if result.returncode:
                    failed.append(f"{name}/{compiler}")
    if failed:
        raise SystemExit("WARP pixel failures: " + ", ".join(failed))


if __name__ == "__main__":
    main()
