# Adaptive graphics — complete Windows x64 distribution

This is the normal portable openOMSI Windows x64 distribution, built with the official `scripts/build-windows.cmd` and the project's unmodified release profile. It contains the game, desktop launcher, launcher helper, 32-bit plugin host and the normal runtime libraries (including ANGLE, DXC and the permitted AMD FidelityFX SDK libraries). Native DX11 is not included.

1. Extract the ZIP into a new folder. This package does not require another openOMSI installation.
2. Double-click `openomsi.exe` to open the desktop launcher, or start `openomsi-launcher-app.exe` directly. Select your original OMSI 2 installation, map and bus. Original OMSI assets and a valid installation are still required; they are not included.
3. Test Vanilla and Vanilla+ with SSAO and rain reflections independently off/on. Test Enhanced, then Enhanced with Real-Time Ray Tracing on hardware that supports it. Unsupported RT is not a passed RT test. Test FSR/DLSS on supported backend/hardware using the existing optional DLSS download path.
4. Compare the same map/bus/camera in daylight, rain and at night. Check reflections, mirrors, headlights, cabin shadows, moving traffic/foliage and tile reassignment. Confirm the selected shadow resolution stays unchanged. Repeat after applying settings/rebuilding the renderer.

Builds now use the standard `Release` workflow and its normal platform artifacts (`windows-x64` for Windows x64). The additional adaptive-graphics workflow has been removed. Identify the tested source commit from the workflow run and the PR version shown by the launcher.

Previous dedicated CI checkpoints validated real D3D12 WARP frames/readback across classic/Enhanced rebuilds and FSR1. The normal CI does not run that ignored GPU test automatically. WARP is functional validation, not a physical GPU benchmark. Real map/mod compatibility, DLSS, hardware RT and performance gains remain for physical testing. Report the exact backend, mode/settings, map/bus and logs with any issue.
