# Graphics

How openOMSI draws the picture: the graphics modes, the quality presets, what each option costs,
upscaling with DLSS, FSR and MetalFX, the graphics API, and the mirror panels. Every setting with
its default is listed in [Launcher and settings](LAUNCHER.md#graphics-settings).

## Graphics modes

Choose the mode in **Settings → Graphics → Graphics style** (`graphics` in `settings.cfg`).

| Mode | What it draws |
| --- | --- |
| **Vanilla** (`vanilla`) | as OMSI 2 draws it by default, with a finer sky: sun shadows off, no ambient occlusion, detail grain, snow cover or rain drops of openOMSI's own |
| **Vanilla+** (`vanilla_plus`, default) | the same renderer with those extras, and a low beam that reaches about twice as far as OMSI 2's |
| **Enhanced** (`enhanced`) | openOMSI's physically based renderer |
| **Enhanced + Real-Time Ray Tracing** | Enhanced with hardware ray tracing (the old name: Enhanced+) |

`--enhanced` and `--enhanced-plus` choose a mode for one game from the command line. A settings
file with `graphics=enhanced_plus` reads as Enhanced with ray tracing on.

Vanilla and Vanilla+ show OMSI 2's own sky and cloud pictures, but light the clouds better than
OMSI 2 (white in the sun, pink at sunset, frayed edges) and add stars on clear nights.

Vanilla and Vanilla+ draw the sun's glow as OMSI 2 does with *Sun glow* on: a glow and a star
round the sun, over the whole picture, while the sun is in sight. A building, a tree, a vehicle
or an overcast sky hides it, and a cloud in front of the sun weakens it. It is on by default;
**Settings → Advanced → Graphics → Sun glow** (`sun_glow`) turns it off.

**Enhanced sky** (`enhanced_sky`, Vanilla+ only, off by default, from the next start) draws the
sky, the moving clouds and the sunlight of Enhanced over the Vanilla+ picture. The world keeps its
Vanilla+ shading: its light, its ambient light and its fog take their colour and strength from that
sky, as the mirrors of an Enhanced picture do. The sky has a sun of its own, so *Sun glow* is not
drawn with it. It costs the graphics card the clouds of Enhanced, but none of its shading. OpenGL
and phones without room for the Enhanced textures keep the ordinary sky.

**Sun shadows** (`shadows`) are a separate switch in every mode: they can be turned on in Vanilla
or off in Enhanced, including with Real-Time Ray Tracing. The Low preset starts them off; the
other presets start them on, and changing them afterwards leaves the mode alone.

### Enhanced

Enhanced uses high-range lighting with energy-conserving diffuse light and GGX reflections
(roughness from `[matl_envmap]`). It adds:

- a computed atmosphere that also lights the scene: Rayleigh scattering, ozone, haze that changes
  with the weather, and light scattered many times over. It gives the blue hour its depth and the
  sunset its colour, different every evening;
- clouds lit by the sun at their own height, so they glow pink after sunset; high veils dim the
  sun, and a passing cumulus takes it away from the street;
- daylight in the saloon that comes through the windows: each seat, wall and ceiling panel is lit
  by what it sees of the panes on both sides and at both ends, in the sky's colour there, in both
  sections of an articulated bus;
- the moon where it really is, with its real phase; stars where the sky is dark enough; a city's
  lamps lighting its own haze and clouds;
- contact-hardening sun shadows, aerial perspective and height fog;
- automatic exposure like a camera, a glow only real highlights produce, and a photographic tone
  curve with FXAA (`post_aa`).

The bus's own screens (IBIS, ticket and HTML terminals, LCDs) dim at night as a real dashboard's
do. Gauges and LED destination matrices are left as they are. A mod can mark a material as its
own light with `[matl_glow]` (see [Content formats](FORMATS.md)).

### Real-Time Ray Tracing

**Real-Time Ray Tracing** (`ray_tracing=1`, Enhanced only, from the next start) lets the
graphics card trace rays. It needs Apple M3/M4 or newer, or an NVIDIA RTX / AMD RDNA 2 card or
newer through Vulkan or DirectX 12. Elsewhere, or when the driver refuses, the game draws
Enhanced.

Every solid mesh within 420 m goes into an acceleration structure each frame. The picture then
traces:

- the sun's shadow per pixel: soft away from its caster, crisp at the contact (cut-out leaves and
  fences keep the shadow map);
