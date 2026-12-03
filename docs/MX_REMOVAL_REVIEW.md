# Proceeding with wgpu while mX matures

Draft upstream PR: https://github.com/openOMSI-org/openOMSI/pull/4589

**Integration hold: no merge, approval, release or direct main change is authorized.**

## Result

wgpu is the only integrated renderer. The 12 exclusive copies (app, render, scene, UI,
settings UI, multiplayer UI, plugin UI, navigator, map drawing, photo, MT and XR), mX port
tools, dependency pins and patched mX naga are removed. Cargo.lock is pruned without
upgrading retained packages. Desktop, Android JNI and iOS dispatch now use the wgpu app.
The launcher and Swift menus no longer expose the retired renderer.

Shared simulation, launcher, content, networking and platform components remain. All wgpu
features and fork pins remain, including Vulkan, DX12, Metal, GLES/OpenGL, ANGLE packaging
and the no-op backend. Existing wgpu upscalers, VR, texture budgets and streaming fixes
remain. mX-only XeSS choices and duplicate frame-generation discovery are retired; menus
use wgpu capabilities. Shader snapshot hashes account for comment cleanup; the WGSL
instructions were verified unchanged after removing the obsolete renderer comment.

The independent openOMSI-org/mX repository was not modified. mX #25 and fork #424 remain
closed. Existing changelog entries are historical, with a current integration notice.

## Settings migration

Old mx_graphics values are ignored at startup. The next save retires the key, including
duplicate/case-varied keys and requests from older launcher pages. Graphics API, memory,
audio, language and other preferences retain their normal parsing behavior. The launcher
also retains unrelated unknown keys. Unsupported old XeSS selections fall back to the
standard upscaler and disabled frame generation. No preferences file is reset wholesale.

## Validation and limits

Latest reconciliation (2026-12-03): merge upstream main
79ae3f8e5f67ee43116a6f2822b4d1f4c6e20c92 into the removal branch, preserving
the retained changes from #4593, #4492, #4484, #4457 and #4476. Removed mX
files stay removed, including newly added mX menu modules. The previous head
8ad6cb1577dc117c983efec1009f2b6e1d419dde passed Release, PR checks, CodeQL,
security audit and secret scan; its Apple rerun was queued. Those results are
not validation of the new merge head. Heavy build/test validation remains in CI.

| Validation | Recorded result |
| --- | --- |
| Linux cargo check --locked --workspace | Passed before the final upscaler cleanup |
| Linux cargo check --locked --release --workspace | Passed before the final upscaler cleanup; compilation check, not a linked release build |
| Launcher Node tests | 151 passed |
| Launcher settings migration test | Passed, desktop and phone cases |
| Locales | Zero errors/warnings; no existing translation changed |
| Formatting, size budget, architecture | Passed on initial removal; lightweight checks repeated for final edits |
| Lock graph and residual integration guard | Passed; retained package versions unchanged |
| Website | 224 pages built, 199 documentation pages on initial removal |
| Full local Clippy | Blocked by 12 preexisting approximate-TAU errors in unchanged omsi-trolley/src/pole.rs |
| Game migration, GPU limits, shader and upscaler tests | Interrupted when work was stopped; delegated to CI on resume, not claimed passed |
| Native debug/release, Android and Apple builds | Configured in CI; inspect current checks |
| Dependency audit and secret scan | Passed on runtime head f52f9a42e474a6ea14558b88d1b5265b964011aa |
| CodeQL Rust/JavaScript/Actions, remaining CI | Running at last inspection; no all-green claim |
| Real startup, legacy GPUs, low VRAM and performance | Hardware validation outstanding |

The duplicate migration workflow was removed; existing Release CI runs regression
tests and packages optimized platform builds without publishing a release for a
pull request; ci:all-platforms is enabled. The PR guard rejects restored crates,
dependencies, entry-point dispatch and launcher switches until an explicitly
reviewed reintegration. Heavy local tests are delegated to CI.

No real-device FPS, memory or startup result is inferred from compilation or the no-op GPU
tests. Before integration, test a map/vehicle session and launcher return on each platform,
old settings with renderer on/off, a <=4 GB VRAM card and older GL hardware. Compare memory,
frame pacing and device-loss recovery to the same wgpu base. DX11/ANGLE's known failures
need a separate rework; compare against the base before identifying any new regression.

## How to continue

Use [the complete PR inventory](MX_PR_COMPATIBILITY.md). Ten auxiliary preparations live
under compat/pr-N-wgpu-only in isaacsa2/openOMSI. They preserve retained author changes and
omit mX copies; their tests and original PR reviews remain necessary. Branches with existing
conflicts are documented for reconciliation rather than silently overwriting author work.
No auxiliary has been integrated into this removal PR or main.

Closed #4384 was **not mX-only**: it contains wgpu shadow/streaming improvements as well.
Its retained changes should be recovered separately after resolving timing.rs conflicts,
preserving the current governor and surface-acquisition API. It is not reopened by this task.

## Mirror visibility follow-up

The proposed optimization already exists as frustum filtering in
crates/omsi-app/src/camera_util.rs, using mirror_in_view and mirror_draw_plan from
crates/omsi-scene/src/camera_util.rs. An empty seen set returns before drawing. Mirrors
reflected in other visible mirrors, on-screen panels and fixed monitor cameras are
intentional exceptions. This is not general scene-occlusion testing. Measure per-mirror
draw counts/GPU time and investigate incorrect exceptions before changing it; blindly
skipping a camera outside the main view can freeze its visible monitor or reflection.
No mirror-rendering behavior is changed in this PR.

## Eventual reintegration

Keep mX development independent. Require native device creation and rendered-frame tests
on every supported backend, explicit non-bindless/bindless coverage, real low-memory GPU
measurements, resource-retention/device-loss checks and visual parity against wgpu. A
fallback must not count as the requested backend passing. Reintroduce it in a separate
experimental PR with an opt-in setting, a migration plan and clear performance evidence.
Avoid restoring duplicate application/simulation crates. Remove the no-mX guard only in
that explicitly reviewed reintegration, after Isaac authorizes the change.

### Final review follow-up

Reintegration requires explicitly revising or removing scripts/check-wgpu-only.py and its CI checks in the reintegration proposal. The guard enforces the current wgpu-only architecture until then.

The renderer dependency is fixed at 2c7697d2c41b49bd56771df049d367c3d43e1b00, including the GLES program-cache deadlock fix. Cargo.lock uses the same revision. The ANGLE WARP check follows artifact upload so diagnostic test builds remain available if startup fails.

Merge order: **#4586 (attribution) → #4597 (native Steam download suspension) → #4589 (this removal)**. All three target main and are intended for individual squash merges. Revalidate each next PR after main changes.

#4586 was reconciled at 2aef53294f81368e728fcc4b43740f8dff5385b5: its notice bundle excludes the deleted mX-only FSR path and retains the mandatory wgpu MIT notice. Steam suspension and governance policy were removed from that attribution PR. #4597 handles the native Steam client separately.

The Windows Graphics API selector now offers one DirectX 11 (through ANGLE) choice. Legacy dx11/d3d11 preferences normalize to angle when loaded or saved by the launcher. This removes duplicate choices without claiming native DX11 support or repairing the known ANGLE runtime limitations.
