# Launcher

The launcher is the window that opens when you start openOMSI: you put a drive together there,
install mods, change keys and settings, and update the game. This page describes every screen
and is the complete reference of every setting with its default.

## The window

The menu on the left has one entry per subject. An entry with several pages shows them as tabs above
the page:

| Entry | Pages |
| --- | --- |
| **Home** | Home |
| **Drive** | Drive |
| **Career** | Career |
| **Depot** | Depot, Companies |
| **Multiplayer** | Servers, Friends |
| **Running games** | Running games (only while a game runs, and for half an hour after it) |
| **Content** | Mods, Plugins, Add-ons, Timetable |
| **Settings** | Settings, Controls, Setup |
| **Help** | Tutorials, Troubleshooting |

The driver's **Profile** is at the foot of the menu. The arrow at the bottom collapses the menu to
icons. A folder or a `.zip`, `.7z` or `.rar` dropped on the window is installed as a mod.

The very first start on a computer opens the setup assistant, whose steps are the stops of a bus
line: OMSI 2 (found by itself, or chosen, dropped on the window, or downloaded from your Steam
account), graphics, controls, driving style, and the first drive or the first tutorial. **Not now**
leaves it; **Setup → Start the setup assistant** opens it again.

The launcher opens on **Home**, or on **Setup** when it cannot find OMSI 2. While a game runs
and the launcher is not in front, it rests (shows nothing) so that the game has the graphics card
to itself.

The launcher is a program of its own beside the game. `openomsi` started without arguments opens
it. Where it is missing, or its window cannot open (no WebView2 on an old Windows, no WebKitGTK
4.1 on Linux), the game says so. On Windows it offers Microsoft's WebView2 installer. On Android
the same page shows over the game's window; iPhone, iPad and the Mac app have a launcher of their
own (see [iPhone, iPad and Mac](APPLE.md)).

## Drive

The duty is put together here and started. **Settings → General → Launcher layout** chooses how
the page is laid out:

| Layout | What it looks like |
| --- | --- |
| **Big Map** (default) | the route map fills the page |
| **Control Room** | everything side by side |
| **Classic+** | two tabs, time and weather on top |
| **Classic** | in steps, as before |

### Map and duty

- **Map**: search the installed maps, filtered by *All*, *Starred*, *OMSI 2* or *Mods*. Star a map
  with the button on its tile to keep it in the *Starred* list, as with a bus. The route map shows
  roads, stops and entry points.
- **Timetable** or **Free drive**. With *Timetable*, choose a **Line** (filter by name) and a
  **Tour** of it. Only lines and tours that run on the chosen date are listed; *Show ended tours*
  adds the rest. A tour that does not run on that date says when it runs next, with *Drive it on
  that day*.
- The **Roadbook** lists the trips of the tour with their departures and IBIS codes (line, route
  code, depot file). Click a trip to start with it. *Shift+U in the game types it for you*.
- **Start at**: the entry point. *Automatic* takes the one nearest the duty's first stop.
- *Show the command line* shows the game command the launcher will run.

### Bus

- Search the buses, filtered by *All*, *Starred* or *Mods*. A bus with parts from packs that are
  not installed says which packs are missing.
- **Livery** (the arrows preview the next and previous one), **Depot file**, **Fleet number** and
  **Number plate** (*Automatic* by default), and the *Onboard computer*.
- The bus picture is drawn by the game's own renderer under the chosen time and weather. Drag to
  turn it, scroll to zoom.
- **Add a note**: your own note on a bus, kept on this computer.

### Part names and Setvars

In any desktop Drive layout, choose a bus and click **Setvars** in the bottom
bar or below **Depot file** in **Vehicle settings & details**. The full-size editor opens
with pins for editable parts. **Done** returns to the same layout with your
choices. Use the header to change vehicle or livery and the preview controls
to change the view. **Auto focus** moves the camera to the selected part.
Switch it off to keep your current angle. **Back** restores the previous overview.
For parts with a known location, the editor renders option thumbnails from the
same angle using your current livery. You can still edit settings without a picture.

The desktop editor loads the local vehicle into a WebGL preview on demand and
reuses meshes when changing settings. Its script and material support is
approximate, so some details may differ in the game. If the vehicle cannot be
read locally or WebGL is unavailable, the native showroom provides the preview
without automatic focus or thumbnails. Other launcher previews use the native
renderer throughout.

Click a numbered pin repeatedly to cycle through nearby parts. A pin selects its category automatically.
Use **Engine**, **Transmission**, **Fuel** or **Accessories** to narrow the list.
Accessories can be filtered by **Exterior** or **Interior**. Dictionary entries
override name-based guesses. **All** lists every editable setting,
even when a name-based category guess is wrong. Use the list for
settings without a pin. **Automatic** restores the livery's value. If there are no matching settings, choose a bus with editable Setvars.

Open **Setvars → Dictionaries**. **Automatic** follows the launcher language
(Chinese, German or English, using English for other languages). You can also
pin one language. Each has a separate community copy and personal dictionary.

- **Use bundled dictionary** installs the [included labels](../launcher/setvar-dictionaries/) offline.
- **Check now** fetches the selected language from the openOMSI repository on GitHub
  for comparison without installing it. **Install** accepts the proposed
  version. **Download** replaces the community copy directly. These explicit
  requests send the selected language in a fixed public URL and no vehicle data.
- **Export JSON** saves a copy of either layer. **Remove** clears the community
  layer. **Reset JSON** clears only the personal layer. Both keep vehicle settings.

Under **Personal dictionary**, **Import JSON** reads a local UTF-8 file up to
2 MiB. Start with this example:

```json
{
  "global": {
    "vis_grill_invisible": {
      "label": "Grille frame",
      "category": "accessories",
      "side": "exterior",
      "description": "Show or hide the trim around the grille.",
      "options": { "0": "Visible", "1": "Hidden" }
    }
  },
  "vehicles": {
    "MAN_SD200": { "vis_grill_invisible": { "label": "Front grille frame" } }
  }
}
```

Optional `category` values are `engine`, `transmission`, `fuel` and `accessories`.
Optional `side` values are `exterior` and `interior`. Studio aliases such as
`gearbox`, `parts` and the Chinese category names are also accepted.
Supply at least one of the objects `global` and `vehicles`. The folder containing the .bus file determines the family, regardless of the
manufacturer or repaint shown in Drive. Community sources use one file per
family in each language. The launcher combines them for installation and export.
The vehicle folder overrides global fields, then a full relative path such as `Vehicles/Test/Example.bus`
overrides the folder. Keys ignore case and accept either path separator. Labels and
option names are limited to 80 characters, descriptions to 240. The dictionary only
names existing variables and values.

Personal entries override community fields. The launcher keeps both across
buses and restarts. The previous single import belongs to the first active
language. Replacing a personal file affects only that language. Invalid JSON or
a failed download leaves the previous copy intact. If local storage is
unavailable, changes last only until the launcher closes.

### Day and weather

- **Start time** and **Date**. The clock button sets the current time, the calendar button
  today's date. The mouse wheel turns the hours (left) or the minutes (right).
- **Season**: *By date* (as in OMSI) or *Spring*, *Summer*, *Autumn*, *Winter*, each with
  *Early*, *Mid* or *Late*.
- **Cars around**: AI traffic, 0 (*None*) to 300 (120 on phones).
- **Passengers**: people wait at the stops and ride along.
- **Timetable buses**: other buses of the timetable drive their lines.
- **Bus ready to go**: engine running, doors and lights set. On at first for a new player.
- **Start on foot**: walk to the bus, or place one later from the menu.
- **Weather**: see [Weather and seasons](WEATHER.md).
- **Start with a comfortable cabin temperature**: the cabin is set to 22 °C (72 °F) at the start
  of a drive. A saved situation keeps its own.

### Starting

Press **Start the duty**, or **Start driving** for a free drive. In multiplayer the button reads
**Host and drive** or **Join and drive** (see [Playing together](MULTIPLAYER.md)). With a game
already running it asks first and then reads **Start another game**. Saved situations from the
openOMSI content folder and the original OMSI 2 installation can be continued from the same page.
Only saves in writable content folders can be renamed or deleted. They must be OMSI `.osn` files
for an installed map; missing buses or unsupported custom save data cannot be restored.

## Depot

Your own buses. Each keeps its number plate, its kilometres, its fuel and its wear from one drive
to the next.