- the sky's occlusion within two metres;
- reflections on wet roads, water, glass and lacquered paint, including what is off screen.

Its occlusion and reflections are tied to ray tracing; the sun's shadows can still be switched
off with **Sun shadows**.

#### Ray-traced global illumination (experimental)

**Ray-traced global illumination** (`rt_gi=1`, default *Off*) works only while Real-Time Ray
Tracing is on and can be switched on and off during the drive. It traces the light that surfaces
send to each other:

- a ray per 4 x 4 pixels leaves each surface within 160 m of the camera in a new direction every
  frame and looks up to 40 m;
- where it meets something the last frame's picture showed, it brings back the light the picture
  had there: everything the scene was lit with (the lamps with their shadows, lit windows and
  signs) and the bounced light already in it, so the light bounces on from frame to frame;
- where it meets something off the picture or hidden, that surface is lit by the sun (with its
  own shadow ray), the sky, the street lamps of the light grid (without their shadow maps) and
  its own light if it is an unlit material; panes let part of the light through;
- the rays are gathered over up to 24 frames and over the pixels round each, then brought up to
  the full picture.

The result replaces approximations of Enhanced:

- the sky light is dimmed by how much of it the rays saw within 40 m (not only within the
  occlusion's two metres; the ground part of the sky light is replaced by the light the rays
  brought back from the real ground);
- the bounced light replaces the multi-bounce brightening of the occlusion and the lamps' guessed
  bounce from the ground;
- a rough surface reflects the sky only as much as its rays saw it, so ceilings, the saloon and
  the space under a roof lose the grey sheen of an open sky;
- in the saloon the even cabin light keeps a quarter of its share; the rest comes in through the
  windows and off the seats, the floor and the walls.

The difference is largest in the saloon with a low sun and in enclosed places; on an open square
it is small.

It costs about 2 ms a frame on an Apple M4 at 1920x1080 (the rays 1.1 ms, the denoiser 0.8 ms,
the picture taken for the next frame 0.1 ms).

Limits:

- the bounced light lags a few frames behind fast changes (a door opening, a passing bus) and
  can shimmer in motion;
- what the picture does not show (behind the camera, round a corner) is lit without the saloon
  lamps, headlamps, lit windows and the moon;
- the ground drawn from its albedo picture gets no traced light (as it
  gets no traced occlusion there), and a graphics card that takes only 16 textures a shader
  stage (the Intel Vulkan profile) has no global illumination.

`OMSI_DEBUG_ENHANCED=18` shows the bounced light alone, `19` the share of the sky light that
reaches each point (magenta where nothing was traced).

## Quality presets

**Quality preset** sets the mode and most options at once. A preset that matches your settings
is shown; anything else reads *Custom*.

| Preset | Mode | Main changes |
| --- | --- | --- |
| **Low** | Vanilla | no MSAA, 75 % render scale, 512 shadows, sun shadows off, 128 mirrors (economical), 300 m view, few small objects, low rain, no puddles |
| **Medium** | Vanilla+ | the defaults: 2x MSAA, 8x anisotropic, 2048 shadows, 256 mirrors |
| **High** | Enhanced | 2x MSAA, street lamps and vehicles cast shadows, low puddles |
| **Extra** | Enhanced | 4x MSAA, 512 mirrors, cloud shadows, glow of lights, street light Auto, full puddles |
| **Max** | Enhanced | 16x anisotropic, 4096 shadows, every light casts shadows, mirrors as the picture, 2000 m view and 1500 m objects, street light On |
| **Ultra** | Enhanced | Max plus Real-Time Ray Tracing |

The video memory is left as it is. **Sun shadows** can be changed after any preset: Low starts
with them off, the others with them on.

### Levels

