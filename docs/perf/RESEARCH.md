# Rendering and engine performance: code research

Scope: a read of the code, not a measurement. No benchmarks, GPU captures or timing runs
were made for this document (the user asked for none). Costs below are worked out from
texture sizes, pass structure and shader code; "expected effect" is an estimate, not a
measured number. The starting point given: on an Apple M4 the window's frame is GPU-bound,
about 0.5 ms of CPU recording against about 6.2 ms of GPU work.

Paths are relative to `crates/`. Line numbers are those of `main` at 9fbd4db.

## Summary

The CPU side of the renderer is in better shape than the task description assumed: the draw
lists are built on the worker pool, instance data is uploaded by dirty ranges, render
bundles are reused between frames, culling has block bounds, streaming is time-boxed and
textures are compressed on workers. With 0.5 ms of CPU recording there is little to win on
the CPU per frame; the CPU waits because the GPU is the bottleneck (the app waits in
`acquire`/present, see `docs/fsr1-experiment.md`).

The largest avoidable GPU cost found is memory traffic of the shadow maps: every frame the
whole sun shadow atlas is loaded and stored to redraw a small part of it, and at night the
whole far map with the lamp tiles under it is loaded and stored to redraw a single lamp
tile. On a tile-based GPU (every Apple GPU, phones) load and store actions move the whole
attachment through memory regardless of the viewport. The shadow code also has bias and
cascade-transition problems that explain the visible shadow artefacts.

## Findings

Severity: H high, M medium, L low. Risk is the risk of the fix.

### 1. [H] The sun shadow atlas is loaded and stored whole every frame

- `omsi-render/src/pipelines/shadows.rs:64`: the near shadow map is one `Depth32Float`
  texture `2S x S` (S = shadow size): near cascade in the left half, close cascade in the
  right half.
- `omsi-render/src/passes/shadow.rs:219-282`: cascade 0 is a render pass on that texture
  every frame (the close cascade is redrawn every frame). On frames that keep the near
  cascade (every other frame, `ShadowPhase::near_due`) the pass uses `LoadOp::Load` for the
  whole atlas; on the other frames `Clear`. Both store the whole atlas.
- Why it is slow: wgpu-hal's Metal backend does not set a render area
  (`renderTargetWidth/Height`), so load and store actions cover the whole attachment, not
  the viewport. Bytes per frame:
  - S = 2048: atlas 32 MB. Keep frames: 32 MB load + 32 MB store. Redraw frames: 32 MB store.
  - S = 4096: atlas 128 MB. Keep frames: 256 MB of traffic, redraw frames 128 MB.
  The close cascade, the only part that changes on a keep frame, is at most 2048^2 = 16 MB.
  At 100-120 GB/s (M4) 256 MB is about 2-2.5 ms of pure bandwidth, competing with the main
  pass for the same memory.
- Fix: a depth texture array. Layer 0 near cascade (S x S), layer 1 close cascade (drawn
  into its top-left `min(S, 2048)` square), each a render pass of its own on its own layer
  view. The near layer is touched only on the frames that redraw it; the close layer is
  cleared (not loaded) and stored every frame. Same binding slot (5), so the texture-unit
  budget of the GL path (16 units) is unchanged.
- Expected effect: S = 2048: 64 MB -> 16 MB per keep frame; S = 4096: 256 MB -> 64 MB.
- Risk: medium. Every shader that reads `t_shadow` changes (scene, enhanced, fog lamps), and
  the GLES 3.0 path rewrites the gathers into single compares (`shaders/sources.rs:56`).

### 2. [H] At night the whole far map is loaded and stored to redraw one lamp tile

- `omsi-render/src/lighting/lights.rs:288-368`: the lamp shadow tiles lie under the far
  cascade in the same texture (`S x (S + rows * tile)`, 1.875 S high with all 56 tiles).
- `omsi-render/src/passes/shadow.rs:371-383`: the lamp pass loads and stores that whole
  texture when any tile changed. Tiles of moving vehicles' headlamps (`lamp_item_hash`
  includes the instance transform) and of trees in wind (`FOLIAGE_TILE_PERIOD`) change
  continuously, so while driving at night this happens nearly every frame: 2 x 30 MB at
  S = 2048, 2 x 126 MB at S = 4096.
