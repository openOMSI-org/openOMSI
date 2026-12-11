# Loading screen

The game uses an operation-scoped 2D canvas in `omsi-loading`. The CPU canvas
draws at the window's physical resolution up to 3840 × 2160 and filters transparent
sprite edges when scaling. A separate presenter module displays the canvas without
a game scene, its shaders or the render scale used for gameplay.

On Windows, Linux and Android the screen can appear before the graphics adapter
has been selected. While Vulkan or Direct3D 12 compiles shaders on Windows, the
window uses its software presenter. The game hands the drawable back to WGPU
after the worker finishes. Compatible desktop backends also build fixed map
scenery and prepare the bus, audio, passengers, traffic and timetable off the
window thread. On Windows these workers can temporarily release the game swap
chain so the loading window keeps drawing even if the graphics queue is busy.

The progress bar reports completed pipeline groups, streamed map tiles and
session preparation steps. The active operation names what the percentage counts.
Adapter discovery, indexing and other work without a reliable total use the
indeterminate bar. Graphics confirmation presents a loading frame before work
starts and saves the draft only after the rebuild finishes.

## Community and local backgrounds

The originals are in [openOMSI-org/GameImages](https://github.com/openOMSI-org/GameImages/tree/main/loading).
The first seven photos from `0bdc6cf` are packaged as WebP files in
`assets/loading/backgrounds` so the screen can show them offline. The background
fills the window with its aspect ratio preserved and has a dark overlay. The
screen shuffles the available photos for each load, crossfades through up to
three different photos, and keeps the third on screen until loading finishes.
New uploads in GameImages become available in the game when optimized WebP
copies are added to the packaged catalog.

The bottom of each photo shows `Foto da Comunidade by: "NICK"`. The credit is
derived from the filename without its extension or a final `_1`. That makes
`sarkzin9.webp` and `sarkzin9_1.webp` display the same credit.

Local PNG, JPEG and WebP in `LoadingBackgrounds` under the openOMSI user directory
take precedence. The decoder accepts up to 64 files per source, 12 MiB per input
and 2048 pixels per side. Missing or unreadable images fall back to the other
source and then to the solid background. The game makes no image requests over
the network and writes no temporary copies of the photos.

Background decoding runs off-thread with a bounded queue. Closing an operation
drops its decoded photos, canvas, textures and presentation objects. A decode
already in progress may finish its bounded file, then discards the result.
WGPU releases submitted resources according to its normal lifetimes.

## Runtime artwork

The artwork comes from `isaacsa2/openOMSI`'s `assets/loading-reference` branch at
commit `4787ea109`. That revision contains the V3 HTML, preview and an animated WebP.
The horizontal wordmark was extracted from the HTML. The transparent orange WebP
was converted to a 1024 × 1024 indexed PNG sheet with the original 63 frame delays
and four-second loop. Frames are sampled at most 30 times per second. The first
frame supplied the static application mark. The V3 sample photograph, HTML and WebP
source are reference files and are excluded from the runtime build.

The HTML V3 stylesheet defines the central wordmark, bottom status row, spinner, rounded track and
graphics/phase labels. The software canvas follows its windowed and fullscreen proportions.
The startup and development-build headings are omitted.
The build embeds `assets/loading/wordmark.png`, `assets/loading/mark.png` and
`assets/loading/mark-frames.json`. The existing static wordmark is a fallback if the
animation is missing or invalid.

The launcher and game menus share the updated mark in `launcher/ui/logo.svg`.
The files in `assets/logos` provide variants for light and dark backgrounds. The
application and window icons, Android launcher icons, Apple asset catalogs and the
Windows/macOS installer artwork use the same static mark.

## Validation still needed

Platform checks still include first paint, graphics rollback, room/map changes and
native suspension. ANGLE, macOS surface creation, VR and upscaler/frame-generation
paths can still require work on the window thread. The asynchronous desktop path
does not move those operations onto a generic worker.