The *Graphics* page of the launcher and the game is short. Below the preset and the screen it has one
level for each thing you see. A level sets several of the single options at once, and shows *Custom*
when those options fit none of its steps. A step with a costly option in it is marked **Heavy** in the
launcher. Part of *Scenery detail* (`object_complexity`) changes at the next start of the game. All
the single options are in the **Advanced** view of the settings.

| Level | Steps | Sets |
|---|---|---|
| Sun shadows | Off, Low, Medium, High, Very high | `shadows`, `shadow_size`, `shadow_distance` |
| Lighting (Enhanced) | Low, Medium, High, Very high | `light_shadows`, `street_light`, `cloud_shadows`, `light_glow` |
| Textures | Low, Medium, High | `anisotropy`, `detail_textures` |
| Trees | Low, High | `detailed_trees`, `windy_trees` |
| Scenery detail | Low, Medium, High, Very high | `min_obj_size`, `max_obj_dist`, `object_complexity` |
| Mirrors | Off, Low, Medium, High, Very high (Enhanced) | `mirror_size`, `mirror_refresh`, `mirror_quality` |

**Set up my game** (Settings, Home and, in the game, Options → Graphics) chooses everything for you.
It measures the computer for about a second, asks what matters most (*Beautiful*, *Balanced* or
*Smooth*), what you drive with and how you like to drive, and shows what would change before
anything does. The graphics are the highest step the computer is expected to hold at the frame rate
of the look you picked, with room for rain, night and heavier maps; ray tracing
only comes with *Beautiful*:

| Look | Frame rate aimed at | The picture gets lighter during a drive under |
| --- | --- | --- |
| Beautiful | 45 fps | 30 fps |
| Balanced | 60 fps | 45 fps |
| Smooth | the screen's, at most 100 fps (60 on a phone) | 60 fps |

These are aims, not promises: the map, the bus, the traffic and the weather all count.

Where FSR 3 or MetalFX is available, the setup turns it on at *Quality* if that reaches a higher
preset from Low or Medium, or ray tracing with *Beautiful*, and off again when it is no longer
needed. It leaves DLSS, FSR 4 and FSR 1 as you chose them, and does nothing about upscaling in VR or
on three screens. Upscaling starts with the next start of the game. The very first start of the game
never turns it on.

The next drive then checks the real frame rate, as *Optimise for my PC* does. **Restore my previous
settings** beside it brings every setting back. Asked again later, it also goes by the frame rates
of your last drives, so it learns what your computer really does on the maps you drive. The very first start of the game uses the same
measurement with *Balanced*.

