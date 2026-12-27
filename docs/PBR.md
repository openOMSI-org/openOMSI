# PBR materials

openOMSI can draw content with physically based materials: a normal map for fine relief, and
roughness, metalness and ambient occlusion maps for how a surface reflects light. This page is
for modders who want to add these maps to buses, objects and splines.

The maps are an addition. Content without them looks as it always did, and content with them
still works in OMSI 2, which ignores the extra files. PBR maps are drawn by Vanilla+ and Enhanced (see [Graphics](GRAPHICS.md)
and [PBR in Vanilla+](#pbr-in-vanilla) below). Vanilla uses the legacy lighting model,
ignoring normal, height and ORM maps and metallic/roughness lighting factors. Authored diffuse
colour, legacy specular highlights and environment maps remain available.

## Adding maps to a texture

No config file changes. Put the maps **beside the diffuse texture**, with the same name plus a
suffix, as Substance, Blender, Materialize and similar tools export them.

1. Take the texture the model uses, for example `Texture/bus.dds`.
2. Export the maps with the same base name and a suffix from the table below, for example
   `Texture/bus_nn.png` and `Texture/bus_orm.png`.
3. Start the game in Vanilla+ or Enhanced. Enhanced adds its HDR sky probe and soft shadows, and
   traced reflections with Real-Time Ray Tracing on.

| Map | Suffixes | Values |
|---|---|---|
| Normal (Direct3D, green down) | `_nn`, `_normal`, `_nrm`, `_normalmap`, `_normal_dx`, `_nn_dx` | Tangent space |
| Normal (OpenGL, green up) | `_nn_gl`, `_normal_gl`, `_nrm_gl`, `_normalgl`, `_normal_opengl` | Tangent space |
| Roughness | `_rr`, `_rough`, `_roughness`, `_rgh` | White = rough |
| Glossiness | `_gg`, `_gloss`, `_glossiness` | Inverse of roughness; used only without a roughness map |
| Metalness | `_mm`, `_metal`, `_metallic`, `_metalness`, `_mtl` | White = metal |
| Ambient occlusion | `_aa`, `_ao`, `_occlusion`, `_ambientocclusion`, `_ambient_occlusion` | White = open |
| Packed ORM | `_orm`, `_arm` | Red occlusion, green roughness, blue metalness |
| Packed ORM with height | `_ormh` | As `_orm`, the height map in its alpha |
| Packed MRA | `_mra` | Red metalness, green roughness, blue occlusion |
| Packed RMA | `_rma` | Red roughness, green metalness, blue occlusion |
| Height (parallax) | `_hh`, `_height`, `_heightmap`, `_disp`, `_displacement`, `_parallax` | White = high; a grey picture |

- File types: `.png`, `.tga`, `.dds`, `.bmp`, `.jpg`, `.jpeg`.
- Case does not matter. The suffix may also start with `-` instead of `_` (`bus-normal`).
- The maps may also lie in the same folder of another content root, for example a mod folder that
  adds maps to a texture of the OMSI 2 installation.
- A normal map must look like one (bluish). Otherwise it is ignored.

> **Note:** The short suffixes are **doubled letters** (`_nn`, `_rr`, `_mm`, `_aa`, `_gg`). OMSI
> mods already use single letters for other purposes (`_n` is often a night map), so a single
> letter is never taken as a PBR map.

## Ground, splines and crossings

The same suffix table works on a spline's or a crossing's ground texture. For example, put
`asphalt_nn.png` beside `asphalt.bmp` to give the road its own normal map. On terrain the map is
read by the **Enhanced** renderer just as on a bus: the green channel follows
the suffix's convention (Direct3D green down, OpenGL green up), and a map whose green looks wrong
can be renamed with `_gl` to invert it. A supplied normal or bump map always wins over generated relief.

With the **Ground bump from texture** graphics option (`ground_bump`, off by default) an Enhanced
renderer also gives the map's **terrain** that has **no** normal or bump map fine relief from the
diffuse texture's own luminance: grit in soil and pale blades in grass become small slopes in the
surface normal, so a low sun or a headlight picks them out. The slopes are taken one texel apart in
the tiled picture and are clamped, so a hard-edged texture cannot tip the ground over. There is no
extra file for a map maker to supply for this path. A uniform picture has no gradient and keeps its
flat normal, and the classic renderers keep the original flat ground. This generated relief applies
only to terrain; road splines and crossings need a supplied normal map to get the same detail.

### Size and memory

- PBR maps are kept at up to 4096 pixels per side.
- They are stored uncompressed, because a normal map does not survive DXT1 compression. Use them
  where they are seen up close.
- The separate maps are packed into one occlusion/roughness/metalness texture on the GPU.

## Factors without textures

A material can also be given its PBR values as numbers, for surfaces that are the same all
over (a polished reflector, a rubber seal, a painted rail), without making texture files. Put
the keywords after the `[matl]` they belong to in the model `.cfg`, one value per line, as the
other `[matl_*]` commands. OMSI 2 does not know these keywords and skips them; every openOMSI
renderer draws them all.

```
[matl]
reflector.bmp
0

[matl_basecolor]
0.9
0.9
0.92

[matl_metallic]
1

[matl_roughness]
0.08
```

| Keyword | Lines | Values |
|---|---|---|
| `[matl_basecolor]` | red, green, blue | 0..1, sRGB (as a colour picker shows it) |
| `[matl_metallic]` | metalness | 0 (dielectric) .. 1 (metal) |
| `[matl_roughness]` | roughness | 0 (mirror) .. 1 (matt) |
| `[matl_normal_strength]` | factor | 0 (flat) .. 4; 1 the map as painted |
| `[matl_occlusion_strength]` | factor | 0 (none) .. 1 (the whole map) |

How a factor works with a map, as in glTF:

- **Base colour** multiplies the diffuse texture (and the `.o3d` material's colour). A slot
  without a texture takes it as its whole colour.
- **Metalness and roughness:** with a map the map's value is multiplied by the factor, without
  one the factor is the value. Either replaces the values derived from OMSI's files (the table
  below), so a material with a factor reflects the sky as a mapped one does.
- **Normal strength** scales the normal map's slopes; without a normal map it does nothing.
- **Occlusion strength** blends the occlusion map towards white; without a map it does nothing.
- A value out of range is taken to the nearer end. A `[matl_item]` takes the factors it does
  not set from its slot's `[matl]`, and the last keyword of a kind counts.

A material without these keywords looks exactly as before.

### glTF models

A `.gltf` or `.glb` material's `metallicFactor` and `roughnessFactor` are taken as
`[matl_metallic]` and `[matl_roughness]` when the material has no metallic-roughness texture
(that texture is not read; put the maps beside the base colour texture instead). Keywords in
the `.cfg` take precedence. The base colour factor is the `.o3d` material colour, as before.

## Emissive materials

A material can give off light of its own, with a colour and a brightness that need not be
those of its texture: a halogen filament, an LED, a dashboard lamp, a display. The scripts can
switch it, dim it and change its colour, and it can fade up and down as a bulb does. OMSI 2
skips the keywords. The **Enhanced** renderer draws the light in HDR: it is
brighter than white where it is strong, blooms by its brightness and keeps its colour. Vanilla
and Vanilla+ draw it too, laid on as a light map is and held at white: a strength of 1, or
200 cd/m² and more, shows the full colour, by day as by night, without the bloom.

```
[matl]
bulb.bmp
0

[matl_emissive]
1
0.9
0.8
40
lights_main

[matl_emissive_kelvin]
3200
filament

[matl_emissive_fade]
0.12
0.25
```

| Keyword | Lines | What it does |
|---|---|---|
| `[matl_emissive]` | red, green, blue; strength; optional variable | The light's colour (sRGB 0..1) and strength. 1 is as bright as a lit display; higher values are HDR (like glTF's `KHR_materials_emissive_strength`). The variable (or a number) scales it from 0 (off) to 1 (full). |
| `[matl_emissive_nits]` | luminance | The brightness in physical units, cd/m², in place of the strength. The colour then only sets the tint. |
| `[matl_emissive_kelvin]` | temperature; optional variable or `filament` | The colour of a black body this hot (K) in place of the colour. A variable gives the temperature from the script. `filament`: the temperature follows the level, as a bulb's filament does: red-orange while it warms up or cools down, the given temperature at full power. |
| `[matl_emissive_texture]` | file | Where and in which colour it shines (rgb, times the colour). Without one the whole slot shines through its diffuse texture. |
| `[matl_emissive_fade]` | seconds up; optional seconds down | The level follows the variable with this lag (63 % of a change in that time). |

- Any of these keywords makes the slot emissive; what is left out stays at white, strength 1,
  full level, no fade.
- **Physical units.** The renderer's radiance unit is 10 000 cd/m², exposed with the scene, so
  a luminance is as bright against its surroundings as it would be: a white LED panel of a few
  hundred cd/m² glows softly by night and is hardly seen in the sun; a halogen filament
  (about 2 x 10^7 cd/m²) burns white in any light.
- **Artist's strength.** It is held against the eye's adaptation as the bus's screens and
  `[matl_glow]` are (strength 1 = `[matl_glow]` value 4).
- The texture uses the light map's slot. A slot with a `[matl_lightmap]` or a `[matl_glow]` keeps
  those; its emission is then not driven by variables and has no texture of its own.
- The variables come from the vehicle's scripts, or from a scenery object's (`.sco`) own
  script; an object without one shines at full level.
- The emission is the material's look. It does not light the surroundings: put a
  `[light_enh]`, `[interiorlight]` or `[spotlight]` beside it for that, switched by the same
  variable.

## Making maps for a map or a bus

Content without maps can get them from its own textures. On the launcher's **Mods** page, the
**PBR maps** card makes them for a map or a bus on this computer:

- a normal map and a roughness map for each texture of a map's scenery, splines and ground.
  Buildings and other objects get a light relief: a facade is a photograph, and its painted
  windows and shadows are no dents in the wall. So do asphalt and concrete, by their names;
- a height map (in the packed map's alpha, `_ormh`) for the ground, the splines and the objects that are roads (a crossing,
  a bus station: told by their meshes, which lie flat), from which the Enhanced picture draws
  cobbles, paving joints and kerbs with real depth (parallax occlusion mapping);
- a surface for each texture: from its `.cfg` and its name (glass, water, metal, paint and
  tiles only by whole words, so `WaterlooStation` stays stone), else matt where it is green
  all over (leaves, grass);
- for a bus, no relief (its panels stay smooth), only roughness and metalness;
- a sharper texture, four times the size for roads, paths and buses and twice for a map's other
  objects, at most the **Largest texture** (automatic:
  4096 px for roads, paths and buses, 2048 px for other objects). Signs and lettering keep their texels and get no relief.
  It is written with its whole mip chain, as DXT1 when it is opaque and BC7 when it has
  transparency (the size of DXT5, with cleaner colour), so the game loads it as it is.

The maps go into a mod folder of their own, `Mods/PBR - <name>` in the content folder, with a
note `openomsi-pbr.txt` in it. The game uses them from its next start; deleting the folder (the
card's delete button) takes them out again. The original textures and the OMSI 2 folder are
never changed. A cancelled run keeps what it made, and making the maps again goes on from there.
The maps are derived from the authors' textures: do not pass them on without their permission.

The AI maps and the sharper textures come from Kim2091's PBRify models (CC0, made for NVIDIA's
RTX Remix), run with ONNX Runtime on the graphics card (DirectML on Windows). The Windows x64
release brings the quick ones and ONNX Runtime beside the game and uses Windows' own DirectML.
Elsewhere, or for other models, they are read from a `pbr-models` folder beside the game or in its
content folder, which goes before the release's (put every file wanted in it):

| File | What it is |
| --- | --- |
| `1x-PBRify_NormalV3.onnx`, `1x-PBRify_RoughnessV2.onnx` | the normal and roughness models |
| `1x-PBRify_Height.onnx` | the height model (optional: without it no height maps) |
| `4x-PBRify-UpscalerV4.onnx` | the fine upscaler (a DAT2 transformer, exported at a 128 px tile: some twenty times slower, cleaner; only with `--pbr-fine`; in no release) |
| `4x-PBRify_UpscalerSPAN_Neutral.onnx` | the quick upscaler, the default (without it the textures stay as they are) |
| `onnxruntime.dll` | ONNX Runtime (its DirectML build; a `DirectML.dll` beside it is used before Windows' own; `libonnxruntime.so` / `.dylib` elsewhere, on the processor) |

The author publishes the models for PyTorch; `scripts/pbr-models.py` converts them.

Without the models the maps are made the simple way: relief from the texture's brightness and a
roughness by its surface, no sharper textures. The same runs from the command line:

| Option | What it does |
| --- | --- |
| `--pbr-map <map>` / `--pbr-vehicle <folder or .bus>` | what to make maps for |
| `--pbr-texture-size <px>` | the largest side of a texture made |
| `--pbr-upscale <n>` | how many times larger a texture is made (default 4 for roads, paths and vehicles, 2 for a map's other objects; 0: not at all) |
| `--pbr-redo` | make every map again (only in a folder an earlier run made) |
| `--pbr-fine` | the fine upscaler instead of the quick one (the card's **Sharper textures: Best**, shown when the model is there) |
| `--pbr-classic` | the simple way, without the models |
| `--pbr-models <folder>` | the models from another folder |
| `--pbr-to <folder>` | write somewhere else than `Mods/PBR - <name>` |

## Tips

- Export at the diffuse texture's resolution, or half of it.
- Prefer one packed `_orm` file to three separate maps: one file is read instead of three.
- Save `_nn`, `_orm` and `_ormh` as BC7 `.dds` with mipmaps: they go to the graphics card as they are
  and take a quarter of the memory of any other file.
- Check the green channel of a normal map. If dents look like bumps, add or remove `_gl`.

## What the maps do

- The **normal map** bends the surface normal. The tangent frame is computed per pixel, so the
  `.o3d` needs no tangents.
- **Roughness** sharpens or blurs the reflections of the environment and the sun's highlight.
- **Metalness** tints the reflection with the diffuse colour and darkens the diffuse part.
- **Occlusion** darkens the ambient light only.
- The **height map** gives the surface relief by parallax occlusion mapping: the texture is
  looked up where the view ray meets the relief, so cobbles, brick joints and tread plates
  hide what lies behind them as the view moves. The relief is 2.5 cm deep, whatever the
  texture's scale. It is stored in the alpha of the occlusion/roughness/metalness map (made
  for it when there is none).
- A `[matl_envmap]` strength still scales the reflection.
- Without a roughness map, the diffuse texture's alpha still works as OMSI's reflection mask.

## Materials without maps

Without maps, the material is derived from OMSI's own files:

| OMSI material | Roughness | Reflectance (F0) |
|---|---|---|
| Terrain | 0.92 | 3 % |
| Vehicle with an `.o3d` specular power *p* | ((2 / (p + 2))^½)^½, clamped to 0.4-0.9 | 4 % |
| Vehicle without specular power; scenery, whatever its power (mostly the exporter's default) | 0.8 | 4 % |
| Leaves, fences (alpha-tested) | 0.7, no reflection | 4 % |
| Paint with `[matl_envmap]` | 0.06 (polished) to 0.8 (satin), from the envmap mask's share | Clear coat matching the share; metal only where its own mask says so |
| Glass (blended pane) | 0.04 | 4-90 %, from the pane's alpha and envmap factor |
| Map water | 0.06 plus ripples | 2 % |

## Weather on surfaces

| Weather | Effect |
|---|---|
| Rain | Porous (rough) surfaces darken as they soak. Upward faces turn glossy, walls much less. Roads with `[moisture]` go dark and smooth, with puddles in low spots. |
| Snow | Covers upward faces, matt (roughness 0.95). |
| Thin cloud or high veil | Part of the sun's light comes from the whole sky. Shadows fade and the light goes flat. |

## The lighting model

The Enhanced renderers light every surface, with or without maps, with the metal/roughness
model of current engines:

- **Specular:** GGX microfacets, height-correlated Smith visibility and Schlick's Fresnel. F0 is
  4 % for a dielectric and the diffuse colour for a metal. Multiple scattering is compensated,
  so a rough metal is not darker than its colour.
- **Diffuse:** Lambert, with only the energy the specular reflection leaves. A surface never
  sends out more light than it receives.
- **Ambient:** the sky and the street reach a surface through the split-sum approximation (a
  pre-blurred sky probe and an analytic DFG term). Ambient occlusion and, under a normal map, the
  horizon of the real surface darken creases.
- **Specular antialiasing:** roughness is widened where the normal changes within a pixel, so
  fine relief and polished curves do not sparkle.
- **Colour:** textures are read as sRGB. PBR maps are read as linear data.

In Enhanced with **Real-Time Ray Tracing** on, reflections are traced. Each noticeably reflective pixel
sends a ray along its GGX lobe, and the rays are gathered over frames and neighbouring pixels.
A rough surface gets a blurred reflection of the real street; glass, chrome or a wet road gets a
sharp one, each as strong as its Fresnel term says.

## PBR in Vanilla+

Vanilla+ draws PBR content with the metal/roughness model, inside OMSI 2's lighting.
Vanilla ignores this lighting model, including PBR normal/height maps and ORM; its base-colour
factor is retained as ordinary diffuse colour, and legacy envmap, bump and specular stay intact.
A fixed Vanilla gameplay session skips discovery, decoding and upload of PBR maps;
restart in Vanilla+ or Enhanced to use them. The legacy bump and environment textures
and diffuse base-colour factors remain available. A material without PBR maps or factors is drawn exactly as before, so stock content
keeps the OMSI 2 look.

- **Normal map:** bends the normal for the sun, the light from above, the map's lamps and the
  vehicles' lights. The sun's shadow keeps the mesh's own normal. A normal map alone keeps
  OMSI's own highlight and `[matl_envmap]`.
- **Height map:** parallax occlusion mapping, as in Enhanced.
- **Occlusion:** the map darkens the sky and ambient light, together with SSAO where it is on.
- **Roughness or metalness** (a map or a factor): the surface is lit as a PBR surface. The sun,
  the map's lamps and the vehicles' lights give GGX highlights (the sun's in its shadow), and the
  sky gives a split-sum reflection. A material with `[matl_envmap]` reflects its sphere map,
  blurred by the roughness and scaled by the envmap strength, in place of the sky. The sphere
  map is a daylight photo, so it is lit by the scene's sun, sky and ambient light: by night a
  polished surface is dark. These replace the `.o3d` specular highlight and
  OMSI's environment stage. A metal has no diffuse colour and reflects in its texture's colour;
  a dielectric's diffuse light is reduced by what its reflection takes.
- **Light levels:** OMSI's light colours (the `envir.cfg` sun, sky and ambient, the lamps) are
  numbers Direct3D multiplies into the gamma-encoded texture. The diffuse part stays on that
  scale, as for every other material. The reflections are added in linear light, with each
  light's colour decoded, so a highlight is as bright against the diffuse picture beside it as
  in Enhanced. The low-range picture holds them at white; there is no bloom.
- Without the Enhanced sky probe, the reflected sky is OMSI's sky colour, fog colour and ambient
  light from zenith to horizon, the same sky the rain on the panes reflects.