1. Press **Add a bus**, choose the bus, its livery, a name and a number plate.
2. Group buses into depots with **New depot**, **Rename the depot** and **Delete the depot**.
3. **Drive this bus** takes it to the Drive page.
4. **Visit the depot** opens a depot in the game: you stand in the yard on foot and your buses are parked
   under the solar roof, the last driven first; those out of order are in the workshop. A click opens the
   workshop's doors, and so does a bus that stops before one. The building carries your company's name. `G` at a driver's door gets in and drives the bus round the yard,
   and its kilometres count. *Refuel* and *Wash* in the game menu work in the wash hall. As many buses stand
   there as the graphics memory holds (*Parked buses on a server* in the settings changes it). A career's Office has
   the same button.

Each bus shows its dirt and its faults, with **Refuel**, **Wash**, **Repair** and **Repair all**,
and its **Recent runs**. Parts never wear out with **Maintenance** set to *Infinite* (the
default): choose *Normal* in **Settings → Gameplay** so that bulbs blow and doors wear as in OMSI.

## Career

A driver's own story on one of your maps, alone and offline, saved in `career.json` in the openOMSI
data folder. You begin as a trainee, get to know the lines, and may found a company; you may also
stay at the wheel to the end.

- **Begin a career** asks for your name, a map with a timetable, how demanding the career is, how
  long a shift is to be, and whether you begin as a trainee or with a company of your own.
- **The roster** is cut out of the map's real timetable, week by week: early, day, late and night
  shifts and two days of rest. Click a day still to come to swap it, or to work on a day of rest.
- **Start the shift** starts the game on that line, tour and trip. You may leave the game after any
  trip: every trip the game has marked since the start appears on the page, and **End the day**
  brings the report with your pay, your reputation on the line and a word from someone. A trip that
  went wrong through no fault of yours can be left out of the count.
- **From the depot**, beside it when the shift is driven with a bus of your depot, begins the shift in the
  yard: walk to the bus, get in and drive out of the gate. The shift's map loads and the same bus stands
  at its start. The clock there is a few minutes before the departure, however long you took in the yard.
- **About one shift in three brings an incident** (a missed connection, a sick colleague, a door
  that sticks, the first snow) with a choice to make. What you choose changes your pay, your
  reputation or how the day's trips are marked. It does not change the traffic or the roads in the game.
- **Six chapters** lead from the first day to a whole network. Three endings are open, and the
  career goes on after each.