**Optimise for my PC** measures your next drive for about a minute and adjusts the graphics to
reach the frame rate you aim at (*Automatic* is the screen's rate, or 60 to 144 fps). Your
settings are saved first; **Restore my previous settings** brings them back.

## Light and shadows

### Light has shadows

**Light has shadows** (`light_shadows`, Enhanced, default *Off*):

- **Street lamps and vehicles** (`street`): the twenty street lamps, floodlights and platform
  lights that light the view most each get a shadow map looking down from their head. The
  headlamps of your bus and of the cars in front of the camera get one along the road. Your own
  saloon's lamps get sixteen more, drawn in the bus's frame (seats, rails and panels cast shadows;
  moving parts are left out until they stop).
- **Every light** (`all`): spots that are no headlamp look along their own axis, and the two
  strongest lamps that shine every way get a cube map, so a wall far to their side also blocks
  them.

A pole, a car or a wall then keeps a lamp's light off what lies behind it, and the lamps' beams
in fog, rain and snow are cut by the same maps. In Enhanced the ground is lit by these lamps
only; the baked lamp pools of the map belong to Vanilla and Vanilla+. The maps are kept while
nothing in them moves and take about 8 MB at shadow size 2048 (33 MB at 4096).

### Street light, clouds and fog

| Option | What it adds | Cost |
| --- | --- | --- |
| **Street light** (`street_light`) | the shade of houses and trees over a street, and the light surfaces send each other | about 0.5 ms a frame (M4, 1080p) |
| **Cloud quality** (`cloud_quality`) | Low: the same clouds, a little grainier at the edges | Low saves about 0.8 ms |
| **Cloud shadows and light shafts** (`cloud_shadows`) | the clouds' shadow over a 9 km square, moving with the wind; sun shafts through gaps out to 7 km | |
| **Glow of lights** (`light_glow`) | lens glare round bright lights, halos in the night air | |
| **Volumetric fog** (`volumetric_fog`) | fog you can see the light in: shafts, mist banks, cloud shadows in the air | off saves about 1 ms |

**Street light** *Auto* turns it on except on a small or shared graphics chip, and the optimiser
turns it off when the graphics card is the limit.

### Other light options

- **Brightness** (`brightness`, 0–150 %): how bright the world's light is, on every map and in
  every weather; 100 % keeps the original look. It is a player preference in Graphics, not a
  property of the weather, so changing maps or loading a saved situation does not change it. An
  old `br=` in custom weather is still read and written, but no longer sets the brightness.
- **Road glare** (`road_glare`, 0–200 %): highlights of the sun, headlights and street lamps on
  roads and ground in Enhanced, wet roads included. Daylight is not changed.
- **Traffic headlight brightness** (`traffic_headlights`, 0–200 %): other vehicles' headlamp
  glow and beams on the road, in every mode. Your bus and street lamps are not changed.
- **Night brightness** (`night_brightness`): lifts the night in Enhanced, on top of the 1.4 stops
  it is always shown brighter than the eye would see it.
- **Nightmap glow** (`nightmap_glow`, Off to 4): soft glow and blur around surfaces lit by a
  night map in the main view of Enhanced, like an exterior display, but not a light map or an
  LED panel's own glow. Off by default; mirrors, photos, off-screen pictures and headset eyes
  keep their original look.
- **LED glow** (`led_glow`, 0–15): how bright an LED destination matrix's dots burn, with a halo.
- **LED mip strength** (`led_mips`, 0–4): how sharp an LED matrix stays. 0 gives the sharpest
  dots and the worst shimmer; 4 is calm; 1.3 keeps the dots a couple of pixels across.
- **OMSI's shadow meshes** (`shadow_blobs`): the flat blob under a vehicle (`[isshadow]`), laid
  on the road. Off, only the sun shadow map shades under a vehicle.
- **Shadows cast by** (`shadow_casters`): every solid mesh, or only the `[shadow]` meshes as in
  OMSI 2.
- **Shadow distance** (`shadow_distance`): the detailed shadows reach 140 m round the camera;
  beyond, up to 700 m, the coarse far shadow map takes only what is 6 m across or more
  (*Normal*). *Far* lets everything from 2 m (cars, trees, houses) cast there, *Farthest*
  everything from 0.6 m (posts, people). The far map is drawn every fourth frame, so the cost
  is small, and its shadows are softer, with texels of a third to two thirds of a metre.

## Rain, puddles and snow

### Rain quality

| Rain quality | Drops on the glass (Enhanced) | Spray | Falling streaks |
| --- | --- | --- | --- |
| **High** (default) | painted 30 times a second | every vehicle | full |
| **Medium** | 15 times a second | your bus only | half |
| **Low** | OMSI 2's texture rain (from the next bus loaded) | none | a quarter |

Vanilla and Vanilla+ use the bus's original texture rain at every rain quality,
without procedural player-window masks or their scene refraction. Settled window snow
and manual snow clearing remain available. Rain quality
still controls spray and falling streaks. Reload the bus after changing the
material's rain policy.

Rain and snow stay outside your bus's bounding box. Heavy rain darkens the day enough for the
saloon lights to matter.

### Spray

On a wet road every vehicle's tyres throw up spray, in every mode: a fan of water behind each
wheel and a mist that drifts and settles. It grows with the square of the speed and the depth of
the puddle, and a bus throws more than a car. Spray shows within 100 m of the camera, at most
1400 puffs at once, and never inside the bus you are in. Some stock vehicles also spray through
their own `[smoke]` on a road wet through.

### Puddles and Real-Time Reflections

Wet roads mirror what stands round them when **Reflective objects reflect** is above 0. The
setting is called **Puddles**, or **Real-Time Reflections** in Enhanced (`puddles`):

- **High** (default): traced up to 100 m at half the picture's size; your own bus (up to three
  coupled parts) is mirrored as real geometry out to 60 m.
