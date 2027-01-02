# Modding

This page is the starting point for people who make buses, maps and objects for openOMSI. It
lists what openOMSI reads exactly like OMSI 2, which OMSI 2 limits it lifts, and the keywords it
adds, with links to the detailed pages.

## OMSI 2 content works as it is

openOMSI reads OMSI 2 content without conversion: `.bus`, `.ovh`, `.sco`, `.sli`, `model.cfg`,
`.o3d`, `.x`, `.osc` scripts, varlists, sound configs, maps, timetables and depot files. A mod made
for OMSI 2 needs no changes.

Everything on this page is an addition. A file that uses an openOMSI keyword still loads in
OMSI 2, which skips lines it does not know. Extra values written after the ones OMSI 2 reads are
ignored there too.

- Weather-appropriate pedestrian clothing uses the human model's existing `.cti` clothing
  variants. Prefix an item's name with `openomsi-weather:` and use `warm`, `cold`, `winter`,
  `rain`, or the combined `warm-rain`, `cold-rain`, and `winter-rain` tags. Warm outfits are
  selected at 15 °C or below, cold outfits at 5 °C or below, and winter outfits in the map's
  winter season; rain tags are selected while rain is falling. Cold outfits can include the
  model's warm footwear and headwear where its assets support them. A combined tag takes
  priority, with the closest available outfit used as a fallback. Untagged items remain ordinary
  random clothing variants. To reuse an existing variant, keep its texture mappings and rename its
  CTC item, for example to `openomsi-weather:cold`; no replacement textures are required. These
  items should provide complete clothing textures for that look.

- File formats in detail: [File formats](FORMATS.md).
- Installing mods and the content folder: [Mods](MODS.md).

## Limits openOMSI lifts

