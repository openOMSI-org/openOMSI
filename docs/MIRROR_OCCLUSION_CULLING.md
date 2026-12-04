# Mirror occlusion culling

The desktop mirror scheduler now filters direct-view roots with bounded, asynchronous GPU occlusion queries. The main view's actual mirror meshes are queried against its completed depth buffer, with no colour/depth writes and no fragment discard. All queried surfaces using one texture must have zero samples. The existing frustum checks, refresh budgets and dependency ordering remain in place.

Fixed cameras, HUD panels (including every-frame panels), forced `Only` updates and indirect mirror dependencies retain their existing behavior. VR, triple screens, OpenGL/ANGLE, Noop and temporal/spatial upscaling currently use the original scheduler. Unsupported/unknown or biased materials, non-diffuse mirror texture uses, overlays and late rain-film draws cannot supply a hidden proof. Visible wind-deformed foliage also disables proof generation because its depth changes without CPU transforms.

Two matching main-view contexts are required before issuing queries, avoiding useless GPU queries during continuous motion. Queries, the two small readback buffers and the depth-only pipeline are created lazily; at most 64 draws and one readback are in flight. Results are accepted only for an identical scene revision, resource/material identities, camera/projection and viewport, within two frames and 100 ms. Every eighth frame forces a normal mirror refresh. Pending instance changes, moving/skinned geometry, changed texture coverage, replaced resources, resize and rebuilt renderers invalidate results. Failed, unavailable or stale results render normally. Native backends may spend CPU/GPU work on a query that produces no saving; no performance gain has been measured.

This conservative first implementation benefits stable views only. Driving, active scene changes and complex content may keep the original update frequency. The renderer never waits for query completion in gameplay. Callers changing public instance fields or GPU handles directly must call `Scene::invalidate_mirror_visibility()`; renderer-managed mutations track this automatically. `Renderer::mirror_visibility_counts()` reports geometry query and direct-root skip counts.

## Tests

- Standard workspace tests cover delayed/stale results, duplicate/shared IDs, fixed/HUD roots and indirect dependencies.
- The existing Release workflow's Windows test job runs `cargo test --locked -p omsi-render --test mirror_visibility -- --ignored --nocapture --test-threads=1` on native D3D12 WARP. It checks real geometry, query resolve/readback, complete/partial occlusion, shared-texture surfaces, camera/instance changes, disabled/unknown paths and unchanged output pixels. A fallback backend does not count as success.
- The normal Release artifact `windows-x64` contains the game and launchers. Extract into a new folder, select the original OMSI 2 folder, map and bus. Compare mirrors from the same camera while stationary, then turn/move the camera and drive. Try interior/door mirrors, articulated buses, camera screens, Ctrl+M panels, every-frame and budgeted refresh, resize, VR/triple screens and ANGLE. Report the actual backend/mode and logs. No original OMSI assets are included.

Physical map/mod compatibility, visual comparisons and performance measurements remain pending. WARP validates functionality, not GPU performance. No merge is performed by this work.