- **Low**: within 40 m, at a quarter of the size, in half the steps.
- **Off**: no puddle reflections. Reflections on paint and glass stay.

From inside the bus they are seen through the windows, dimmed by the glass and the rain on it.
Dry and snowy roads and the mirrors draw none. On OpenGL the puddles show the sky only. Enhanced
also shades shallow rain ripples.

In Enhanced a wet road does not shine all over under the lamps. The film of water closes in the
road's hollows and wheel tracks, where a lamp lies as a soft streak; the asphalt between stays
dark. A damp road darkens before it starts to shine.

### Vehicle smoke

**Vehicle smoke** (`vehicle_smoke`): *All vehicles*, *Player only* (your bus and its sections) or
*Off*. It hides the vehicles' non-glowing smoke particles only. Scenery smoke, glowing effects
and spray keep their own settings. It works at once.

### Fireworks

**Fireworks** (`fireworks`): *Automatic*, *All*, *Fewer sparks* or *Off*. It is about the rockets of a
map's festive nights only: an object counts as fireworks when one of its glowing particle
emitters sets a burst off from the particles of another. Chimneys, fountains and flames are left
alone, and the bangs are heard in every case. All the fireworks of a map share a ceiling on the
particles in the air, 30 000 with *All* and 8 000 with *Fewer sparks*; as the sky fills, the far bursts
get thinner first. *Automatic* is *All* in Enhanced on a computer and *Fewer sparks* otherwise. *Off*
updates and draws none of them. It works at once.

### Snow

**Built-up snow on roads and roofs** (`road_snow`, off by default, not in Vanilla): while it
snows, snow builds up on roads and roofs, with ruts and tyre tracks, and thaws again. Off, the
weather's own road snow of OMSI 2 is used.

### Road dirt

**Road dirt on the vehicles** (`procedural_dirt`, on by default, Enhanced only):
every bus, including stock, DLC and old mod buses, gathers road dirt where it would land, with
no dirt texture of its own needed. It takes the place of the bus's own dirt overlay (OMSI's
`Dirt_Norm` layer): with the setting on the overlay is hidden, off the overlay shows as in OMSI 2,
never both. Vanilla and Vanilla+ always show the bus's own dirt.

- **Wet roads:** spray behind and above each wheel, on the lower sides and on the back, where
  the air behind the bus lays a film that reaches higher up.
- **Dry roads:** a thin dust all over, the roof included. Off the road it builds up fast, and
  wet ground throws up mud.
- **Winter roads:** grey slush and salt.
- **Rain** washes the dust off within minutes and the caked spray slowly; the wheels keep
  laying it on below. Wet dirt is darker and glossy, dry dirt matt.
- **Windows** get dirty too, and a dirty pane is harder to see through from inside as well.
- **The wash** (game menu, or a bus wash) cleans it along with OMSI's own dirt.

