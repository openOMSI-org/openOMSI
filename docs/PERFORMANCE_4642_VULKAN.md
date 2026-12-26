# #4642 renderer performance: Vulkan regression review and A/B plan

This file records what changed, what is suspected, what was tested and what is still
open. Historical benchmark numbers are hints only. Nothing here replaces a measurement on a
physical GPU: compiling, software rendering (lavapipe/llvmpipe) and instruction counts are
not GPU validation.

## Builds and wgpu pins

| Build | Commit | wgpu fork pin |
|---|---|---|
| main (reference) | ef2e67e99 | 2c7697d |
| #4642 as benchmarked earlier | a180311a3 | ac0b96f |
| #4642 head before this review | 756a0bea2 | abe0f879 |
| #4642 with this review | _this branch_ | _pending: wgpu-openomsi #30 merge commit_ |

`Cargo.toml` and `Cargo.lock` must name the same wgpu revision. Update the pin only after
wgpu-openomsi #30 has finished validation and is merged.

### Separate builds

Each change is measured on its own before they are combined. Build all four from the same
#4642 base, with the same toolchain and release profile:

| Build | How | What it isolates |
|---|---|---|
| A | 756a0bea2 | the #4642 head as reviewed (wgpu abe0f87) |
| B | 756a0bea2 plus only the wgpu pin commit of this branch (`git cherry-pick`) | wgpu-openomsi #30 |
| C | ffa71be60 (mirror key change, wgpu abe0f87) | the mirror key change |
| D | this branch's head (both) | the combination |

The pin commit comes last on this branch so that C stays a plain commit of the branch.

## wgpu-openomsi #30 (Vulkan upload path)

- Staging buffers are pooled by size class (Vulkan and DX12 only) and released after 256
  idle submissions or over a 64 MiB budget, instead of a create/destroy per `write_buffer`
  and `write_texture`. This removes the gpu-allocator block churn seen when streaming
  textures (54 memory blocks allocated and freed over 400 frames on abe0f87, 6 with #30,
  all during warm-up; 3 on 2c7697d).
- Vulkan: no MAP_WRITE -> COPY_SRC barrier for staging buffers (`vkQueueSubmit` already
  makes host writes visible), and the first-write barriers of uploads are hoisted into one
  barrier batch at the start of the pending-writes command buffer.
