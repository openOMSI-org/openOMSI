# Adaptive graphics Windows x64 test overlay

This package contains the real openOMSI game executable from the Adaptive Graphics Resources PR. It is an optimized test build (release optimizations; LTO disabled to reduce CI time), not a benchmark release. Native DX11 is not included. The build uses the existing wgpu renderer and the upstream wgpu-only architecture.

1. Copy your current Windows x64 openOMSI installation to a separate test folder. Keep its launcher, plugin host and optional upscaler libraries.
2. Extract this overlay into that test folder and replace files there. Keep the original installation intact.
3. Start the existing launcher in the test folder and select your original OMSI 2 installation, map and bus as usual. This overlay does not contain original OMSI assets and cannot replace a complete installation.
4. Test Vanilla and Vanilla+ with SSAO and rain reflections independently off/on. Test Enhanced, then Enhanced+ on a device that supports its ray tracing; unsupported RT is not a passed RT test. Test FSR/DLSS only on their supported backend/hardware with the existing optional libraries.
5. Compare the same parked bus/camera in dry daylight, rain and at night. Check vehicle/road reflections, mirrors, player headlights, cabin shadows, moving traffic/foliage and light/tile reassignment. Confirm the configured shadow resolution stays unchanged. Repeat after applying settings/rebuilding the renderer.

`BUILD-COMMIT.txt` identifies the executable. `adaptive-graphics-upstream.patch` contains the renderer changes, tests and documentation against upstream 4ae0ac6c, excluding fork-only CI changes. Review/apply it on a matching clean base; do not apply it on top of this PR. No merge or upstream publication is performed by this workflow.

The CI also renders/readbacks synthetic D3D12 WARP frames across classic/Enhanced rebuilds and FSR1, and publishes validation PNGs separately. WARP proves functional execution only. It does not establish physical GPU performance, actual OMSI map/mod compatibility, DLSS or native DX11 functionality. Report the mode/backend, selected settings, map/bus and logs with any issue. No performance gain is claimed before physical testing.
