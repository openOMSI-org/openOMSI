# Developer tools

The developer tools are a menu bar, windows ("widgets") and a console drawn over the game.
They live in the crate `omsi-devtools`; the game's side (its variables, the hot reload, the
input) is `crates/omsi-app/src/devtools`. The design is in [PLAN.md](PLAN.md).

## Opening them

- Hold Shift and move the mouse to the top edge of the window: the menu bar comes down, as a
  full-screen program's menu bar does on a Mac. It goes up again a moment after the mouse
  leaves it. `dev.topbar_pin 1` (Game > Keep this bar shown) keeps it down.
- The devtools shortcut (Ctrl+Shift+D, see the keyboard settings) keeps the bar shown or
  hides it.
- The "Performance details" setting turns on the corner readout (`perf.hud`) without the bar.
- An input script can run console lines: `devtools <line>` (see `OMSI_INPUT`).

The tools are made the first time one of these happens. Until then they cost nothing.

On the right of the bar: the frame rate and frame time, the number of errors and warnings in
the log (a click opens the log), a recording mark while the log or the frame record is being
written, and the console button.

## Menus

| Menu | What is in it |
|------|---------------|
| Game | Console, Log, Time and weather, All settings; pause, close all widgets, reset the layout, keep the bar shown |
| Performance | Performance, CPU stages, GPU passes, Memory and counters; the corner readout, frame record (CSV), reset, print, GPU timers |
| Graphics | Graphics settings, Render debug, Device simulation; the term view (`r.view`), no shadow maps, no back-face culling |
| Vehicle | Vehicle, Script variables, Bus overlays, Mirrors, Bus files |
| World | Traffic, People, Time and weather; the AI and people overlays |
| System | System, Variables, Environment flags; copy the system information, save the log, list the commands |

## Widgets

Every widget is a window: drag the title to move it, drag the lower right corner to resize
it, double-click the title to collapse it to the title, the cross closes it. A right click
on the title opens its menu (opacity, take out of the tabs, collapse or expand, close). Drop one window's title on another's
to join them as tabs in one frame; drag a tab off the strip to make it a window again. The
layout (positions, sizes, tabs, which are open) is kept.

