#!/usr/bin/env python3
"""Prepare one-build DX12 shader A/Bs; never changes settings or shader caches.

python scripts/dx12-shader-ab.py --output target/dx12-ab
Set OMSI_SHADER_HOT to one emitted absolute directory and restart the game.
Use the SAME build, scene, camera, settings and compiler for each comparison.
"""
import argparse
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import threading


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
    # Historical candidate is a diagnostic fixture, not a second maintained shader.
    candidate = subprocess.check_output([
        "git", "show", "96a3852bcf1dbe5a7e2c77bddc8e45c8c1c97a6d:crates/omsi-render/src/shaders/scene/03_vertex_dx12.wgsl"
    ], cwd=src, text=True, encoding="utf-8")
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
    return {"fixed": direct, "candidate": candidate, "affected": packed, "enhanced-direct": direct, "packed-direct": direct,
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
    results = []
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
        if name == "enhanced-direct":
            # Isolate the remaining struct-return boundary on FXC. Keep the shading
            # arithmetic and both MRT outputs identical, with no effect removed.
            path = root / "shaders/enhanced/03_surface.wgsl"
            surface = path.read_text(encoding="utf-8")
            signature = "fn enhanced_surface(in: FsIn) -> EnhancedOut {"
            start = surface.index(signature) + len(signature)
            end = surface.index("\n}", start)
            body = surface[start:end]
            surface = replace_once(surface, "    return enhanced_surface(in);", body.strip("\n"))
            # The outer-only expansion still fails. Expand the inner colour helper
            # as well, preserving all six early/final exits and their MRT packing.
            main_start = surface.index("fn fs_enhanced(")
            main_end = surface.index("\n}", main_start)
            main = surface[main_start:main_end]
            call = "    let c = shade_enhanced(in, &puddle_weight, &night_glow, false, camera.cam_pos.xyz);"
            before, tail = main.split(call)
            before = before.replace("puddle_weight", "dx12_puddle_weight").replace("night_glow", "dx12_night_glow")
            tail = tail.replace("puddle_weight", "dx12_puddle_weight").replace("night_glow", "dx12_night_glow")
            tail = re.sub(r"\bc\b", "dx12_result", tail)
            shade = (root / "shaders/enhanced/04_shade.wgsl").read_text(encoding="utf-8")
            shade = shade[shade.index("{") + 1:shade.rindex("}")]
            shade = shade.replace("*puddle_weight", "dx12_puddle_weight").replace("*night_glow", "dx12_night_glow")
            shade, count = re.subn(r"\breturn ([^;]+);", lambda m: "{ let dx12_result = " + m[1] + ";" + tail + "\n}", shade)
            if count != 6:
                raise ValueError("Expected six Enhanced shading exits")
            replacement = before + "\n    let capture = false;\n    let eye = camera.cam_pos.xyz;" + shade
            surface = surface[:main_start] + replacement + surface[main_end:]
            path.write_text(surface, encoding="utf-8")
        print(f"{name}: OMSI_SHADER_HOT={root}", flush=True)
        if args.test:
            # Keep all hot shader variants for manual diagnosis. The fixed case
            # must exercise the compiled production source, not a generated override.
            # Test DXC with and without the same rich-only pipeline shortcut used by
            # FXC, so a fixture/variant-sharing defect cannot be mistaken for FXC.
            if name not in {"fixed", "candidate", "affected"}:
                continue
            if name != "fixed" and not args.dxc:
                continue
            env = dict(os.environ, RUST_MIN_STACK=str(32 << 20),
                       RUST_LOG="omsi_render::pipelines::common=debug")
            if name == "fixed":
                env.pop("OMSI_SHADER_HOT", None)
            else:
                env["OMSI_SHADER_HOT"] = str(root)
            compilers = []
            if args.dxc:
                compilers.append(("dxc", str(args.dxc.resolve()), False))
                if name == "fixed":
                    compilers.append(("dxc-rich", str(args.dxc.resolve()), True))
            if name == "fixed":
                compilers.append(("fxc", None, True))
            for compiler, dxc, shared_rich in compilers:
                env.pop("DX12_AB_DXC", None)
                env.pop("OMSI_TEST_REUSE_RICH_SCENE_VARIANTS", None)
                if dxc:
                    env["DX12_AB_DXC"] = dxc
                if shared_rich:
                    # Native FXC probes still compile the specialization matrix
                    # separately. Match this test-only shortcut on both compilers.
                    env["OMSI_TEST_REUSE_RICH_SCENE_VARIANTS"] = "1"
                env["DX12_AB_IMAGES"] = str(root / "images" / compiler)
                print(f"Pixel test: {name}, {compiler}", flush=True)
                log_dir = root / "images" / compiler
                log_dir.mkdir(parents=True, exist_ok=True)
                command = ["cargo", "test", "--locked", "--lib", "-p", "omsi-render", "dx12_scene_pixels",
                           "--", "--ignored", "--nocapture", "--test-threads=1"]
                process = subprocess.Popen(command, cwd=repo, env=env, stdout=subprocess.PIPE,
                                           stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
                timed_out = threading.Event()

                def stop_hung_compiler():
                    if process.poll() is None:
                        timed_out.set()
                        if os.name == "nt":
                            subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                        else:
                            process.kill()

                # The optimized FXC source compiles more slowly than DXC on WARP;
                # retain a finite watchdog without cutting off progressing variants.
                timeout_seconds = 900 if compiler == "fxc" else 300
                watchdog = threading.Timer(timeout_seconds, stop_hung_compiler)
                watchdog.daemon = True
                watchdog.start()
                lines = []
                with (log_dir / "test.log").open("w", encoding="utf-8") as log:
                    for line in process.stdout:
                        print(line, end="", flush=True)
                        log.write(line)
                        log.flush()
                        lines.append(line)
                code = process.wait()
                watchdog.cancel()
                # Production shaders and both matched rich-only controls must pass.
                # The affected historical DXC control must reproduce the known defect.
                must_pass = name == "fixed" or (name == "candidate" and compiler == "dxc")
                negative = name == "affected" and compiler == "dxc"
                detected = code != 0 and "expected channel" in "".join(lines)
                unexpected = (must_pass and code != 0) or (negative and not detected)
                expectation = ("must reproduce the pixel failure" if negative else
                               "must pass" if must_pass else "diagnostic")
                print(f"{name}/{compiler}: exit={code}, {expectation}, unexpected={unexpected}", flush=True)
                results.append(dict(variant=name, compiler=compiler, exit_code=code, timeout=timed_out.is_set(),
                                    shared_rich=shared_rich, production_source=name == "fixed",
                                    required_pass=must_pass, regression_control=negative,
                                    regression_detected=detected, unexpected=unexpected))
                (output / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
                if unexpected:
                    failed.append(f"{name}/{compiler}")
    if failed:
        raise SystemExit("WARP pixel failures: " + ", ".join(failed))


if __name__ == "__main__":
    main()
