# Adaptive graphics resources

Experimental implementation scope; runtime changes pending.

## Lazy pipelines
Audit renderer constructors and mode transitions. Defer mode-exclusive shader modules, pipelines and targets until required. Preserve shared resources, error scopes, fallback profiles and backend compatibility. Validate Vanilla, Vanilla+, Enhanced and supported upscalers.

## Adaptive shadows
Use fresh GPU timing samples and hysteresis to adjust dynamic lamp admission and refresh budgets. Preserve the configured shadow map resolution, existing hardware safety limits, sun shadows and explicit user settings. Prioritize player headlamps and visible cabin lights. Never sample an invalid or reassigned shadow tile. Without GPU timing support retain existing behavior. Avoid blocking GPU readback.

## Validation
Compare startup time, RAM/VRAM, GPU pass timings and frame pacing across graphics modes, day/night, mirrors and mode transitions. Test unsupported timing backends and recovery from GPU pressure. No performance claims until measured.