- The Synchronization2 port (#28) is reverted. Its per-barrier stage masks exposed that
  wgpu-core depends on Sync1's union of stages across one call. The Khronos sync validation
  reported about 1700 WRITE_AFTER_WRITE hazards per test run with it; the revert gives the
  same 2 as 2c7697d.

Evidence collected so far (software only):

| Measurement | 2c7697d | abe0f87 | #30 |
|---|---|---|---|
| CPU instructions per frame, default frame (M) | 13.27 | 13.03 | 11.94 |
| CPU instructions per frame, upload-heavy (M) | 12.12 | 11.74 | 9.32 |
| wgpu test suite on lavapipe | 886/892 | - | 886/892 (same 6 environment failures) |

openOMSI main and #4642 both build with #30; omsi-render and omsi-ui unit tests pass on main.
The #4642 GPU tests (`--ignored`) run one per process on lavapipe for both pins; see
"Tests" below.

## Renderer changes in #4642 and their suspects

1. **Mirror occlusion queries (new, not on main).** Every frame in the cab with mirrors,
   `context_key` hashed every material uniform and texture generation of the scene with
   SipHash, up to three times per frame (collect, plan, resolve). Measured on a desktop CPU
   in isolation: 0.28 ms per hash at 2 000 materials, 1.4 ms at 10 000, 5.1 ms at 30 000. While
   driving, the camera moves every frame, so no query is ever issued and that work is pure
   overhead. When queries do record, the main pass also stores its multisampled depth
   instead of discarding it (`depth_store`), which costs memory bandwidth on DDR3 cards
   such as the R7 240.
   - Change on this branch: the key is split into a cheap view key (camera, viewport,
     scene revisions, requested mirrors) and the material/texture content hash. The content
     is only hashed when the view has stayed the same, or when a ready result was submitted
     for the same view. A result is still accepted only for an identical full key, as
     before. Nor is it hashed while a readback is in flight, when no query can be recorded.
     The one difference is timing: queries start one frame later after the camera stops.
     While driving this removes all content hashes. With a still camera (the renderer suite's
     scripted input does not drive) it leaves about one hash every second frame, against
     two or three every frame before.
   - A/B: the runner's `no-queries` case (`OMSI_NO_MIRROR_OCCLUSION=1`), and builds A
     against C.
   - When it applies: only with mirrors on (`mirror_size` not 0), with the camera in the
     cab or within 12 m of the bus, a vehicle with reflection cameras that are not fixed
     and not shown as HUD panels, no VR or triple screens, no temporal upscaling, and the
     Vulkan, DX12 or Metal backend. With mirrors off nothing is hashed: `active` is false
     and both functions return before the key. **So this change cannot explain an earlier
     regression measured with mirrors off, or outside the cab.** Check the mirror settings
     in the earlier reports (the runner records them) before you attribute anything to it.
2. **Scene shader specialisation** (`09_vanilla.wgsl`, `enhanced/*`): texture samples and
   lighting moved into material-uniform branches; `CLASSIC_PBR_ENABLED` is replaced in the
   text for fixed Vanilla sessions; `OPAQUE_SCENE` is an override for opaque pipelines.
   The branches depend on uniforms, so they do not diverge within a wave. Whether they raise
   register pressure on GCN (fewer waves in flight) is not measured yet. The plan is to
   compile the modules for RADV/Oland (`RADV_DEBUG=shaderstats`) and compare VGPRs, SGPRs,
   spills and code size against main.
3. **Varyings** (`03_vertex.wgsl`, `sources.rs`): the Classic packed interface is already
   reverted to the original on Vulkan (`classic_unpacked_varyings`). The Enhanced packing
   is kept. DX12 keeps its own vertex entry points (geometry corruption fixes); do not
   change them without a DX12 test on a physical GPU.
4. **Submission**: depth planning was split out (`batch/depth_plan.rs`, `batch/order.rs`).
   The main pass is no longer split on GL. The SSAO uniform is only written when SSAO runs.
   The section timers are off unless `OMSI_GPU_TIMERS` and `OMSI_GPU_TIMERS_SECTIONS` are
   set. Front-to-back opaque ordering is opt-in. Nothing here is a suspect yet; draw and
   triangle counts are not in profile schema 1.
5. **Texture updates and mirror proofs** (`invalidate_texture_visibility`, new in #4642).
   Once a mirror query has run, every `update_texture`, `update_texture_rect`,
   `update_texture_mips`, `refresh_texture`, `clear_texture` and `render_to_texture` scans
   every material (`uses_texture`). `render_to_texture` of a requested mirror first scans
   them again (`opaque_mirror_texture`). One scan measured in isolation: 5 us at 2 000
   materials, 30 us at 10 000, 240 us at 30 000 (out of cache). So a bus with a dozen dynamic
   textures (displays, clocks, ticket machine) and four mirrors updated each frame costs
   about 0.1 ms at 2 000 materials and 2-4 ms at 30 000. How many textures a real bus
   updates per frame has not been counted yet.
   There is also an effectiveness problem. Each such update bumps `visibility_revision`
   when any material uses the texture. A display that changes every frame therefore makes
   every result stale. With such a bus the queries may never save a mirror, while still
   costing their scans. Not changed on this branch; the `no-queries` case measures all of
   it together.

## Tests

| Test | Result |
|---|---|
| wgpu suite on lavapipe, #30 vs 2c7697d | same 886/892 pass, same 6 environment failures |
| Khronos sync validation, #30 | 2 errors, same as 2c7697d (abe0f87: ~1767) |
| openOMSI main with #30: build, omsi-render + omsi-ui unit tests | pass, 0 validation errors |
| #4642 with #30: full build | pass |
| #4642 GPU tests (`--ignored`) on lavapipe, #30 vs abe0f87 | in progress |
| wgpu suite on the GL backend (llvmpipe EGL), #30 vs 2c7697d | in progress |
| Mirror results in flight vs material, texture, geometry and camera changes (`mirror_proofs_in_flight_reject_scene_and_camera_changes`) | written; to run on A and C |
| Metal type-check (aarch64-apple-darwin) | pass |
| DX12 type-check (x86_64-pc-windows-msvc) | pass |
| Physical GPU (R7 240, Vulkan) | not run yet: see the plan below |

### The two remaining sync validation errors (wgpu)

Both come from wgpu's own `water` example, on 2c7697d as well as with #30: one
`SYNC-HAZARD-WRITE-AFTER-READ` at `vkCmdEndRenderPass` and one `SYNC-HAZARD-WRITE-AFTER-WRITE`
at `vkQueueSubmit`, both for its depth buffer. The example samples the depth texture in the
pass that also has it as a read-only depth attachment, and the Vulkan backend still records
`storeOp = STORE` for it. This is upstream gfx-rs/wgpu#5231. The test already expects it to
fail, but it matches a message that validation layer 1.3.275 no longer prints. openOMSI has
one read-only depth attachment (the ground albedo pass), and that pass does not sample the
depth, so the game does not hit this. The fix would be `storeOp = NONE` for read-only depth
(`VK_KHR_load_store_op_none`). That is a separate change, not part of #30.

## Shader statistics (RADV, Oland)

Planned: compile main's and #4642's scene modules (Vanilla, Vanilla+, Enhanced; opaque,
alpha-tested and depth variants) for RADV with `RADV_FORCE_FAMILY=oland` and
`RADV_DEBUG=shaderstats`. Compare VGPRs, SGPRs, spills, estimated occupancy (waves per SIMD
from the VGPR count) and instruction count. RADV/ACO is not the Windows AMD driver: these
numbers show which shaders got heavier, not how much the R7 240 slows down on Windows.

## A/B plan for the R7 240 (4 GB)

Same OMSI 2 install, driver, resolution and settings for every case. Run each scenario for
120 measured seconds (`scripts/bench-review-120s.py`, see `performance-review-120s.md`), with
two runs and reversed case order:

1. `--suite renderer --backend vulkan --graphics vanilla`, then `vanilla_plus`, then
   `enhanced`: main against #4642 with this branch. This is the headline number.
2. In the same suite, compare the `optimized` case with `no-queries`. It isolates the mirror
   occlusion cost, in the cab with mirrors on.
3. Builds A against B, A against C, and A against D (see "Separate builds"), Vulkan,
   Enhanced, in the cab with mirrors on. These isolate wgpu-openomsi #30 and the mirror key
   change.
4. DX12: steps 1 and 3 with `--backend dx12`. #30 changes DX12 less than Vulkan: it pools
   staging buffers and batches their barriers into one call, and it keeps every other
   barrier where it was. Also check for the geometry corruption that earlier DX12 changes
   caused (`DX12_REGRESSION_AB.md`): take matching screenshots of the bus, the terrain and
   the scenery.
5. OpenGL (ANGLE on D3D11 on Windows, native GL elsewhere): step 1 with `--backend gl`.
   #30 changes nothing on GL beyond wgpu-core's shared code: no staging pool, barriers as
   before. Mirror queries do not run on GL. Treat this as a regression check, `--runs 1`
   first.

Record the average FPS and p99 against main, and the profile's CPU frame time against its
GPU time. If the GPU time dominates, the CPU-side changes (wgpu uploads, mirror hashing)
cannot show their gain, and the shader register pressure (item 2) is the next suspect.

## Results

No physical GPU results yet.
