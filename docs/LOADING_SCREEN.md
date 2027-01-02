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
window thread. On Windows the worker that prepares a drive can temporarily release
the game swap chain so the loading window keeps drawing even if the graphics queue
is busy.

The progress bar reports completed pipeline groups, streamed map tiles and
session preparation steps. The active operation names what the percentage counts.
Adapter discovery, indexing and other work without a reliable total use the
indeterminate bar. Graphics confirmation keeps the swap chain. When the renderer
has to be built again, it presents loading frames on it while a worker builds and
saves the draft only after the rebuild finishes. When nothing is built again, the
settings apply at once, without a loading frame.

Forty gameplay tips appear above the status row in the interface
language. A random first tip changes every six seconds with a short fade. The text
wraps to two lines on narrow windows. Tip layout is cached until the tip or window
size changes and is released with the loading canvas.

## Community and local backgrounds

The originals are in [openOMSI-org/GameImages](https://github.com/openOMSI-org/GameImages/tree/main/loading).
Uploads on `main` regenerate the [optimized catalog](https://github.com/openOMSI-org/GameImages/tree/catalog).
The loading worker shuffles the catalog and fetches one WebP at a time over
HTTPS. It checks the published size and SHA-256 before decoding. A long load can
show the full catalog without repeats. The next load starts with a fresh shuffle.

The bottom of each photo shows a localized `Community photo by: "NICK"`, using
the same selected interface language as the launcher and loading tips. The author
is derived from the filename without its extension or a final `_1`; the nick is
never translated. This also applies to bundled, downloaded and cached offline
photos. `sarkzin9.webp` and `sarkzin9_1.webp` therefore display the same author.

The game keeps three reserved slots for compressed community photos under
`cache/loading-photos` in the openOMSI user directory. Once those slots are full,
each new download replaces the oldest cached photo. Offline loads shuffle the
usable cache slots. First launches and empty or unreadable caches can fall back
to three bundled photos, then to the solid backdrop. Local PNG, JPEG and WebP in
`LoadingBackgrounds` take precedence. The local decoder accepts up to 64 files,
12 MiB per input and 2048 pixels per side.

A map can bring its own pictures (#4813): `loading.png` and any
`loading_<name>.png` (or `.jpg`, `.jpeg`, `.webp`) in the folder of its
`global.cfg`. Once the game knows which map is loading, they replace every other
photo for the rest of that load, shown in random order without an author line.
The same limits apply. A map without them keeps the photos above. `picture.jpg`,
the map's preview in the launcher, is not used. Remote WebPs also have a 1 MB download cap.

Background decoding and HTTP requests run off-thread with a bounded queue and
short request timeouts. Closing an operation drops its decoded photos, canvas,
textures and presentation objects. Work already in progress may finish, then
discards its result. WGPU releases submitted resources according to its normal
lifetimes.

## Runtime artwork

The loading screen uses the original openOMSI identity from the existing application
assets. Its horizontal wordmark is rasterized from
`assets/logos/openomsi-wordmark-light.svg` at 2400 pixels wide. The status row uses the transparent orange animation from the V3 reference package,
with its original frame timings sampled at up to 30 FPS. The central wordmark uses
the original logo. The progress bar and background transitions remain time-based.

The HTML V3 stylesheet supplies the central wordmark placement, bottom status
row, rounded track and graphics/phase labels. The software canvas follows its
windowed and fullscreen proportions. The startup and development-build headings
are omitted. The reference ZIP, HTML and source animation stay outside the runtime
build.

The launcher and game menus use their original logos. Application and window icons,
Android launcher icons, Apple asset catalogs and Windows/macOS installer artwork
also use the original assets.

## Validation still needed

Platform checks still include first paint, graphics rollback, room/map changes and
native suspension. ANGLE, macOS surface creation, VR and upscaler/frame-generation
paths can still require work on the window thread. The asynchronous desktop path
does not move those operations onto a generic worker.
