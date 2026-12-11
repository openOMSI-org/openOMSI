# Loading screen

The game uses an operation-scoped 2D canvas in the GPU-independent `omsi-loading` crate for the first window, map loading, shader
compilation and graphics confirmation. The canvas does not build a game scene or use
the gameplay renderer's shaders, post-processing or texture cache.

On Windows, Linux and Android it can present to the native window before the graphics
adapter has been selected. Adapter discovery runs off the window thread. The native
presenter is released before configuring the WGPU surface. Once a WGPU swap chain is
available, a separate fullscreen pass presents the same canvas. Apple targets currently
use that latter path. The first screen can be delayed on those targets until WGPU opens
a device.

Tile streaming reports completed and total tiles. Operations without a reliable count
show an indeterminate bar. Confirming graphics first presents a loading frame. Rebuilds
on Vulkan, Direct3D 12 and Metal can run off the window thread when the session has no
VR or temporal/frame-generation runtime to preserve. Graphics confirmation and its
deadline still work through the existing settings draft. The draft is persisted once the
rebuild completes.

## Local backgrounds

Place PNG, JPEG or WebP images in `LoadingBackgrounds` under the openOMSI user
directory. The screen picks up to 64 files, presents them with a dark overlay and cycles
through them with a short transition. The image fills the view while preserving its
aspect ratio. Each input is limited to 12 MiB and 2048 pixels on either side. Missing
or unreadable images fall back to a solid background.

Background decoding happens off-thread, with at most one requested result waiting.
Closing a loading operation drops its images, canvas, textures and presentation
objects. Pending decode requests are cancelled. The decoder may finish the bounded
file it already started, after which its result is dropped. The WGPU objects are
released through WGPU's normal submission lifetimes.

The offline selection consists of the local and embedded providers. The embedded
default can be added when its image is available. A future remote provider can read
validated cached images through the same provider interface. The loading screen
makes no image requests over the network.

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

Check the first visible frame on each supported windowing system, shader compilation
with an empty cache, graphics confirmation/cancellation, room/map changes, native
suspension and consecutive loads. Monitor process memory and GPU memory after each
load. Adapter/surface creation, ANGLE and other UI-thread-bound operations, and
synchronous parts of final world setup still need separate responsiveness checks.
