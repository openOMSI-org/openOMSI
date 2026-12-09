# Developer tools: plan

The game's debug environment is rebuilt as one system: a hidden menu bar along the top of the
window, movable widgets under it, and one model of variables and commands that the widgets,
the console and the input scripts all use.

## What there is now (replaced)

| Piece | Where | Fate |
|---|---|---|
| Developer tools panel (Ctrl+Shift+D): bus variables, overlays, mirrors, file reload | `omsi-app/src/devtools/{mod,panel,overlay}.rs` | moved into `omsi-devtools` as widgets; reload logic stays in the app (it needs `App`) |
| Performance overlay (`perf_overlay=compact/detailed`), drawn with HUD textures | `omsi-app/src/perf_overlay.rs`, `omsi-app/src/ui/perf_panel.rs`, `omsi-ui/src/performance.rs` | replaced by the Performance widget; the setting now opens it |
| `devtools ...` input script verb | `omsi-app/src/input_script.rs` | becomes "run this console line" |
| `OMSI_*` env flags (read once) | `omsi-cfg/src/flags.rs` | listed read-only in the Variables widget; a few render ones get live overrides |
| FPS corner (`show_fps`) | `omsi-app/src/ui.rs` | stays: it is a player feature, not debug |

## Architecture

New crate `crates/omsi-devtools` (the app crate may grow by at most 300 lines, so all logic
lives here; `omsi-app` keeps glue only). Dependencies: `omsi-ui` (widget kit and its wgpu
pipeline), `omsi-cfg` (flags, profile keys), `omsi-sim`, `omsi-vehicle`, `omsi-model`,
`omsi-render` (camera type, render debug switches), `wgpu`, `glam`, `log`.

```
omsi-devtools
  vars.rs       registry of variables and commands (cvars)
  exec.rs       console line parsing, execution, completion
  logbus.rs     process-wide ring buffer of log records
  perf.rs       frame history, CPU stages, GPU passes, memory, counters, CSV recording
  sysinfo.rs    build, OS, device model, CPU, GPU, RAM, disk (background thread)
  layer.rs      own kit::Ui + omsi_ui::Gpu; drawn over everything (after the pause screens)
  wm.rs         window manager: move, resize, collapse, close, opacity, tabs, z-order
  layout.rs     layout and settings persistence (~/.openomsi/devtools/)
  topbar.rs     the menu bar and its menus
  scene.rs      world-to-screen projection, 3D line drawing
  widgets/      console, log, perf, system, variables, vehicle, modding (vars, overlays,
                mirrors, files), traffic, people, time and weather, graphics, render debug,
                device simulation
```

### Variables and commands (one model)

* `Var { name, help, kind: Bool | Int{min,max} | Float{min,max,step} | Text | Enum(options),
  value, default, flags: ARCHIVE | READONLY | APP }`.
  * Local vars (owned by devtools: layout, overlay toggles, perf options) change at once.
  * App vars (`APP` flag: time, weather, every game setting, render switches) store the last
    value the app published; a write is queued as a `Change` and the app applies it, then
    publishes the real value back (so a refused write shows the true state).
  * `ARCHIVE` vars are saved to `~/.openomsi/devtools/vars.cfg` and read at start.
* Commands: `Cmd { name, help, usage, args completion }`. Built-in ones run inside devtools
  (`help`, `find`, `set`, `toggle`, `reset`, `list`, `echo`, `clear`, `open`, `close`,
  `layout save|load|reset`, `log level|save|record`, `perf record|stop|reset`, `exec <file>`,
  `alias`). The rest are queued as `AppCall` and run by the app (`time`, `weather`,
  `reload`, `input <script line>`, `settings save`, `restart`, `mirror ...`, `car follow`).
* Line syntax: `name` prints a var, `name value` sets it, `cmd args...`; `;` separates
  commands; quotes group words.
* Every game setting is a var `s.<key>` generated from `Settings::to_text()`; a write goes
  through `Settings::from_text` (same parser as the file) and the same live apply the pause
  menu uses (`sync_live`, graphics rebuild). Not saved unless `settings save`.