| Area | OMSI 2 | openOMSI |
|---|---|---|
| Memory | 32-bit program, about 2 GB of address space | 64-bit, no address-space limit |
| Texture size | Limited by memory and Direct3D 9 | Up to 16384 × 16384, halved until the card accepts it |
| Texture formats | BMP, TGA, JPG, DDS (DXT1-5) | Also DDS DX10 (BC4-BC7, float), KTX, PNG, WebP, EXR and more ([list](#textures)) |
| Interior lamps per mesh | 4 | Up to 63 |
| Spotlights on a vehicle | One at a time (`Spot_Select`) | Plus any number of `[spotlight_2]` and `[spotlight_cookie]` lamps |
| World lights | Few at once | Up to 32 point and spot lights per 25 m square, nearest first |
| Interior lamps per vehicle | Limited | No limit, drawn per pixel |
| Mesh visibility | One `[visible]` condition counts | Ranges, negation and groups of conditions |
| Passenger doors | 8 entries, 8 exits | 16 entries, 16 exits |
| Ticket validators | Only the last `[stamper]` is used | Every `[stamper]`, nearest to the passenger's door |
| Passenger places | Always available | Can be switched by a script variable |
| Meshes, materials, `[matl_change]` items, `[CTC]` entries, cameras, doors, passenger places, wheels, axles | Limited counts | No limit |
| Script variables and string variables | Limited count | No limit |
| `.o3d` with 32-bit indices | Limited | Full vertex and face count |
| Script texture, `[htmltexture]`, `[texttexture]` size | Limited | Any size the graphics card accepts |
| Suspension | Coil spring and damper | Coil, progressive, leaf or air, per axle |
| Model formats | `.o3d`, `.x` | Also glTF/GLB, FBX and OBJ |

## New keywords

Each keyword is described in a section below or on its own page.

### Model files (`model.cfg`, object models)

| Keyword | What it does | Details |
|---|---|---|
| `[visible_range]` | Shows a mesh while a variable is inside a range | [Visibility](#mesh-visibility) |
| `!` and `\|\|` in `[visible]` | Negate a condition, start an alternative group | [Visibility](#mesh-visibility) |
| `[spotlight_2]` | An extra switchable spotlight (pair or single) | [Lights](#extra-spotlights) |
| `[spotlight_cookie]` | A spotlight whose beam is a picture | [Lights](#picture-spotlights) |
| `[matl_glow]` | A material that is its own light source | [Glowing materials](#glowing-materials) |
| `[light_emitter_interior]` | A light-mapped mesh lights the saloon | [Light-emitting meshes](#light-emitting-meshes) |
| `[led_glow_effect]` | How strongly an LED panel's dots glow | [Glowing materials](#glowing-materials) |
| `[matl_emissive]`, `[matl_emissive_nits]`, `[matl_emissive_kelvin]`, `[matl_emissive_texture]`, `[matl_emissive_fade]` | A material's own light: colour, HDR strength or cd/m², temperature, script control and fading | [Emissive materials](PBR.md#emissive-materials) |
| `[matl_basecolor]`, `[matl_metallic]`, `[matl_roughness]`, `[matl_normal_strength]`, `[matl_occlusion_strength]` | PBR values of a material without texture maps | [PBR materials](PBR.md#factors-without-textures) |
| `[matl_nodirt]` | A material that takes no road dirt | [Road dirt](#road-dirt) |
| `[htmltexture]`, `[useHtmlTexture]` | A display drawn from an HTML page | [HTML textures](HTMLTEXTURE.md) |
| `[navigatortexture]`, `[useNavigatorTexture]` | A GPS screen showing the navigator | [Navigator textures](NAVIGATORTEXTURE.md) |
| More than four numbers in `[illumination_interior]` | More interior lamps per mesh | [Interior lamps](#interior-lamps) |

### Vehicle files (`.bus`, `.ovh`)

| Keyword | What it does | Details |
|---|---|---|
| `[add_camera_reflexion_static]` | A fixed camera for a CCTV or reversing screen | [Camera screens](#camera-screens) |
| `[suspension]` | Leaf, air or progressive springs per axle | [Suspension](SUSPENSION.md) |
| `[vehicle_script]` | A Lua or `.oop` script that belongs to the vehicle | [Plugins](PLUGINS.md) |
| `[procedural_dirt_off]`, `[procedural_dirt_rate]`, `[procedural_dirt_box]` | The vehicle's road dirt: off, how fast, its layout | [Road dirt](#road-dirt) |
| `[accessible]`, `[accessible_ramp]`, `[accessible_platform]`, `[accessible_ramp_trigger]` | The bus is wheelchair-accessible, and how a wheelchair gets in (step-free, ramp, lift) | [Accessible buses](#accessible-buses) |
| `[damage_off]`, `[damage_stiffness]`, `[damage_max_depth]`, `[damage_no_scratches]`, `[damage_rigid]`, `[damage_glass]`, `[damage_engine]`, `[damage_engine_none]`, `[damage_engine_toughness]`, `[damage_smoke]` | How the vehicle takes realistic damage | [Damage](#damage) |
| `[trolley_pole]`, `[trolley_rheostat]`, `[trolley_async]` | Trolley poles and electric drive | [Trolleybuses](TROLLEYBUS.md) |
| `[rail_class]`, `[rail_power]`, `[rail_traction]`, `[rail_brake]`, `[rail_coupler]`, `[rail_body_osc]`, `[pantograph_var]`, `[pantograph_trigger]` | Rail vehicle behaviour | [Rail](RAIL.md) |

### Passenger cabin (`passengercabin.cfg`)

| Keyword | What it does | Details |
|---|---|---|
| Two extra lines after `[passpos]` | Switch a place on and off, report who sits there | [Passenger places](#passenger-places) |
| Several `[stamper]` blocks | One validator per door | [Ticket validators](#ticket-validators) |
| `{wheelchair}` after a standing `[passpos]`, `[wheelchair_path]` | The wheelchair bay and its dedicated way in and out | [Accessible buses](#accessible-buses) |
| `{preferential}` after a seated `[passpos]` | A preferential seat | [Accessible buses](#accessible-buses) |

### Scenery objects (`.sco`)

| Keyword | What it does | Details |
|---|---|---|
| `[lua_script]`, `[lua_range]`, `[lua_rate]` | Lua or `.oop` logic for map objects | [Object scripts](OBJECT_SCRIPTS.md) |
| `[htmltexture]` in the object's model | A sign or screen drawn from HTML | [HTML textures](HTMLTEXTURE.md#scenery-objects) |

### Files in a map folder

| File | What it does | Details |
|---|---|---|
| `radio.cfg` | The map's own radio stations and frequencies | [Map radio](#map-radio-stations) |
| `openomsi_weather.cfg` | Live weather of a real place | [Weather](WEATHER.md) |
| `openomsi_climate.cfg` | Monthly climate for natural weather | [Climate](#climate-of-a-map) |
| `trolley.txt` | The overhead wire | [Trolleybuses](TROLLEYBUS.md) |
| `openomsi-realmap/` | A pre-built map picture for the navigator and city map | [Map packages](MAP_PACKAGE.md) |
| `openomsi-career.json` | People and events of the map's own for careers | [Career events](#a-maps-own-career-events) |
| `dependencies.json` | Signed publisher packs the map needs | [Publisher packs](PUBLISHER_PACKS.md) |

### A map's own career events

A map can bring people and events to the [careers](LAUNCHER.md#career) made on it, in a file
`openomsi-career.json` beside its `global.cfg` (UTF-8, 512 KB at most). Every part may be left out:

```json
{
  "people": { "tutor": "Hanna Krause", "dispatcher": "Jo Weber", "trainee": "Mika Lange", "rival": "Kai Blitz" },
  "regulars": ["Olga from the bakery", "Professor Stein"],
  "events": [
    {
      "who": "Olga from the bakery",
      "line": "5",
      "text": "The oven is broken and I have forty rolls to deliver. Can I put them beside you?",
      "answers": [
        { "text": "Of course", "reply": "The whole bus smells of rolls.", "reputation": 3, "money": -5 },
        { "text": "Sorry, no", "reply": "Then I will walk.", "reputation": -2 }
      ]
    }
  ]
}
```

- `line` limits an event to one line; without it the event can come on any.
- An answer may change `money` (-300 to 300), `reputation` (-10 to 10) and `trust`, the dispatcher's
  (-10 to 10); larger numbers are brought back to these. An event has one to three answers.
- The texts are shown as they are written, in the map's own language.
- The file is read when a career begins on the map or moves to it.

### Script variables and callbacks

| Name | What it is | Details |
|---|---|---|
| `PAX_Entry8_Open` … `PAX_Entry15_Open`, the same with `_Req` and for `PAX_Exit` | Doors 9 to 16 | [Doors](#passenger-doors) |
| `PAX_Entry<n>_Busy`, `PAX_Exit<n>_Busy` | Someone stands in the doorway | [Doors](#passenger-doors) |
| `articulation_<n>_damping` | The joint's damping, declared in a varlist and set by the script; declared, it takes the place of the realistic model's own | [Articulation](FORMATS.md) |
| `PAX_Ramp_Req`, `PAX_Ramp_Ready` | The ramp or lift is asked for / reported ready | [Accessible buses](#accessible-buses) |
| `ev_Stamper<n>`, `PAX_Stamper_Used`, `PAX_Stamper<n>_Used` | A ticket was stamped at validator *n* | [Ticket validators](#ticket-validators) |
| `(M.V.GetRadioName)`, `(M.V.GetRadioSong)` | The radio's station and song | [Bus radio display](#bus-radio-display) |
| `Snd_Radio_Text` | Station and song text for a radio display | [Bus radio display](#bus-radio-display) |
| `Till_Total`, `Till_Piece_<k>` | With *The change can run out* on: the value of the money in the driver's till, and how many of piece *k* it holds (from 0: the coins, then the notes, in the order of the map's money system); 0 while it is off | [Driving](DRIVING.md) |
| `Trolley_Pole<k>_Elev`, `Trolley_Pole<k>_Azim` | Trolley pole angles | [Trolleybuses](TROLLEYBUS.md) |
| `wind_spd`, `wind_dir`, `directional_light` | The map's wind and the sun's altitude as numbers a script can read | [Weather and orientation in scripts](#weather-and-orientation-in-scripts) |
| `(M.V.GetRoll)`, `(M.V.GetPitch)`, `(M.V.GetYaw)`, `(M.V.GetRoadGradientAngle)`, `(M.V.GetRoadGradientPercent)` | The vehicle's angles and the road's slope | [Weather and orientation in scripts](#weather-and-orientation-in-scripts) |
| `Damage_Engine`, `Damage_Body`, `Damage_Front`, `Damage_Rear`, `Damage_Left`, `Damage_Right`, `Damage_Glass`, `Damage_Misfire`, `Damage_Repair` | The realistic damage, read and set by scripts | [Damage](#damage) |

## Textures

- Textures up to 16384 × 16384 pixels load. If the graphics card cannot take that size, the
  texture is halved until it fits.
- A file is read by its content, whatever its extension says.
- A texture named in a model (`bus.bmp`) is looked for as `bus.dds` first, then under its own
  name, then as `.bmp`, `.tga`, `.jpg`, `.png`, `.jpeg`, `.webp`, `.tif`, `.tiff`, `.gif`,
  `.ktx2`, `.ktx`, `.qoi`, `.hdr`, `.exr` and `.pnm`.
- A texture keeps its full resolution within 150 m of the camera, so a bus's own 4K textures
  stay sharp. Distant scenery loses detail only when video memory runs out (the video memory
  setting, see [Graphics](GRAPHICS.md)). This replaces OMSI's `[texmemlimit]`.

Supported formats:

| Format | Variants |
|---|---|
| DDS | OMSI's DXT1-5 and uncompressed; DX10 header with BC4, BC5, BC6H, BC7; R10G10B10A2, R11G11B10 float, R9G9B9E5, 16- and 32-bit float, 16-bit channels, B5G6R5, B5G5R5A1, B4G4R4A4, R8G8, R8, A8; DX10 cube maps; ATI1, ATI2, BC4U, BC5U, RXGB; Direct3D float formats |
| KTX 1, KTX 2 | RGBA8, BC1-BC7, ETC1, ETC2/EAC, ASTC (not supercompressed) |
| Others | PNG (also 16-bit), JPEG (also progressive and CMYK), BMP, TGA, WebP, GIF, TIFF, QOI, OpenEXR, Radiance HDR, ICO, PNM, farbfeld |

For a two-channel normal map (BC5, ATI2), the z component is rebuilt from x and y.

### PBR maps

Normal, roughness, metalness and occlusion maps placed beside a texture are picked up
automatically. See [PBR materials](PBR.md).

## Liveries

Repaints (`.cti` files in the model's `[CTC]` folder) work as in OMSI 2. openOMSI adds three things.
OMSI 2 passes over the items it does not know, so give such a livery a name of its own.

**Only the new paint.** Name the picture after the texture it is laid over, with `.paint.png` behind
it: `EN92_1.tga.paint.png` for `EN92_1.tga`. The game takes the texture the player has and paints its
bodywork; lamps, windows, seams, dirt and reflections stay. You share nothing of the original.

| Alpha of the paint | What it covers |
|---|---|
| 0 | Nothing |
| 128 | The bodywork: everything in the texture's most common colour, light or shaded |
| 255 | Everything, for letters over a seam or to hide an old logo |

The finished picture has the paint's size, so a 2048 px paint on a 1024 px texture has sharp letters.
The original texture is looked for in the `.cti`'s folder and in those above it.

**Any texture.** The second line of an `[item]` may be the file name of a texture of the model instead
of a `[CTCTexture]` slot, for a rim, a seat or the dots of a display.

**A page for the display.** `\S:n` as the slot gives script texture n (counted from 0) an
[HTML page](HTMLTEXTURE.md), which is shown in place of what the bus's scripts draw there. `\S:n` as
the *picture* of an item shows script texture n itself, so the page's colours are seen and not only
its shape:

```text
[item]
My livery
\S:1
display.html

[item]
My livery
vmatrix_voll.bmp
\S:1
```

*openOMSI Test Bus* uses all three; its files are in `crates/omsi-cfg/src/builtin/Vehicles`.

## Models

### Model formats

A `[mesh]` (and every other place that names a mesh) may point to a **glTF/GLB**, **FBX** or
**OBJ** file as well as `.o3d` and `.x`. The format is detected from the file's content.

- The model is read as the modelling tool shows it: exported from Blender with the vehicle's
  front along +Y, as for an `.o3d`.
- Units are metres. FBX files may use any unit.
- Every node's transform is applied.
- Materials keep their base colour and colour texture. The material is named after the
  picture's file name, so `[matl] <picture> <n>` in the `.cfg` works as for an `.o3d`.
- A texture is found beside the model or in a `texture` folder beside it. A texture packed into
  a `.glb` or `.fbx` is read from the file.
- Skins (bone names and weights) and blend shapes are kept.
- FBX can be ASCII or binary of any version. OBJ reads its `.mtl` (`Kd`, `d`, `map_Kd`) and any
  polygon.

`.o3d` files with 32-bit indices (the long-index flag) are drawn with their full vertex and face
count.

### Mesh visibility

A mesh can have several visibility conditions, so no script is needed to show a mesh by two
variables at once.

```text
[mesh]
door_light.o3d

[visible_range]
door_open
0.5
1.5

[visible]
lights_on
1
```

- `[visible_range]` takes a variable, a lowest and a highest value. The mesh shows while the
  variable is between them, both ends included.
- Once a mesh has a `[visible_range]`, a `!` or a `||`, **all** its conditions must hold.
- With only plain `[visible]` blocks, OMSI 2's rule stays: the last one counts. To combine two
  variables, write one of them as a `[visible_range]` around its value.
- A `!` after the variable name negates the condition. `door_open !` with `1` shows the mesh
  while the door is not open. On a `[visible_range]` it means "outside the range".
- A line `||` between blocks starts another group. The mesh shows when all conditions before
  it hold, or all conditions after it.
- A variable the vehicle does not have reads 0, as in OMSI 2.

### Interior lamps

OMSI 2 lights a mesh with at most four `[interiorlight]` lamps, the four numbers of its
`[illumination_interior]`. openOMSI reads up to 63. Write the extra lamp numbers on the lines
after the first four. A blank line ends the list.

```text
[mesh]
saloon.o3d

[illumination_interior]
0
1
2
3
4
5
6
7
```

OMSI 2 reads the first four and skips the rest. The same works in `passengercabin.cfg`.

### Light-emitting meshes

`[light_emitter_interior]` after a `[mesh]` turns the mesh's light-mapped parts into lamps that
light the saloon, from what the texture shows. Use it for ceiling light strips, a lit
destination sign's back, an illuminated advert, a ticket machine's glow.

```text
[mesh]
saloon_lights.o3d

[light_emitter_interior]
1.5
4
lights_innen
```

- Every line after the tag is optional. A blank line or the next keyword ends it.
  - Line 1: the strength (`1` = as bright as the texture shows). Default `1`.
  - Line 2: the most lamps it may make (1 to 16). Default `4`.
  - Line 3: the variable that switches the light. Default: the `[matl_lightmap]`'s variable.
- The mesh needs a `[matl_lightmap]` or `[matl_nightmap]`. A night map alone has no switch:
  give the variable on line 3.
- openOMSI samples the map on every triangle of those materials. The lit triangles are
  gathered into groups, and each group becomes an `[interiorlight]` at the centre of its light,
  in its light's colour. A bigger and brighter lit area reaches further.
- The lamps are added to every mesh that has an `[illumination_interior]`, so the seats,
  floor and walls are lit by them, and they cast shadows like the other saloon lamps.
- OMSI 2 skips the tag.

### Glowing materials

`[matl_glow] <texture> <value>` after a `[matl]` makes the material its own light.

- The texture is a greyscale mask: white shines fully, black not at all.
- The light has the material's own colour.
- `value` is the brightness on the scale of the **LED glow** setting: `6` matches that
  setting's default, `20` is brighter than its maximum. The setting itself does not scale it.
- It shows by day and by night, in every graphics mode. Enhanced draws it brighter than white
  with a glow round it; Vanilla and Vanilla+ hold it at the material's full colour
  (`6`, the default's match, and more is full, `3` half).
- A material that also has a `[matl_lightmap]` keeps the light map and does not glow.
- For a switched glow (a tail lamp), put it on a `[matl_item]` of a `[matl_change]`.

`[led_glow_effect] <value>` (0 to 1) says how much an LED panel's dots glow: `1` is the full
**LED glow** setting, `0.5` half of it, `0` means the material is no LED panel. Without it,
openOMSI guesses: a material with a `\S:n` script mask and an all-white light map counts as an
LED panel.

Both keywords are described in full in [File formats](FORMATS.md).

## Road dirt

With **Road dirt on the vehicles** on (the default, in Enhanced), every vehicle
gathers road dirt where it lands, laid out by its `.bus` file's `[boundingbox]` and axles (see
[Graphics](GRAPHICS.md#road-dirt)). It takes the place of the vehicle's own dirt overlay: a
material with `[alphascale] Dirt_Norm` is hidden while the road dirt is drawn, so the two
never show together. Off, or in Vanilla and Vanilla+, the vehicle's own dirt shows as in
OMSI 2. The windscreen's `Dirt_Wiped` layer, which the wipers clear, stays as it is.

A vehicle works without any of the following. They let a modder tune or refuse it; OMSI 2 skips
them.

| Keyword | File | What it does |
|---|---|---|
| `[procedural_dirt_off]` | `.bus`, `.ovh` | No road dirt on this vehicle: it keeps its own dirt overlay whatever the setting. For a bus whose dirt textures are made for it. |
| `[procedural_dirt_rate]` + a number | `.bus`, `.ovh` | How fast it gathers dirt: `1` as any vehicle, `0.5` half as fast, `0` never. The rain washes it off as fast as any. |
| `[procedural_dirt_box]` + six numbers | `.bus`, `.ovh` | The box the dirt is laid out on, as `[boundingbox]` (width, length, height, then the middle's x, y, z). For a body the `[boundingbox]` does not fit, such as one with a long overhang or a roof box. |
| `[matl_nodirt]` | model `.cfg`, after a `[matl]` | This material takes no road dirt: a destination display, a chrome strip, a logo, glass that should stay clear. |

A rear section of an articulated bus is laid out by its own file and carries the dirt of the
front section. To look at the dirt without driving for an hour, start the game with
`OMSI_ROAD_DIRT=spray,film,dust,wet[,slush,mud,snow[,front,left,right]]` (each 0..1, see
[Debug flags](DEBUG_FLAGS.md)).

## Damage

With **Realistic damage** on (the default; Options, Simulation), a vehicle that runs into
something takes damage where it was hit. Off, vehicles take none, as in OMSI 2. The collision
scripts (`coll_energy`, `{trigger:collision}`) run the same way either way.

- **Dents.** The body crumples round the blow: a rounded hollow, deepest in the middle, with
  the ripples a buckled panel shows. Every mesh the blow reaches moves by the same amount, so
  the seams between panels stay closed. Blows add up, but no panel is pushed in further than
  `[damage_max_depth]`. The player's bus and the AI vehicles are dented alike. The driver's
  place keeps its shape however often the bus crashes: a box round the steering wheel (the
  mesh turned by `Axle_Steering_*`; without one, where the driver's camera has it), from
  behind the seat to the windscreen, with every part whose middle is in it.
  The body round it is never pushed further than up to that box.
- **Scratches.** Sliding along a wall, a post or another vehicle leaves a scratch along the
  paint, as long as the slide went on: a scuffed band with bare metal and gouged paint in it.
  It follows the curve of the body. Each scratch also carries a dark rub mark, 20 to 40 cm
  long, of a random size and place. A light knock without a slide leaves such a mark on the
  spot. Wheels (meshes turned by `Wheel_Rotation_*`) take none.
- **Glass.** A windscreen is laminated: it cracks in a web round a crushed spot and stays in
  its frame. A side or rear window is tempered: it crumbles into small cubes over the whole
  pane, and most of the time it falls out a moment later: its crumbs lie on the road for about
  two minutes, and a ragged rim stays in the frame.
  openOMSI takes a pane named like a windscreen, or one facing forward at the front, for a
  windscreen, and any other pane for tempered glass. Every window near the blow breaks; the
  partitions inside do not, unless `[damage_glass]` names them. In a
  mesh with several textures (a door), the faces whose texture is named like glass (`glass`,
  `Fenster`, `Scheibe`, `window`) are the pane, and the rest is its frame. The door glass of a
  traffic vehicle does not break.
- **Engine.** Where the engine's place is known, a blow near it damages it. A damaged engine
  gives less drive, stumbles, loses its power for a second or two now and then, and smokes out of the engine bay, grey at first,
  then thick and black, and so does its exhaust (a `[smoke]` whose rate is an `auspuff...` or
  `exhaust...` variable). A wrecked engine gives no drive at all. Braking with the engine
  is left as it is. Off with **Engine damage**.
- **Lamps.** A `[light_enh_2]` lamp of the vehicle's own model that stands close to a blow
  flickers, and goes out after a harder one; the scripts' variables stay as they are. The beam of
  a headlamp goes out with its lamp. Lamps at the driver's place, a coupled part's, those of a
  `[light_enh]` and light maps are left alone. Off with **Lamps that fail**.
- **Steering.** A hard blow ahead of the front axle bends the steering: it pulls to the side that
  was hit, turns slower and loses up to half of its lock, and jams where it stands once wrecked.
  `[damage_stiffness]` counts here too. Off with **Steering damage**.

The workshop's repair mends all of it.

### Where the engine is

openOMSI does not guess where an engine is. It uses the vehicle file's `[damage_engine]`, or
the sound configuration: the engine's running sounds (those whose pitch, volume or condition
follows `engine_n`) are placed where they come from. The place is taken only when at least
one of them has a `[3d]` place of its own (one at the model's origin is heard all round and
has none) and two thirds of them agree within 2.5 m along the bus. A vehicle whose engine
sounds are not placed, or placed all over, gets no engine damage and no smoke; its body and
glass still take damage. Give it `[damage_engine]` to change that, or `[damage_engine_none]`
for an electric bus or a trolleybus whose motor sounds follow `engine_n`.

### Keywords

A vehicle works without any of them. OMSI 2 skips them.

| Keyword | File | What it does |
|---|---|---|
| `[damage_off]` | `.bus`, `.ovh` | No dents, scratches, broken glass or engine damage on this vehicle. |
| `[damage_stiffness]` + a number | `.bus`, `.ovh` | How hard the body is: `2` dents half as deep and over a smaller area, `0.5` twice as deep. The default is `1`. |
| `[damage_max_depth]` + metres | `.bus`, `.ovh` | How far a panel can be pushed in at most, all blows together. The default is `0.35`. |
| `[damage_no_scratches]` | `.bus`, `.ovh` | The paint takes no scratches. |
| `[damage_rigid]` + a mesh | `.bus`, `.ovh` | This mesh is never dented: a frame, the chassis, a part that should keep its shape. One keyword per mesh. |
| `[damage_glass]` + a mesh + a kind | `.bus`, `.ovh` | How this pane breaks: `laminated` (a web of cracks, stays in), `tempered` (crumbles, falls out) or `none` (a mesh whose name only sounds like glass, or glass that never breaks). |
| `[damage_engine]` + x, y, z | `.bus`, `.ovh` | Where the engine is, in the vehicle's frame (x right, y forward, z up, metres). |
| `[damage_engine_none]` | `.bus`, `.ovh` | No engine to damage. |
| `[damage_engine_toughness]` + a number | `.bus`, `.ovh` | `2`: the engine takes half the damage from the same blow. The default is `1`. |
| `[damage_smoke]` + x, y, z | `.bus`, `.ovh` | Where a damaged engine's smoke leaves the body. Without it, the smoke comes out of the end of the body whose third the engine is in, or from under the side. |

A mesh is named by its file (`Fenster_vorne.o3d`; the folder is optional) or its
`[mesh_ident]`. For example:

```text
[damage_stiffness]
1.5

[damage_glass]
model\Scheibe_vorne_rechts.o3d
laminated

[damage_engine]
0
-4.9
0.9
```

### Script variables

A vehicle's scripts see the damage in these variables, if they declare them in a varlist.
openOMSI writes them every frame.

| Variable | What it holds |
|---|---|
| `Damage_Engine` | The engine, `0` sound to `1` wrecked. A script that sets it mends or breaks the engine. |
| `Damage_Body` | The worst of the four zones below. |
| `Damage_Front`, `Damage_Rear`, `Damage_Left`, `Damage_Right` | Each zone of the body, `0` to `1`. |
| `Damage_Glass` | How many panes are broken. |
| `Damage_Misfire` | `1` while the engine misfires. |
| `Damage_Repair` | Set it to `1` and everything is mended. It goes back to `0`. |

On an articulated bus or a bus with a trailer, `Damage_Engine` is the worst engine of the whole
train, and a value a script sets goes to the section that has that engine. `Damage_Repair` mends
every section. `Damage_Body`, the four zones and `Damage_Glass` are those of the front section only.

A script can, for example, switch on a warning lamp above `Damage_Engine` 0.5, cut the
engine when it reaches 1, or let the driver mend the bus with a key.

## Lights

### Extra spotlights

`[spotlight_2]` in `model.cfg` is a spotlight of its own. Low beam, main beam, fog lamps or a
lamp over a door can light the road together, each switched by its own variable. They add to
the one `[spotlight]` that `Spot_Select` picks.

```text
[spotlight_2]
0.95
5.95
0.652
0
1
-0.3
255
255
233
200
30
80
lights_fern
0
```

The values, one per line:

| Lines | Meaning |
|---|---|
| 1-3 | Position x, y, z |
| 4-6 | Direction x, y, z |
| 7-9 | Red, green, blue (0-255) |
| 10 | Range (m) |
| 11-12 | Inner and outer cone angle |
| 13 | Variable: 0 off, 1 full, between dimmed. A number is a constant. |
| 14 | `0` (or left out): a mirrored pair. `1`: a single lamp. |

- With flag `0`, a twin lamp stands on the other side, mirrored across the vehicle's axis.
  Put the position on one headlamp. A pair is as bright as one `[spotlight]` of the same colour.
- With flag `1` there is one lamp, for example over a door or a cornering lamp.
- The position is used as written. Unlike a `[spotlight]`, it is not moved to the vehicle's front.
- A rear section's model may have its own. Their variables are the bus's.

### Picture spotlights

`[spotlight_cookie]` is a lamp whose beam is a picture: the picture is what the lamp would show
on a wall in front of it.

```text
[spotlight_cookie]
0.9
5.85
0.75
0
1
-0.04
255
250
235
80
70
30
lowbeam_right.png
lights_main
0.15
cornering_yaw
```

| Lines | Meaning |
|---|---|
| 1-3 | Position x, y, z |
| 4-6 | Direction x, y, z |
| 7-9 | Red, green, blue (0-255) |
| 10 | Range (m) |
| 11 | Horizontal angle the picture covers (degrees) |
| 12 | Vertical angle the picture covers (degrees) |
| 13 | The picture |
| 14 | Switching variable |
| 15 | Optional: fade time (s) |
| 16 | Optional: variable that turns the lamp right (degrees) |
| 17 | Optional: variable that turns the lamp up (degrees) |

- The picture's right is the lamp's right, seen from behind the lamp.
- White is as bright as a headlamp's strongest beam. Black is no light.
- The Enhanced renderers draw up to eight different pictures at once.
- The classic renderer, and a lamp whose picture is missing, light a plain cone instead.

Sobol's buses (MAN Enhance V4, Urbino III and others) write a shorter layout with the same
keyword. The picture carries the colour there, so there are no colour numbers or cone angles:

```text
[spotlight_cookie]
0.71507
5.82032
0.67736
0
1
0
200
lights_fern_front_1
0
cookie_fern_H4_lens.png
0.05
lamp_pitch
lamp_yaw
```

| Lines | Meaning |
|---|---|
| 1-3 | Position x, y, z |
| 4-6 | Direction x, y, z |
| 7 | Range (m) |
| 8 | Switching variable (a number is a constant) |
| 9 | Flag: 0 (or left out) for a twin across the vehicle's axis, 1 for the one lamp |
| 10 | The picture, in the vehicle's texture folder |
| 11 | Optional: fade time (s) |
| 12 | Optional: variable that turns the lamp up (degrees) |
| 13 | Optional: variable that turns the lamp right (degrees) |

The picture is 1280 x 1024, 0.09375 degrees a pixel (-60 to 60 across, 36 to -60 up/down); the
lamp covers that whole frame. The twin's place and direction are mirrored, but its offsets are
not, so both beams steer the same way. The two offsets come in the opposite order from the
openOMSI layout above. A block with no picture name after the flag is read in the openOMSI
layout, so both can live in one model.

With shadows on, the player's headlamps also cast shadows in Enhanced. The front lamps that
light the road share one shadow map.

## Camera screens

`[add_camera_reflexion_static]` in the `.bus` adds a fixed camera for a screen: a CCTV monitor
of the doors, or a reversing camera.

```text
[add_camera_reflexion_static]
0.0
-5.2
2.4
0.5
60
180
-30
```

- It takes the same values as `[add_camera_reflexion]`: x, y, z, distance, field of view, yaw,
  pitch.
- It counts together with the mirrors. Camera *N* draws into the texture `reflexionN.bmp`.
- Its picture does not follow the driver's head. It looks along its yaw (degrees clockwise from
  the vehicle's forward) and pitch (up).
- The picture is not mirrored, so map the screen's texture the right way round.

In an articulated bus, the cameras of a rear section count on from those of the section in
front. With mirrors 0 to 3 in the front section, the first camera of the rear section is
number 4. A cab screen showing `reflexion4.bmp` then shows that camera.

## Passengers

### Passenger doors

OMSI 2 has door variables for eight `[entry]` and eight `[exit]` paths. openOMSI has them for
sixteen of each: `PAX_Entry8_Open` to `PAX_Entry15_Open`, the same with `_Req`, and the same for
`PAX_Exit`.

- An entry or exit past the eighth becomes a door of its own once a script sets its `_Open`
  variable (or a varlist lists it). Its passengers then wait for that variable and request the
  door through its own `_Req`.
- Without its own variable, it opens with the eighth door, as in OMSI 2. Its passengers'
  requests go through the eighth's `_Req`. (OMSI 2 loses these requests.)

`PAX_Entry<n>_Busy` and `PAX_Exit<n>_Busy` (*n* 0 to 15) are 1 while someone is on the door's
threshold or between the door and the step outside: what a light barrier sees. People queueing
outside a closed door, in the aisle or on the upper deck do not count.

- A door script can keep a door open, or open it again, while `_Busy` is set.
- Like `_Req`, they are written before the scripts run each frame and cleared after.
- A door past the eighth without its own variables reports through the eighth's.

### Passenger places

In openOMSI a `[passpos]` may name script variables on the lines after its five values:

```text
[passpos]
0.94
0.04
0.92
0.43
0
layout_transverse
seat_12_taken
```

- **First extra line:** while this variable is 0, no new passenger takes the place. Whoever sits
  there stays until they get off. A bus can have two seating layouts and switch with a setvar.
- **Second extra line:** the game sets this variable to 1 while someone is on the place and to 0
  when it is free. A tip-up seat can fold down for the person on it.
- Both are ordinary variables from the bus's varlists.
- A place without the lines, or naming a variable the scripts do not have, is always available.
- A blank line or the next block ends the list. OMSI 2 skips the lines.

### Accessible buses

Passengers with belongings and mobility aids ride when **Passengers carry things** is on
(Options, Simulation; on by default): bags, a backpack, a suitcase, a cane, a rollator, a
pram, a wheelchair. A pram or a wheelchair waits standing at the stop and presses the
pram button (`door_kinderwagenwunsch`) to get off; where the bus declares a wheelchair
bay (below) a pram rides in it until a wheelchair user needs it, and a rollator user
sits with the rollator folded away beside them rather than walk the aisle with it.

A wheelchair user, though, only boards a bus that is accessible - declared by its mod,
or recognised by a complete, working ramp/lift system it already has (below) - and
where the mod declares how - a bay, the way to it, a ramp or lift - the passenger uses
exactly that. Everything below is openOMSI's; OMSI 2 skips the keywords and lines, so one
mod serves both.

#### Start here: a bus for wheelchair users in five steps

Copy, then change the numbers and names to your bus's. The sections after this one explain every
line.

**1. Say in the `.bus` file how a wheelchair gets in.** One of these three:

```text
A low floor, no step:     A ramp:                   A lift:

[accessible]              [accessible]              [accessible]
1                         1                         1
[accessible_ramp]         [accessible_ramp]         [accessible_ramp]
0                         1                         2
                                                    [accessible_platform]
                                                    lift_platform
```

`lift_platform` is the `[mesh_ident]` of your platform's mesh in `model.cfg`; the passenger rides
up and down on it.

**2. Mark where the wheelchair stands**, in `passengercabin.cfg`: a standing place (the fourth
number, the seat height, is 0) with `{wheelchair}` right after it.

```text
[passpos]
0.55
-1.2
0.35
0
180
{wheelchair}
```

**3. Say which way it takes from the door to that place**, in the same file: how many points, then
their numbers in `paths.cfg`. The first is the `[entry]`/`[exit]` point of the door with the ramp,
the last one stands beside the place, and no two are more than 3 m apart. (Without it the
passenger finds their own way along the ordinary paths.)

```text
[wheelchair_path]
4
7
8
9
10
```

**4. Move the ramp or the lift by script.** A low-floor bus needs none. For the others there is a
script to copy in [`examples/accessible-bus`](examples/accessible-bus):

- [`ramp.osc`](examples/accessible-bus/ramp.osc) with `ramp_varlist.txt`: the ramp goes out by
  itself once a wheelchair user asks, the door is open and the bus stands, and back in after they
  are through.
- [`lift.osc`](examples/accessible-bus/lift.osc) with `lift_varlist.txt`: the driver works the
  lift with two buttons, out/in and down/up.

Put the `.osc` in the bus's `[script]` list and the varlist in its `[varnamelist]` (and raise the
count of each by one), and call the script's macro in `{frame}` of the main script. Then animate
the meshes in `model.cfg` by the script's variables:

```text
A ramp that folds out:    A lift, out and then down:

[newanim]                 [newanim]
origin_from_mesh          anim_trans
anim_rot                  lift_pos_x
wheelchair_ramp           0.8
170                       [newanim]
                          origin_rot_y
                          -90
                          anim_trans
                          lift_pos_z
                          1
```

The ramp turns about the x axis of its mesh's own origin: put that origin on the hinge. The lift
goes 0.8 m out to the right (`-0.8`: to the left), then down as many metres as the script says.

The bus already has a ramp or lift with a script of its own? Keep it, and only let it write 1 to
`PAX_Ramp_Ready` when it is out and safe, 0 otherwise ([the ramp handshake](#the-ramp-handshake)).

**5. Try it.** Switch *Passengers carry things* on, stop where a wheelchair user waits, open that
door. What goes wrong is in the log: a mark in the wrong place, a path with a gap. Somebody who
only waits is waiting for the door, the bus to stand still, or the ramp's ready; after 45 seconds
they give up.

| What you see | What is missing |
| --- | --- |
| They let the bus go | `[accessible] 1`, or every wheelchair place is taken |
| They wait at the door for ever | nothing writes `PAX_Ramp_Ready` 1 (a ramp), or `lift_pos_x`/`lift_pos_z` never get there (a lift) |
| They take the wrong door | the first point of `[wheelchair_path]` is not that door's `[entry]`/`[exit]` point |
| They stand in the aisle | no `{wheelchair}` after the place, or the place is a seat |
| They float beside the lift | `[accessible_platform]` does not name the platform's `[mesh_ident]` |

OMSI 2 skips all of these lines, so the same bus works there too.

#### Declaring the bus accessible

In the `.bus` file:

```text
[accessible]
1
[accessible_ramp]
1
```

- `[accessible] 1`: this vehicle is wheelchair-accessible. `0`: declared not accessible -
  and that word wins even over a complete system recognised below.
- **No `[accessible]` at all: not accessible, unless the bus's system is complete and
  working already.** A bus is recognised with no declaration where one section has the
  whole chain - request, animation, and a ready report its script writes: the stock
  `ramplift.osc` with its `ramplift_wunsch` trigger and `ramp_pos` written (a ramp), or
  `lift_pos_x` and `lift_pos_z` written (a lift) - so the original M&R MAN NL/NG needs
  no `.bus` edit - or a manual ramp whose mesh is animated by a `cp_rampa_*` position
  its script writes, with `cp_rampa_open` written to report it open (the driver drags
  it out; boarding waits for the report). The mode is inferred from the system, no bay
  is invented (a standing place by a door is used, as on a declared bus with no bay),
  and the log says once per vehicle that it was recognised and by what. Anything less
  proves nothing: ramp or lift geometry alone, a `*_pcd_request` button with no ready
  report, `cp_rampa_*` variables declared but never written, tip-up seats alone - such
  a bus is let go, and strong signs of it earn one log warning suggesting the
  declaration. This is deliberate: a standing place and a door alone do not prove a
  wheelchair can get in, and most existing mods declare nothing - so if your bus is
  accessible and its system is not one of the complete ones above, say so, or
  wheelchair users will never board it.
- `[accessible_ramp]` says how a wheelchair gets in: `0` step-free (level boarding; the
  default where the keyword is absent), `1` a ramp the mod deploys, `2` a lift. Any other
  value is warned about and taken as step-free. A bus with both stock systems complete
  (the stock MAN: lift at the front, ramp at the middle) takes whichever the driver puts
  out, each at its own door, with `1` as with `2`. With `1` or `2` the passenger waits for
  your script to report the ramp or lift ready before crossing (below); the hardware, its
  animation and its script state stay the mod's - the game invents no ramp and overrides
  no script.
- `[accessible_ramp_trigger]` names the trigger fired when a wheelchair user asks for the
  ramp or lift, boarding and getting off (at most once every 15 seconds per passenger,
  beside the pram button). Default `ramplift_wunsch` - the trigger of the stock MAN NL/NG
  `ramplift.osc`, which deploys its ramp and nothing else, so it is the default for a
  ramp bus only: on a lift bus whose mod names no trigger it is not fired, and asking
  for the lift never sends the other system's ramp out. Its own preconditions still
  apply where it is fired (parking brake, doors in manual, lift master switch); where
  they are not met nothing deploys and the passenger gives up after 45 seconds, as below.
- `[accessible_platform]` names the `[mesh_ident]` of the lift platform mesh (only with
  `[accessible_ramp] 2`): while the passenger crosses, their height and heading follow
  that mesh, so a platform that rises carries them - and while it travels they stand on
  it, carried sideways with it, crossing into the saloon only once it is up at the floor
  and off it only once it is down at the ground. On a recognised stock lift the platform
  mesh is found from its animation (`hublift_2`) with nothing declared.
- Articulated buses: declare `[accessible]` in the section that has the accessible door
  and bay (often the rear one). One section declaring `1` makes the whole bus accessible;
  sections declaring only `0` make it not accessible, recognition notwithstanding; none
  declaring anything leaves it to recognition by a complete system, else not accessible. The
  ramp mode is the first accessible section's that declares one; the platform and trigger
  come from that section, else from the first accessible section declaring each. Where
  the bay's section runs its own scripts, `PAX_Ramp_Ready` is read from them and
  `PAX_Ramp_Req` is written into them as well as the leading vehicle's (for a timetable
  bus, the request reaches the leading vehicle only).

#### The bay and the way to it

In `passengercabin.cfg`, mark the wheelchair bay - a standing `[passpos]` (seat height 0)
with a `{wheelchair}` line straight after it (the two script variable lines of a place
may stand before it):

```text
[passpos]
0.55
-1.2
0.35
0
180
{wheelchair}
```

`[passpos]` values are x, y, z, seat height, rotation, as always; the rotation is the way
the wheelchair faces in the bay. `{wheelchair}` marks the `[passpos]` written last and no
other - after any other block it marks nothing. On a seated place (seat height above 0)
it is ignored and warned about: a bay is a standing place.

Mark a preferential seat the same way, with a `{preferential}` line after a seated
`[passpos]`. Somebody walking with a cane or a rollator, aged 60 or over, a child under 5
(the `[age]` of the `.hum`), or whose `.hum` holds the line `[priority_seat]` - for a figure
who is expecting, or has a leg in plaster - takes a free preferential seat first and sits
whenever any seat is free; anybody else takes one only once no ordinary seat is free, and gets
up again for somebody standing near who needs it. Nothing is invented: a cabin without the
mark has no preferential seats. On a standing place the mark is ignored and warned about.
OMSI 2 knows neither the mark nor `[priority_seat]`.

Declare the dedicated way in and out with `[wheelchair_path]`: a count, then that many
`paths.cfg` point indices, from the accessible door to the bay. Getting off walks it
reversed.

```text
[entry]
7
[exit]
7
[wheelchair_path]
4
7
8
9
10
```

Here point 7 is the accessible door, declared as both an entry and an exit, and point 10
stands beside the bay. The rules, checked when the cabin is put together:

- At least two points: the door and the bay end.
- Every point exists in the section's `paths.cfg`, and consecutive points are at most 3 m
  apart - put intermediate points along the way, as the ordinary paths do.
- The first point is an `[entry]` or `[exit]` point of the same section. That door is the
  accessible door: a wheelchair user with this path boards and gets off by it and no
  other, whichever side the platform is on. Declare it in both lists to bind both
  directions; declared in one list only, that direction is bound and the other keeps its
  ordinary door choice.
- The last point is within 1.5 m of a `{wheelchair}` bay of the same section; the path
  serves the nearest such bay. One path per bay; a bus with two bays declares two.
- A path that breaks a rule is warned about in the log with its reason and ignored. The
  bay stays reservable and the passenger then walks the ordinary path network to it - a
  broken declaration loses the dedicated way, it never strands anybody. The same where no
  path is declared at all.
- On the declared path the passenger does not go to a validator or the cash desk: the
  ticket counts as already dealt with, rather than sending a wheelchair across the
  saloon to a machine. They do not squeeze past anybody either; other passengers make
  room as usual.

A declared bay is the wheelchair user's place, with a pram as its guest:

- A wheelchair user takes a bay and nothing else, and has priority over a pram riding
  in it: when they board, the pram gives way - to a free standing place by a door, else
  to a seat with the pram folded away - and walks there while the wheelchair user takes
  the bay. Where the bus has nowhere at all for the pram to go, nobody is put off on
  the street: the wheelchair user waits for the next accessible bus. Every bay taken by
  another wheelchair user, likewise; the capacity is the number of bays. A wheelchair
  user is likewise never put aboard a non-accessible bus, or one whose bays are all
  taken by wheelchairs, when a bus is seeded with riders.
- A pram rides in a declared bay where one is free, as above; the bays taken, it keeps
  the standing place by a door. No other passenger takes a bay - not a standing
  passenger, not a short ride, not a rollator, however full the bus: a rollator user
  sits with it folded away where a seat is free, else stands in an ordinary standing
  place, never the bay and never the room by a door a pram or a wheelchair needs.
- `[accessible] 1` with **no bay declared** keeps the behaviour from before bays existed:
  a standing place by a door of the accessible bus, the ordinary path network, the pram
  button - for a pram too. Declaring a bay takes over completely.

#### The ramp handshake

Two script variables, both always in the program (no varlist entry needed):

| Variable | Direction | Meaning |
| --- | --- | --- |
| `PAX_Ramp_Req` | engine → script | 1 while a wheelchair user waits for, or crosses on, this bus's ramp or lift |
| `PAX_Ramp_Ready` | script → engine | 1: the ramp or lift is deployed and safe to cross |

The sequence at a stop, boarding: the passenger reserves the bay, walks to the accessible
door and asks - the pram button, your trigger, and `PAX_Ramp_Req` held at 1. They cross
only with the bus still (under 0.3 m/s), the accessible door open and `PAX_Ramp_Ready` at
1; step-free, the still bus and the open door are the whole of it. `PAX_Ramp_Req` stands
for the whole crossing, so the script keeps the ramp deployed until the passenger is in
the bay, then it may stow. Getting off is the same in reverse: the passenger waits **in
the bay** - not in the aisle - until the bus stands at a stop with the door open and the
ramp ready, and only then walks out. The bus is held meanwhile, as it is for anybody
boarding or getting off.

Your script deploys on the trigger or on `PAX_Ramp_Req`, sets `PAX_Ramp_Ready` to 1 when
the ramp or lift is down and safe, and back to 0 when it stows. **A ramp or lift bus
whose script never reports ready is never ready**: nobody crosses onto a ramp
that may not be there. After 45 seconds waiting at the door the passenger gives up
boarding - the bay is freed and they wait for the next accessible bus - and after 45
seconds waiting in the bay to get off they stay aboard and try again at the next stop;
they never get down without the ramp. If the bus moves or the door shuts mid-crossing,
the passenger stops where they are until it is safe again; nobody is teleported.

#### Signals the game already recognises

Most accessible mods already speak some of this vocabulary, and the game reads and fires
it beside the contract above - on a bus declared `[accessible] 1`, nothing else needs
changing for these to work:

- **Ready, by the chosen system only.** A ramp bus believes, in order: `PAX_Ramp_Ready`
  at 1; `ramp_pos` fully out (the stock ramp: a 2 s warning timer, then `ramp_pos`
  0 to 1 at 0.15/s, its flap fully open by 0.125 - ready only at the end);
  `cp_rampa_l_pos` / `cp_rampa_r_pos` (or their `pos1` forms) at 0.95 or more (the
  Brazilian manual ramp dragged fully open - `cp_rampa_open` alone is not ready, it is
  written from a fifth of the travel). A lift bus believes its own stages:
  `lift_pos_x` fully out with `lift_pos_z` down at its `lift_pos_z_limit` to board
  (where the script reports no limit, `lift_pos_z` past 0.2 of travel), fully out and
  up at the floor to get off, and the passenger stands on the platform while it
  travels between the two, crossing into the saloon only once it is up and off it
  only once it is down. Where the measured limit is about nothing - kneeling on high
  ground, a raised platform - the platform out at the floor is flush with the ground
  and both crossings may use it as it stands. `PAX_Ramp_Ready` is believed on a lift
  bus only where the lift reports no `lift_pos_*` of its own; it never overrides a
  platform still moving. Neither system ever reports the other ready: the ramp
  standing open does not board anybody by the lift, and the lift down does not board
  anybody by the ramp. A variable your varlist does not declare is never invented,
  and one declared but never written reports nothing, so a decorative lift still
  times out instead of boarding anybody onto it.
- **Request buttons**: a trigger named `*_pcd_request` (for example
  `vip6_pcd_request`) is fired with the ramp ask, boarding and getting off, under the
  same 15-second throttle - your panel LED lights as your script already expects. Where
  it is also your `[accessible_ramp_trigger]`, it is fired once.
- **Tip-up seats**: `klappsitz*` triggers are fired when the bay is reserved, to fold
  the wheelchair area's seats away. Best-effort: your script may keep a seat down (its
  occupancy guard), and boarding never waits on it.

While a wheelchair user waits for or crosses on the ramp or lift, that door is theirs:
other passengers board and get off by another door where there is one, and wait where
there is not, until the crossing ends or times out. Where they came in is where they
get out: a wheelchair user - and a pram riding in the bay - gets off by the same door
and the same system in reverse (the bay path's door, or the door nearest the chosen
system on a recognised bus), kept for the whole ride whatever other door opens or
other system stands ready during the trip, and never by a nearer stair door. That
door is one physical door even where the cabin declares it in one list only - the
stock MAN's front lift door is an `[entry]` and its `[exit]`s stand at the middle
ramp, so alighting by the lift waits on the front door and the platform, not on the
middle door opening. In the bay or a standing place they ride back to the side
wall, facing the saloon, where the place's rotation faces the wall and the chair
still fits turned round; a rotation already facing in is kept.

The stock MAN carries both systems - a lift at the front door (`lift_pos_x`
out at 0.2/s, then `lift_pos_z` down at 0.05/s to the measured ground limit,
`lift_movemode` 0/1/2 for out/transition/down, worked by hand with the master
switch on) and a ramp at the middle door - and each is
crossed at its own door: a wheelchair user boards by the front door with the
lift down at the ground, or by the middle door with the ramp out, whichever
the driver puts out, and gets off by the ramp (asked out with
`ramplift_wunsch`) unless the lift is offered. The middle ramp's state never
reports the lift ready, nor the lift's the ramp. One wheelchair crosses at a
time: they wait about two metres out of the doorway, clear of the platform,
go to its middle once it is down (or to the ramp's foot), ride up with it and
go straight in through the middle of the doorway. The accessible door is the whole
doorway: where its leaves are declared separately and worked by separate
buttons, as the stock MAN's front leaves are, either leaf open is that door
open - the lift stands between them, and opening only the front leaf boards
by it just as opening both does. Kneeling (`cp_kneeling_sw`, -7 cm) is a separate manual switch, not
interlocked with either, and boarding does not wait on it - kneel first if you want the lower step.

Detection alone never makes a bus accessible - only a complete system does, above. A bus with strong signs - the stock
`ramplift.osc` or its variables, `cp_rampa_*`, a `*_pcd_request` button, ramp or lift
geometry - but no `[accessible]` declaration earns one warning in the log when it is
first loaded, naming what was found and suggesting `[accessible] 1` with a bay and
path; wheelchair users still let it go until the declaration exists. A bus declaring
`[accessible] 0` is taken at its word and not warned about.

Everybody else boards as before, a pram included - it needs no declaration to ride in
a declared bay, and gives way when a wheelchair user comes; the declaration only gates
wheelchair boarding. In multiplayer the bus's owner simulates its passengers, each game reads the
declaration from its own copy of the mod, and the two variables travel with the vehicle's
script state where both sides have the same mod - no extra channel, and a client never
claims a bay or forces a lift on another player's bus.

### Passenger prop models

What passengers carry - bags, a backpack, a briefcase, a suitcase, a cane, a
rollator, a pram, a wheelchair - is drawn from models. The game has three of
each in it (`assets/props` of the source), and a fourth shopping bag that one carrier in 300 has. Your own go into the props folder,
`~/.openomsi/props` (or the folder `OMSI_PROPS_DIR` names): they join the game's,
and one with the same name takes its place. `<piece>.glb` is a piece's base model
and `props.json` beside it declares, per piece, the materials that take a colour
(`tint`) and the colours drawn among (`colours`, linear RGB). The models are purely
how it looks, never how anybody behaves.

Extra models of a piece are drop-in variants: no JSON edit, no registration.
To add one, in three steps:

1. Make the model a `.glb` in metres, at its real size, already in the piece's
   frame (the table below): the game does not rescale, turn or re-anchor it.
   Only a backpack is fitted to its wearer: sized to their back and laid on it. Loose
   parts of it that reach over 3 cm forward of the origin are its straps: they show when
   it is held on the lap, and the game draws straps over the shoulders while it is worn.
   In glTF coordinates (y up) the piece faces -z; the game reads that as
   x right, y forward, z up. Keep it light - the game's own are
   600 to 8700 triangles, textures at most 512 px, embedded or beside the file.
   A node named `far` may hold the whole piece again (but for its wheels) with fewer
   triangles: it is drawn in place of the rest from about 6 m away. The game's own bags
   and suitcases have one of 500 to 1700 triangles.
2. Name it `<piece>__<variant>.glb` - the piece's name, two underscores, then
   any variant name: `wheelchair__esportiva.glb`, `pram__gemeo.glb`,
   `backpack__couro.glb`. The pieces are `handbag`, `shoppingbag`, `briefcase`,
   `backpack`, `suitcase`, `cane`, `rollator`, `pram` and `wheelchair`.
3. Drop it into the props folder and start the game. The folder is scanned
   once at the start; the variant joins the piece's rotation beside the game's
   own, each person getting the variant their id picks - the same person, the
   same variant, on every computer in a LAN game with the same models.

For example, with `~/.openomsi/props/wheelchair__motorizada.glb` one wheelchair
user in four has that chair and the rest the game's three, from the next start,
with nothing else changed; named `wheelchair__esportiva.glb` it would take the
place of the game's sports chair.

| Piece | Height (m) | Anchor: where the origin is, and which way it faces |
| --- | ---: | --- |
| `wheelchair` | 0.92 | `seat`: the floor under the middle of the seat (seat itself about 0.50 up), facing forward, push rims and backrest behind |
| `pram` | 1.03 | `grips`: the floor under the middle of the push bar (bar about 1.00 up), the pram in front of the bar |
| `rollator` | 0.89 | `grips`: the floor under the middle of the grips (grips about 0.86 up), the frame in front |
| `cane` | 0.90 | `cane`: the grip at the origin, the shaft straight down from it |
| `backpack` | 0.45 | `back`: on the wearer's back between the shoulder blades, about 0.15 below the top, the body behind the origin |
| `shoppingbag` | 0.42 | `top`: the top middle, where the hand holds it, the bag hanging below |
| `handbag` | 0.42 | `top`: the top middle, where the hand holds it, the bag hanging below |
| `briefcase` | 0.34 | `top`: the top middle, at the handle, the case hanging below |
| `suitcase` | 0.96 | `handle`: the floor under the pulled-out handle (handle top at the height), the case behind the handle |

Height, anchor and facing are the model's own, as in the table - `props.json`
declares only colours at run time. A variant takes its piece's `tint` and
`colours` unless `props.json` declares its own under its file stem, which then
wins; what your `props.json` does not declare is as in the game's own, which colour
the first material of the file:

```json
{
  "wheelchair": { "tint": [0], "colours": [[0.2, 0.2, 0.25]] },
  "wheelchair__esportiva": { "tint": [1, 3], "colours": [[0.7, 0.1, 0.1]] }
}
```

A file that does not parse, names no known piece (`skateboard.glb`) or has an
empty variant (`wheelchair__.glb`) is warned about in the log and ignored; the
rest carry on as before. An old pack with only the base models needs no change.

Wheels turn if they are nodes of their own: a node whose name begins with `wheel_` or
`handrim_`, its origin on the axle, which lies along the glTF x axis as far above the floor
as the wheel's radius. The game's `wheelchair.glb` is an example (`wheel_left_1`,
`handrim_left`, ...). Without such nodes the model is drawn in one piece.

Mind the licence of a model you pass on, and credit its author beside it.

## Blind spot sensors: what the traffic sees

OMSI 2 scripts cannot ask the game what is around the vehicle, so a blind spot monitor in an
add-on could only be faked (a timer, a fixed route trigger). openOMSI measures it: the AI
traffic looks at the cars around the player's bus each frame and puts the result into six
variables of the bus's varlists.

| Variable | What it holds |
| --- | --- |
| `BSM_Left`, `BSM_Right`, `BSM_Rear` | 1 while a car is in that zone, 0 while it is clear |
| `BSM_Left_Dist`, `BSM_Right_Dist`, `BSM_Rear_Dist` | the gap to it in metres (0 while clear) |

The zones are the bus's own: 3.5 m out from each side along the body (plus 2 m past the
front so a car just pulling alongside counts), and 20 m behind the rear body line, all
within 3.5 m of the centre line. The gap is measured between the two bodies, not between
their centres. `BSM_Left`/`BSM_Right` are from the driver's seat, so they turn with the bus.

Declare only the variables the bus uses; a name the varlist does not have is not written at
all, and a bus that declares none of them is not touched - OMSI 2 add-ons need no change:

```
[varlist]
BSM_Left
BSM_Left_Dist
```

Then light a mirror lamp or play a sound as usual:

```
(L.L.BSM_Right) 1 =
{if}
  (L.L.BSM_Right_Dist) 3 <
  {if}
    (S.L.bsm_beep) 1 (S.L.mirror_lamp_right) 1
  {endif}
{endif}
```

These zones are the same for every bus and see only the traffic's vehicles. For anything else,
place sensors of your own.

### Sensors the bus places itself

A bus can place up to eight sensors, `BSM_Sensor1` to `BSM_Sensor8`, where the real one has them.
Each looks along a strip on the ground and sees vehicles, parked cars, the map's solid objects and
people on foot. The scripts write where it is, in metres in the bus's model frame (x to the right, y
ahead), and may move it at any time:

| Variable | What the script writes |
| --- | --- |
| `BSM_Sensor<n>_X1`, `BSM_Sensor<n>_Y1` | where the sensor sits, at most 30 m from the origin of its section, or it is off |
| `BSM_Sensor<n>_X2`, `BSM_Sensor<n>_Y2` | where its strip ends, at most 50 m away; the same point as above switches it off |
| `BSM_Sensor<n>_Width` | the width of the strip (1 m when 0, at most 20 m) |
| `BSM_Sensor<n>_Section` | the part of the bus it sits on: 0 the front section, 1 the one behind the joint; a section the bus does not have switches the sensor off |

| Variable | What the game writes |
| --- | --- |
| `BSM_Sensor<n>` | 1 while something is in the strip |
| `BSM_Sensor<n>_Dist` | how far along the strip the nearest thing is, in metres (0 while clear) |
| `BSM_Sensor<n>_Type` | what it is: 1 a vehicle, 2 an object or a parked car, 3 a person |

A sensor sees what stands between 0.3 m and 2.5 m over the road, so no kerbs and no bridges. It never
sees the bus itself. Declare the variables the scripts use in a varlist; a bus that declares none of
the three the game writes costs nothing.

### Ticket validators

OMSI 2 uses only the last `[stamper]` of a `passengercabin.cfg`. openOMSI keeps every
`[stamper]` of every section. A passenger stamps at the validator nearest to the door they came
in by.

1. Write one `[stamper]` block per validator: path point, then x, y, z of the device.
2. The validators are numbered from 0 in the order of the file.

When a ticket is stamped at validator *N*:

| Event | Kind |
|---|---|
| `ev_Stamper` | Sound trigger (as in OMSI 2) |
| `ev_Stamper<N>` | Sound trigger, so each validator can have its own sound |
| `PAX_Stamper_Used` | Script trigger |
| `PAX_Stamper<N>_Used` | Script trigger |

OMSI 2 still uses the last block and fires only `ev_Stamper`. A bus that gives each validator its
own sound can mute the `ev_Stamper` sound with a variable that the `PAX_Stamper_Used` trigger sets.

### Equipment for any bus: ticket printers, validators, on-board computers, displays

A pack can hold equipment that players fit into the bus they drive: *Esc → Vehicle → Bus equipment*.
The player adds a device, clicks the bus's old one to take it out, and moves the new one into place. A
bus can have several, also the same one twice (a validator at each door). openOMSI keeps the choice for
that bus. Equipment is fitted offline only: in a multiplayer session every bus is as its files have it.

Put a text file with the ending `.device` into the pack's folder under `Vehicles`, beside its `Model`,
`Script`, `Sound` and `Texture` folders. It has the keywords of a `.bus`, and `[device_kind]`:

```
[friendlyname]
ACME
Printer 200

[device_kind]
printer

[model]
Model\model.cfg

[sound]
Sound\sound.cfg

[varnamelist]
1
Script\printer_varlist.txt

[stringvarnamelist]
1
Script\printer_stringvarlist.txt

[constfile]
1
Script\printer_const.txt

[script]
1
Script\printer.osc
```

- **Kind**: `printer`, `validator`, `computer` (an on-board computer, IBIS) or `display` (for the
  passengers). Without `[device_kind]` the device is listed as other equipment.
- **Model**: only the first `[LOD]` is used. Meshes, `[texttexture]`, `[scripttexture]`,
  `[mouseevent]` and animations work as in a bus, and the numbers of the textures count from 0. The
  model may stand anywhere: openOMSI places it by its middle. `[htmltexture]`, `[navigatortexture]`,
  `[smoke]`, `[spotlight]` and `[interiorlight]` are not read.
- **Scripts**: the device's `{init}` and `{frame}` run after the bus's. If your script only has
  macros that a bus's main script calls, add a small `.osc` that calls them:

  ```
  {init}
      (M.L.printer_init)
  {end}

  {frame}
      (M.L.printer_frame)
  {end}
  ```

- **Names**: a macro belongs to the device it is in. Variables are shared with the bus, so a
  printer can read `Velocity` or `GivenTicket`. Put every variable your script uses into your own
  lists: another bus may not have it. A trigger of the device replaces the bus's trigger of
  the same name, and the bus's constants and textures come first when names are the same: start your own
  names with the device's.
- **Validators**: passengers stamp at the bus's own `[stamper]` points. The game then fires
  `PAX_Stamper_Used` and `PAX_StamperN_Used` (or `..._Rejected`), which your script can have as
  triggers, and the `ev_Stamper` sounds.
- **On-board computers and displays**: the bus's own scripts keep running, also those of a part taken
  out. Read what they work out (`IBIS_Route`, the next stop) and send keys to them, instead of setting
  the same variables twice.
- **The same device twice** runs once: both show and do the same.

## Scripts and plugins

- Script variables and string variables have no count limit.
- `(M.V.GetRadioName)` and `(M.V.GetRadioSong)` put the bus radio's station name and song title
  on the string stack. Both are empty while the radio is off or the station sends nothing.
  OMSI 2 does not have them, so check for an empty string.
- A vehicle can carry its own Lua or `.oop` scripts with `[vehicle_script]`. Lua plugins can
  read and write script variables, fire triggers and react to game events. See
  [Plugins](PLUGINS.md) and the [plugin API](PLUGIN_API.md).
- Map objects can run Lua scripts: see [Object scripts](OBJECT_SCRIPTS.md).
- The developer tools (`Ctrl+Shift+D`) show and hold variables, draw paths, places, boxes,
  axles, lights, mirrors and views over the bus, and reload `paths.cfg`, `[passengercabin]`,
  `sound.cfg`, `.bus`, `model.cfg` and constfiles while driving. See
  [Command line and developer tools](COMMAND_LINE.md).

### Weather and orientation in scripts

A vehicle script reads the map's weather and the bus's pose through these system variables
(`(L.S.name)`):

| Variable | Value |
|---|---|
| `wind_spd` | Horizontal wind speed in km/h |
| `wind_dir` | Degrees clockwise from north **towards which the air moves** (0 = north, 90 = east) |
| `directional_light` | `sin(SunAlt)`, 0 at night and 1 with the sun straight overhead |

`wind_dir` deliberately differs from the weather file's direction, which says where the wind
*blows from*; this one says where it goes. All three variables are read-only. A script's store
to them is ignored; the wind is refreshed from the map each frame and an AI or LAN snapshot
still applies the host's wind to its copies.
`directional_light` is only the sun's altitude: clouds, shadows and tunnels do not change it.

The `(M.V.GetRoll)`, `(M.V.GetPitch)`, `(M.V.GetYaw)`, `(M.V.GetRoadGradientAngle)` and
`(M.V.GetRoadGradientPercent)` callbacks return the bus's roll, pitch and yaw in radians and
the road's slope in radians or percent. OMSI passes a consist index on the stack; openOMSI
accepts it but supports only vehicle 0, the one running the script, and every part reads that
vehicle's values. The gradient comes from the plane through the tyre contacts, so braking or
accelerating does not change it; rail vehicles report zero.

#### Extended vehicle variables and callbacks

Vehicle scripts can also declare and use these local variables (`(L.L.name)` / `(S.L.name)`):

| Variable | Access | Value |
|---|---|---|
| `Steering` | read/write | Steering input (-1…1); writing overrides input steering for the next step |
| `inv_turnradius` | read/write | Normalized wheel steering angle (-1…1), updating `Axle_Steering_#_L/R` |
| `rot_pnt_long` | read/write | Longitudinal turning pivot point (m, clamped to -50…50) |
| `FF_Force` | read/write | Force-feedback steering force (-1…1, scaled by the wheel's strength option) |
| `FF_Resistance` | read/write | Force-feedback drag and damping scale (0…1) |
| `Altitude` | read-only | Vehicle world height (m) |
| `mass_factor` | read/write | Longitudinal mass multiplier (default 1.0, clamped to 0.1…10.0) |
| `path_width` | read-only | Width (m) of the current street lane, or -1 if none is found |
| `path_offset` | read-only | Lateral offset (m, positive right) from the lane centreline, or -999 if none |

And these `(M.V.…)` callbacks (arguments pushed left to right, consist index 0 = lead vehicle):

| Callback | Arguments | Result |
|---|---|---|
| `GetMass` | `veh` | Total vehicle mass in tonnes |
| `SetMass` | `veh mass_t` | Sets total mass in tonnes (clamped to 0.1…500) |
| `GetDifflock` | `veh axle` | Differential lock (0 open … 1 locked) |
| `SetDifflock` | `veh axle lock` | Sets differential lock (0…1) |
| `Raycast_envir` | `veh ox oy oz dx dy dz range` | Distance (m) to ground/scenery in local space, or -1 |
| `Raycast_AI` | `veh ox oy oz dx dy dz range` | Distance (m) to nearest AI vehicle box in local space, or -1 |
| `SetDroppoint` | `veh id` | Saves the vehicle's world pose (up to 1024 IDs) |
| `GetDroppoint` | `veh id` | Writes relative position (`s0..s2`, m) and rotation (`s3..s5`, rad, pitch/roll/yaw) |
| `GetReflection` | `cam_id` | Writes `s0` = ID (-1 if invalid) and `s1..s6` = across, along, up, turn, tilt, FOV |
| `SetReflection` | `cam_id across along up turn tilt fov` | Sets reflection camera position, turn/tilt (deg) and FOV (8…110°) |
| `GetHumanIDOnPathLink` | `link_idx` | ID of a passenger standing on that `paths.cfg` link (0 if none) |

## Displays

| Display | Use it for | Page |
|---|---|---|
| `[htmltexture]` | IBIS, passenger information, signs, any screen drawn from HTML | [HTML textures](HTMLTEXTURE.md) |
| `[htmltexture]` with the modern engine | Screens that need flexbox, positioning or modern JavaScript | [Modern HTML engine](HTMLTEXTURE_MODERN.md) |
| `[navigatortexture]` | A GPS screen in the cockpit | [Navigator textures](NAVIGATORTEXTURE.md) |
| `[add_camera_reflexion_static]` | CCTV and reversing cameras | [Camera screens](#camera-screens) |

## Radio

What the player sees and hears is on the [Radio](RADIO.md) page. This section covers what a map
or a bus can add. Omsi.exe reads none of it.

### Map radio stations

Put a `radio.cfg` beside the map's `global.cfg`, written like the player's: one
`name = address` per line.

- The map's stations come first on the station buttons while the map is driven. The player's
  stations follow. A player station with the same address as a map station is left out.
- The file's `volume` line is ignored: loudness stays the player's choice.
- The file is read again when another map is loaded.

### Frequencies

After the address, list the frequencies a station is on, for radios that show one:

```text
# name = address | frequency @ x, y | ...
Radiozurnal = https://rozhlas.stream/radiozurnal.mp3 | 94.6 @ 25500, 20000 | 90.9 @ 2307, -717
Regional    = https://example.org/regional.mp3 | 97.9
```

- `| 94.6` is the frequency everywhere. `| 94.6 @ x, y` is the frequency near that place.
- A station may list as many places as it has transmitters along the route.
- The place nearest to the bus decides the shown frequency. There is no blending, so one place
  per town is enough.
- `x, y` are game metres: the tile's column and row times 300 m, plus the position in the tile.

To find coordinates, look in the log when a bus is placed: `spawned at entry point 38
"Chlum,hl.sil." (12810.6, 3735.5, 60.3)`. Or take an entry point's numbers from `global.cfg`
(`[entrypoints]`: the position in the tile, then the tile's index into `[map]`). These are map
positions, not coordinates on the globe.

### Bus radio display

A radio script that shows the station and song declares the string variable `Snd_Radio_Text`
(in a `[stringvarnamelist]` file of the bus) and shows it in a text texture. openOMSI writes the
text there while the radio plays: ten characters, with longer text scrolling.

The radio itself reacts to the variables of OMSI's radio plugins:

| Variable | Meaning |
|---|---|
| `Snd_Radio` | 1 while a cassette or the radio plays (the first station) |
| `SndExt_Radio` | The station button, 0 = off |
| `SndVol_Radio` | Volume, 0 to 1, up to 2 |

Dmitrij's "Magnitola" works as it is. While it shows its track, its `magnitola_1` variable
(`frequency@station`, `@` being the line break) gets the map's frequency for the current place
in its first line and the station and song in its second.

## Weather

### Live weather of a real place

A map can have live weather: add an `openomsi_weather.cfg` beside its `global.cfg`. The format
and the player's setup are on the [Weather](WEATHER.md) page.

### Climate of a map

A map can give its climate in `openomsi_climate.cfg`. The natural weather preset uses it as its
baseline.

```text
[temperature]
-1.5
0.2
4.1
8.9
13.8
17.0
18.9
18.4
14.3
9.2
4.1
0.4

[precipitation]
42
35
41
37
55
68
71
62
49
40
47
50
```

- `[temperature]`: 12 monthly mean temperatures in °C, January to December, one per line.
- `[precipitation]`: optional, 12 monthly values in millimetres. Not used yet.

## Trolleybuses

OMSI 2 has no overhead wire of its own. Its trolleybus add-ons ship a plugin DLL that reads
Omsi.exe's memory and cannot run in openOMSI. openOMSI simulates the wire itself. A trolleybus
add-on needs two things:

1. **In the vehicle's `.bus`:** a `[trolley_pole]` per pole (roof hinge, boom length, spring
   force, mass, retriever and motor) and a drive, `[trolley_rheostat]` or `[trolley_async]`.
   - A vehicle with its own scripted drive just adds the poles. Its torque then works on the
     wire and stops without it.
   - A model with its own pole meshes says `visible 0` and rotates them by the game's
     `Trolley_Pole<k>_Elev` and `_Azim` variables.
2. **For the map:** a `trolley.txt` beside its `global.cfg`, or in a mod's `maps/<name>/` folder
   for a map that has none. It lists the wire spans with their sag, the sections and dead
   sections, the insulators and the switches.

The map's masts and hangers stay the map's own objects. Every key and variable is on the
[Trolleybuses](TROLLEYBUS.md) page. Converting existing add-ons: [Trolleybus mods](TROLLEY_MODS.md).

## Electric and hybrid buses

The game works out the energy of a battery bus itself and writes the charge into the bus's own
variable after the scripts have run, so dashboards and the cut-off at an empty battery go on
working. What the scripts take from that variable each frame is not used. A charge they give the
standing bus is kept.

The game finds the battery in one of two ways:

- a variable with `batt` or `akku` in its name and a constant of the same name with `_capacity`,
  `_kapazitaet` or `_max` (`electric_battery` and `electric_battery_capacity`). Names beginning with
  `elec_` are the 24 V battery and are left alone. As a diesel may have such a variable too, two of
  these must hold: the `[friendlyname]` says that the bus is electric, the variable's name does
  (`electric`, `elektr`, `traction`, `traktion`, `hochvolt`), the scripts keep no
  `engine_tank_content`;
- `engine_tank_content` and `engine_tank_capacity`, when the `[friendlyname]` says that the bus is
  electric (`electric`, `Elec`, `E-Bus`, `eCitaro`, `12E`...) and names no other drive.

A capacity from 100 to 800 is taken as kWh; any other counts as 350 kWh. Traction comes from
`M_Wheel`. Braking charges the battery: a negative `M_Wheel`, and, with the brake pedal down, 70 % of
the wheels' brake forces, as the motor of a real bus does most of the pedal's braking.
Auxiliaries, heating and cooling run while `engine_on` is 1. Trolleybuses are not concerned.

A hybrid is one of two kinds:

- with a battery variable whose name has `hybrid` in it (`hybrid_battery` and
  `hybrid_battery_capacity`), the scripts run the battery themselves. They are taken to count by the
  frame, for OMSI's 30 frames a second;
- with `hyb` in its `[friendlyname]` and no such variable, the game holds a battery of 5 kWh. Braking
  fills it, and its motor of up to 80 kW takes over part of the fuel the scripts burn.

HTML displays read `battery.charge`, `.energyKwh`, `.capacityKwh` and `.powerKw`
([HTMLTEXTURE.md](HTMLTEXTURE.md)).

## Rail vehicles and routes

Trams, metros and trains use their own `.bus` blocks and a map's transport folder:

- [Rail](RAIL.md): vehicle classes, track, pantographs, traction, brakes and couplings.
- [Transport modes](TRANSPORT_MODES.md) and [Transport formats](TRANSPORT_FORMATS.md):
  stations, routes, wires, switches, depots and signals.
- [Routes](ROUTES.md): lines and timetables of a map.

## What stays as in OMSI 2

These behave as in OMSI 2, so existing content works unchanged:

- The script stack (8 values) and registers (`l0`-`l9`, `s0`-`s9`).
- One `[spotlight]` lit at a time per vehicle, the one `Spot_Select` picks. `[spotlight_2]` and
  `[spotlight_cookie]` add more.
- 100 particles per emitter.

In a multiplayer session, other players see up to 7 doors, 15 wheels and 127 lamps of a vehicle.

## Specialised pages

| Page | Covers |
|---|---|
| [File formats](FORMATS.md) | Every OMSI 2 file format as openOMSI reads it |
| [PBR materials](PBR.md) | Normal, roughness, metalness and occlusion maps |
| [HTML textures](HTMLTEXTURE.md) | Displays drawn from HTML, and the `window.omsi` API |
| [Modern HTML engine](HTMLTEXTURE_MODERN.md) | Flexbox, modern CSS and full JavaScript for displays |
| [Navigator textures](NAVIGATORTEXTURE.md) | A GPS screen in the cockpit |
| [Suspension](SUSPENSION.md) | Leaf, air and progressive springs |
| [Object scripts](OBJECT_SCRIPTS.md) | Lua logic for map objects |
| [Map packages](MAP_PACKAGE.md) | A pre-built map picture, street names, lines and relief |
| [Publisher packs](PUBLISHER_PACKS.md) | Signed and protected content packs |
| [Plugins](PLUGINS.md), [Plugin API](PLUGIN_API.md) | Lua and compiled plugins |
| [Trolleybuses](TROLLEYBUS.md), [Trolleybus mods](TROLLEY_MODS.md) | Overhead wire and poles |
| [Rail](RAIL.md) | Trams, metros and trains |
| [Freetex sync](FREETEX_SYNC.md) | `[matl_freetex]` pictures in multiplayer |
| [Mods](MODS.md) | Installing and ordering mods |
