# Testing DLSS, FSR 3, FSR 4 and MetalFX

This is the test plan a tester runs before NVIDIA DLSS, AMD FSR 3, AMD FSR 4 and Apple MetalFX (upscaling and frame generation) are called working. For what these upscalers are and how players use them, see [Graphics](GRAPHICS.md).

**Summary**

| Area | Status |
|---|---|
| DLSS / FSR 3, runs 1–5 | Done on an RTX 5080 |
| DLSS, tester reports | RTX 5070 Ti, RTX 3060 Laptop, RTX 2070 |
| FSR 3, tester reports | RX 580, GTX 1050 |
| FSR 4 and FSR 3, runs 6, 7, 9 and 10 | Done on an RX 7900 XT; RX 6000 and RX 9000 not tried yet |
| Intel cards | Not tried yet |
| MetalFX upscaling, run 1 | Done on an Apple M2 (macOS 27.2) |

Every further result counts, a failure as much as a success.

## TAA, on any system

TAA (**Anti-aliasing** in **Settings → Graphics**) needs no files and runs with Enhanced only. It has been
compared with FXAA and DLSS *Native* on one computer (RTX 4060 Ti, DirectX 12, Enhanced,
1920×1080): wires, trees, rain on the windscreen, displays, traffic and night lights. Moving wipers, the
mirrors, ray tracing, Intel cards and Linux are still to be tried. The median frame time there, one
run each of a parked bus in Thüringer Wald, no frame limit, with the wait for the graphics card counted
in every frame:

| Edge smoothing | 2560×1440 | 3840×2160 |
| --- | --- | --- |
| Off | 18.4 ms | 30.9 ms |
| FXAA | 19.1 ms | 31.5 ms |
| TAA | 19.6 ms | 32.9 ms |
| DLSS *Native* | 20.6 ms | 37.0 ms |
| MSAA 4× | 18.2 ms | 27.7 ms |

(These are from before NVIDIA cards laid the depth first without MSAA as well, which was why MSAA was
quicker there than nothing at all. Since then, at 1920×1080 with ray tracing off: 230 fps with TAA and
236 with MSAA 2×.)

Others measured TAA against MSAA 2× in a window, ray tracing off:

| Computer | Place | MSAA 2× | TAA |
| --- | --- | --- | --- |
| Radeon RX 7900 XT, Vulkan, 1080p | Spandau, driver's seat, detailed trees | 707 fps | 621 fps |
| the same | Thüringer Wald, outside view, detailed trees | 341 fps | 263 fps |
| GeForce RTX 3050 Ti Laptop, DirectX 12, 1080p | Spandau, driver's seat | 219 fps | 187 fps |
| MacBook Air, Metal, 720p | Spandau, driver's seat, parked | 61 fps | 48 fps |

With **Upscaling** on *Standard*, drive in Enhanced on each graphics API the
computer has, and look at:

- overhead wires, fences and trees, standing still and driving;
- other traffic and people: no trail behind them;
- rain on the windscreen, the wipers and the mirrors;
- the ticket printer, IBIS and destination displays as their text changes;
- lamps at night, and a change of camera.

`game.log` must say `taa upscaling (native) running`. Report the frame rate with FXAA and with TAA.

## Windows: DLSS, FSR 3 and FSR 4

### Before you start

