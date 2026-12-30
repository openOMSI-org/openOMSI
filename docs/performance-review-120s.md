# 120-second performance review runs

Run on real hardware with the same installed OMSI 2 content, graphics settings and driver.
Use separately extracted main and current PR builds; the tool does not build the game.
Each run lasts 135 seconds of play, discarding the first 15 seconds as warm-up.
A profile shorter than 118 seconds is rejected (small frame-boundary tolerance).
Runs are sequential and the case order reverses on the second repetition.

Windows PowerShell (also works with native Python 3 on Linux/macOS):

```powershell
python scripts/bench-review-120s.py --suite texture --root "D:\OMSI 2" --base "D:\main\openomsi.exe" --candidate "D:\pr4684\openomsi.exe" --backend vulkan --texture-mb 512 --out results-4684-vk
python scripts/bench-review-120s.py --suite renderer --root "D:\OMSI 2" --base "D:\main\openomsi.exe" --candidate "D:\pr4642\openomsi.exe" --backend vulkan --graphics enhanced --out results-4642-vk
```

Repeat with DX12 (Windows), each graphics mode, and 2560x1440 on RX 7900 XT if reproducing the reviewer scenario.
Use `--runs 1` for a first pass. For GPU pass diagnostics, run a separate renderer matrix with `--gpu-timers`; it enables explicit timers on both builds and omits the automatic-timer isolation case.
For texture pressure, choose an appropriate texture budget and optionally `--video-mb`. The default scripted drive is the repository's existing simple bench-window route, which pulls away from the stop and brakes again before the kerb; it is a smoke test, not a complete long-drive streaming test. For meaningful streaming coverage, provide a repeatable route via `--input`, suitable map/entry, or supplement with a longer real drive. The same script, content, and budget must be used in both builds.

Results, per run: the profile JSON, the full log, the arguments and environment, and in `report.md` and `results.json`:

- the GPU and backend (the adapter as the game names it), OS, graphics mode, window and scene size, MSAA, SSAO, shadows, mirrors and reflections, and each case's version and build (the commit tested);
- frames, average FPS, frame time p50, p95 and p99, and the worst frame, over the 120 measured seconds;
- memory from the game's last status line, written once a minute (so after about two minutes): textures and meshes as the game counts them, and the process RAM where the platform reports it. This is not the driver's total VRAM;
- VRAM failures: lines of the log with "Out of Memory", "ran out of memory" or "device lost". For the texture suite a run under real pressure shows them for main; compare them with the candidate's;
- a summary of each case's mean over the runs, with FPS and p99 against main.

Draw calls and triangles are not recorded: profile schema 1 has no field for them, and the tool reports them as n/a rather than estimating them.

The runner rejects backend fallback, mismatched profile settings and incomplete runs. Close background programs and keep FSR, mirrors, shadows and all other settings identical. Take matching screenshots separately. Hosted CI renders in software: do not use it as evidence of physical GPU performance.