* Every `OMSI_*` flag is listed as read-only `env.<NAME>` with its doc line.
* UI widgets only read and write vars and issue command lines; nothing a widget can do is
  unreachable from the console.

### Log bus

`logmask::Masked::log` also pushes every record (after address masking) into
`omsi_devtools::logbus` (bounded ring, 20 000 entries, sequence numbers). The console and
the Log widget read from it by sequence; filters by level and text; `log save <file>`
writes the buffer; `log record on` tees new records to a file.

### Drawing and input

* The devtools layer has its own `kit::Ui` and `omsi_ui::Gpu`, rendered after the pause
  screens in `present.rs`, so it works over the game, the pause menu and the photo mode.
* Input: the app forwards pointer, buttons, wheel, keys and text first to devtools; devtools
  takes them only when the pointer is over a widget or the bar, or a text field has focus.
* Top bar: hidden by default. The devtools shortcut (Ctrl+Shift+D, `bar toggle`, the variable
  `dev.bar`) shows it with the open windows and hides both again; nothing has to be held.
  (First planned as Shift with the pointer at the top edge; changed on review.) Touch screens: the shortcut command
  `devtools` from the pause menu's quick actions is left for later.

### Window manager

* Each widget kind has one window (id = kind). Title bar: drag to move, double click to
  collapse, buttons collapse and close; right-click title: opacity 100/85/70/50/30 %,
  "ungroup". Bottom-right corner resizes. Click raises.
* Tabs: dropping a title bar onto another window's title bar joins it as a tab; the tab
  strip shows the group; dragging a tab off the strip makes it a window again.
* Layout (rects, open, collapsed, opacity, groups, z-order) saved to
  `~/.openomsi/devtools/layout.cfg` when it changes (debounced) and on exit.

### Hooks outside the crate (kept small)

* `omsi-render`: `debug.rs` with atomics read where the env flags are already read:
  `debug_view` override (enhanced shader's term views: albedo, normals, AO, shadow, ...),
  `no_shadows`, `no_cull`; `gpu_timers` request (device asks for timestamp queries; timers
  made lazily). No pass is rewritten.
* `omsi-app`: replace old modules; small glue modules `devtools_link.rs` (frame, input,
  app vars and calls); `logmask.rs` one line; `present.rs` one call; `platform.rs` touch
  simulation override.

## Menus

* **Game**: Console, Log, Variables, Time and weather, Pause/resume, Restart traffic
  (command), Save layout, Hide bar.
* **Performance**: Overview (frame, FPS, percentiles, graph), CPU stages, GPU passes,
  Memory and streaming, Record CSV on/off, Reset.
* **Graphics**: Settings (all graphics `s.*` vars), Render debug (term views, shadows,
  culling), Graphics API (needs restart), Device simulation (window size presets, touch UI,
  UI scale).
* **Vehicle**: Status (speed, rpm, gear, pedals, position, doors, script vars watch),
  Script variables, Overlays, Mirrors, Files (reload).
* **World**: Traffic (counts, list, selected car details; overlay of car paths), People
  (passengers and pedestrians, their targets; overlay), Overlays (all 3D overlays).
* **System**: Device and build info, Variables browser, Flags (`OMSI_*`), About devtools.

## Stages (one local commit each)

1. Plan (this file).
2. Crate skeleton: vars, exec, logbus, layout persistence, unit tests.
3. Layer, window manager, top bar, console and log widgets; app glue; old panel removed.
4. Performance tracker and widgets, system info; old perf overlay removed.
5. Modding widgets ported (variables, overlays, mirrors, files), vehicle status.
6. Traffic and people state with 3D overlays.
7. App vars: settings, time, weather, render debug switches, device simulation, API.
8. Docs (`docs/devtools/README.md`), formatting, build and offscreen check.

## Not in scope / later

* Touch-only entry to the bar.
* Live switching of the graphics API without restart (device recreation is not supported
  by the renderer; the var writes the setting and offers a restart).
