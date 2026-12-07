# Performance plan

Order of the fixes from `RESEARCH.md`, largest expected gain first. Each step is one local
commit with its reasoning in the message. Graphics changes are checked by eye on the
offscreen frame (Grundorf, MAN EN92, 12:00, `--enhanced`, and a vanilla run), not by
benchmarks.

## Stage 1: shadow map memory traffic (findings 1, 2, 3)

1. Sun shadow maps as one depth texture array (`t_shadow`, binding 5):
   layer 0 near cascade, layer 1 close cascade, layer 2 the lamp tiles (Enhanced only; layer 3
   since stage 4).
   The far cascade stays its own `S x S` texture (`t_shadow_far`, binding 7).
   - Passes: near layer cleared and drawn only on its redraw frames; close layer cleared and
     drawn every frame; far texture cleared on its redraw frames (no load); lamp pass loads
     and stores the lamp layer only.
   - Shaders: layer index instead of atlas offsets in `05_sun_shadow.wgsl`,
     `enhanced/01_brdf_shadow.wgsl`, `enhanced/02_lamps.wgsl`, `fog_lamps.wgsl`,
     `beam_shadow.wgsl`; the GLES 3.0 gather rewrite in `shaders/sources.rs` follows.
   - `LampAtlas` lays its tiles out in a layer of S x S.
   - Same number of bindings and textures: the GL path's 16-unit budget is unchanged.
   - Fixes the precipitation's far-map lookup as a side effect.

## Stage 2: shadow artefacts (findings 4, 5)

2. Sun cascade pipelines: slope-scaled bias 3.0 -> 1.0 (lamp tiles unchanged). Check acne on
   the road, the bus roof and walls; tune `SHADOW_BIAS_*` if needed.
3. Vanilla `sun_shadow`: radial near/far blend as in the Enhanced path (no seam square).

## Stage 3: small CPU items (finding 8)

4. `update_mesh`: one byte buffer per update, reusing the pending entry's allocation.

## Stage 4: moving casters (finding 6)

5. Vehicles and people out of the near map, into a layer of the array drawn every frame with
   the near matrix (`MOVING_LAYER` 2, lamp tiles move to layer 3); the near lookups multiply
   both layers' compares under the same tent while the layer holds something.

## Later, needs a decision or measurements

- Near cascade shifted forward along the view (finding 7): now possible, since the moving
  casters no longer depend on the near cascade's redraw policy (finding 6 is done), but the
  box would move as the camera turns and force near redraws while turning.
- Vertex-cache reordering of index buffers at load time (finding 9).
- Per-pass GPU cost of the Enhanced post chain, clouds, puddles and ray tracing, with
  `OMSI_GPU_TIMERS` once measurements are allowed.
- GPU skinning.

## Constraints kept

- Bound level (GL/GLES, DX12/Vulkan, Metal 2) keeps working: no new bindings, texture arrays
  are core in GLES 3.0.
- No visual feature removed; the debug overlays and tool UI are not touched (another session
  works on them).

## Status

- Stage 1: 84c1ec1. Stage 2: 92c6086 (bias), 55cfba2 (vanilla seam). Stage 3: b844e9f.
  Stage 4: 596a79f.
- None of it has been built or run yet: the data volume had about 3-4 GB free, below the
  6 GB the shared build script needs. Before anything else: `cargo check -p omsi-render`,
  `cargo test -p omsi-render` (shader parsing, atlas tests), then offscreen frames with
  `--enhanced` and without, at noon and with a low sun, and at night for the lamp tiles. For
  stage 4: a frame with traffic 40-130 m away (the car's shadow under the car, no ghost at its
  previous place, same softness as a house's shadow).
