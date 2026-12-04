# Mirror occlusion culling (experimental)

This draft tracks implementation; no runtime optimization is enabled yet.

## Integration

- Preserve `mirror_in_view`, `mirror_draw_plan` and `mirror_turn_plan` in `crates/omsi-app/src/camera_util.rs`. Filter direct-view roots only; dependencies must still be drawn.
- Identify actual mirror-sampling surfaces, not reflection camera positions. Aggregate visibility across all surfaces sharing a texture. Unknown geometry, transparent materials and unsupported query paths fail open.
- Investigate wgpu occlusion queries against the main view's opaque depth, with conservative proxy geometry or actual mirror meshes. Use asynchronous bounded readback, never wait for the GPU on the render thread. Results are delayed and must not be treated as current-frame proof.
- Invalidate stale results on camera/projection changes, vehicle or mirror changes, scene changes and resize; periodically refresh hidden mirrors and prioritize newly visible mirrors. Preserve fixed cameras, HUD panels, indirect reflection dependencies and existing VR/triple-screen behavior until all relevant views can be tested.
- Keep existing refresh budgets and texture lifetime. No new settings or backend requirements.

## Validation

Test visible, partially visible, fully hidden, unknown, newly visible, shared-texture and indirect mirrors; fixed cameras, HUD, articulated buses, VR and triple-screen. Test unsupported backends and delayed readback. Compare mirror pictures, GPU frame time and CPU frame time on identical routes and camera poses. Do not claim gains without measurements.