- **The office** opens with your company: accounts and loan, buses (bought, used or leased), drivers,
  line contracts, tenders and depots. The company is one of the [Companies](#companies) page. A bus you buy
  goes to your [Depot](#depot) with its own plate and keeps its wear. Hired drivers work when you end
  your day; you do not see them drive on the map.
- **Journal** keeps your days and your figures. There you can also take the last day back (not in a
  demanding career), move to another map, or end the career. The file of a career you end is kept as
  `career-previous.json`.

The author of a map can add people and events of their own: see
[A map's own career events](MODDING.md#a-maps-own-career-events). On a phone the Career and
Companies pages are under **More**.

## Companies

Your own bus companies, saved on this computer (`companies.json` in the openOMSI data folder). A
company is made here, before any multiplayer: playing together still needs one player to host a
session, as before.

- **New company** asks for a name (48 characters at most). Each company has:
  - a **picture** (the logo): any picture file; the launcher shrinks it to a small square PNG,
    and **Remove the picture** takes it away,
  - a **colour** and a **description**,
  - a **fleet**: **Add a bus** picks a bus the way the Depot does. Each bus has its livery, a
    fleet number (one of the numbers the bus offers, or typed when it offers none; two buses of
    a company never share one) and a name of the company's own. A bus you do not have installed
    stays in the fleet and says *not installed*,
  - **lines**: a map, a line, a tour (empty: every tour of the line), the days of the week and
    the first and last departure. A last departure before the first runs past midnight.
    **Drive** starts the game on the line's first departure of the next day it runs, looking two
    weeks ahead from the date on the Drive page, with the bus of the fleet chosen above the lines.
- **Export the company...** writes the company as a `.omsicompany` file into a folder you
  choose. **Import...** reads one back as a new company, so a company can be kept, moved to
  another computer or sent to a friend. The file is checked as it is read: a picture that is not
  a small PNG, a bus path that leaves the game folder or a company of a newer openOMSI is refused.
  The Android app has no file dialogs, so it can neither import, export nor choose a picture.
- **Delete the company** removes it from this computer only.

This page is the first part of [the companies idea](https://github.com/openOMSI-org/openOMSI/issues/1072). A [career](#career) can run a company; members,
invitation codes and putting a company to use in a multiplayer session are not part of it yet.

## Servers

Dedicated servers and friends' sessions: saved servers, public servers, joining by address or by
session code. See [Playing together](MULTIPLAYER.md) and [Dedicated server](SERVER.md).

## Friends

Who of your friends is online and on which map, with a button to join their session; signing in goes
through Steam. See [Friends list](MULTIPLAYER.md#friends-list).

## Running games

Every game started from the launcher, and the games that ended in the last half hour.

- **Show the log file** opens that game's log. Any number of games can run at once.
- **Stop** asks the game to end as if Escape and Quit were chosen. It is given up to 8 s; only a
  stuck game is killed, and then its run is not saved.
- An ended game shows how it ended (its exit code, or killed).
- For a multiplayer session: the session code to copy, the players, and the chat.

## Mods

Install buses, maps and scenery from a folder or a `.zip`, `.7z` or `.rar`; switch installed
mods off or delete them; share a map's depot files. See [Mods](MODS.md).

## Plugins

Lua and OMSI plugins of the game. The **Installed** tab lists them with how they did in the last
game (*Ran*, *Did not load*, *Stopped after errors*), each with its settings. **Browse** lists
reviewed plugins to install, update or remove, with *Read the code*. **Plugins folder** opens the
folder. Nothing runs while **Settings → General → Disable plugins** is on. See
[Writing plugins](PLUGINS.md).

## Timetable

A map's timetable, edited and saved.

1. Choose the map and a **Line**, or make one with **New line**.
2. Make a **Tour**: the day of one bus, trip after trip, each with its departure time.
3. Add trips that exist, or **New trip on the map**: click the stops one after the other. Only
   the stops the map has a way to are ringed, and the route is drawn as you go. Depots are the
   amber squares.
4. **Copy +min** copies a tour later in the day; **Repeat** copies it every few minutes up to a
   time. `-1 min` / `+1 min` move a whole tour.
5. **Save all**.

Changes are saved as the line's `.ttl` and the trip's `.ttp` files in the content folder. OMSI
2's own files stay as they are. **Reset** puts the map's own timetable back.

## Add-ons

Projects made for openOMSI by others, with a link to each website. The list is read from [openOMSI-org/add-ons-list](https://github.com/openOMSI-org/add-ons-list) each time the page opens. See [Add-ons](ADDONS.md).

## Controls

The keys of `Inputs/keyboard.cfg` and the game controllers. Keys and controllers are kept in
`~/.openomsi/Inputs` (on Windows `C:\Users\<you>\.openomsi\Inputs`), so an update or a new
program folder keeps them. Keys saved beside the program are brought over there.

### Keyboard

The keys are in three lists: the game's (views, menu, chat …), the bus's (*Driving & the bus*) and
**App shortcuts**, openOMSI's own (timetable window, change by its value, wave to other drivers …),
some of which have no key at first. The app shortcuts are kept in the settings: every controls
profile shares them. The game's list also holds the view's zoom, the four look directions, the radio,
the route arrows and the free camera's keys, unbound until you give them one.

1. Click a key, then press the new one. Hold Shift, Ctrl or Alt for a combination. `Esc` cancels,
   `Backspace` or `Delete` clears the key.
2. A key that is used twice is red, and the page says what else uses it.
3. **Add another key for this action**, **Clear the key**, **Remove the entry** and **Add
   binding** edit the list. **Reset to defaults** brings back OMSI 2's keys.

The bus list can be filtered by a bus folder or `.bus` file, and says how many installed buses
use each action. With a ready-made **Driving keys** preset (Settings → Driving), the preset's
driving keys win over the list; changing a key switches to **Custom controls**. Every default key
is listed in [Driving](DRIVING.md#keys).

### Controls profiles

A profile is a named set of every key and every controller setting. One is in use, one is the
default for every bus, and a bus can have its own (**Use for {bus}**). Before each drive the
launcher switches to the bus's profile, or to the default one. Profiles can be duplicated,
renamed and deleted.

In the game, **Options > Controls** lists the profiles too: switching one on puts its keys and
controllers in use at once, without leaving the drive.

### Game controllers

Wheels, pedals, joysticks and button boxes, as OMSI's `gamectrler.cfg` has them. A gamepad works
without setting up (see [Driving](DRIVING.md#gamepad)).

- **Set up step by step** finds a device's axes: turn the wheel left, press each pedal. **Set up
  its buttons only** skips the axes.
- **Axes and pedals**: each axis with its job, *Reversed*, *Dead zone* and *Response curve*.
- **Buttons**: every button of the device, *By action* or *By button*. Press a button on the
  device to jump to it. An action can be *Latching* or *Continuous*. A hat can look round.
- **Use this device** switches a device off: it is neither read nor used for steering. **Remove
  this device** forgets its axes and buttons.
- A device nobody set up steers with its X axis. On Windows devices are read through DirectInput,
  as OMSI does.

**Force feedback** needs a driver that supports constant force. Per wheel:

| Setting | What it does | Default |
| --- | --- | --- |
| Steering force | overall strength of the steering forces | 100 % |
| Self-centring | how strongly the moving bus turns the wheel back straight (0–200 %) | 100 % |
| Damping | resistance to fast movement, so a released wheel settles (0–300 %) | 100 % |
| Parking resistance | how heavy the wheel is at a standstill (0–200 %) | 100 % |
| Minimum force | lifts small forces above a belt or gear wheel's dead zone (0–20 %) | 0 % |
| Smoothing | softens grainy steps in the force (0–50 ms) | 0 ms |
| Vibration | shakes, kerb jolts, road and engine tremble | 100 % |
| Invert force feedback | for a wheel that pushes the wrong way | off (on for a Logitech G27 or G29 on Windows) |

**Test the direction** checks the direction (take your hands off the wheel). Until a direction is
saved, *Home* and the wheel's page offer the test. A Logitech G923 is
turned round by itself. **Reset tuning** puts the tuning back. Changes are saved in
`~/.openomsi/Inputs/gamectrler.cfg`, the tuning in a section `[openOMSI.FFTuning]` that OMSI 2
ignores. A running game takes them the next time you drive, or at once with **Reload saved
controllers** in its controller menu. The same rows are in the game under **Controls → Game
controllers**, and the vibration every wheel shares (road, impacts, engine, fade-out) on its
**Force feedback** tab.

## Setup

Where things are.

| Field | What it is |
| --- | --- |
| **OMSI 2 folder** | the folder with `Omsi.exe`, `maps` and `Vehicles`; the folder around it or one inside it does as well. Empty: the usual places are searched (Steam libraries, Wine bottles) |
| **Game program** | the `openomsi` program the duties start. Empty: the one beside the launcher |

Press **Save**. The page also shows the content folder (mods), the settings and logs folder
(`~/.openomsi`), with buttons to open them. The OMSI 2 folder may be given with quotes, as
`Omsi.exe`, or as a folder inside it. Unpacked into the OMSI 2 folder itself, openOMSI keeps its
own content in an `openOMSI` folder there and never writes to the game's.

### Folders of this copy

Several copies of openOMSI (a test build beside the release, say) share `~/.openomsi` and the
content folder beside the program unless they are told apart. **Folders of this copy** sets, for
the copy the launcher belongs to:

| Field | What it is |
| --- | --- |
| **Settings folder** | settings, logs, caches, the launcher's choices, and the controls unless a content folder is chosen. Empty: `~/.openomsi` |
| **Content folder** | mods, saves, screenshots, and its own copy of the controls, which starts with those set before one was chosen. Empty: the one beside the program |

They are written to `openomsi-folders.cfg` beside the program and apply from the next start. The
file may be written by hand as well; a relative path is taken from the program's folder, so
`settings = settings` makes a portable copy:

```text
settings = settings
content = D:\openOMSI-test\content
```

`cache = <folder>` moves only the caches (textures, map pictures, the shader cache: the many
files that may take gigabytes) out of the settings folder, e.g. off the system drive (the
**Cache folder** of the Setup page). They go into a folder `openOMSI-cache` inside it: cleaning
them up deletes the oldest files, and the folder may hold others.

`OMSI_USER_DIR`, `OMSI_CONTENT` and `OMSI_CACHE_DIR` win over the file. A game the launcher starts is given the
launcher's folders, also when the **Game program** is somewhere else.

On a phone: copy the whole OMSI 2 folder into `openOMSI/OMSI 2` in the internal storage (see
[Android](ANDROID.md)).

## Tutorials

OMSI 2's four lessons, each started in its own situation with its pages beside the picture.
They come from OMSI 2's `Tutorials` folder.

## Troubleshooting page

**Help → Troubleshooting** has two tabs (phones have the Overview only):

- **Overview**: what went wrong in the **last game**, as its log tells it, with a button for the
  setting that helps and **Copy report**; problems by content (packs waiting for their bus, buses missing parts, map depot
  files, failed installs), with a fresh scan. **Disk cache and multiplayer downloads** shows
  their size, with **Clean to limits**, **Clear local cache…** and **Clear multiplayer
  downloads…** (close the games first; mods, saves and settings stay).
- **Model test**: loads a bus, a map, a mod, or any file or folder the way the game does and
  lists every warning. See [Troubleshooting](TROUBLESHOOTING.md#checking-content).

## Profile

The driver whose personnel file the game writes: hours, kilometres, punctuality, tickets,
experience and level, the best mark of each line and tour, the marks of the last trips and the
recent runs. Create, choose or delete a driver here,
and set their sex and date of birth. The figures
come from OMSI's `.odr` personnel files and the session summaries the game writes to
`~/.openomsi/sessions`.

Experience: a point per 100 m, and for each stop of a finished trip 5 points times the trip's mark
(10 km with 20 stops: 200 at a mark of 100, 140 at 40, 100 when the trip is left before its end). A
run without a finished trip loses 20 per crash, 50 per pedestrian hurt and 1 per jolt; in a finished
trip these are part of the mark. Runs from before trips were kept have their older formula.

## Settings

**Settings** holds every setting of `~/.openomsi/settings.cfg`. Every change is saved at once;
the game reads them when it starts (many also change at once in a running game, through its
**Options**). Keys the page does not manage are kept as they are.

- The search box (`Ctrl+F`) searches all settings, their help and their file keys.
- Tabs: Graphics, Driving, Camera, Sound, Gameplay, General, AI Lists (not on phones). The
  *Troubleshooting* tab opens the Model test.
- Rows that do not apply are hidden: Enhanced-only rows in Vanilla, Windows-only rows elsewhere.
- **Heavy** marks a choice that can cost many frames per second.

The tables below give each setting's name in the file in brackets. Phones and tablets start with
lower graphics defaults (2x MSAA, 4x anisotropic, no ambient occlusion, 1024 shadows, 128 mirrors,
60 fps, 900 m objects, 70 % passengers).

## Graphics settings

**Settings → Graphics** opens with a short page; **Advanced graphics** below it shows every option
under its topic, and **Simple** leads back. The launcher remembers which of the two you used. What
each mode and option looks like is explained in [Graphics](GRAPHICS.md).

| Setting | What it does | Default |
| --- | --- | --- |
| Graphics style (`graphics`) | Vanilla (as OMSI 2), Vanilla+, Enhanced | Vanilla+ |
| Real-Time Ray Tracing (`ray_tracing`) | Enhanced: traced sun shadows (when Sun shadows is on), occlusion, reflections; next start | off |
| Ray-traced global illumination (`rt_gi`) | experimental, with Real-Time Ray Tracing: light bounced between surfaces | off |
| Quality preset | Low, Medium, High, Extra, Max, Ultra, or Custom | Medium |
| Set up my game | chooses every setting for this device and the way you drive (see [Graphics](GRAPHICS.md)) | |
| Optimise for my PC | measures your next drive and adjusts the graphics | |
| Anti-aliasing (`msaa`) | Off, 2x, 4x, 8x MSAA | 2x |
| Upscaling (`upscaler`) | Standard (Catmull-Rom), AMD FSR 1, and DLSS / FSR 4 / FSR 3 / MetalFX where available | Standard |
| NVIDIA DLSS runtime | Windows with RTX: installs NVIDIA's DLLs after you accept their terms | |
| Upscaling quality (`upscale_quality`) | DLSS / FSR 4 / FSR 3 / MetalFX: Native to Ultra performance | Quality |
| Frame generation (`frame_generation`) | DLSS / FSR 3 / MetalFX: generated frames between the drawn ones | Off |
| FSR quality (`fsr_quality`) | FSR 1: Ultra Quality (77 %) to Performance (50 %), Automatic, or the render scale | Quality (67 %) |
| FSR sharpness (`fsr_sharpness`) | FSR 1's sharpening | 80 % |
| Render scale (`render_scale`) | draw smaller and upscale: Auto, 100 % to 50 %; on a computer also 150 % and 200 %, drawn larger and scaled down for smoother edges on a strong card | Auto |
| Anisotropic (`anisotropy`) | texture filtering, Off to 16x | 8x |
| Shadow map (`shadow_size`) | 256 to 4096 | 2048 |
| Ambient occlusion (`ssao`) | not in Vanilla | on |
| Sun shadows (`shadows`) | all graphics modes: the sun's drawn or ray-traced shadows | on |
| Shadows cast by (`shadow_casters`) | every solid mesh, or only `[shadow]` meshes as OMSI | every solid mesh |
| Shadow distance (`shadow_distance`) | how far smaller things cast shadows: normal (140 m), far or farthest (up to 700 m) | normal |
| Detail texturing up close (`detail_textures`) | fine grain on ground and roads | on |
| Ground bump from texture (`ground_bump`) | Enhanced: fine relief on terrain with no normal map, read from its own texture; road splines need a supplied normal map | off |
| Brightness (`brightness`) | every map and weather: the world's light, 0–200 % | 100 % |
| Night brightness (`night_brightness`) | Enhanced: lifts the night, Off to +3 | Off |
| Nightmap glow (`nightmap_glow`) | Enhanced: glow around nightmap-lit surfaces in the main view, Off to 4 | Off |
| LED glow (`led_glow`) | Enhanced: LED destination dots' glow, Off to 15 | 6 |
| LED mip strength (`led_mips`) | Enhanced: LED matrix sharpness vs. shimmer, 0 to 4 | 1.3 |
| OMSI's shadow meshes (`shadow_blobs`) | the flat shadow under a vehicle | on |
| Reflective objects reflect (`reflections`) | strength of the reflection maps, Off to 100 % | 100 % |
| Road glare (`road_glare`) | Enhanced: highlights on roads, 0–200 % | 100 % |
| Traffic headlight brightness (`traffic_headlights`) | other vehicles' headlamps, 0–200 % | 100 % |
| Clouds (`clouds`) | | on |
| Enhanced sky (`enhanced_sky`) | Vanilla+: the sky, the clouds and the sunlight of Enhanced over the Vanilla+ picture; from the next start | off |
| Sun glow (`sun_glow`) | Vanilla and Vanilla+: the glow and star round the sun while it is in sight, as in OMSI 2 | on |
| Driving motion blur (`driving_motion_blur`) | the view streaks away from the centre with speed; with its strength (`driving_motion_blur_intensity`), 0–100 % | off, 50 % |
| Cloud quality (`cloud_quality`) | Enhanced: High or Low | High |
| Street light (`street_light`) | Enhanced: shade and bounced light of a whole street; Auto, On, Off | Off |
| Light has shadows (`light_shadows`) | Enhanced: Off, Street lamps and vehicles, Every light | Off |
| Cloud shadows and light shafts (`cloud_shadows`) | Enhanced | off |
| Glow of lights (`light_glow`) | Enhanced: glare and halos round lights | off |
| Volumetric fog (`volumetric_fog`) | Enhanced: fog you can see light in | on |
| Rain quality (`rain_quality`) | High, Medium, Low | High |
| Tyre dust (`tyre_dust`) | wheels on dirt, grass or gravel throw dust on a dry road; needs a rain quality above Low | off |
| Breath in the cold (`cold_breath`) | below about 7 °C the breath of people outside shows within 25 m, thicker the colder it is | on, off on a phone |
| Vehicle smoke (`vehicle_smoke`) | All vehicles, Player only, Off | All vehicles |
| Fireworks (`fireworks`) | the rockets and bursts of a map's festive nights: Automatic, All, Fewer sparks, Off; the bangs stay | Automatic (All in Enhanced on a computer, Fewer sparks otherwise) |
| Puddles / Real-Time Reflections (`puddles`) | wet-road reflections: High, Low, Off | High |
| Frosted windows (`window_frost`) | frost on the bus's panes in freezing weather; a warm cabin and the defroster clear it | off |
| Misted windows (`window_mist`) | mist on the inside of the bus's panes in cold, wet weather; the heating and the defroster clear it. Off: the glass always stays clear | on |
| Windy trees (`windy_trees`) | foliage sways in the wind, a little even in a calm | on |
| Moving tree shadows (`moving_tree_shadows`) | with *Windy trees*, the trees' shadows sway too | off |
| Detailed trees (`detailed_trees`) | full crowns of leaves close up, falling leaves in autumn | on |
| Fallen leaves (`fallen_leaves`) | in autumn, leaves lie under the trees and along the kerbs; a change shows in the parts of the map loaded after it | on, off on a phone |
| Built-up snow on roads and roofs (`road_snow`) | snow builds up, with ruts and tracks | off |
| Road dirt on the vehicles (`procedural_dirt`) | Enhanced: road dirt where it lands, washed by rain; off: the bus's own dirt as in OMSI 2 | on |

### Display

| Setting | What it does | Default |
| --- | --- | --- |
| Fullscreen (`fullscreen`) | | off |
| Window size (`resolution`) | Automatic, or 1280 x 720 to 5120 x 1440 (including 3440 x 1440) | Automatic |
| 16:9 HUD safe area (`hud_safe_area`) | desktop only: centre the interface in a 16:9 area in very wide windows; off: OMSI 2's edge-to-edge layout | off |
| V-sync (`vsync`) | | on |
| Simulation on its own thread (`sim_thread`) | | on (off on phones) |
| Frame limit (`max_fps`) | screen refresh rate, 30 to 144 fps, Unlimited; at most 30 fps while another window has the focus | screen refresh rate |
| Minimum frame rate (`min_fps`) | Off, 30, 45, 50, 60 fps: under it the game lowers the costly graphics step by step during the drive (FSR 3 or 4 quality down to Performance without frame generation, mirrors, light shadows, fog, glow, street light, ambient occlusion, clouds, rain, render scale) and raises them again with room; steps that do not make the game faster go back, and only the mirrors are lowered when the processor is the limit; nothing is lowered with `auto_lighten` off; the saved settings are not changed | 30 fps (Off on phones) |
| Lighten the picture when the card is slow (`auto_lighten`) | at the smallest render scale, ambient occlusion and frame generation go off for the drive; off, the minimum frame rate lowers nothing either | on |
| Draw the mouse cursor in the game (`software_cursor`) | for a G-SYNC screen that stutters when the mouse moves | off |
| Graphics API (`graphics_api`) | Windows: Automatic, Vulkan, DirectX 12, DirectX 11 (through ANGLE), OpenGL; Linux/Android: Automatic, Vulkan, OpenGL; not on a Mac | Automatic |

### World and memory

| Setting | What it does | Default |
| --- | --- | --- |
| View distance (`view_distance`) | how far tiles stay loaded, 300 to 2500 m; tiles load as OMSI 2's neighbouring tiles, a square around you: 9 tiles at 300 m, 25 at 600 and 900 m, 49 at 1200 m, 81 at 1500 m, 169 at 2000 m, 225 at 2500 m (a free camera or LAN players elsewhere add nine each, and more only up to 64 tiles in all, 100, 196 and 256 above 1200 m; with the tiles left behind up to 81, 121, 225 and 289, the farthest going first), fewer while the game runs under 20 fps or the card is nearly full | 1200 m |
| Force minimum loading (`force_minimum_loading`) | on: only the tile you are on and its eight neighbours stay loaded (9 tiles), whatever the view distance says, never adapting up; the least memory and loading work possible | off |
| Object distance (`max_obj_dist`) | Automatic, 300 to 3000 m | Automatic |
| Small objects (`min_obj_size`) | All, Normal, Fewer, Few | Normal |
| Object complexity (`object_complexity`) | All (3), Normal (2), Fewer (1), Few (0): OMSI 2's *Max. complexity* - decoration that its `.sco` (`[complexity]`) or its record on the map marks above this is neither drawn nor run into; roads, stops, signals, waiting places and what makes a sound always stay; from the next start | All (1 in the *Low* preset) |
| Mirrors (`mirror_size`) | Off, 128, 256, 512, 1024 | 256 |
| Bus mirror refresh (`mirror_refresh`) | None (frozen), Economical, Full, Every frame | Full |
| Mirror quality (`mirror_quality`) | Enhanced: Standard, or As the picture | Standard |
| Mirror panels every frame (`mirror_hud_every_frame`) | the panels' mirrors drawn every frame | off |
| Shadows in the mirrors (`mirror_shadows`) | | off |
| Smoke and spray in the mirrors (`mirror_particles`) | | off |
| Video memory (`video_memory`) | Automatic (nine tenths of the card), or 1 to 16 GB | Automatic |
| Lower texture quality to save video memory (`texture_vram_saver`) | on: textures turn blurry when the card runs short of memory, which can spare a small card from running out; off: those near you always keep their full quality, and only those 150 m away or more are made smaller when the card is full | off |
| Compress textures on loading (`texture_compression`) | | on |
| DXT/BC textures stay compressed on the GPU (`gpu_texture_compression`) | off: for a driver that mishandles them, at 4–8 times the memory | on |

### Graphics profiles

Save the graphics settings under a name (**Save current graphics as profile**), then **Load** or
**Delete** them. **Import** and **Export** share a profile as a file. A profile holds only the
graphics settings, not the full screen choice or the graphics API.

## Driving settings

**Settings → Driving**, column *Keyboard & mouse*. On phones *Touch controls* come first: **Door
buttons** (Standard / Direct OMSI triggers, default Standard), **Pedal length** (80–160 %,
default 100 %), **Pedal rest zone** (0–40 %, default 15 %) and **Hide the touch controls while a
gamepad is used** (`touch_hide_with_pad`, default on).

| Setting | What it does | Default |
| --- | --- | --- |
| Driving keys (`drive_keys`) | W A S D + arrows, W A S D only, Arrow keys only, Custom controls | W A S D + arrows |
| Steering linearity (`steering_linear`) | keys turn at OMSI's steady pace | off |
| Old Steering (`old_steering`) | the wheel stays where you leave it | off |
| Dynamic steering (`red_steer_spd`) | slower keys at speed | off |
| Mouse steering sensitivity (`mouse_sens`) | 10–300 %, 100 % = OMSI | 100 % |
| Mouse pedal strength (`mouse_pedal_strength`) | cursor travel for full pedal, 50–200 % | 100 % |
| Smooth mouse steering (`mouse_smooth`) | off: the wheel follows the cursor at once | on |
| The mouse works the pedals (`mouse_pedals`) | off: the mouse only steers | on |
| Hold the cursor while the mouse steers (`mouse_hold`) | off: system crosshair, window edges are the lock | on |
| A right click ends the mouse steering (`mouse_right_off`) | as in OMSI | off |
| Keep cursor at steering point (`mouse_keep_cursor`) | Leave the pointer at the steering cross when mouse steering ends | off |
| Indicators cancel themselves (`blinker_cancel`) | as the bus's script does | on |
| The keyboard brake stays on until the throttle (`brake_hold`) | as in OMSI | on |
| Pedal keys speed (`key_pedal_speed`) | 25–200 %, 100 % = OMSI | 100 % |
| Automatic clutch (`auto_clutch`) | manual gearboxes | on |
| Automated manual gearbox (`auto_shift`) | shifts a manual gearbox by the engine speed | off |

**Change the keys** opens the Controls page.

### Wheel, pedals and gamepad

Column *Game controllers*. **Set up a wheel or pedals** opens Controls → Game controllers.

| Setting | What it does | Default |
| --- | --- | --- |
| Wheel rotation (`wheel_range`) | your wheel's rotation lock to lock, 180–2700° | 900° |
| Full lock at (`wheel_lock`) | wheel angle for the bus's full lock; OMSI = the whole wheel; 1:1 = as far as the cab's steering wheel of each bus turns (`wheel_lock=1`) | OMSI |
| Cab wheel rotation (`cab_wheel_rotation`) | how far the cab's wheel model turns; Automatic = the bus's own | Automatic |
| Throttle pedal strength (`pedal_throttle`) | 50–200 % | Normal |
| Brake pedal strength (`pedal_brake`) | 50–200 % | Normal |
| H-pattern shifter: return to neutral (`momentary_gears`) | for a shifter with no neutral button | off |
| Arrow keys switch the cameras with a wheel too (`arrows_switch_cams`) | off: with a wheel the arrows turn the view | off |
| The view stays after looking aside (`arrow_look_stays`) | off: the view returns to the road when a look left/right key or button, or an arrow with a wheel, is let go | on |
| Keep driving in the background (`ctrl_background`) | controllers work and the frame rate stays full while the window is not in front | off |
| Gamepad type (`pad_type`) | Automatic, Xbox, PlayStation 4, PlayStation 5 | Automatic |
| Default gamepad buttons (`pad_buttons`) | indicators, doors, views, gears, horn, menu, pause | on |
| Stick steering speed (`pad_steer_speed`) | 0.8–5 s | 2.0 s |
| Stick steering smoothing (`pad_steer_smooth`) | Off to 300 ms | 120 ms |
| Stick dead zone (`pad_deadzone`) | 0–40 % | 8 % |
| Stick steers like a wheel (`pad_steer_linear`) | for a wheel seen as a gamepad | off |

### Force feedback

| Setting | What it does | Default |
| --- | --- | --- |
| Force feedback and vibration (`ff_enabled`) | off: the game sends the wheel no forces and, on Windows, leaves it to its own software | on |
| Invert force feedback by default (`ff_invert`) | wheels with a saved direction keep their own | off |
| Road texture vibration (`ff_road_vib`) | Off to 400 % | Normal |
| Impact vibration (`ff_impact_vib`) | Off to 400 % | Normal |
| Engine vibration (`ff_engine_vib`) | Off to 400 % | Normal |
| Vibration fade-out (`ff_fade`) | how long a jolt eases away, Off to 1.5 s | 280 ms |

**Reset wheel settings** puts these and the wheel rows back.

## Camera settings

**Settings → Camera**, column *Driver's view*.

| Setting | What it does | Default |
| --- | --- | --- |
| Seat forward / back, up / down, right / left (`seat_y`, `seat_z`, `seat_x`) | moves the driver's eye, ±60 cm | 0 |
| Head pitch (`seat_pitch_deg`) | the neutral view angle, ±45° | 0° |
| Field of view (`fov`; `triple_fov_deg` with three screens) | 20–120°, or Default (the bus's cameras) | Default |
| Mouse look sensitivity (`look_sens`) | 10–200 % | 100 % |
| Right stick turns the view (`right_stick_look`) | off: the gamepad's right stick leaves the camera alone | on |
| Smooth the mouse look (`look_smoothing_ms`) | Off to 200 ms | Off |
| Head sway at a standstill (`head_idle`) | a head at rest breathes and shifts, Off to 100 % | Off |
| Sway pace (`head_idle_pace`) | 50–200 % | 100 % |
| Driver's view turns with the steering (`steer_look`) | the view turns into the curve | off |
| Steering view angle (`steer_look_angle`) | at full lock, 0–60° | 30° |
| Steering view response (`steer_look_response`) | smoothing, 50–1000 ms | 250 ms |
| Head moves with the bus (`head_movement`) | | on |
| Camera glides between viewpoints (`driverview_smooth`) | | on |
| Driver's hands in the cab view (`hands_in_cab`) | | off |
| Driver's body in the cab view (`body_in_cab`) | only the head hidden | off |
| Driver sits as in OMSI 2 (`driver_like_omsi`) | | off |
| Right mouse button turns the view (`alt_view`) | off: right zooms as in OMSI, the wheel button turns | on |
| Mirror panels on the screen (`mirror_hud`) | first panels for a bus without a layout: Off, Left, Right, Left and right, Left right and front | Off |
| Precision mouse zoom (`precision_zoom`) | FOV curve instead of linear | off |
| Zoom on a key (`zoom_hold_amount`) | how far *Zoom while held* zooms | 2x |
| Zoom key stays (`zoom_hold_latch`) | one press in, the next out | off |
| Flashlight follows the cursor (`flashlight_cursor`) | with the cursor free | off |

**Reset the seat position** puts the seat and pitch back. The seat set in the game menu is kept
per bus in `~/.openomsi/seats.cfg`; a bus never fitted uses the seat of these settings. The
automatic steering turn is suppressed while VR or head tracking controls the view.

### Outside views, head tracking, triple screen, VR

| Setting | What it does | Default |
| --- | --- | --- |
| Camera collisions (`camera_collision`) | outside view: objects stop the camera (the ground always does) | on |
| Driver at the wheel (`driver`) | outside views | on |
| Driver's character (`driver_character`) | who you are at the wheel and on foot, seen by the other players too: one of 58 of the high quality people, a character from the map's `drivers.txt` or `humans.txt`, an installed `Humans` `.hum` file, or the map's driver | the map's driver |
| Head tracking (`head_tracking`) | TrackIR / opentrack, natively | off |
| Head tracking with (`head_tracking_source`) | Automatic, Tobii eye tracker, opentrack (UDP 4242) | Automatic |
| Look further at the screen's edges (`tobii_edges`) | Tobii | off |
| Smoothing (`head_tracking_smoothing`) | Tobii, 0–100 % | 50 % |
| Dead zone (`head_tracking_dead_zone`) | Tobii, 0–1° | 0.1° |
| Yaw, pitch, roll, X, Y, Z sensitivity | per axis, 0 switches it off | 100 % |
| Invert yaw … Invert Z | per axis | off |
| Two or three screens (`triple_screen`) | a projection of its own for each screen | off |
| Screens in the row (`triple_layout`) | Three screens, Main screen and left screen, Main screen and right screen | Three screens |
| Span the monitors at startup (`triple_span`) | | on |
| HUD on centre screen (`triple_hud_center`) | | on |
| Visible width of one panel (`triple_width_mm`) | | 600 mm |
| Eye to centre screen (`triple_distance_mm`) | | 650 mm |
| Both frames at each join (`triple_bezel_mm`) | | 0 mm |
| Left / right screen inward angle | | 45° |
| Eye above screen centre (`triple_eye_height_mm`) | | 0 mm |
| Use OpenXR headset (`vr`) | Windows | off |
| Eye resolution (`vr_scale`) | 50–100 % | 65 % |
| Head tracking smoothing (`vr_head_smoothing_ms`) | Off to 30 ms | Off |
| Bus mirror refresh (`vr_mirror_rate`) | Off, 8/s to 360/s, Every frame | 16/s |
| Show headset picture on monitor (`vr_desktop_mirror`) | | on |

**Reset head-tracking axes** sets all six to 15 % and not inverted. Several screens:
[Two or three screens](triple-screen.md). VR: [Virtual reality](VR.md).

## Sound settings

**Settings → Sound**.

| Setting | What it does | Default |
| --- | --- | --- |
| Volume (`volume`) | master volume | 60 % |
| Passengers (`vol_passengers`) | what the passengers say | 100 % |
| Spoken directions (`vol_directions`) | the navigator's directions, by Windows' voices; 0 % is off | 0 % |
| Traffic (`vol_ai`) | AI vehicles | 100 % |
| Surroundings (`vol_scenery`) | scenery sounds | 100 % |
| Doppler effect (`doppler`) | | on |
| 3D sound for headphones (`audio_headphones`) | each `[3d]` sound comes from where it is, all round the head; Auto: when the system says the sound comes out of headphones; no effect with 5.1 or 7.1 output | Auto, Off on phones |
| Buildings and echoes (`audio_acoustics`) | buildings hide the sounds behind them, far sounds are duller, walls beside you throw sounds back, tunnels, streets and the inside of your bus echo | on, off on phones |
| Ambience (`ambient`) | places, weather, nature, town | on |
| Ambience volume (`vol_ambient`) | | 80 % |
| Passenger voices (`pax_voices`) | Greetings and tickets, Only the ticket asked for, Silent | Greetings and tickets |
| Radio: small speaker / FM hiss / signal dropouts | see [Radio](RADIO.md) | 0 |
| Voice chat (`voice_enabled`) | multiplayer voice | off |
| Microphone (`voice_mode`) | Push to talk, or Open microphone (nearby) | Push to talk |
| Microphone gain (`voice_mic_gain`) | 0–400 % | 100 % |
| Open microphone: speech threshold (`voice_threshold_db`) | −80 to −10 dB | −45 dB |
| Voices: volume / nearby / radio | 0–200 % | 100 % |
| Nearby voice range when you host (`voice_range`) | 10–300 m | 75 m |
| Show who is talking (`voice_talker_list`) | | on |
| Everybody else's voice chat off (`voice_all_off`) | | off |

If the sound crackles with *3D sound for headphones* or *Buildings and echoes* on, look at the sample rate
of the sound device: at 96 kHz both cost about twice as much as at 48 kHz, at 192 kHz about four times.
Set the device to 48 kHz in the system's sound settings, or turn the two off.

The second column, **Radio stations**, edits your stations (see [Radio](RADIO.md)). Voice chat:
[Voice chat](VOICE.md).

## Gameplay settings

**Settings → Gameplay**, column *Passengers*.

| Setting | What it does | Default |
| --- | --- | --- |
| Boarding (`boarding`) | Pay and take the ticket, The driver sells the ticket, Just walk in | Pay and take the ticket |
| Standing passengers (`standing_chance`) | Never, 5 % to Always | 5 % |
| Passenger animations (`passenger_animation`) | Original OMSI, or Natural (procedural, with IK) | Original OMSI |
| Character models (`character_models`) | Original, High quality (Rocketbox avatars), or Mixed (half of the people each) | Original |
| Payment (`pax_payment`) | As the ticket pack says, Cash only, Cash and card (half of the buyers each), Card only. A card lies on the cash desk and is clicked like the coins; no change is due | As the ticket pack says |
| Passengers pay the exact fare (`exact_fare`) | off: they overpay and need change, as in OMSI | off |
| The change can run out (`cash_till`) | the driver has a till of 20 of each coin and 3 of each small note; payments go in, change comes out | off |
| Passengers get up near their stop (`pax_stand_near_stop`) | on long legs they ring and get up in the last 500 m | off |
| Passengers react to bad driving (`pax_bad_driving`) | complaints, falling over, getting off early | on |
| Passengers ask for their stop early (`pax_ask_early`) | on: everybody rings in the first half of the way to the stop; off: anywhere along it, the last ones 100 m before | off |
| Passengers board by the destination sign only (`pax_need_sign`) | the duty alone fills no bus, as in OMSI 2 | off |
| Riders in the aisle make way (`pax_make_way`) | standing riders step aside for those getting off | off |
| Loud passengers at night (`pax_loud`) | now and then somebody gets loud on a late trip and bothers those near them; ask them to be quiet or to leave, or call the police; single player and LAN host only | off |
| Some passengers ride back from the last stop (`pax_ride_back`) | one in four of those who get in at the last three stops before the end stays aboard for the next trip, if it leaves within 15 minutes; the player's bus on a duty only | off |
| Passenger connections between lines (`passenger_connections`) | onward trips, single player only | off |
| Connection chance (`passenger_transfer_percent`) | 0–100 % | 20 % |
| Passengers signal approaching buses (`passenger_hailing`) | one of those waiting raises a hand, with either animation | off |
| Signal only at request stops (`passenger_hailing_requests`) | not where the timetable has the bus stop anyway | off |
| Passengers react to full buses (`passenger_full_bus_reaction`) | | off |
| Passengers add weight to the bus (`passenger_mass`) | each rider's weight on the bus's physics, as in OMSI 2, see below | on |
| Passenger weight (`passenger_weight_kg`) | for passengers whose `.hum` gives no `[mass]`, 40–120 kg | 75 kg |
| Short rides stand by a door (`pax_short_rides_stand`) | | off |
| Passengers with luggage and mobility aids (`pax_belongings`) | bags, backpacks, suitcases, canes, rollators, prams and wheelchairs; prams and wheelchairs press the pram button (`door_kinderwagenwunsch`) | on |
| Arrival announcements at the stop (`auto_announce`) | depot files with two recordings per stop | off |
| …also on buses without a standard IBIS (`announce_universal`) | the game plays the recordings itself where the bus has no `IBIS_vor` key or `IBIS_busstop` counter; a bus that announces by itself is left alone | off |
| How many passengers (`pax_density`) | 0–200 % | 100 % |
| Read the map's passenger numbers exactly (`pax_stop_numbers_exact`) | a stop's numbers as the map writes them, not rounded as in OMSI 2 | off |
| Ability to get up (`get_up`) | `Ctrl+Shift+G` gets up and walks | off |
| Start with a full tank (`full_tank`) | | on |
| Trip summary (`trip_summary`) | | on |

**High quality** character models draw the people with 91
[Microsoft Rocketbox avatars](https://github.com/microsoft/Microsoft-Rocketbox) with living faces:
they blink, look about, smile when they pay and move their lips. It is drawn on your computer
only; where people go, sit and pay does not change, and in multiplayer the others see their own
people. The avatars are downloaded once (about 250 MB, into `~/.openomsi/avatars`); until then
the people stay the content's own. On Android the passengers are twelve of them, with smaller
pictures and still faces, to spare the phone's memory.

**Passengers with luggage and mobility aids** gives some people a bag, a backpack, a briefcase or
a suitcase, and a few a cane, a rollator, a pram or a wheelchair, in several colours. They walk
slower; a pram or a wheelchair rides in a standing place by a door, and a wheelchair waits for
the next bus when there is none (the SD200 double-deckers have none). There are
three models of each in the game; more of them, or others in their place, go into
`~/.openomsi/props` ([how to make them](MODDING.md#passenger-prop-models)).

### Traffic

| Setting | What it does | Default |
| --- | --- | --- |
| Random traffic (`ai_unsched_factor`) | 25–200 % | 100 % |
| Player traffic schedule (`ai_traffic_00`, `ai_traffic_06`, `ai_traffic_09`, `ai_traffic_15`, `ai_traffic_18`) | Five 0–300 % scale points at 00:00, 06:00, 09:00, 15:00 and 18:00; interpolated between times | 100 % each |
| AI reaction time (`ai_reaction`) | 25–200 % | 100 % |
| AI horn patience (`ai_honk_factor`) | 25–400 % | 100 % |
| Timetable vehicles (`ai_max_scheduled`) | All, or at most 10, 25, 50 | All |
| Parked cars (`ai_max_parked`) | None, Every space, at most 35, 100, 250 | Every space |
| People at once (`ai_max_humans`) | 50 to 1000 | 200 |
| Drive as an extra bus (`extra_bus`) | off: the timetable leaves your tour to you; on: its own bus of the tour runs as well, OMSI 2's "Driving as Amplifyer" (in a LAN game, as the host has it) | off |
| Parked buses on a server (`parked_buses_drawn`) | Automatic, None, at most 5, 10 or 25 | Automatic |
| Timetable buses ahead of time wait only at timed stops (`ai_wait_timed_stops_only`) | off: an early bus waits at every stop, as in OMSI | off |
| AI cars overtake a slow bus (`ai_overtake_buses`) | on: on a road with one lane each way a car goes past a slow bus on the move when the other side is free for long enough; off: it goes past only a bus that stands | off |
| AI bus drivers greet you (`ai_greet`) | on: drivers of timetable buses coming the other way raise a hand to you as you meet, though not every driver does; off: they wave back only when you wave | off |
| AI bus drivers flash their headlights (`ai_greet_flash`) | on: they flash their high beam at you, and at each other near you, though not every driver does | off |
| Cyclists in the traffic (`ai_cyclists`) | on: on the quiet streets of a map without bicycles of its own, up to 10 of the random vehicles are cyclists; off: none | on, off on a phone |
| Quiet and busy days (`ai_varied_days`) | on: each start of the game draws a day with 80 to 100 % of the random traffic you chose and 85 to 115 % of the people at the stops; while rain or snow falls 10 % fewer cars and 10 % more people; Saturdays, Sundays and holidays have fewer cars and people, school holidays a thinner rush hour, and a Friday afternoon runs up to an hour ahead, unless the map has its own curves by day of the week; off: as in OMSI 2 | off |
| AI drives through cars parked in its lane (`ai_drive_through_parked`) | on: as in OMSI 2, for maps with cars left in the lane where there is no way round; off: the AI stops behind such a car and goes round it | off |

The time-of-day settings multiply the map's own traffic schedule, so leaving them at 100 %
preserves each map's existing behavior. The final point at 18:00 transitions to the 00:00 value
at midnight. The schedule applies to random road traffic, not timetable buses.

With this setting on, an early timetable bus waits only at its first and last stop, railway
stations and stops with a time of their own.

### Simulation

OMSI's own options.

| Setting | What it does | Default |
| --- | --- | --- |
| Maintenance (`maintenance`) | Infinite (no wear), Very bad, Bad, Normal, Good | Infinite |
| Autosave (`autosave`) | Off, every minute, every 3, 5 or 10 minutes, or when the bus stops (at most once a minute); leaving the game always saves; not in multiplayer | every 5 minutes |
| Collisions with vehicles (`collision_vehicles`) | impacts deform the struck AI vehicle where its model allows | on |
| Collisions with objects (`collision_objects`) | walls, poles, bridges; off is OMSI's `no_collision` | on |
| Collisions with people (`collision_pedestrians`) | | on |
| Realistic damage (`realistic_damage`) | dents, scratches, broken glass, an engine that runs worse and smokes; off is as in OMSI 2 | on |
| Lamps that fail (`damage_lamps`) | with realistic damage: a lamp hit close by flickers or goes out until the bus is repaired | on |
| Steering damage (`damage_steering`) | with realistic damage: after a hard blow at the front the steering pulls, turns slower and less far, and jams once wrecked | on |
| Engine damage (`damage_engine`) | with realistic damage: an engine hit close by smokes black, stumbles and loses power, and gives no drive once wrecked | on |
| Start at the real time (`use_real_time`) | | off |
| Start on today's date (`use_real_date`) | | off |
| Keep today's year (`use_real_year`) | even outside the map's years | off |
| Sync the clock with the real time (`time_sync`) | locks the time; the host's in multiplayer | off |
| Sync the weather with METAR (`metar_sync`) | locks the weather; see [Weather and seasons](WEATHER.md) | off |
| Airport (`metar_station`) | whose METAR report is used | the nearest to the map |
| Time speed (`time_speed`) | Real time, x2 to x30; not in multiplayer | Real time |

`collision_objects` and `autosave` (OMSI's `noAutoSave`) are taken from OMSI's own options when
openOMSI starts the first time.

## General settings

**Settings → General**, column *Interface & online*.

| Setting | What it does | Default |
| --- | --- | --- |
| Launcher theme | openOMSI V2 (dark, light or as the system) and the look before it (Dark, Light, System); the game follows dark or light | openOMSI V2: Dark |
| Launcher layout | Big Map, Control Room, Classic+, Classic | Big Map |
| Launcher size | Smallest to Largest | Normal |
| Language (`language`) | the interface's language | English |
| Translate the remaining texts automatically (`machine_translation`) | offline, downloads 620 MB once | off |
| The launcher rests while a game runs (`launcher_rest`) | gives the graphics card to the game | on |
| Discord Rich Presence (`discord_status`) | your status in Discord, with the version on the logo (Discord must run on this computer) | on |
| Discord: the map / bus / line / next stop / multiplayer / buttons | what Discord shows | on |
| Disable plugins (`disable_plugins`) | next game without Lua or OMSI plugins | on (new installs) |
| WebSocket host 1–3 (`ws_host_1` to `ws_host_3`) | hosts a plugin may connect to, see [Plugins](PLUGINS.md) | not set |
| Remote cockpit (`remote_cockpit`) | the cockpit on a phone or tablet of the same network; the address and the code are in the game menu | off |
| Stream overlay (`stream_overlay`) | a page for OBS, Streamlabs or TikTok LIVE Studio with your line, next stop and score, see [Streaming](DRIVING.md#on-your-stream) | off |
| Streamer mode (`streamer_mode`) | a game you host tells nobody your address, and others join with a short code, see [Streamer mode](MULTIPLAYER.md#streamer-mode) | off |
| Game interface size (`ui_scale`) | 50–200 % | 100 % |
| Interface grows with the window (`ui_scale_window`) | above 1080 lines, up to twice | on |
| Interface opacity (`ui_opacity`) | backgrounds only, texts stay solid; 20–100 % | 85 % |
| Theme pack (`ui_theme_pack`) | see [Interface themes](THEMES.md) | openOMSI |
| Name of the button under the mouse (`tooltips`) | | on |
| Frame rate in the corner (`show_fps`) | | off |
| Performance details (`perf_overlay`) | Off, Compact, Detailed | Off |
| Benchmark recording (`bench_log`) | every 10 s while playing: frame rate, slow frames and where the time went, into `benchmarks/bench-<time>.jsonl` in the settings folder | off |
| Style of the on-screen panels (`hud_style`) | Thin glass (computers), or Classic: the look of the information bar, the frame rate, the stops and the navigator's texts | Thin glass |
| Arrange the on-screen panels (in the game's settings) | the mouse moves the information bar, the next stops, the frame rate and the navigator, and changes their size; `Backspace` puts them back, `Esc` ends | |
| Information bar (`info_bar`) | time, speed and more at the top of the screen (`Shift+Y`) | off |
| Information bar content (`info_bar_detail`) | Simple, or Detailed: a second row with passengers, fuel, temperatures and distance | Detailed |
| Solid box behind the delay (`hud_delay_box`) | the time ahead or behind on the information bar in white on a solid green, red or amber box, in both panel styles | off |
| Notes in the top-left corner (`notes`) | and each kind of note | on |
| Notes: tickets and change on the right (`notes_tickets_right`) | for head tracking | off |
| Notes by topic (`notes_weather`, `notes_view`, `notes_controls`, `notes_passengers`, `notes_accidents`, `notes_online`, `notes_alerts`, `notes_howto`, `notes_other`) | one switch for each: weather and time, cameras and mirrors, the bus's controls, what passengers say, accidents, online play, errors and warnings, what to do next, all other messages | on |
| Notifications from plugins, from the server (`notes_plugins`, `notes_server`) | shown even with the notes off, unless switched off here | on |
| Chat in online games (`chat`) | | on |
| Chat size (`chat_size`) | 50–300 %; `Ctrl+wheel` over the chat too | 100 % |
| Other players' names above their buses (`name_tags`) | | on |
| Collisions with other players (`player_collisions`) | multiplayer: your bus and those of players who also turned it on can crash into each other, see [Multiplayer](MULTIPLAYER.md#collisions-between-players) | off |
| Photo mode (`photo_mode`) | Simple, or Advanced (for photographers) | Simple |

OMSI's own texts (such as cockpit switch names) exist in English, German and French only; other
languages show them in English.

**Disable plugins** is on by default for new installations only. Normal bus scripts still run;
plugin features of a vehicle may be missing. An existing settings file keeps its plugins. To use
a trusted plugin, switch it off and start a new drive. `--no-plugins` does the same for one game
started from the command line.

### Navigator

| Setting | What it does | Default |
| --- | --- | --- |
| Navigator (`navigator`) | `Shift+N`: map, schedule, off | on |
| Dynamic route arrows (`nav_dynamic_arrows`) | arrows over the road | off |
| Map-placed route arrows (`nav_map_arrows`) | the map's own arrows | off |
| AI vehicles on the map (`nav_ai`) | | on |
| Cars on the map too (`nav_ai_cars`) | | on |
| Map surface under the roads (`nav_surface`) | water, land, rail from a map package | on |
| Classic 2D navigator (`nav_classic_2d`) | lighter top-down map | off |
| Bus badge instead of the arrow (`nav_badge`) | your bus as a tag with its plate on both maps | off |
| 3D buildings on the map (`nav_3d`) | | on |
| Navigator as a widget (`nav_widget`) | drag it anywhere, size it at its corner | on |
| Navigator size (`nav_size`) | 60–200 % | 100 % |
| Corner (`navigator_corner`) | top left, top right, bottom left, bottom right | bottom left |

Bind *Show / hide the route arrows* on the **Controls** page to switch the dynamic and the map-placed
arrows together without opening the Alt menu, as its **Route arrows** tile does.

### Updates, privacy and support

| Setting | What it does | Default |
| --- | --- | --- |
| Look for updates when the launcher starts (`update_check`) | | on |
| Update channel (`update_channel`) | Stable, or Beta (for testers) | Stable |
| Install updates without asking (`update_auto`) | | off |
| Tell me about a new version during a session (`update_notify`) | | on |
| Count me in the website's "playing now" (`presence`) | anonymous | on |
| Send crash reports (`crash_reports`) | asked once, see below | not sent until you say yes |
| Share mods with other players (`mod_sharing`) | only what authors allow, after you accept the terms ([more](MULTIPLAYER.md#sharing-and-paid-content)) | off |
| Send servers an identifier for bans (`hardware_id`) | different for each server owner | on |

- The version line, **Check now**, and **Choose a version…** (see [Updates](#updates)).
- **Reset all settings…**: graphics, sound, controllers and game settings go back to how they
  came. The language, the drivers, the key bindings and the game folder stay.
- **Support package**: logs, settings and a description of the machine in one zip, for a bug
  report (see [Troubleshooting](TROUBLESHOOTING.md#reporting-a-bug)).

**Playing now.** While you drive, the game tells the project's counter every ten minutes that it
is being played, and says goodbye at the end. It sends a random id made for each session, the
version and the kind of system, nothing else; no addresses are kept. A dedicated server is never
counted.

**Crash reports.** The launcher asks once whether to send them (on the last page of the first start, or in a window if you played before), and sends nothing before you say yes.
After that, a game that ended on an error sends a short report: where the program failed (for a crash outside openOMSI's own code, the file
name of the program part it was in, such as the graphics driver's), on a phone the reason the system gives, the
version, the system, the graphics card and driver, the memory, the graphics preset, the map and the
bus (their folder names), and how long the game ran. A game that ended well sends nothing. **See
exactly what is sent** shows the reports that wait, or an example from this computer. Your files,
log and chat are never in one, nor an identifier, and openOMSI never adds your name. The map and the bus go
under the name of their folder, so a person's name in it is sent too, and a rare graphics card with a
rare map can let someone guess whose report it is. A game you
stop from the launcher sends nothing, and neither does one started while the answer was no, even after a later yes.
The service stores no internet address and deletes reports within 30 days; its
[source](../services/reports) is public.

## AI Lists

**Settings → AI Lists** (not on phones) chooses which AI cars, lorries and buses a map's traffic
and depots are made of, and which buses run on which line.

- **Traffic**: the map's groups of AI vehicles. Add, replace or remove vehicles, and set how
  often each appears.
- **Depot buses**: the buses of each depot; the timetable draws its buses from here in
  proportion. Fleet numbers and plates can be set.
- **Lines**: per line, *As the map has it*, *Only these types*, *Mostly these types* and the
  tours that get them, or *Its own buses*: buses of its depot by their fleet number, which its tours
  take in that order. The line keeps its tours and times; only the bus changes.

Every choice comes from the installed vehicles. Changes are saved beside the map in the content
folder as the files OMSI reads; the map's own files stay. **Reset the map** deletes your changes.

**Save as profile** keeps the lists shown under a name, and *Profile* goes from one kept set to
another, or to *The map's own lists*. A chosen profile is an unsaved change: **Save** makes the map
use it, **Discard** takes it back. Profiles belong to the map and are kept in
`~/.openomsi/ai_list_profiles/`, a file for each map; **Reset the map** leaves them.

On a map with scenarios in its `Chrono` folder, a list beside the map chooses what is edited:
*Every date (the map)*, or one of the scenarios that run on the date chosen on the Drive page.
A scenario's changes to the cars and depots hold only while it runs (they go into its folder
below the map's `Chrono` in the content folder, as `ailists_#user.cfg`); line rules hold on every
date. Reset with a scenario chosen deletes only that scenario's changes.

## Settings only in the file

These keys of `settings.cfg` have no row on the Settings page. Some are switched in the game's
menus.

| Key | What it does | Default |
| --- | --- | --- |
| `post_aa` | Enhanced's edge smoothing: `fxaa` or `off` | `fxaa` |
| `lamp_shadows` | Enhanced: street lamp and headlamp shadow maps | on |
| `rain_lights` | in a downpour some house windows light up by day | on |
| `units` | units of the game's texts: `metric`, `uk`, `us` | `metric` |
| `mouse_steering` | mouse steering as last left (`O`) | off |
| `milezero` | the MileZero radio card over the navigator | off |
| `milezero_volume` | how loud the MileZero stream plays, 0 to 1 | 0.8 |
| `pax_no_ticket` | the fare is paid without a ticket | off |
| `pax_conductor` | passengers board through all open doors and fares are collected automatically inside the cabin | off |
| `pax_late_tolerance_min` | minutes late before boarders complain; 0 off; a map's `[pax_late_tolerance_min]` overrides it | 5 |
| `pax_free_drive` | stops fill in free drive: `auto`, `on`, `off` | `auto` |
| `pax_board_when_stopped` | people walk to the bus only once it stands with a door open | off |
| `passenger_weight_fixed` | with `passenger_mass`: everybody weighs `passenger_weight_kg`, whatever their `.hum` says | off |
| `passenger_weight_spread` | with `passenger_mass`: how much one person's weight varies either way, 0–50 % | 0 |
| `ctrl_deadzone` | dead zone of set-up controller axes (0–0.3) | 0 |
| `ctrl_off` | controllers switched off, by name, separated by `\|` | empty |
| `head_tracking_port` | opentrack's UDP port | 4242 |
| `pause_quick_actions` | the quick menu's actions | `default` |
| `remote_cockpit_port` | the remote cockpit's port | 8642 |
| `stream_overlay_port` | the stream overlay's port | 8643 |
| `stream_overlay_offered` | the game has said once that there is an overlay, a streaming program being open | off |
| `version` | the file's version | |

## Updates

When the launcher starts, it asks GitHub for the latest release of your channel. When there is a
newer one, a dialog offers it.

- **Update now** downloads it, checks it against the SHA-256 GitHub lists, puts it in place and
  restarts the launcher. Mods, content and settings stay.
- A broken download resumes where it stopped (up to four times). A failed request is retried
  after 3 and 10 s. When the GitHub API does not answer, the version is read from github.com.
- While open, the launcher looks again every 30 minutes, and shortly after a game ends.
- During a drive the game looks a minute in and every hour. A newer version is downloaded in the
  background and a card over the navigator says so. The launcher installs it when the session
  ends (by itself with *Install updates without asking*, else it asks), never while a game runs.
- A folder openOMSI cannot write to (Program Files, an app opened straight from Downloads on
  macOS) is reported with what to do.
- On Android the system's installer asks; **Update** replaces openOMSI and starts it again.

**Choose a version…** (Settings → General) lists the releases. Installing an older one turns the
update check off so that it stays. Versions that did not start on this computer, or are known to
be broken, are marked. Any release can also be downloaded by hand from
[GitHub](https://github.com/openOMSI-org/openOMSI/releases/latest).

What happens when a new version does not start: [Troubleshooting](TROUBLESHOOTING.md#a-version-does-not-start).
