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
in a fresh process. CI reruns fixed with FXC and DXC, restored candidate with DXC,
and affected with DXC. An additional FXC diagnostic expands `enhanced_surface`
into `fs_enhanced`, retaining the exact shading body and both output attachments.
Source directories remain available for hardware diagnosis without repeating every probe.

Both compilers must pass the new fixed shader. The restored candidate must pass DXC;
the affected DXC negative control must reproduce the pixel assertion. A fixed-shader failure stays a CI failure. PNGs and
per-case compiler logs are retained even on failure. The first matrix also exposed FXC
stack overflow on both restored and affected shaders; that is a separate failure, not
proof of the cause of the graphical corruption.

The synthetic scene covers indexed/instanced meshes, batching, translation, textures,
hidden-instance indirection and overlapping depth. Full OMSI terrain/maps, MSAA,
materials, actual GPU drivers and controlled performance measurements remain separate.

## FXC and ANGLE compilation follow-up

The full FXC renderer log narrows the stack overflow further: classic opaque pipelines
with `RICH=0, DIRT=0` complete; the next `RICH=true, DIRT=true` pipelines
abort. Both flags change at this boundary; it does not isolate dirt alone. `fxc-dirt-probes.py` compiles one pipeline per isolated process, comparing the
original function, a diagnostic zero-return stub, an ascending-mask early exit and a
uniform-bounded traversal. The stub is never used by production rendering. Candidate
control-flow rewrites are evaluated before selecting a production change.

ANGLE now omits explicit overrides equal to the WGSL-declared defaults for alpha test,
sample coverage and terrain painting. The GLES program key hashes override-map iteration
order, so redundant keys can split equivalent programs into several cache entries.
Every effective override value is preserved and checked against the shader declarations.
Other backends retain their existing overrides. The ANGLE startup regression records
initialization duration and repeats the full normal set in a fresh process after saving
the program-binary cache. No fixed time improvement is claimed before those results.

### FXC isolated compiler result (16b56a3)

All five standalone probes passed with `RICH=0`, including the unmodified dirt
helper (about three seconds). The production renderer still overflows when
compiling the next `RICH=true, DIRT=true` material set. This rules out claiming
the mask traversal alone as the confirmed cause. The next probes keep the
production RICH default and compare dirt disabled, unmodified, stubbed and two
equivalent loop rewrites, each in an independent process. No production effects
are disabled by these probes.

### FXC RICH result (1332220)

Every RICH=true isolated case overflows, including dirt disabled and the zero-return
dirt stub. All corresponding RICH=false probes passed previously. Dirt traversal
and parallel compilation are therefore not necessary to trigger the crash. The
next isolated probes remove parallax, glass film, glass snow, PBR sampling and PBR
specular one at a time, plus a fragment-helper expansion, to identify the relevant
shader operation. These diagnostic removals never enter production.

### FXC helper-boundary result (e59566e)

Removing parallax, film, snow, PBR sampling or PBR specular individually still
overflows. Expanding the unchanged `shade_vanilla` body directly into `fs_main`
passes optimized FXC with RICH and DIRT enabled (25.19 seconds for the native
pipeline). This isolates a helper-call/lowering trigger, not a specific internal
FXC optimizer routine. The production candidate expands the classic fragment
entry points from their single maintained source, preserving all effects and
puddle output weights. GL/ANGLE and the other backends retain their shader forms.
Full-renderer FXC pixels and DXC parity must still pass before declaring this fixed.

### Current render/build validation (cdf7207)

Run 47679345474 produced the Windows x64 test artifact. WARP/DXC passed Vanilla,
Vanilla+ and Enhanced; decoded full-frame pixels are identical to the historical
vertex reference in all three modes. The affected control still fails its pixel
assertion. Optimized FXC reproduces the original helper overflow in an isolated
process and passes the expanded full-feature candidate (21.92 seconds). Its full
renderer advanced into Enhanced pipelines without overflow, then the old
300-second harness watchdog stopped it. This is not a completed FXC pixel pass.
Run 47681576026 confirmed that FXC kept compiling without a new stack overflow,
but WARP still had not finished the full specialization matrix when the 900-second
watchdog expired. Several Enhanced pipelines each took roughly 110--174 seconds.
Increasing the timeout again would not be useful evidence. The FXC/WARP renderer
readback therefore reuses the full-feature scene pipeline for equivalent slots,
as GL already does; this override exists only under `cfg(test)`. The companion
native FXC probes remain hard gates and still compile the full-feature, plain and
no-dirt sources separately. DXC continues to exercise the complete production
matrix and the affected pixel control remains intentionally failing.

### Completed full-renderer FXC result (4d5a27f)

Run 47685199765 completed the shared-rich FXC renderer probe in 727.11 seconds:
Vanilla and Vanilla+ passed, but Enhanced failed its red foreground assertion at
(24, 48), reading [0, 1, 1]. This is a real pixel failure, not a watchdog timeout
or another stack overflow. Fixed/DXC and restored/DXC still pass; affected/DXC
still reproduces its intended missing-foreground failure. The production FXC gate
remains mandatory and red until corrected.

The next controls isolate whether the Enhanced result depends on sharing rich
pipelines or the vertex source/compiler combination: shared-rich fixed/DXC must
pass, while restored/FXC records a historical reference with the same sharing.
No expectation of a passing historical FXC image is asserted before measurement.
The 900-second per-FXC watchdog is unchanged; the enclosing step allows time for
the two additional independent controls. No production shader is changed on the
basis of the new failure alone.

### Enhanced FXC controls (4dd866c)

Run 47694745333 confirms that shared-rich fixed/DXC passes all modes while both
fixed/FXC and restored-vertex/FXC fail the pixel assertion without timing out.
Restoring the old vertex source alone therefore does not resolve this FXC result.
These completed controls are replaced by the narrower `enhanced-direct` FXC probe:
only the struct-returning `enhanced_surface` body is expanded into `fs_enhanced`,
generated from the same source. The fixed FXC production gate still must pass.
Run 47700168993 completed the outer-helper probe: Enhanced/FXC still failed,
but the foreground changed from [0, 1, 1] to [255, 254, 230]. Expanding only
`enhanced_surface` is therefore insufficient. The next `enhanced-direct` fixture
also expands `shade_enhanced` and replaces its two output pointers with local
variables. Each of its six returns retains the original MRT packing. DXC must
validate and render this fixture too, and FXC records the targeted comparison.
No production shader change is selected until that diagnostic has pixel evidence.

The same run exposed a missing registry/documentation entry for the test-only
rich-sharing flag. Both are now added; this fixes the Windows/Linux workspace
flag-contract failures without changing the production pipeline matrix.

The Windows build and all ANGLE/WARP startup cases passed. Normal initialization
was 26.74 seconds initially and 27.35 seconds in a fresh repeated process; basic
initialization was 10.84 seconds. These synthetic CI timings are not a before/after
comparison and do not establish a speedup on the user's hardware. Repetition did
not show persistent-cache acceleration on WARP. R7 240 and GTX 1650 validation
remains pending. The shader expansion also passed local WGSL parsing/validation
through a prebuilt wgpu binding, without a local game build.
