# DX12 scene regression: diagnostic status

The fallback in `96a3852bc` is temporary and is **not a confirmed fix**. No hardware
rendering result is implied by WGSL validation, HLSL generation or pipeline creation.

## Review of the candidate

The candidate changes scene shader selection only for DX12, retaining the same vertex
buffer (32-byte stride, position/normal/UV), instance draw-list indirection, model buffer,
material/camera bind groups and depth format/comparison. Its twelve vertex locations
match the classic/enhanced fragment input aliases, including flat instance parameters.
The main and depth vertices use the same `scene_clip` function and invariant position.
The backend name suffix matches the name assembled in `gpu/open.rs`.

It reverts several independent changes together, so it cannot identify the culprit:

- `c9b96bb39`: packed classic interpolators;
- `b2dd71f6d` / `077185b13`: enhanced vertex specialization/reduced interpolators;
- `6910d9662`: hidden-instance early return in main and depth vertices;
- conditional lighting/environment/wiper work and shared vertex helpers.

The remaining shadow UV-only interface and non-vertex optimizations are not rolled back.
A passing candidate still would not establish which of the reverted changes mattered.

## One build, controlled shader A/Bs

Download the Windows artifact for the tested head and the `dx12-shader-ab` artifact from
its Release run. Alternatively generate directories from this checkout:

```powershell
python scripts/dx12-shader-ab.py --output target/dx12-ab
$env:OMSI_SHADER_HOT = (Resolve-Path target/dx12-ab/candidate).Path
# Launch the game normally, using DX12. Fully exit before changing variants.
```

Keep the same executable, compiler/DLLs, driver, settings, map, vehicle, camera and weather.
Record the adapter/backend, build SHA and the active variant with each screenshot/log.
Start with candidate versus affected. Then use the isolating comparisons:

| Variant | Inter-stage interface | Visibility | Other vertex work |
| --- | --- | --- | --- |
| candidate | restored twelve locations | late | restored candidate |
| affected | packed classic/reduced enhanced | early | optimized |
| packed-direct | packed classic/reduced enhanced | early | optimized, helper body inlined |
| packed-late | packed classic/reduced enhanced | late | optimized |
| unpacked | twelve locations | early | optimized |
| unpacked-late | twelve locations | late | optimized |

`affected` versus `unpacked` changes only the inter-stage ABI and its pack/unpack helpers.
`affected` versus `packed-direct` inlines only the shared vertex helper, testing
precise-position propagation across helper returns without changing the varying ABI.
`affected` versus `packed-late` changes only the two visibility early returns.
`unpacked` versus `unpacked-late` repeats the visibility test with the original ABI.
`candidate` versus `unpacked-late` tests the remaining shared/conditional vertex work.
These are diagnostic hypotheses, not claims that any variant is safe on real hardware.
The script marks the source to avoid the candidate's exact-text substitution swallowing
an affected-source override. It fails if the expected source fragments no longer match.

Test Vanilla, Vanilla+ and Enhanced on the same affected map, including distant terrain,
objects, overlapping surfaces and camera movement. Compare with a separate main build as
an external visual reference; do not exchange shader directories between different builds.
For a failed pair, retain screenshots/logs privately and isolate the remaining difference
before choosing a production change. A synthetic WARP pass does not clear an AMD/NVIDIA
driver-specific failure or prove performance parity.

Remove the override after testing:

```powershell
Remove-Item Env:OMSI_SHADER_HOT -ErrorAction SilentlyContinue
```

## CI evidence

Normal workspace tests now translate both scene paths to HLSL SM5.1/SM6.0/SM6.8 for every entry
point, in addition to the existing WGSL/uniform/SPIR-V validation. The Windows job also
explicitly runs optimized FXC pipeline creation and production-renderer WARP pixel tests
for all six variants with both FXC and DXC, each in a fresh process. Pixel assertions exercise indexed meshes,
instance indirection/batching, translations, textures and overlapping depth in all three
modes. PNGs are uploaded even when an assertion fails. These scenes do not cover a full
OMSI terrain/map, all materials, MSAA or hardware-specific behavior. Failed diagnostic
variants must be investigated; the candidate is not declared fixed based on CI alone.