- The Windows x64 build under test (the `windows-x64` artifact of its Release run). Beside `openomsi.exe` it holds the four AMD files: `amd_fidelityfx_loader_dx12.dll`, `amd_fidelityfx_upscaler_dx12.dll`, `amd_fidelityfx_loader_vk.dll`, `amd_fidelityfx_upscaler_vk.dll`.
- For DLSS: the NVIDIA files `sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll` and `nvngx_dlss.dll`. They are not in the release ZIP. Install them in the launcher with **Settings → Graphics → Install NVIDIA DLSS** (after accepting NVIDIA's terms); see [NVIDIA DLL license scope](NVIDIA_DLL_LICENSE_SCOPE.md).
- An up-to-date graphics driver. Note the card, the driver version and the Windows version.
- One map and one bus for every run, at the same time of day, so the pictures compare.

### Steps for each run

1. In **Settings → Graphics**, set **Upscaling**, **Upscaling quality** and **Graphics API** as the run's row says.
2. Start the game anew.
3. Drive for a minute: at a stop, past other traffic, through rain if possible.
4. Take a screenshot.
5. Quit and keep `game.log`.

### Runs

| # | Card | Graphics API | Upscaler | Quality | `game.log` must say |
|---|---|---|---|---|---|
| 1 | NVIDIA RTX | DirectX 12 | DLSS | Quality | `DLSS: Streamline 2.14.1 ... (DirectX 12)`, `dlss upscaling (quality) running` |
| 2 | NVIDIA RTX | DirectX 12 | DLSS | Native (DLAA) | As 1, the window's size drawn |
| 3 | NVIDIA RTX | Vulkan | DLSS | Quality | `DLSS on Vulkan: the device is made with ...`, `(Vulkan)` |
| 4 | NVIDIA RTX | DirectX 12 | FSR 3 | Balanced | `FSR upscaling: AMD FidelityFX for Dx12 loaded`, `FSR upscaling: 3.` |
| 5 | NVIDIA RTX | Vulkan | FSR 3 | Balanced | `FSR upscaling: AMD FidelityFX for Vulkan loaded`, `FSR upscaling: 3.` |
| 6 | AMD or Intel | DirectX 12 | FSR 3 | Quality | As 4; DLSS is not in the list at all |
| 7 | AMD or Intel | Vulkan | FSR 3 | Performance | As 5 |
| 8 | NVIDIA GTX (no RTX) | any | – | – | DLSS is not in the list; FSR 3 is, FSR 4 is not |
| 9 | Radeon RX 6000 or newer | DirectX 12 | FSR 4 | Quality | `FSR upscaling: 4.`; the frame rate's corner says `FSR 4` |
| 10 | Radeon RX 6000 or newer | Vulkan | FSR 4 | Quality | As 9, and `FSR 4 on Vulkan: the device is made with` |

Run 3 may end with `dlss upscaling is off: ...` instead. That line (Streamline asking for a Vulkan feature, queue or extension the game's device does not have) is the result to report, not a failure of the test.

### What to look at

- The picture is sharp at the window's size. The bus's displays and the cab's gauges are readable. The HUD and the menus are at full size on top.
- No ghosting behind moving buses and cars, no smearing on the windows in the rain, no flickering on fences and trees.
- The frame rate, against the same scene with **Upscaling: Standard** (Settings: show FPS, or the performance overlay).
- The screenshot shows the upscaled picture.
- Resize the window, go full screen and back, Alt+Tab: no black picture, no crash.
- On failure the game goes on without the upscaler. The log says `upscaling is off` or `upscaling stopped working`, and why.

### Measuring FSR on Radeon

Keep the driver, map, bus, traffic, camera,
weather, window size and graphics preset fixed. Enable **Benchmark recording** and disable
V-sync, the frame cap, frame generation and **Minimum frame rate** for the baseline.

1. Compare Standard at 100% render scale with FSR 3 and FSR 4 at Quality, Balanced and
   Performance on the same API. Warm up for 30 seconds, then record at least 60 seconds
   per run. Repeat with the other API. Include a busy street and a GPU-heavy view.
2. In `benchmarks/bench-*.jsonl`, compare `average_fps`, `p95_ms` and `p99_ms` for unpaused windows.
   Each `fsr` object records the provider and internal input size at the **end** of the
   sample. Check the version in `game.log` to identify a fallback. Check the gauges,
   glass and moving vehicles in rain, including when `reactive mask false` is logged.
3. Repeat with FSR 4 Quality, automatic lightening and a minimum of 60 fps. In a sustained
   GPU slowdown, check for `upscale_quality` steps in the log, down to Performance at most.
   Move to a light view and check recovery. Restart and confirm Quality is still saved.
   A CPU-limited run and a run with frame generation should keep the selected FSR quality.
4. With both sets of DLLs on a discrete Radeon, check Auto tries Vulkan first, and
   DirectX 12 with frame generation or after a recorded Vulkan device loss.

With the AMD DLLs beside the Windows test binary, the following GPU tests change quality
in both directions and check the rendered picture on both backends.

```sh
cargo test -p omsi-render --lib -- --ignored --test-threads=1 fsr4_on_ fsr3_on_
```

#### RX 7900 XT spot check

Windows, driver 32.0.32031.5009, release build of 9e5594691 with the changes above,
except for the baseline marked “before”. The MAN EN92 stood at its starting point in
Berlin-Spandau, driver view, 08:00, CAVOK, seed 1, traffic 30, passengers and timetable
on. Ultra with ray tracing, still trees, no V-sync, frame cap, frame generation or
minimum frame rate. Each row is a single short run after excluding the first 15 seconds
of play. The fixed camera and different sample lengths limit the comparison.

| Output | Mode | API | Seconds | Average fps | P99 (ms) |
|---|---|---|---:|---:|---:|
| 1080p | Standard, MSAA 4× | Vulkan | 13.2 | 246.7 | 5.94 |
| 1080p | FSR 4 Quality, Auto before | DirectX 12 | 45.5 | 259.2 | 5.97 |
| 1080p | FSR 4 Quality, explicit API | DirectX 12 | 45.3 | 261.1 | 5.81 |
| 1080p | FSR 4 Quality, Auto | Vulkan | 26.4 | 278.2 | 5.27 |
| 1080p | FSR 4 Performance | Vulkan | 26.5 | 308.2 | 4.76 |
| 1080p | FSR 3 Quality | Vulkan | 25.9 | 315.3 | 4.76 |
| 2160p | Standard, MSAA 4× | Vulkan | 36.9 | 89.7 | 13.05 |
| 2160p | FSR 4 Quality | Vulkan | 34.1 | 92.0 | 13.30 |

Auto changed the graphics API. The 7.3% increase at 1080p Quality includes that change.
Keeping DirectX 12 gave a 0.7% difference, too small to draw conclusions from one run.
FSR 4.1.2 reported no use for the reactive mask. FSR 3.1.6 kept the mask. All four
Windows GPU tests passed, including changes of input size and a return to Quality.

For a separate stress test, setting `min_fps=240` in the test profile kept Quality
at 1080p. At 2160p the same run spent over half its time waiting for the GPU. Its
`fsr.input` samples went from 2561×1441 to 2227×1253 and then 1920×1080 without
recreating the FSR context. The saved quality remained `quality`.

### Report

Per run, send:

- the card and the driver version;
- the run's number;
- works / fails;
- the frame rates with and without the upscaler;
- the screenshot;
- `game.log`, or at least its lines with `DLSS`, `Streamline`, `FSR`, `FidelityFX`, `upscaling` and `opening graphics device`.

## macOS: MetalFX upscaling

MetalFX is the Mac's temporal upscaler (`upscaler=metalfx`). It needs Apple silicon, macOS 13 or newer and Metal. No extra files are needed. Note the Mac's chip and the macOS version.

Follow the same steps, things to look at and report as for Windows. The log lines to send are those with `MetalFX`, `metalfx`, `upscaling` and `opening graphics device`. Frame rate and frame times can also be read off Metal's own overlay: start the game with `MTL_HUD_ENABLED=1`.

| # | Mac | Upscaler | Quality | `game.log` must say |
|---|---|---|---|---|
| 1 | Apple silicon, macOS 14.4 or newer | MetalFX | Quality | `MetalFX upscaling: Apple's temporal scaler, up to ...x on this Mac`, `metalfx upscaling (quality) running` |
| 2 | Apple silicon | MetalFX | Native | As 1, the window's size drawn (`MetalFX upscaling: WxH to WxH`) |
| 3 | Apple silicon | MetalFX | Ultra performance | As 1, plus `this Mac's MetalFX does ...x at most; drawing at ...` where the chip scales up less than three times |
| 4 | Apple silicon, macOS 13.0 to 14.3 | MetalFX | Quality | As 1, with `without the mask` |
| 5 | Intel Mac, or macOS 11 or 12 | – | – | MetalFX is not in the list |

On a Mac with a graphics card, this runs the upscaler's tests with MetalFX, including a still picture that must settle on the full-sized one (`metalfx_settles_on_the_full_sized_picture`):

```bash
cargo test -p omsi-render --lib -- --ignored fsr::
```

## macOS: frame generation

Apple's MetalFX frame interpolator (`frame_generation=metalfx`) needs Apple silicon, macOS 26 or newer, and MetalFX upscaling on. Start the game with `MTL_HUD_ENABLED=1` and the frame rate shown.

| # | Mac | Settings | Log and screen must say |
|---|---|---|---|
| 6 | Apple silicon, macOS 26 or newer | MetalFX Quality, Frame generation on, V-sync off | `frame generation: Apple MetalFX for WxH, the scene drawn at WxH`; the corner shows `N fps (M + FG)` with N about twice M; Metal HUD's frame rate about N |
| 7 | As 6 | As 6, V-sync on | Metal HUD's frame-interval graph flat or a regular pattern; its histogram at most two buckets |
| 8 | As 6 | Switched off and on in the game's menu | `frame generation: off`, then 6's line again, without a restart |
| 9 | As 6 | Upscaling changed to Standard while on | No generated frames (no `+ FG` in the corner) |
| 10 | macOS 25 or older | – | Frame generation is not in the list |
| 11 | As 6 | A heavy place, or full screen at full resolution, where fewer than 30 frames a second are drawn | After about 10 s: `frame generation off to keep up` in the log, "The graphics card cannot keep up: frame generation off for this drive" on screen, no `+ FG` in the corner. Off and on in the menu tries again. |

What to look at:

- The HUD, the cab's displays and the menus over generated frames: steady, not doubled or wobbling.
- Fast turns and camera cuts: no smear from the frame before.
- `OMSI_FG_SHOW=generated` shows only the generated frames, `OMSI_FG_SHOW=drawn` only the drawn ones, to look at one kind alone.

This checks that a generated frame lies between its two drawn ones and that the HUD stays put:

```bash
cargo test -p omsi-render --lib -- --ignored metalfx_makes_the_frame_between_two
```
