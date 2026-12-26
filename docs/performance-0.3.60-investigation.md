# Wet-weather and streaming investigation

This change investigates reports around 0.3.59–0.3.60 and removes two sources of
unnecessary work. It does not claim that every report below has the same cause, or
that the reported frame rates have been recovered.

## Evidence already available

| Report | Evidence | Limit of the evidence |
| --- | --- | --- |
| [#4513](https://github.com/openOMSI-org/openOMSI/issues/4513) | Simulation time reportedly rises from about 3 ms to 30 ms. The reporter later associates it with rain, including older builds. | No isolated profile identifies the function responsible. |
| [#4400](https://github.com/openOMSI-org/openOMSI/issues/4400) | A reported 80 to 20 FPS regression, existing 0.3.58/0.3.59 logs, and a separate reproduction showing a smaller regression. | The attached comparison starts overcast without rain. It cannot establish a rain-only cause. |
| [#4781](https://github.com/openOMSI-org/openOMSI/issues/4781) | Android reportedly falls from 30 to 8 FPS despite lower settings. | No device, backend or profile is supplied. The underlying Android regression is not established here. |
| [#4791](https://github.com/openOMSI-org/openOMSI/issues/4791) | Tile placement warnings reach 11.43 seconds on 0.3.60. | These measure background preparation, not a measured 11-second block of the render thread. |
| [#4779](https://github.com/openOMSI-org/openOMSI/issues/4779) | Missing map sections on Carrão City on Android. | Without the affected tile data or a diagnostic trace, missing content, preparation failure and delayed streaming remain distinct possibilities. |

The cloud optimization in [#4426](https://github.com/openOMSI-org/openOMSI/pull/4426)
already shipped in 0.3.60. Its scope is temporal upscaling above a 2560×1440 pixel
budget; it does not address every rainy frame, FSR 1 or Vanilla.

## Changes

### Low precipitation quality

Low rain quality reduces the precipitation particles (fewer rain drops per layer,
fewer enhanced snowflakes, one ring of far veil panels instead of two) and throws no
tyre spray; medium sprays from the player's vehicle only, high from traffic and
remote players too.

It does **not** skip the precipitation roof depth map. An earlier revision of this
branch did, and was reverted: the renderer prepares and draws the roof pass whenever
it rains or snows, at low, medium and high alike (`precipitation_roof_needed` in
`crates/omsi-render/src/passes/shadow_plan.rs` takes no quality). Precipitation
therefore stays out of buildings and other vehicles at every quality, and low
quality saves no scene traversal or depth pass here. No weather simulation, road
wetness or grip changes.

### Wet-road bookkeeping

The road-snow field also draws wet lane ruts. On a wet road with no snow, it
collected every vehicle's tyre positions even though only snow tracks consumed
them, and created/updated zero-snow roof entries for the vehicle population.
Both operations are skipped when they have no work. Snowfall, existing snow and
the weather's own snow cover continue to drive roofs and tracks.

### Repeated crossing geometry

Crossing deformation uses the model's own height field, independently of the
placement. It was recomputed for every placement, with a full height-field
triangle search per vertex and new GPU buffers for every placed crossing.

The object type now computes one shared result, safely across tile workers. Its
GPU type uploads that result once; repeated placements reuse the mesh IDs and
the model-space remainder of terrain-mapped meshes. Ground mapping that depends
on the placement remains separate. Flat fields retain no second mesh copy.

The cache has the object's lifetime and is released with it; GPU buffers retain
the existing type-user/unload ownership. No unbounded global geometry cache is
introduced. This removes a concrete source of placement work and duplication,
but does not establish the cause of every slow tile in #4791.

## Validation and remaining checks

Automated coverage checks that the roof pass is needed for rain, snow and both,
whatever the quality, and not without precipitation; shared deformation under concurrent requests, unchanged source meshes, flat
fields, elevated bridge geometry and wet-only roof bookkeeping. Existing renderer
and scene suites are run alongside format, architecture and size guards.

Actual FPS, p99, memory changes, Android device behavior and visual comparisons
remain unmeasured here. Use the forthcoming benchmark results with their recorded
build IDs; results for a different commit must not be presented as measurements
of this branch. No new benchmark results are invented or requested by this change.

The Android empty-map and low-FPS reports remain open for diagnosis. This change
does not revert the climate model, switch the default graphics API or claim to
repair unavailable content.