| Id (`open <id>`) | Title | What it shows |
|------------------|-------|---------------|
| console | Console | The full log and the command line |
| log | Log | The log with level and text filters; save, copy, clear, record to a file |
| perf | Performance | Frame time graph, stages by part, draws, GPU, memory; recording controls |
| perf_cpu | CPU stages | Each stage of the frame (the game's profile), last, average, worst |
| perf_gpu | GPU passes | Each render pass on the GPU (with `perf.gpu_timers` on) |
| perf_mem | Memory and counters | Process memory, CPU use, texture memory, AI cars, people, lanes, and the game's other counters |
| system | System | Build, system, CPU, GPU (adapter, backend, driver), display |
| vars | Variables | Every variable, with search, "changed only", and a reset per row |
| flags | Environment flags | The `OMSI_*` environment flags, read-only |
| vehicle | Vehicle | Speed, acceleration, steering, mass, controls, the common script variables, the bus's status |
| bus_vars | Script variables | Watch, set and hold script variables of the player's bus |
| bus_overlays | Bus overlays | The bus's files drawn over the picture (paths, seats, doors, cameras, mirrors, box ...) |
| mirrors | Mirrors | Move, turn and widen each mirror live; copy its `[add_camera_reflexion_2]` block |
| files | Bus files | The bus's files with their times; reload each one, auto reload |
| traffic | Traffic | The AI vehicles nearest the camera; for the chosen one its lane, speed, plan, what holds it, its bus service |
| people | People | The pedestrians and passengers nearest the camera; for the chosen one their task, bus, stop, target |
| world | Time and weather | Time, date, clock speed, pause, weather preset and every weather value |
| graphics | Graphics settings | Quality, detail, light and view settings, live |
| render | Render debug | Term views, switches that turn parts of the picture off, GPU timers |
| device | Device simulation | Phone or tablet profile, touch controls, interface scale, window size presets |
| settings | All settings | Every setting of the settings file as `s.<key>` |

## Over the picture

These switches draw in 3D over the game (World and Vehicle menus, or the console):

| Variable | What it draws |
|----------|---------------|
| `ov.ai.paths` | Each AI vehicle's lanes ahead as it planned them; the chosen one longer and in yellow, a held one in red |
| `ov.ai.labels` | Each AI vehicle's number, speed and what holds it |
| `ov.lanes` | The traffic lanes around the camera (lanes with a traffic light in orange) |
| `ov.people.paths` | The people's ways ahead; passengers' targets in violet |
| `ov.people.labels` | Each person's task |
| `ov.bus.<key>` | One kind of the player's bus's files (see `bus.overlay`) |
| `ov.radius` | How far from the camera the traffic and people overlays reach (m) |

`ai.select <id>|nearest` and `people.select <id>|nearest` choose the one shown in detail.

## Console

Open it from the bar's right end or Game > Console. Enter runs the line; Tab completes the
command, the variable or the argument; Up and Down go through the history (kept between
runs); Escape lets the keyboard go back to the game. Several commands go on one line with
`;`. A line `<variable>` prints it, `<variable> <value>` sets it.

| Command | What it does |
|---------|--------------|
| `help [name]` | What a variable or command is; all commands without a name |
| `find <text>` | Variables and commands whose name or help has the text |
| `list [prefix]` | Variables starting with the prefix, with their values |
| `set <var> <value>`, `toggle <var>`, `reset <var>` | Change a variable |
| `echo <text>`, `clear` | Write into the console, empty it |
| `open`, `close <id or all>`, `widget <id>`, `widgets` | Widgets |
| `layout save|load|reset` | The window layout |
| `alias [name [line]]`, `unalias <name>` | Named lines (kept) |
| `exec <file>` | Run every line of a file (relative to the tools' folder) |
| `log save [file]`, `log record [file]`, `log stop`, `log level <level>` | The log |
| `perf record [file]`, `perf stop`, `perf reset`, `perf print`, `perf pause` | The performance tracker; `record` writes every frame to CSV |
| `sys print|copy` | The system information |
| `bar pin|unpin|toggle` | The menu bar |
| `bus.watch`, `bus.unwatch`, `bus.set`, `bus.hold`, `bus.release`, `bus.vars` | Script variables of the player's bus (`$name`: a string variable) |
| `bus.mirror <n> <dx>,<dy>,<dz>,<dyaw>,<dpitch>,<dfov>`, `bus.mirror_block <n>` | Mirrors |
| `bus.overlay <name>|all|none`, `bus.auto_reload [on|off]` | Bus overlays and the hot reload |
| `ai.select`, `ai.list [n]`, `people.select` | Traffic and people |
| `reload paths|sound|bus|model|const` | Read a file of the player's bus again; the bus takes it over as it drives |
| `settings save` | Write the settings changed from the tools into the settings file |
| `input <line>` | Run one line of an `OMSI_INPUT` script (key, click, move, shot ...) |
| `weather.presets` | The weather files of the game |
| `toggle pause` | Pause or resume |

## Variables

Everything that can be changed is a variable, the same one in the widgets, the menus and the
console. Variables marked as kept are written to `vars.cfg`.

| Variable | What it is |
|----------|------------|
| `s.<key>` | Each setting of the settings file. It takes effect at once where the options page would apply it (graphics settings rebuild the graphics); the rest at the next start. `settings save` keeps the changes |
| `time`, `date`, `time.speed`, `pause` | The game's clock (not in a LAN session as a client, not with the real-time sync) |
| `weather.preset` and `weather.*` | The weather: visibility, clouds, cloud base, precipitation and its rate, temperature, pressure, wind and its direction, wetness, snow on the ground and on the roads (not while a weather station drives it) |
| `window` | The window's size in points, `WxH` |
| `device.touch` | The on-screen touch controls: auto, on, off |
| `device.profile` | desktop, phone (844x390 with touch controls) or tablet (1180x820 with touch controls) |
| `r.view` | One term of the Enhanced picture alone: albedo, lighting without textures, PBR (roughness, F0, metalness), lamps, shadow, normals and more |
| `r.no_shadows`, `r.no_cull` | No shadow maps; draw every mesh from both sides |
| `perf.hud` | The corner readout: off, compact, detailed (the "Performance details" setting sets it too) |
| `perf.gpu_timers` | Time the GPU passes (the device asks for timestamp queries at the next start) |
| `log.capture` | The most detailed level the console keeps (game.log keeps its own) |
| `dev.topbar_pin`, `dev.ui_scale`, `dev.reveal_px` | The bar kept down, the tools' size, how close to the edge the mouse must come |
| `env.OMSI_*` | The environment flags, read-only |

The graphics API is the setting `s.graphics_api`; it takes effect at the next start.

## Files

The tools keep their files in `~/.openomsi/devtools`:

- `layout.cfg` - the windows: where, how big, open or not, tabs, opacity;
- `vars.cfg` - the kept variables and the aliases;
- `history.txt` - the console's history;
- `log-<time>.txt`, `perf-<time>.csv` - what `log save`, `log record` and `perf record` wrote
  without a file name.

A bus's watch list (`bus.watch`) is kept per bus in the same folder, as `<bus file>.watch`.
