# DX12 scene regression: controlled A/B

## Evidence and current correction candidate

The full shader restoration in `96a3852bc` was diagnostic. WARP/DXC pixel tests on
`491dfe619` reproduced missing foreground geometry with the optimized shader while
that restoration passed Vanilla, Vanilla+ and Enhanced. The optimized Vanilla image
showed the blue object behind the expected red foreground object at pixel (24, 48).
This is renderer readback evidence, not a hardware/map validation or performance result.

Evidence: [initial WARP run](https://github.com/openOMSI-org/openOMSI/actions/runs/47669103485),
artifact `dx12-shader-ab`. Restored and packed-direct full-frame pixels are identical
in all three modes. Affected, packed-late, unpacked and unpacked-late failed the Vanilla
foreground assertion; their later modes were not run after that assertion failed.

The initial six-case matrix isolated `b2dd71f6d`, which moved the common vertex body
into the struct-returning `scene_vertex` helper. Keeping the optimized packed interface
and expanding only that body into the vertex entry points passed all three modes.
Removing only the packing or the early visibility return still failed. The exact Naga/DXC
internal defect is not established; the source-level trigger and effective workaround
are demonstrated independently of a guess about compiler precision or instance handling.

The current DX12 correction generates those direct entry points from the single existing
vertex source. Its body matches the passing `packed-direct` fixture byte-for-byte apart
from the diagnostic label. It retains packing, enhanced lighting specialization,
hidden-instance rejection and the other vertex optimizations. The duplicated 511-line
fallback shader has been removed. Vulkan, Metal and GL still receive their existing
source. No vertex layout, draw-list indirection, bind group or depth comparison changed.

## Reproduce using one executable

Download `windows-x64` and `dx12-shader-ab` from the same tested Release run. The latter
contains the shader directories, images, compiler logs and `results.json`. Alternatively:

```powershell
# The old shader is fetched only as a diagnostic fixture, not built as another game.
git fetch --no-tags --depth=1 https://github.com/isaacsa2/openOMSI.git 96a3852bcf1dbe5a7e2c77bddc8e45c8c1c97a6d
python scripts/dx12-shader-ab.py --output target/dx12-ab
$env:OMSI_SHADER_HOT = (Resolve-Path target/dx12-ab/fixed).Path
# Launch the game normally using DX12. Fully exit between variants.
```

Keep the executable, compiler/DLLs, driver, settings, map, vehicle, camera and weather
identical. Record the adapter/backend, build SHA and variant with each screenshot/log.

| Variant | Inter-stage interface | Visibility | Other vertex work |
| --- | --- | --- | --- |
| fixed | packed classic/reduced enhanced | early | optimized, common helper body expanded |
| candidate | restored twelve locations | late | historical restoration from 96a3852bc |
| affected | packed classic/reduced enhanced | early | optimized, logical clip undecorated |
| packed-direct | packed classic/reduced enhanced | early | optimized, helper body inlined |
| packed-late | packed classic/reduced enhanced | late | optimized |
| unpacked | twelve locations | early | optimized |
| unpacked-late | twelve locations | late | optimized |

`fixed` is the proven `packed-direct` source. Versus `affected`, it expands only the
shared vertex helper without changing the arithmetic or varying interface. The other
pairs isolate packing and visibility independently. Historical
candidate source comes from Git history; there is no second maintained runtime shader.
Each source is marked so production shader selection cannot silently rewrite a diagnostic
case into another one. Generation fails if the expected fragments no longer match.

Test all three modes on the affected map, including distant terrain, objects, overlapping
surfaces and camera movement. Compare with a separate main executable as an external
visual reference. Do not exchange shader directories between different builds. A WARP
pass does not establish AMD/NVIDIA driver compatibility or performance parity.

```powershell
Remove-Item Env:OMSI_SHADER_HOT -ErrorAction SilentlyContinue
```

## CI contract

Scene tests validate WGSL, uniform layout and SPIR-V and translate every entry point to
HLSL SM5.1/6.0/6.8. Windows explicitly exercises optimized FXC pipeline creation and
production-renderer WARP readback in Vanilla, Vanilla+ and Enhanced, each case/compiler
in a fresh process. After the initial full isolation matrix, CI reruns four probes:
fixed with FXC and DXC, restored candidate with DXC, and affected with DXC. All seven
source directories remain available for hardware diagnosis without repeating every probe.

Both compilers must pass the new fixed shader. The restored candidate must pass DXC;
the affected DXC negative control must reproduce the pixel assertion. A fixed-shader failure stays a CI failure. PNGs and
per-case compiler logs are retained even on failure. The first matrix also exposed FXC
stack overflow on both restored and affected shaders; that is a separate failure, not
proof of the cause of the graphical corruption.

The synthetic scene covers indexed/instanced meshes, batching, translation, textures,
hidden-instance indirection and overlapping depth. Full OMSI terrain/maps, MSAA,
materials, actual GPU drivers and controlled performance measurements remain separate.