- `omsi-render/src/passes/shadow.rs:231-246`: the far cascade's own redraw (every 4th frame)
  loads the whole texture as well whenever lamp tiles are kept, only to keep the tiles.
- Fix: move the lamp tiles into layer 2 of the array of finding 1. The far map becomes a plain
  `S x S` texture that its pass clears; the lamp pass loads and stores only the lamp layer.
- Expected effect: lamp pass traffic about halved; far-cascade redraws lose their load.
- Risk: medium (shaders `shaders/enhanced/02_lamps.wgsl:60-90,150-163`, `beam_shadow.wgsl`).

### 3. [M, bug] Rain and snow read the far shadow map at the wrong place

- `omsi-render/src/precip_common.wgsl:147` samples `t_shadow_far` with the cascade's 0..1 uv
  over the whole texture. With the lamp tiles under the far map (Enhanced) the cascade
  occupies only the top `S / (S + rows * tile)` of it (0.53 with all tiles), so drops and
  flakes took the sun's visibility from a squashed, wrong part of the map and the lamp tiles.
- Fixed by finding 2 (the far texture is the cascade alone again).

### 4. [M, artefact] Double depth bias: hardware slope bias on top of receiver-plane bias

- `omsi-render/src/pipelines/shadows.rs:123-128`: every shadow pipeline has
  `slope_scale: 3.0`. On top of that the lookup has a normal offset
  (`shadow_push_near/far/close`), a constant bias in metres and a receiver-plane slope
  (`shaders/scene/05_sun_shadow.wgsl:17-35`) - the receiver plane is the part that replaced
  the large constant bias against acne (comment at the top of that file).
- Why it shows: the slope bias moves a caster's depth away from the sun by
  `3 x texel x cot(sun elevation)` for horizontal faces. Sun at 30 degrees: about 0.7 m in
  the near cascade at S = 2048, 0.35 m at 4096, and 3.5 m in the far cascade (0.68 m texels).
  A car roof 1.4 m over the road is 2.8 m from the road along the ray at that sun height, so
  in the far cascade the roof stops casting; in the near cascade shadows start detached from
  the base of walls, kerbs and wheels (peter-panning), and how much changes with the sun's
  height.
- Fix: for the sun cascades keep a small slope bias (1.0) and let the receiver plane do its
  job; the lamp tiles (perspective, read without a receiver plane) keep theirs.
- Risk: medium. Acne must be checked visually on the offscreen frame (ground, bus roof, low
  sun). The constants are in one place, easy to tune.

### 5. [M, artefact] Vanilla: hard seam between the near and far cascades

- `omsi-render/src/shaders/scene/05_sun_shadow.wgsl:176-201`: `sun_shadow` (classic and
  Vanilla+ pictures) uses the near cascade inside 0.48 of its box and switches straight to
  the far one outside. The far map has 5x the texel size and other biases, so the shadow
  changes abruptly along a square around the camera, and the square moves with the camera.
- The Enhanced path already blends by radial distance (`enhanced/01_brdf_shadow.wgsl:193-224`).
- Fix: the same radial blend in `sun_shadow`.
- Risk: low.

### 6. [M, artefact, trade-off] Shadows of moving objects lag in the kept cascades

- `omsi-render/src/passes/shadow_plan.rs:136-161`: the near cascade (to 140 m) is redrawn
  every other frame, the far one every 4th. Static shadows are fine (the light matrix is kept
  with the map), but a car driving 32-140 m from the camera has its shadow drawn where it was
  one frame earlier, every other frame: at 50 km/h and 60 fps that is 23 cm, so the shadow
  steps relative to the car.
- Fix (596a79f): the moving casters - vehicle parts and posed meshes (people) - are left
  out of the near map and drawn every frame into a layer of their own (`MOVING_LAYER`) with
  the near cascade's current matrix. The shaders multiply the two layers' compares texel by
  texel under the same tent filter, and read the second layer only while it holds something
  (`camera.shadow.x` = 2). Redrawing the whole near cascade every frame was the rejected
  alternative: it would double the costliest shadow pass for a few cheap meshes.
- Cost: one more S x S depth layer of memory; a clear and store of it per frame while a
  moving caster is in the near box; four more gathers per pixel in the near range.