How fast it builds up: an hour on wet roads leaves the wheel arches and lower sides plainly dirty;
an hour on dry roads barely shows. Only the outside of the body is dirtied: surfaces near the
`.bus` file's `[boundingbox]` that face out of it. Interior panels, seats and the dashboard stay
clean. The `Dirt_Norm` and `DirtRate` variables are kept for the scripts, and the windscreen's
dirt that the wipers clear stays. Dirt is drawn on the six vehicle bodies nearest the camera that
have any. Modders can switch it off for a bus, change how fast it gathers, lay it out on a box of
their own and keep materials clean (see [Road dirt](MODDING.md#road-dirt)).
`OMSI_ROAD_DIRT` sets the dirt on every vehicle for pictures (see
[Debug flags](DEBUG_FLAGS.md)).

### Trees

**Windy trees** makes foliage sway in the weather's wind; its shadow keeps still unless **Moving
tree shadows** is on. **Detailed trees** stops leaf pictures showing as streaks close up and shades
the crowns, for a little graphics time.

## Upscaling

The picture can be drawn smaller and brought up to the window's size. **Settings → Graphics →
Upscaling** (`upscaler`):

| Upscaler | Where | When it applies |
| --- | --- | --- |
| **Standard (Catmull-Rom)** (`default`) | everywhere | at once, with the render scale |
| **AMD FSR 1** (`fsr1`) | everywhere | at once; *FSR quality* and *FSR sharpness* |
| **NVIDIA DLSS** (`dlss`) | Windows, NVIDIA RTX, DirectX 12 or Vulkan | next start |
| **AMD FSR 4** (`fsr4`) | Windows, Radeon RX 6000 and newer and some Ryzen AI chips, DirectX 12 or Vulkan | next start |
| **AMD FSR 3** (`fsr3`) | Windows, any card, DirectX 12 or Vulkan | next start |
| **Apple MetalFX** (`metalfx`) | Mac with Apple silicon, macOS 13+ | next start |

The temporal upscalers (DLSS, FSR 3 and 4, MetalFX) use the last frames and take the place of the
anti-aliasing and the render scale. Set them with **Upscaling quality** (`upscale_quality`):
*Native* (only smooths edges), *Quality*, *Balanced*, *Performance*, *Ultra performance*. They are
not used with a headset or a triple screen. Where one cannot start, `game.log` says why and the
picture is drawn without it.

### NVIDIA DLSS

DLSS is offered only when NVIDIA's DLLs are beside `openomsi.exe`. They are not part of the
openOMSI download. On Windows with an RTX card:

1. Open **Settings → Graphics**. **NVIDIA DLSS runtime (optional)** stands under *Upscaling*; press
   **Install NVIDIA DLSS** and read NVIDIA's licences (the buttons open them).
2. Tick the box to accept NVIDIA's Streamline and RTX/NGX terms.
3. Press **Install NVIDIA DLSS** below it.

The launcher downloads NVIDIA's official Streamline SDK 2.14.1 from NVIDIA's GitHub release,
checks its SHA-256 and each DLL's NVIDIA signature, and installs only `sl.interposer.dll`,
`sl.common.dll`, `sl.dlss.dll`, `nvngx_dlss.dll` and their licences. It then restarts to show
DLSS. NVIDIA's runtime still checks the card and driver when it starts.

### AMD FSR 3 and FSR 4

FSR 4 rebuilds the picture with a neural network: it is steadier and keeps more detail than FSR 3,
and takes more of the graphics card's time for it. Choose FSR 3 when the frame rate matters more.

FSR 4 is offered on the cards AMD lists: Radeon RX 6000 and newer, and the Radeon 880M, 890M and
8000S of the Ryzen AI chips. AMD's runtime has the last word when the game starts: where FSR 4
cannot run, FSR 3 takes its place. The frame rate's corner names the one that runs, and `game.log`
gives its exact version (`FSR upscaling: 4.1.2 for 2560x1440`). A newer FSR 4 in AMD's driver is
used by itself. FSR 3 stays FSR 3 on every card.

With both FSR backends installed, **Automatic** follows the usual Radeon choice of
[graphics API](#graphics-api). Frame generation needs DirectX 12.

For a 60 fps target, start with *Quality*, set **Minimum frame rate** to 60 and leave
**Lighten the picture when the card is slow** on. If the graphics card falls behind while
driving, the game tries *Balanced* and then *Performance*. At *Balanced* it can try
*Performance* directly. It measures the gain and restores quality when there is room.
Only the 3D scene changes size. The HUD stays at the window resolution and the saved
preset stays as chosen.

These FSR steps are skipped with frame generation, a fixed-scale override or a CPU
bottleneck. *Native* and *Ultra performance* remain manual choices. For a fixed FSR
quality, turn off **Minimum frame rate**. A busy simulation can limit the frame rate
even at the lowest resolution.

The Windows x64 package includes AMD's four FidelityFX SDK 2.4.0 DLLs, which AMD's licence lists
as MIT-licensed. FSR 3 is offered on any vendor's card where the runtime supports it.

### Licensing

openOMSI's own source, DLSS and FSR integration included, is AGPLv3. NVIDIA's and AMD's
binaries keep their own licences; installing NVIDIA's DLLs yourself gives you only the rights
NVIDIA grants. Details: [Upscaler licensing](UPSCALER_THIRD_PARTY_LICENSING.md)
and [NVIDIA DLL license scope](NVIDIA_DLL_LICENSE_SCOPE.md). For the hardware test plan, see
[Testing DLSS and FSR 3 and 4](UPSCALING_TESTS.md).

### Apple MetalFX

MetalFX is part of macOS: nothing to install. It scales up as far as the Mac's chip allows,
twice a side on most, so *Ultra performance* may be drawn at that size (`game.log` says so).
Glass and rain are passed to it as a mask on macOS 14.4 and newer. It is not offered on an Intel
Mac or on macOS 11 and 12.

### Frame generation

**Frame generation** (`frame_generation=metalfx`; macOS 26 or newer, with MetalFX upscaling on)
shows a generated frame between every two drawn ones, so 45 drawn frames a second show as 90.

- Motion looks smoother. The controls answer a little later (half a frame) and no faster than
  the drawn frames.
- Generated frames cost the chip time too: about 5 ms per million pixels on an M2. At the Mac's
  full resolution it can show fewer frames than without it.
- With V-sync on, the game draws half the display's rate.
- The HUD, menus and pause screen are not interpolated. Screenshots show drawn frames only.
- After 15 s, when two readings in a row find fewer than 30 drawn frames a second, the game turns
  it off for this drive and says so. Switching it off and on in the menu tries again.
- With the frame rate shown, the corner reads e.g. `90 fps (45 + FG)`.

It is switched in the game's menu without a restart.

## Graphics API

**Settings → Advanced → Graphics → Graphics API** (`graphics_api`, not on a Mac) names the
interface the game asks for first. The others follow, so a machine without it still starts.

| Platform | Automatic tries |
| --- | --- |
| Windows | DirectX 12, Vulkan, OpenGL, ANGLE (Vulkan first with a discrete AMD Radeon) |
| Linux, Android | Vulkan, then OpenGL |
| Mac, iPhone, iPad | always Metal |

After a lost device on Vulkan, *Automatic* keeps to DirectX 12 on that machine until the next
version, or until `~/.openomsi/vulkan-lost` is deleted.

**ANGLE (DirectX 11)** (Windows) runs OpenGL ES through Google's ANGLE on the card's DirectX 11
driver. It is for chips whose DirectX 12, Vulkan and OpenGL drivers are missing or broken (Intel
HD Graphics 2000–4000, AMD Radeon HD 5000/6000). It is tried last, and only when `libEGL.dll` and
`libGLESv2.dll` are beside `openomsi.exe`. The Windows x64 package ships them (there is no ARM64
build). With ANGLE the log names the adapter `ANGLE (…Direct3D11…)`.

## Memory and distances

- **Video memory** (`video_memory`): all the game keeps on the graphics card (textures, models,
  the picture). *Automatic* is nine tenths of a discrete card's memory, never more than the
  driver's budget. Big maps stay within it through compressed textures and tiles that free
  everything when they unload. OMSI's `texmemlimit` is not read.
- **Compress textures on loading**: loose pictures compressed to BC1–BC3.
- **DXT/BC textures stay compressed on the GPU**: off decodes them to RGBA, for a driver that
  mishandles block formats, at four to eight times the memory.
- **Far textures**: a compressed texture only tiles 400 m away or more use goes up without its
  finest one or two levels (never under 256 texels a side or eight texels a metre of what it is
  drawn on) and comes back whole as the bus nears or a camera zooms in on it, the idea of OMSI 2's
  `_#low` copies. One the bus
  has left 500 m behind for 20 seconds loses the same levels again. This does not
  depend on how full the card is; a full card also takes from what is 150 m away or more, and gives
  it back beside the bus or when there is room. `OMSI_NO_FAR_TEXTURES=1` turns it off.
- **View distance**: how far round the camera tiles stay loaded (1200 m by default), as a
  square of OMSI 2's neighbouring tiles: 9 at 300 m, 25 at 600 and 900 m, 49 at 1200 m, 225 at
  2500 m. A tile left behind stays until it is a tile and a half beyond that, or until there are
  more than 81 tiles in all (121, 225 and 289 at 1500, 2000 and 2500 m): then the farthest of
  those left behind go first. While the game runs under 20 fps, or the card is nearly full, a ring
  of tiles goes, and it comes back once there is room.
- **Object distance** and **Small objects**: how far and how small objects are still drawn.

## Mirrors

**Mirrors** (`mirror_size`) sets the resolution of the bus's mirror pictures (0 turns them off).
**Bus mirror refresh** (`mirror_refresh`) sets how often they are drawn: *None* (a frozen
picture), *Economical*, *Full* or *Every frame*. **Mirror quality** *As the picture* draws the
mirrors of an Enhanced picture with its light, sky and sun shadows; *Standard* uses plain light,
which costs a weak card less. **Shadows in the mirrors** and **Smoke and spray in the mirrors**
add those (both off).

### Mirror panels

Copies of the bus's mirrors can be laid over the picture, so the street behind is in view without
looking at the glass. A panel shows its mirror as the glass in the model does (turned over, or on
its side).

1. In the cab, press **Ctrl+M** to show or hide the panels.
2. Press **Ctrl+Shift+M** to start the editor. Each panel gets a yellow frame.
3. Arrange the panels with the keys below.
4. Press **Esc** (or **Ctrl+Shift+M** again) to end the editor and keep the layout.

| In the editor | What it does |
| --- | --- |
| left drag | move a panel |
| wheel / `Shift+wheel` | taller or shorter / wider or narrower |
| `[` / `]` | narrower / wider (the panel under the cursor) |
| `;` / `'` | shorter / taller |
| arrows | turn that panel's mirror |
| `Alt+arrows`, `Page Up` / `Page Down` | shift the mirror across and up, forward and back |
| `-` / `+` | narrow / widen its field of view |
| `R` / `Shift+R` | put this mirror / every mirror back as the bus has it |
| `Insert` | add a panel (main side mirrors first) |
| `Delete` | remove the panel under the cursor |
| `C` | show another mirror in it |

Outside the editor the panels are only pictures; mouse and keys work as always. The layout is
kept per bus in `~/.openomsi/mirror_hud.cfg`; mirror turns and fields of view per bus in
`mirrors.cfg`. **Settings → Camera → Mirror panels on the screen** gives a bus without a layout
its first panels.

The panels need the mirrors on (`mirror_size` not 0) and are redrawn at the *Bus mirror refresh*
rate. **Mirror panels every frame** (`mirror_hud_every_frame`) draws the panels' mirrors every
frame instead, at the cost of one mirror picture a frame per panel. Panels are not drawn in VR.

## Triple screen and VR

Two or three monitors as one wide view: [Two or three screens](triple-screen.md). OpenXR headsets on
Windows: [Virtual reality](VR.md). The settings for both are in
[Launcher and settings](LAUNCHER.md#outside-views-head-tracking-triple-screen-vr).

### Optional lightweight SSAO

Set `ssao_cheap=1` in `settings.cfg` (with `ssao=1`) to use raster AO at one quarter of each screen dimension with eight samples. Set `ssao_cheap=0` (default) for the existing half-resolution, twelve-sample AO. The launcher and in-game Graphics menu expose **Lightweight ambient occlusion (SSAO)**, and graphics profiles retain the choice. Restart the game after changing the setting. The option does not enable AO by itself or override Vanilla, OpenGL, ray-traced lighting, or weak-GPU restrictions. `OMSI_SSAO_CHEAP=1` remains available for A/B runs. On supported Android devices, compatible complete sRGB ASTC/ETC2 KTX mip chains can remain compressed using the existing GPU texture compression setting; otherwise the RGBA path remains available.

### Enhanced picture controls

In the **Advanced** view, Options → Display and memory → Colour grading offers live colour grade strength (0% disables automatic white balance, colour tint and selective foliage/sky grading), saturation (0–200%), and contrast (50–150%). The tone mapping control selects Default (AgX unless overridden by `OMSI_TONEMAP`), Natural, AgX, or PBR Neutral. Defaults retain the Enhanced picture, and Vanilla and Vanilla+ are unaffected. `OMSI_GRADE=0` still forces the automatic grade off; manual saturation and contrast remain independent.