- Left: the far cascade (beyond about 130 m, every 4th frame) still lags; a car there covers
  a few of its 0.7 m texels.

### 7. [L, quality] The near cascade is centred on the camera

- `omsi-render/src/passes/shadow_plan.rs:36-51`: the 280 m box is centred on the camera, so
  half of its texels cover what is behind the camera. Shifting the centre forward along the
  view (snapped to texels as now) would roughly double the useful resolution, but the box
  would then move as the camera turns, forcing near-cascade redraws while turning. Left for
  later; needs a decision on the redraw policy of finding 6 first.

### 8. [L, CPU] Skinned meshes are copied twice per update

- `omsi-render/src/resources/meshes.rs:491-523`: `update_mesh` builds a `Vec<Vertex>`, then
  copies it again into a new `Vec<u8>` for the pending list, every update of every skinned
  mesh (passengers, pedestrians, bellows). Cheap fix: build the bytes once, reuse the pending
  entry's allocation.
- The skinning itself runs on the CPU (`omsi-app/src/view_sync/people.rs:990-1050`, already
  spread over the pool) and is uploaded with one `write_buffer` per mesh. Real GPU skinning
  would need a bone buffer and a skinned vertex path in every scene pipeline - a separate
  project.

### 9. [L, GPU] Mesh index order is not optimised for the vertex cache

- No vertex-cache / overdraw reordering of index buffers anywhere
  (`omsi-o3d`, `omsi-geometry`, `omsi-render/src/resources/meshes.rs`). OMSI models come from
  many exporters; an unoptimised order re-runs the vertex shader for shared vertices. On
  Apple's GPUs the effect is smaller than on desktop GPUs. Candidate for a later stage
  (a Forsyth-style reorder at load time, per material range, on the loader threads).
- Not done blind: the triangle order inside a range is visible. A blended range (glass,
  dirt, text layers) composites in that order, and coplanar triangles of one range resolve
  by it under the `GreaterEqual` test, as Omsi.exe's LESSEQUAL draws them; some code also
  addresses triangles by index (`omsi-geometry/src/damage.rs`, pane UVs). A reorder has to
  be limited to opaque ranges, known only once `model.cfg` has set the alpha modes, and
  checked on content.

## Checked and found reasonable

These were read with the same questions and need no change now:

- Draw list and batching (`passes/batch.rs`, `frame_plan.rs:63-145`): sorted by one packed
  key, instanced by (pipeline, look, mesh, range), material bind groups shared between
  identical looks, built on the worker pool.
- Render bundles of the main pass are kept between frames per chunk (`passes/batch.rs:1023-1150`).
- Instance upload (`scene/upload.rs`): dirty list, range coalescing, buffers grown with room;
  the render origin move rewrites only translations.
- Culling (`passes/cull.rs`, `scene/instances.rs:588-710`): block bounding boxes, rebuilt
  incrementally; shadow caster gathering uses the same blocks.
- Mesh storage: shared vertex/index pages (`resources/meshes.rs:569-600`), so most batches do
  not rebind vertex buffers.
- Textures: DDS kept compressed, loose pictures compressed to BC on workers, GPU mip
  generation, budget and residency (`docs/ADAPTIVE_TEXTURE_RESIDENCY.md`).
- Main pass: the MSAA depth prefill is inside the main pass (no store/load of the MSAA depth),
  Apple's hidden-surface removal is relied on for plain opaque draws.
- Lamp shadow tiles are only redrawn when what they hold changes (`passes/shadow.rs:36-60`).
- Streaming: time-boxed (`omsi-app/src/app.rs:1443-1500`, 6 ms), textures upgraded with a
  2 ms budget.
- CPU-GPU sync: no `poll(Wait)` in the frame path apart from the debug switch
  `OMSI_PROFILE_GPU` and the hidden-window path; frame latency 2.

## Not covered in depth

The cost of the individual enhanced post passes, clouds, puddle reflections and ray-traced
features was not analysed shader by shader. Without a GPU capture it is not possible to say
which of them dominates the 6.2 ms; this is the natural next step once measurements are
allowed again (`OMSI_GPU_TIMERS` already reports per-pass GPU time).
