//! The route navigator: a small tilted 3D map in a corner of the screen, after the Route
//! Advisor of Euro Truck Simulator 2, made for a bus driver's duty.
//!
//! * The map turns with the bus and zooms out with speed; the camera looks over the bus
//!   from behind and above, so the road ahead fills the picture.
//! * Roads are drawn from the traffic network's lanes (dark casing, grey surface); the
//!   trip's route from the first stop to the last lies on them with arrows, coloured by
//!   how busy each stretch is (blue empty, green, yellow, red, dark red jammed), and its
//!   stops as markers (the last is a chequered flag).
//! * Leaving the route is noticed after a moment: a way back is searched on the lanes
//!   (Dijkstra, towards any lane of the route still ahead) and drawn instead - the route
//!   is recalculated as often as the driver goes wrong.
//! * Traffic: every AI vehicle near the bus is on the map, and roads whose cars crawl or
//!   stand are tinted amber or deep red (smoothed over seconds, so one car at a red light
//!   is no jam); the route itself takes the colour where it runs into one, and the header
//!   says how long it costs.
//! * The header: speed, the line, passengers aboard, day and time; the next stop with its
//!   distance and whether the bus is early or late; the speed limit sign and signals ahead
//!   on the map.
//!
//! Everything is drawn with `omsi-ui` into a texture of its own (4x MSAA) that the game
//! shows as a premultiplied overlay. Roads are built once per area and kept on the GPU;
//! their width is in metres near the camera and in pixels far away, so zooming rebuilds
//! nothing.

use glam::{DVec2, DVec3, Mat3, Mat4, Vec2, Vec3};
use hashbrown::HashMap;
use omsi_render::{Renderer, Scene, TextureId};
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::ai_traffic::laws::TrafficLaws;
use omsi_sim::traffic::{LaneKind, Network};
use omsi_ui::paint::Align;
use omsi_ui::vision::shown;
use omsi_ui::{Atlas, Color, Draw, Fonts, Gpu, Layer, Painter, Rect, Weight};

// --- colours (sRGB) -------------------------------------------------------------------

// neutral dark, half transparent, calm
const NAV_SLOW_FPS: f32 = 30.0;
const NAV_MAX_FPS: f32 = 75.0;
// (the launcher's map picture draws with these too, so the two maps cannot look apart)
pub const ROAD_CASING: Color = style::LIGHT.road_edge;
pub const ROAD: Color = style::LIGHT.road;
pub const ROAD_MAIN: Color = style::LIGHT.road;
pub const ROUTE: Color = style::LIGHT.route;
const DOT: Color = Color::rgba(70, 140, 255, 1.0);
/// The public transport's kinds: trolleybuses, buses, trams.
const TROLLEY: Color = Color::rgba(46, 184, 92, 1.0);
/// The public transport's drops and their line numbers.
const TRANSIT: Color = Color::rgba(52, 168, 83, 1.0);
const TRANSIT_TEXT: Color = Color::rgba(80, 200, 110, 1.0);
const BUS: Color = Color::rgba(226, 58, 52, 1.0);
const TRAM: Color = Color::rgba(226, 58, 52, 1.0);
const TRAM_TEXT: Color = Color::rgba(255, 130, 120, 1.0);
/// The other players of a LAN session or server: an arrow the way they face, with their name.
const PLAYER: Color = Color::rgba(190, 96, 255, 1.0);
const FRIEND: Color = Color::rgba(22, 132, 72, 1.0);

fn player_color(p: &NavPlayer) -> Color {
    if p.friend { FRIEND } else { PLAYER }
}

/// An aircraft of the timetable (Spandau's approaches into Tegel run as line `TXL` on the
/// map's air paths): no vehicle of the streets, left off the maps.
pub fn in_the_air(c: &omsi_sim::ai_traffic::model::AiCar, net: &Network) -> bool {
    net.lanes
        .get(c.state.lane)
        .is_some_and(|l| l.kind == LaneKind::Air)
}

/// What a traffic vehicle is on the map: a trolleybus (its model has trolley poles to
/// raise, `cp_SHTANGALEV` or `shtanga_lev_rot`), a tram, a bus (one on a timetable or
/// showing a line), or any other car; and the line it shows, if it is public transport.
fn traffic_kind(c: &omsi_sim::ai_traffic::model::AiCar) -> (Color, Option<String>) {
    let v = &c.vehicle;
    let line =
        v.ty.program
            .str_var("SetLineTo")
            .and_then(|i| v.state.str_vars.get(i as usize))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "0");
    let trolley = v.var("cp_SHTANGALEV").is_some() || v.var("shtanga_lev_rot").is_some();
    let color = if c.is_rail() {
        TRAM
    } else if trolley {
        TROLLEY
    } else if c.bus.is_some() || line.is_some() {
        BUS
    } else {
        return (DOT, None);
    };
    (color, line)
}
/// The public transport's mark, as the city transport maps draw it: a green drop with a bus
/// in it (a red one with a tram for a tram), its point the way the vehicle heads (`dir`, on
/// the screen), and the line beside it on a dark tag where there is room (`taken`: what is
/// drawn there already).
#[allow(clippy::too_many_arguments)]
fn transit_drop(
    ui: &mut Painter,
    atlas: &mut Atlas,
    fonts: &Fonts,
    p: Vec2,
    dir: Vec2,
    line: Option<&str>,
    tram: bool,
    s: f32,
    taken: &mut Vec<Rect>,
    pal: &style::Palette,
) {
    let r = 8.5 * s;
    let d = dir.normalize_or(Vec2::new(0.0, -1.0));
    let drop = |r: f32| -> Vec<Vec2> {
        // the circle from where the point's sides touch it, round to the other side
        let tip = 1.75 * r;
        let side = (r / tip).acos();
        let a0 = d.y.atan2(d.x);
        let mut pts = vec![p + d * tip];
        let k = 20;
        for i in 0..=k {
            let a = a0 + side + (std::f32::consts::TAU - 2.0 * side) * i as f32 / k as f32;
            pts.push(p + Vec2::new(a.cos(), a.sin()) * r);
        }
        pts
    };
    ui.convex(&drop(r + 1.6 * s), Color::rgba(255, 255, 255, 0.95));
    let (fill, ink, icon) = if tram {
        (TRAM, TRAM_TEXT, "tram")
    } else {
        (TRANSIT, TRANSIT_TEXT, "directions_bus")
    };
    ui.convex(&drop(r), fill);
    ui.icon(atlas, icon, p, 11.5 * s, Color::WHITE);
    taken.push(Rect::new(p.x - r, p.y - r, 2.0 * r, 2.0 * r));
    let Some(line) = line.map(str::trim).filter(|l| !l.is_empty()) else {
        return;
    };
    let px = 11.5 * s;
    let l = fonts.fit(line, px, Weight::Bold, 54.0 * s);
    let w = fonts.width(&l, px, Weight::Bold) + 10.0 * s;
    let h = 17.0 * s;
    // (beside the drop, away from its point)
    let right = d.x <= 0.3;
    for side in if right { [1.0f32, -1.0] } else { [-1.0, 1.0] } {
        let x = if side > 0.0 {
            p.x + r + 4.0 * s
        } else {
            p.x - r - 4.0 * s - w
        };
        let tag = Rect::new(x, p.y - h * 0.5, w, h);
        if taken.iter().any(|o| roads::rects_overlap(o, &tag)) {
            continue;
        }
        taken.push(tag);
        ui.rounded(tag, 4.0 * s, pal.card);
        ui.text_in(atlas, fonts, &l, px, Weight::Bold, tag, Align::Center, ink);
        return;
    }
}

const ON_TIME: Color = Color::rgba(110, 200, 120, 1.0);
const WARN: Color = Color::rgba(235, 170, 60, 1.0);
const STOP_REQUEST: Color = Color::hex(0xF0A030);

fn stop_request_icon(
    ui: &mut Painter,
    atlas: &mut Atlas,
    requested: bool,
    mut row: Rect,
    scale: f32,
) -> Rect {
    if requested {
        let size = 32.0 * scale;
        ui.icon(
            atlas,
            "stop_request",
            Vec2::new(row.right() - size * 0.5, row.center().y),
            size,
            STOP_REQUEST,
        );
        row.w -= size + 6.0 * scale;
    }
    row
}

/// Vertical field of view and tilt of the map camera (degrees).
const FOV: f32 = 40.0;
const PITCH: f64 = 52.0;
/// Off the route for this long (s) before a way back is looked for, and between tries.
const OFF_ROUTE_AFTER: f32 = 2.0;
const REROUTE_EVERY: f32 = 2.5;
/// Off the route for this long (s) before a way back may leave out the next stop.
const SKIP_STOP_AFTER: f32 = 30.0;

/// One stop of the trip for the map.
#[derive(Debug, Clone)]
pub struct NavStop {
    /// The stop's map object (its place is looked up in the navigator's map when the
    /// timetable does not know it: its tile is not loaded yet).
    pub object_id: i64,
    pub position: DVec3,
    pub name: String,
    /// Planned arrival (s of the day).
    pub arrival: f64,
    /// Closed today (a diversion, roadworks: `duty.set_closed_stops`), with the way round it
    /// ("" when not said): struck through, and the bus does not call there.
    pub closed: Option<String>,
}

/// Another player of the session as the maps show them (the session's, see `lan`).
pub use omsi_lan::game::NavPlayer;

/// What the navigator is told each frame.
pub struct NavFrame<'a> {
    pub traffic: Option<&'a TrafficSim>,
    /// The game shows on-screen touch controls (a phone or tablet, or `OMSI_TOUCH`): the panel
    /// keeps clear of their row.
    pub touch: bool,
    /// The other players of a LAN session or server, on both maps (#1011, #1080).
    pub players: Vec<NavPlayer>,
    pub bus: DVec3,
    /// Compass heading (degrees, 0 = +y, clockwise).
    pub heading: f64,
    pub speed_kmh: f32,
    /// Outside weather and cabin air temperatures (°C).
    pub outside_temp: f32,
    pub inside_temp: f32,
    /// Line, terminus, and the trip's stops from the next one on (the next is first).
    pub line: Option<String>,
    pub terminus: Option<String>,
    pub stops: Vec<NavStop>,
    /// How late the bus is (s, negative early), when on a duty.
    pub delay: Option<f64>,
    pub passengers: Option<usize>,
    /// The vehicle script's latched stop request or illuminated request lamp.
    pub stop_requested: bool,
    /// Seconds of the day and weekday (0 = Monday).
    pub time: f64,
    pub weekday: i32,
    /// The date of the session (yyyymmdd): which form of each line holds (a map with eras).
    pub date: i32,
    pub language: &'a str,
    /// Window size in physical pixels.
    pub screen: (f32, f32),
    /// The player's interface size (`Settings::ui_scale`): the panel and the city map's
    /// texts and buttons grow with it.
    pub ui_scale: f32,
    /// The interface grows with a tall window (`Settings::ui_scale_window`); off, the panel
    /// is held to 480 px, as before.
    pub follow_window: bool,
    pub dt: f32,
    pub paused: bool,
    /// Where the information bar is (`ui::Ui::info_rect`): a navigator along the top keeps
    /// below it.
    pub info_rect: Option<[f32; 4]>,
    /// The on-screen controls' row along the top (`touch::Touch::top_gap`): the gap between
    /// its buttons, left and right, and the buttons' bottom.
    pub touch_gap: Option<[f32; 3]>,
}

/// Street name signs (place, heading, name) and weaker hints (place, name).
type NameHints = (Vec<(DVec3, f64, String)>, Vec<(DVec3, String)>);

/// The texts, in English: the painter shows them in the interface's language.
struct Words {
    days: [&'static str; 7],
    off_route: &'static str,
    rerouting: &'static str,
    recalculated: &'static str,
    no_duty: &'static str,
    last_stop: &'static str,
    on_time: &'static str,
    closed: &'static str,
}

const WORDS: Words = Words {
    days: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    off_route: "Off route",
    rerouting: "Recalculating route",
    recalculated: "Route recalculated",
    no_duty: "Free drive",
    last_stop: "Final stop",
    on_time: "on time",
    closed: "Closed",
};

/// The route being followed: the lanes, how far along the bus is, and whether it was
/// replaced by a way back after leaving it.
#[derive(Default)]
struct Route {
    key: String,
    lanes: Vec<usize>,
    /// Original timetable route, retained when navigation replaces `lanes` with a way back.
    original_lanes: Vec<usize>,
    complete: bool,
    generation: u64,
    /// Index into `lanes` of the lane the bus is on, and how far along it.
    progress: usize,
    s: f32,
    on_route: bool,
    off_for: f32,
    retry_in: f32,
    /// Seconds the "recalculated" note still shows.
    note: f32,
    /// Bumped whenever `lanes` or `progress` change (the cached route mesh).
    version: u64,
    /// Bumped only when `lanes` itself is replaced (not on normal `progress` advances).
    path_version: u64,
    /// `lanes` is a way to the next stop found by the navigator itself (the trip's own
    /// route is not there yet: its tiles still load); the trip's replaces it.
    provisional: bool,
    /// The bus has been on the route: before that, the way to it is simply the way to the
    /// next stop (found at once, and no "recalculating").
    joined: bool,
    /// `lanes` begins with a way to the route (the bus is looked for on it too).
    approach: bool,
}

/// Roads around a centre, built into vertex buffer 0.
struct Roads {
    reach: f64,
    /// `Navigator::look_key` it was built for.
    look: u64,
    anchor: DVec2,
    lanes_seen: usize,
    /// Vertices of the houses: their shadows (buffer 12), standing (8) and flat (13).
    houses: [usize; 3],
    runs: [cull::Runs; 4],
    built_at: f32,
}

pub struct Navigator {
    /// The current small-map texture in Scene::overlays, for the cockpit display.
    pub panel_overlay: Option<usize>,
    pub cockpit_display: bool,
    /// The speed limit (km/h) the top bar showed last, for the information bar (#2476).
    pub speed_limit: Option<f32>,
    frame_dt: f32,
    last_frame: Option<std::time::Instant>,
    draw_every: u32,
    frames_since_drawn: u32,
    pub enabled: bool,
    /// The next stops with their times under the map (Shift+N cycles map, map and
    /// schedule, off).
    pub schedule: bool,
    /// A plugin's panel for the board under the map (`anchor = "navigator"`): the height it
    /// came to (physical pixels; 0 before it is laid out). It takes the stop list's place.
    pub dock: Option<f32>,
    /// Where that board is this frame: its top left, width and the most height it may take
    /// (physical pixels on the window), the navigator's scale, whether the navigator made
    /// room for the panel yet, and whether it is the whole frame (`frame_panel`). None: no
    /// board shown.
    pub dock_slot: Option<([f32; 4], f32, bool, bool)>,
    /// A plugin's panel that fills the navigator's whole frame (`frame = true`): it takes the
    /// map's, the place row's and the board's place, and the map shows only where the panel
    /// says (physical pixels, from the last frame). Set, `dock_slot` is the whole frame.
    pub frame_panel: Option<FramePanel>,
    /// That panel's map in this frame's picture (texture pixels) and its cards, for `draw`:
    /// Some(None) a frame without a map; None no such panel.
    framed: Option<Option<(Rect, bool)>>,
    /// The colour that panel gives the navigator's card (None: the card's own).
    frame_card: Option<Color>,
    /// What `framed` and `frame_card` were when the picture was last drawn (drawn again at
    /// once when they change).
    framed_drawn: (Option<Option<(Rect, bool)>>, Option<Color>),
    /// A board was asked for once: the lower part opened for it by itself then.
    dock_seen: bool,
    /// The board's height in this frame's picture (physical pixels), for `draw`.
    board: Option<f32>,
    /// Smoothed speed (m/s) for the time to the next stop.
    speed_avg: f32,
    pub opacity: f32,
    pub corner: String,
    /// Where the navigator was dragged to (#940): its top-left corner as a share of the
    /// room the window leaves it across and down (`navigator_corner = at x,y`); None: the
    /// corner.
    pub at: Option<[f32; 2]>,
    /// Dragged in this session: a phone's buttons round the top right corner otherwise
    /// keep it there, whatever place was saved under its old layout.
    dragged: bool,
    /// A press on the navigator: where it was (cursor and the panel's top-left) and whether
    /// it has moved far enough to be a drag rather than a click.
    panel_drag: Option<([f32; 2], [f32; 2], bool)>,
    /// The room the window leaves the navigator (width, height) when it was last placed.
    panel_room: [f32; 2],
    /// The city map (a click on the navigator or Shift+M) and where the navigator is on the
    /// screen.
    pub city: CityMap,
    panel_rect: [f32; 4],
    origin_x: f32,
    gpu: Option<Gpu>,
    fonts: Fonts,
    atlas: Atlas,
    target: Option<(TextureId, u32, u32)>,
    /// Do not retry a failed target allocation on every frame while VRAM is exhausted.
    target_retry_after: Option<std::time::Instant>,
    /// The map's own lanes when there is no traffic system.
    own_net: Option<std::sync::Arc<Network>>,
    /// The whole map's road network and object places (read in the background at the
    /// start, see `World::navigation_map`): routes, roads and stops beyond the loaded
    /// tiles. Its version changes when it arrives.
    global: Option<std::sync::Arc<Network>>,
    stop_pos: std::sync::Arc<HashMap<i64, DVec3>>,
    /// Street names of the map's lanes (from its street name signs).
    streets: Option<std::sync::Arc<Streets>>,
    #[allow(clippy::type_complexity)]
    building: Option<
        std::sync::mpsc::Receiver<(
            Network,
            HashMap<i64, DVec3>,
            Streets,
            (
                Option<omsi_map::package::Package>,
                Option<omsi_map::package::Package>,
            ),
            NameHints,
        )>,
    >,
    /// What the street names were made from (signs and weaker hints), to make them again
    /// when the timetable's stop names add hints; and whether those were added.
    name_hints: NameHints,
    stop_names_learnt: bool,
    pub global_version: u64,
    roads: Option<Roads>,
    route: Route,
    /// A free-drive destination temporarily owns `route`; timetable updates use `duty_route`.
    destination: Option<destination::Destination>,
    waypoints: Vec<destination::Destination>,
    duty_route: Option<Route>,
    entries: Vec<destination::EntryMarker>,
    route_mesh_history: [Option<(
        (u64, u64, DVec2, usize, u64, f32),
        Vec<omsi_ui::paint::Vertex>,
        u32,
    )>; 2],
    route_mesh_generation: [u64; 2],
    route_mesh_uploaded: Option<(usize, u64)>,
    /// The last picture's shapes, kept for their room.
    painter: Painter,
    /// The street lane the bus is on, where and in which networks it was looked for.
    bus_lane: Option<(DVec3, (u64, u64), Option<usize>)>,
    completed_stops: Vec<NavStop>,
    trip_completed: bool,
    /// Per lane of the traffic: how congested it is (0 free … 1 standing), smoothed.
    congestion: HashMap<usize, f32>,
    /// The same for the route's lanes ahead (in the route's network), and a version that
    /// changes when any of their levels does (the route is drawn again).
    route_jam: HashMap<usize, f32>,
    jam_version: u64,
    congestion_t: f32,
    /// Traffic lane → the same lanes of the map's network, and the versions it is for.
    lane_map: HashMap<usize, Vec<usize>>,
    lane_map_gen: (u64, u64),
    /// Map camera: distance, heading, both smoothed.
    zoom: f64,
    cam_heading: f64,
    time: f32,
    /// Distance along the route to the next stop (m), refreshed now and then.
    next_dist: Option<(i64, f64)>,
    dist_t: f32,
    /// The next turn on the route: direction (-1 left, 1 right, 2 back), how sharp
    /// (degrees), how far (m) and the street it turns into.
    /// OMSI 2's route arrows are wanted (see `turn_hint`).
    pub arrows: bool,
    /// It speaks: the route is followed with nothing of it shown, too.
    pub spoken: bool,
    directions: directions::Directions,
    pub remote: bool,
    remote_area: Option<(DVec2, u64)>,
    remote_pic: remote_picture::RemotePicture,
    /// The other (AI) vehicles are drawn on the maps (the `nav_ai` setting).
    pub show_ai: bool,
    pub show_cars: bool,
    /// The timetable's buses all over the map on the city map, not only the traffic's near
    /// the bus (the `nav_ai_all` setting, #3082).
    pub show_ai_all: bool,
    /// The map's own surface (`Maps/<Map>/openomsi-realmap`), once read, and a number that changes
    /// when it arrives (the meshes are built again).
    surface: Option<std::sync::Arc<omsi_map::package::Package>>,
    /// The lines panel's lines read from the map's timetable, where the package has none or
    /// there is no package (`timetable_lines`, #3005).
    timetable_lines: Option<std::sync::Arc<omsi_map::package::Package>>,
    surface_version: u64,
    /// The surface is drawn (the `nav_surface` setting).
    pub show_surface: bool,
    /// The terrain view of the city map: contour lines and their heights, where the map's package carries them (a button
    /// on the map; not kept between runs).
    pub show_contours: bool,
    /// How the city map is turned: 0 as the map is drawn, 1 real north up (where the package says which way it lies), 2 the
    /// heading of the bus up. A click on the compass changes it.
    pub orient: u8,
    /// The package the worker of the contour marks was started for (its surface version + 1; 0 = none yet).
    marks_started: u64,
    /// The light look of the maps, shared with the game's UI theme.
    pub light: bool,
    /// The map's own layers (houses, ground, paving: `omsi_scene::mapgen`), once read, and a
    /// number that changes when they arrive.
    pub map_data: Option<std::sync::Arc<mapmesh::MapData>>,
    map_version: u64,
    layers_rx: Option<std::sync::mpsc::Receiver<mapmesh::MapData>>,
    /// Houses standing in 3D (the `nav_3d` setting); flat roofs otherwise.
    pub show_3d: bool,
    /// Simpler top-down 2D map style, independent of the 3D buildings toggle.
    pub classic_2d: bool,
    /// What the bus's badge says, drawn in place of its arrow (the `nav_badge` setting, #5110).
    pub badge: Option<String>,
    /// Where that badge stands on the city map: no entry point's name goes there.
    own_tag: Option<Rect>,
    /// The navigator is a widget: dragged anywhere and resized by its corner (`nav_widget`).
    pub widget: bool,
    /// The thin glass look (`hud_style`): texts on the map instead of cards, the grip only
    /// under the mouse (`hovered`).
    pub glass: bool,
    pub hovered: bool,
    /// Its size against the usual one (`nav_size`, 0.6 - 2).
    pub size: f32,
    /// A press on the navigator's corner: the size, the cursor and the panel's width then.
    resizing: Option<(f32, [f32; 2], f32)>,
    /// The ground being built on a worker for the small map (its look and lane count) and for
    /// the city map, and the network's carriageways with whether the paving covers each.
    panel_job: Option<build::Job<(u64, usize, f64)>>,
    city_job: Option<build::Job<CityJob>>,
    road_cache: Option<(u64, std::sync::Arc<Vec<(MapRoad, bool)>>)>,
    road_job: Option<(
        u64,
        std::sync::mpsc::Receiver<std::sync::Arc<Vec<(MapRoad, bool)>>>,
    )>,
    /// Bumped when a new list of carriageways arrives (the ground is built again).
    roads_version: u64,
    /// Where each car was drawn last (eased towards where it is, so they glide).
    drawn_cars: HashMap<u64, (DVec3, f32)>,
    /// The timetable's vehicles the traffic does not drive: where they are, where they are
    /// drawn, when to look again, and the trips' routes worked out so far.
    live: Vec<live::LiveVehicle>,
    live_drawn: Vec<live::LiveVehicle>,
    live_t: f32,
    /// The departures on the road (looked for every few seconds) and their timetables.
    live_list: Vec<usize>,
    live_list_t: f32,
    live_tt: HashMap<usize, std::sync::Arc<omsi_sim::ai_traffic::bus_service::AiTimetable>>,
    trip_paths: HashMap<usize, Option<std::sync::Arc<live::TripPath>>>,
    /// What the package names: icons, names, where the bus is.
    place: place::PlaceView,
    /// The date of the session (yyyymmdd).
    date: i32,
    /// The game's clock (seconds of the day) and weekday (0 = Monday): the timetable lights the next departure.
    day_clock: (f64, i32),
    /// The map's timetable for the lines panel, for the date it was read for.
    times: Option<(i32, std::sync::Arc<line_times::LineTimes>)>,
    /// The worker reading it (for which date, and where the result comes).
    times_job: Option<(
        i32,
        std::sync::mpsc::Receiver<std::sync::Arc<line_times::LineTimes>>,
    )>,
    /// How far the panel has faded in (Shift+N fades it in and out rather than cutting).
    shown: f32,
    /// The trip's next stops (place, name, the bus's heading there) and where the bus is,
    /// for the route arrows.
    stop_spots: Vec<(DVec3, String, f64, i64)>,
    bus_at: DVec3,
    next_turn: Option<(i32, f32, f64, Option<String>)>,
    /// The street the bus is on.
    street_here: Option<String>,
    /// Seconds of delay the jams ahead on the route cost.
    jam_cost: f32,
    first: bool,
    screen: Option<Screen>,
    screen_state: screen::ScreenState,
    live_prediction: live_prediction::LivePredictionState,
    laws: TrafficLaws,
}

/// Screen position of a world point (relative to the anchor) in target pixels.
fn project(vp: Mat4, viewport: [f32; 4], p: Vec3) -> Option<Vec2> {
    let c = vp * p.extend(1.0);
    if c.w <= 0.1 {
        return None;
    }
    let n = c.truncate() / c.w;
    Some(Vec2::new(
        viewport[0] + (n.x * 0.5 + 0.5) * viewport[2],
        viewport[1] + (0.5 - n.y * 0.5) * viewport[3],
    ))
}

fn angle_diff(a: f64, b: f64) -> f64 {
    let mut d = (b - a) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    d
}

fn draw_every(now: u32, frame_dt: f32) -> u32 {
    let slow = 1.0 / (NAV_SLOW_FPS * frame_dt.max(1e-4));
    let ideal = 1.0 / (NAV_MAX_FPS * frame_dt.max(1e-4));
    if slow < 0.92 || (now == 2 && slow < 1.08) {
        return 2;
    }
    let n = now as f32;
    if ideal > n - 1.0 - 0.08 && ideal <= n + 0.08 {
        return now;
    }
    (ideal.ceil() as u32).clamp(1, 8)
}

const MAX_ZOOM: f64 = 320.0;

fn zoom_target(speed_kmh: f32, turn_dist: Option<f64>, turning_deg: f64) -> f64 {
    let speed = 150.0 + speed_kmh.abs() as f64 * 2.4;
    let turn = turn_dist.map_or(f64::MAX, |d| 150.0 + d * 0.6);
    let bend = 1.0 - (turning_deg.abs() / 25.0).clamp(0.0, 1.0) * 0.25;
    (speed.min(turn) * bend).clamp(150.0, MAX_ZOOM)
}

fn ease(dt: f32, tau: f32) -> f64 {
    (1.0 - (-dt / tau.max(1e-3)).exp()) as f64
}

/// A `navigator_corner` of the form `at x,y` (where the navigator was dragged to, #940).
pub fn placed_at(corner: &str) -> Option<[f32; 2]> {
    let (x, y) = corner.trim().strip_prefix("at")?.trim().split_once(',')?;
    let (x, y) = (x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?);
    (x.is_finite() && y.is_finite()).then(|| [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)])
}

/// The GPS is a separate render texture composed after the scene's post AA.
fn map_samples(format: wgpu::TextureFormat) -> u32 {
    if format
        .guaranteed_format_features(wgpu::Features::empty())
        .flags
        .sample_count_supported(4)
    {
        4
    } else {
        1
    }
}

impl Navigator {
    pub fn new(enabled: bool, opacity: f32, corner: &str, laws: &TrafficLaws) -> Navigator {
        Navigator {
            panel_overlay: None,
            cockpit_display: false,
            speed_limit: None,
            frame_dt: 1.0 / 60.0,
            last_frame: None,
            draw_every: 1,
            frames_since_drawn: u32::MAX,
            enabled,
            schedule: false,
            dock: None,
            dock_slot: None,
            frame_panel: None,
            framed: None,
            frame_card: None,
            framed_drawn: (None, None),
            dock_seen: false,
            board: None,
            speed_avg: 8.0,
            opacity: opacity.clamp(0.2, 1.0),
            corner: corner.to_string(),
            at: placed_at(corner),
            dragged: false,
            panel_drag: None,
            panel_room: [0.0; 2],
            city: CityMap::default(),
            panel_rect: [0.0; 4],
            origin_x: 0.0,
            gpu: None,
            fonts: Fonts::new(),
            atlas: Atlas::new(1024),
            target: None,
            target_retry_after: None,
            own_net: None,
            global: None,
            stop_pos: Default::default(),
            streets: None,
            building: None,
            name_hints: Default::default(),
            stop_names_learnt: false,
            global_version: 0,
            roads: None,
            route: Route::default(),
            destination: None,
            waypoints: Vec::new(),
            duty_route: None,
            entries: Vec::new(),
            route_mesh_history: [None, None],
            route_mesh_generation: [0; 2],
            route_mesh_uploaded: None,
            painter: Painter::new(),
            bus_lane: None,
            completed_stops: Vec::new(),
            trip_completed: false,
            congestion: HashMap::new(),
            route_jam: HashMap::new(),
            jam_version: 0,
            congestion_t: 0.0,
            lane_map: HashMap::new(),
            lane_map_gen: (u64::MAX, u64::MAX),
            zoom: 120.0,
            cam_heading: 0.0,
            time: 0.0,
            next_dist: None,
            arrows: false,
            spoken: false,
            directions: Default::default(),
            remote: false,
            remote_area: None,
            remote_pic: Default::default(),
            show_ai: true,
            show_cars: true,
            show_ai_all: true,
            surface: None,
            timetable_lines: None,
            surface_version: 0,
            show_surface: true,
            show_contours: false,
            orient: 0,
            marks_started: 0,
            light: false,
            map_data: None,
            map_version: 0,
            layers_rx: None,
            show_3d: true,
            classic_2d: false,
            badge: None,
            own_tag: None,
            widget: true,
            glass: false,
            hovered: false,
            size: 1.0,
            resizing: None,
            drawn_cars: HashMap::new(),
            panel_job: None,
            city_job: None,
            road_cache: None,
            road_job: None,
            roads_version: 0,
            live: Vec::new(),
            live_drawn: Vec::new(),
            live_t: 0.0,
            live_list: Vec::new(),
            live_list_t: 0.0,
            live_tt: HashMap::new(),
            trip_paths: HashMap::new(),
            place: Default::default(),
            date: 0,
            day_clock: (0.0, 0),
            times: None,
            times_job: None,
            shown: if enabled { 1.0 } else { 0.0 },
            stop_spots: Vec::new(),
            bus_at: DVec3::ZERO,
            next_turn: None,
            street_here: None,
            dist_t: 0.0,
            jam_cost: 0.0,
            first: true,
            screen: None,
            screen_state: Default::default(),
            live_prediction: LivePredictionState::with_laws(laws),
            laws: laws.clone(),
        }
    }

    /// Read the whole map's road network on a worker (once per session).
    pub fn start_map(&mut self, world: std::sync::Arc<omsi_scene::World>) {
        if self.building.is_some() || self.global.is_some() {
            return;
        }
        self.read_entry_markers(&world);
        let (tx, rx) = std::sync::mpsc::channel();
        let wm = world.clone();
        std::thread::Builder::new()
            .name("navigator map".into())
            .spawn(move || {
                let world = wm;
                // (the map's package: Maps/<Map>/openomsi-realmap, if it has one)
                let surface = omsi_map::package::Package::open(&world.map_dir);
                let m = world.navigation_map();
                let lines = (surface.as_ref().is_none_or(|s| s.lines().is_empty()))
                    .then(|| {
                        timetable_lines::timetable_package(&world.map_dir, |id| {
                            m.places.get(&id).copied()
                        })
                    })
                    .flatten();
                let mut net = Network {
                    lanes: m.lanes,
                    ..Default::default()
                };
                net.link(1.5);
                confirm_road_surfaces(&mut net, &m.road_surfaces);
                probe_lanes(&net);
                let streets = build_streets(&net, &m.signs, &m.names);
                let _ = tx.send((net, m.places, streets, (surface, lines), (m.signs, m.names)));
            })
            .ok();
        self.building = Some(rx);
        // the map's own layers: a second worker, they take longer the first time (then come
        // from the cache in a moment)
        if self.map_data.is_none() && self.layers_rx.is_none() {
            let (ltx, lrx) = std::sync::mpsc::channel();
            let w = world.clone();
            std::thread::Builder::new()
                .name("navigator layers".into())
                .spawn(move || {
                    let _ = ltx.send(mapmesh::MapData::new(std::sync::Arc::new(
                        omsi_scene::threads::background_pool().install(|| w.map_layers()),
                    )));
                })
                .ok();
            self.layers_rx = Some(lrx);
        }
    }

    /// The map's layers, given at once (an offscreen picture reads them on its own thread).
    pub fn set_layers(&mut self, layers: omsi_map::layers::Layers) {
        self.map_data = Some(std::sync::Arc::new(mapmesh::MapData::new(
            std::sync::Arc::new(layers),
        )));
        self.map_version += 1;
    }

    /// The map's network given at once (an offscreen picture reads it on its own thread).
    pub fn set_map(&mut self, map: omsi_scene::NavigationMap) {
        let mut net = Network {
            lanes: map.lanes,
            ..Default::default()
        };
        net.link(1.5);
        confirm_road_surfaces(&mut net, &map.road_surfaces);
        probe_lanes(&net);
        self.streets = Some(std::sync::Arc::new(build_streets(
            &net, &map.signs, &map.names,
        )));
        self.name_hints = (map.signs.clone(), map.names.clone());
        let global = std::sync::Arc::new(net);
        self.global = Some(global);
        self.stop_pos = std::sync::Arc::new(map.places);
        self.global_version += 1;
        self.reset_navigation_network();
    }

    /// The timetable's stop names (stop object → name) as hints of the streets' names: a stop
    /// named after its street names the street where no sign does. Once, when the map's
    /// network is there.
    pub fn stop_names_learnt(&self) -> bool {
        self.stop_names_learnt
    }

    pub fn learn_stop_names(&mut self, names: &HashMap<i64, String>) {
        if self.stop_names_learnt {
            return;
        }
        let Some(net) = self.global.clone() else {
            return;
        };
        self.stop_names_learnt = true;
        let mut hints = self.name_hints.1.clone();
        let before = hints.len();
        for (id, name) in names {
            if let (Some(p), Some(n)) = (self.stop_pos.get(id), omsi_scene::street_name_of(name)) {
                hints.push((*p, n));
            }
        }
        if hints.len() > before {
            self.streets = Some(std::sync::Arc::new(build_streets(
                &net,
                &self.name_hints.0,
                &hints,
            )));
            self.name_hints.1 = hints;
        }
    }

    /// The places of every object on the map (stops beyond the loaded tiles), once read.
    pub fn places(&self) -> Option<&HashMap<i64, DVec3>> {
        self.global.as_ref().map(|_| &*self.stop_pos)
    }

    /// The whole map's network, once read.
    pub fn map_net(&self) -> Option<&Network> {
        self.global.as_deref()
    }

    /// The speed and the limit stand on the map (not under a plugin's panel without them).
    pub fn shows_texts(&self) -> bool {
        self.enabled
            && self
                .framed
                .is_none_or(|map| map.is_some_and(|(_, cards)| cards))
    }

    /// The route-following distance to its stop, refreshed during navigator frames.
    pub fn next_stop_distance(&self) -> Option<f64> {
        self.next_dist.map(|(_, distance)| distance)
    }

    pub fn next_stop_distance_for(&self, object_id: i64) -> Option<f64> {
        self.next_dist
            .filter(|(id, _)| *id == object_id)
            .map(|(_, distance)| distance)
    }

    fn invalidate_next_stop_distance(&mut self) {
        self.next_dist = None;
    }

    /// The map's lanes, for a session without a traffic system (added as tiles stream in).
    pub fn add_lanes(&mut self, lanes: Vec<omsi_sim::traffic::Lane>) {
        if lanes.is_empty() {
            return;
        }
        match self.own_net.as_mut() {
            Some(n) => {
                // (only `draw` borrows it, for the length of a frame)
                if let Some(n) = std::sync::Arc::get_mut(n) {
                    n.extend(lanes, omsi_sim::traffic::LINK_TOLERANCE);
                    n.build_grid();
                }
            }
            None => {
                let mut n = Network {
                    lanes,
                    ..Default::default()
                };
                n.link(omsi_sim::traffic::LINK_TOLERANCE);
                n.build_grid();
                self.own_net = Some(std::sync::Arc::new(n));
            }
        }
    }

    /// Does the route of trip `key` need (re)building? (a new trip, or tiles brought the
    /// lanes a partial route was missing)
    pub fn wants_route(&self, key: &str, generation: u64) -> bool {
        let r = self.duty_route_ref();
        if self.global.is_some() {
            return r.key != key || r.generation != self.global_version + (1 << 40);
        }
        r.key != key || (!r.complete && r.generation != generation)
    }

    /// The route of trip `key`: its lanes as the timetable drives them.
    pub fn set_route(&mut self, key: &str, lanes: Vec<usize>, complete: bool, generation: u64) {
        let r = self.duty_route_mut();
        let same_trip = r.key == key;
        if !same_trip || !lanes.is_empty() {
            r.original_lanes = lanes.clone();
            r.version += 1;
        }
        r.key = key.to_string();
        r.complete = complete;
        r.generation = generation;
        if same_trip && !r.lanes.is_empty() && !r.on_route && !r.provisional {
            // a partial route grew while the driver was off it: keep the way back
            return;
        }
        if r.provisional && lanes.is_empty() {
            return;
        }
        r.provisional = false;
        r.lanes = lanes;
        if !same_trip {
            r.progress = 0;
            r.on_route = false;
            r.off_for = 0.0;
        }
        r.version += 1;
        r.path_version += 1;
    }

    /// No duty: nothing to follow.
    pub fn clear_route(&mut self) {
        self.completed_stops.clear();
        self.trip_completed = false;
        let r = self.duty_route_mut();
        if !r.key.is_empty() || !r.lanes.is_empty() {
            *r = Route {
                version: r.version + 1,
                path_version: r.path_version + 1,
                ..Route::default()
            };
        }
    }

    /// Advance, draw into the texture and put it on the screen.
    fn poll_map_jobs(&mut self) {
        if let Some(rx) = self.building.as_ref() {
            match rx.try_recv() {
                Ok((net, pos, streets, (surface, lines), hints)) => {
                    self.name_hints = hints;
                    log::info!(
                        "navigator: the map's road network is there ({} lanes, {} streets named)",
                        net.lanes.len(),
                        streets.names.len()
                    );
                    self.streets = Some(std::sync::Arc::new(streets));
                    self.set_surface(surface);
                    self.timetable_lines = lines.map(std::sync::Arc::new);
                    self.surface_version += 1;
                    self.global = Some(std::sync::Arc::new(net));
                    self.stop_pos = std::sync::Arc::new(pos);
                    self.global_version += 1;
                    self.building = None;
                    // routes and roads again on the whole map
                    self.roads = None;
                    self.reset_navigation_network();
                    self.route_mesh_history = [None, None];
                    self.route_mesh_uploaded = None;
                    self.route_jam.clear();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) if self.streets.is_none() => {
                    self.streets = Some(std::sync::Arc::new(Streets {
                        names: Vec::new(),
                        of_lane: Vec::new(),
                        labels: Vec::new(),
                    }));
                }
                Err(_) => {}
            }
        }
        if let Some(rx) = self.layers_rx.as_ref() {
            if let Ok(m) = rx.try_recv() {
                log::info!(
                    "navigator: the map's layers are there ({} houses, {} trees)",
                    m.layers.buildings.len(),
                    m.layers.trees.len()
                );
                self.map_data = Some(std::sync::Arc::new(m));
                self.map_version += 1;
                self.layers_rx = None;
            }
        }
    }

    /// Advance, draw into the texture and put it on the screen.
    pub fn frame_at(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        f: &NavFrame,
        origin_x: f32,
    ) {
        for rect in [&mut self.panel_rect, &mut self.city.rect] {
            rect[0] -= self.origin_x;
            rect[2] -= self.origin_x;
        }
        if self.origin_x != origin_x {
            self.panel_drag = None;
            self.city.drag = None;
        }
        let start = scene.overlays.len();
        self.frame(renderer, scene, f);
        scene.shift_overlays(start, origin_x);
        if let Some((r, ..)) = self.dock_slot.as_mut() {
            r[0] += origin_x;
        }
        for rect in [&mut self.panel_rect, &mut self.city.rect] {
            rect[0] += origin_x;
            rect[2] += origin_x;
        }
        self.origin_x = origin_x;
    }

    pub fn frame(&mut self, renderer: &Renderer, scene: &mut Scene, f: &NavFrame) {
        self.panel_overlay = None;
        self.dock_slot = None;
        self.board = None;
        self.release_closed_city(renderer, scene);
        if !self.enabled
            && !self.city.open
            && !self.arrows
            && !self.spoken
            && !self.remote
            && self.shown < 0.01
            && !self.screen_wants_frame()
        {
            if self.live_prediction.enabled {
                self.frame_live_prediction_only(f);
            } else {
                self.invalidate_next_stop_distance();
            }
            return;
        }
        let target = if self.enabled { 1.0 } else { 0.0 };
        self.shown += (target - self.shown) * (1.0 - (-f.dt * 8.0).exp());
        if (self.shown - target).abs() < 0.005 {
            self.shown = target;
        }
        self.time += f.dt;
        self.date = f.date;
        self.day_clock = (f.time, f.weekday);
        self.poll_map_jobs();
        // stops whose tiles are not loaded: their place from the map
        if omsi_cfg::flags::OMSI_DEBUG_NAV.is_set() && self.time < 0.15 {
            log::info!(
                "navigator: stops {:?}",
                f.stops
                    .iter()
                    .map(|s| (
                        s.name.clone(),
                        s.object_id,
                        s.position != DVec3::ZERO,
                        self.stop_pos.contains_key(&s.object_id)
                    ))
                    .collect::<Vec<_>>()
            );
        }
        let f2;
        let f = if f.stops.iter().any(|s| s.position == DVec3::ZERO) {
            f2 = NavFrame {
                stops: f
                    .stops
                    .iter()
                    .filter_map(|s| {
                        if s.position == DVec3::ZERO {
                            self.stop_pos.get(&s.object_id).map(|p| NavStop {
                                position: *p,
                                ..s.clone()
                            })
                        } else {
                            Some(s.clone())
                        }
                    })
                    .collect(),
                ..f.clone_ref()
            };
            &f2
        } else {
            f
        };
        if self.destination.is_some() {
            self.follow_destination(f);
        } else {
            self.follow(f);
        }
        self.bus_at = f.bus;
        self.stop_spots = if self.destination.is_some() {
            Vec::new()
        } else {
            f.stops
                .iter()
                .take(3)
                .map(|st| (st.position, st.name.clone(), f.heading, st.object_id))
                .collect()
        };
        if omsi_cfg::flags::OMSI_DEBUG_NAV.is_set() && (self.time % 1.0) < f.dt {
            log::info!(
                "navigator: route {} lanes (complete {}, provisional {}, at {}, on it {}, off for {:.1} s), {} stops ahead, next {:?}, key {:?}",
                self.route.lanes.len(),
                self.route.complete,
                self.route.provisional,
                self.route.progress,
                self.route.on_route,
                self.route.off_for,
                f.stops.len(),
                f.stops.first().map(|s| (
                    s.name.clone(),
                    s.position.x.round(),
                    s.position.y.round()
                )),
                self.route.key
            );
        }
        self.update_congestion(f);
        self.update_live_prediction(f);
        self.update_drawn_cars(f);
        self.poll_road_job();
        // camera: zoomed out with speed, turned with the bus (both eased)
        let want = zoom_target(
            f.speed_kmh,
            self.next_turn.as_ref().map(|t| t.2),
            angle_diff(self.cam_heading, f.heading),
        );
        if self.first {
            self.zoom = want;
            self.cam_heading = f.heading;
        }
        self.zoom += (want - self.zoom) * ease(f.dt, if want < self.zoom { 0.7 } else { 1.8 });
        self.cam_heading += angle_diff(self.cam_heading, f.heading) * ease(f.dt, 0.3);
        let v = f.speed_kmh.abs() / 3.6;
        self.speed_avg += (v - self.speed_avg) * ease(f.dt, 20.0) as f32;
        self.dist_t -= f.dt;
        if self.dist_t <= 0.0 || self.first {
            self.dist_t = 0.4;
            let global = self.global.clone();
            let net = global.as_deref().or(f.traffic.map(|t| &t.net));
            self.next_dist = match (f.stops.first(), net) {
                (Some(s), Some(n)) if !self.route.lanes.is_empty() => self
                    .route_distance(n, s.position)
                    .or_else(|| Some((s.position - f.bus).truncate().length()))
                    .map(|d| (s.object_id, d)),
                (Some(s), _) => Some((s.object_id, (s.position - f.bus).truncate().length())),
                _ => None,
            };
            self.next_turn = net.and_then(|n| self.turn_ahead(n));
            self.street_here = if self.route.on_route {
                self.route
                    .lanes
                    .get(self.route.progress)
                    .and_then(|&l| self.street_of(l))
            } else {
                global
                    .as_deref()
                    .and_then(|g| g.nearest_lane_near(f.bus, LaneKind::Street))
                    .filter(|l| l.2 < 10.0)
                    .and_then(|l| self.street_of(l.0))
            }
            .map(str::to_string);
            self.update_place(f.bus.truncate());
        }
        self.first = false;
        self.pace();
        self.frame_screen(renderer, scene, f);
        self.remote_picture_frame(renderer, f);
        if !self.enabled && self.shown < 0.01 {
            self.panel_rect = [0.0; 4];
            if self.city.open {
                self.city(renderer, scene, f);
            }
            return;
        }

        // --- size and place on the screen: small, a corner of its own
        let (sw, sh) = f.screen;
        // (a third of the window's height however tall it is - held to 480 px, it was a
        // sixth of a 4K screen's - but 300 px at least, where its smallest texts were 8 px
        // high on a 720p window; made larger, still short enough to fit the window with its
        // schedule)
        // (of the shorter side: a tablet held upright gave it half the screen's width, over
        // the on-screen buttons along the top)
        let base = (sh.min(sw) * 0.33).max(300.0);
        let base = if f.follow_window {
            base
        } else {
            base.min(480.0)
        };
        // (the widget's own size on top: `nav_size`, dragged at its corner)
        // (a phone's a little smaller: it sits over the windscreen)
        let touch_size = if f.touch { 0.85 } else { 1.0 };
        let pw = (base * f.ui_scale * self.size.clamp(0.6, 2.0) * touch_size)
            .min((sh * 0.7).max(300.0) * self.size.clamp(1.0, 2.0))
            .min(sw * 0.92)
            .round();
        let map_h = (pw * 0.8).round();
        let look = panel::PanelLook::hud(self, pw);
        let s = look.scale;
        // (a plugin's board takes the stop list's place, as tall as its panel came to and
        // as there is room for; asked for the first time, it opens the lower part itself)
        if self.dock.is_some() && !self.dock_seen {
            self.dock_seen = true;
            self.schedule = true;
        }
        let loc_h = self.place_row_height(s);
        let room = (sh - map_h - loc_h - 32.0 * s).max(40.0 * s).round();
        // (a plugin's panel in the whole frame: as tall as it came to and as the window has
        // room for - the map's height until it is laid out -, the map where it says)
        let whole = self
            .frame_panel
            .filter(|_| !self.cockpit_display && self.shown > 0.99);
        let frame_room = (sh - 32.0 * s).max(map_h).round();
        self.framed = whole.map(|p| {
            p.map
                .map(|m| framed_map(m, pw, p.height.max(1.0).min(frame_room).round()))
                .filter(|(r, _)| r.w >= 1.0 && r.h >= 1.0)
        });
        self.frame_card = whole.and_then(|p| p.background);
        self.board = self
            .dock
            .filter(|_| {
                whole.is_none() && self.schedule && !self.cockpit_display && self.shown > 0.99
            })
            .map(|h| h.max(1.0).min(room).round());
        let sched = match self.board {
            Some(h) => h,
            None => self.stop_list_height(s, f.stops.len()),
        };
        let ph = match whole {
            Some(p) if p.height > 0.0 => p.height.min(frame_room).round(),
            Some(_) => map_h,
            None => (map_h + loc_h + sched).round(),
        };
        let (w, h) = (pw as u32, ph as u32);
        let (x0, y0) = self.panel_origin((sw, sh), (pw, ph), f.touch, f.info_rect, f.touch_gap);
        if !self.city.open {
            if let Some(p) = whole {
                self.dock_slot = Some(([x0, y0, pw, frame_room], s, p.height > 0.0, true));
            } else if self.board.is_some() {
                self.dock_slot = Some((
                    [x0, y0 + (map_h + loc_h).round(), pw, room],
                    s,
                    self.dock.is_some_and(|h| h > 0.0),
                    false,
                ));
            }
        }

        let resized = self.target.map(|t| (t.1, t.2) != (w, h)).unwrap_or(true);
        if resized {
            // Drop the previous target first so its allocation can be reused.
            if let Some((t, _, _)) = self.target.take() {
                renderer.free_texture(scene, t);
                scene.premultiplied.remove(&t);
            }
            let now = std::time::Instant::now();
            if self.target_retry_after.is_some_and(|until| now < until) {
                return;
            }
            let Some(t) = renderer.try_add_render_texture(scene, w, h) else {
                // Keep the slot empty, not an invalid GPU resource permanently cached
                // under the current size. Retry when the memory budget has settled.
                self.target_retry_after = Some(now + std::time::Duration::from_millis(500));
                return;
            };
            self.target_retry_after = None;
            scene.premultiplied.insert(t);
            self.target = Some((t, w, h));
        }
        self.ensure_gpu(renderer);
        let (tex, _, _) = self.target.unwrap();
        let Some(view) = renderer.texture_view(scene, tex) else {
            return;
        };
        self.frames_since_drawn = self.frames_since_drawn.saturating_add(1);
        // (a frame panel's map moved, or came or went: at once, not a few frames late)
        if !self.city.open
            && (resized
                || self.frames_since_drawn >= self.redraw_every(f.speed_kmh)
                || (self.framed, self.frame_card) != self.framed_drawn)
        {
            self.frames_since_drawn = 0;
            self.framed_drawn = (self.framed, self.frame_card);
            self.draw(renderer, &view, (w, h), map_h, &look, None, f);
        }
        // (the small navigator steps aside while the city map is open)
        if !self.city.open {
            self.panel_overlay = Some(scene.overlays.len());
            scene.overlays.push((tex, [x0, y0, x0 + pw, y0 + ph]));
        }
        self.panel_rect = [x0, y0, x0 + pw, y0 + ph];
        if self.city.open {
            self.city(renderer, scene, f);
        }
    }
}

/// A plugin's panel that fills the navigator's frame, as the panels laid it out (physical
/// pixels): its height (0 before it is laid out) and where its map goes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FramePanel {
    pub height: f32,
    pub map: Option<FrameMap>,
    /// The colour of the navigator's card under it (its `background`; None: the card's own).
    pub background: Option<Color>,
}

/// The navigator's map in a frame panel: x, y, width and height from the panel's top left
/// (physical pixels), and whether the navigator's cards go over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameMap {
    pub rect: [f32; 4],
    pub cards: bool,
}

/// Where a frame panel's map goes in a picture `pw` x `ph`: its rectangle kept inside it.
fn framed_map(m: FrameMap, pw: f32, ph: f32) -> (Rect, bool) {
    let [x, y, w, h] = m.rect;
    let (x, y) = (x.clamp(0.0, pw), y.clamp(0.0, ph));
    (
        Rect::new(x, y, w.clamp(0.0, pw - x), h.clamp(0.0, ph - y)),
        m.cards,
    )
}

/// The lanes of `net` that are traffic lane `l`: the same path by its key, else (a junction's
/// paths have none) the lane of `net` that starts and ends where it does, the same way.
fn same_paths(net: &Network, traffic: &Network, l: usize) -> Vec<usize> {
    let Some(lane) = traffic.lanes.get(l) else {
        return Vec::new();
    };
    if let Some(cands) = lane.key.and_then(|k| net.by_key.get(&k)) {
        let v: Vec<usize> = cands
            .iter()
            .copied()
            .filter(|&g| net.lanes[g].reversed == lane.reversed)
            .collect();
        if !v.is_empty() {
            return v;
        }
    }
    let mid = lane.at(lane.length() * 0.5);
    roads::lanes_near(net, mid.0.truncate(), 20.0)
        .into_iter()
        .filter(|&g| {
            let o = &net.lanes[g];
            o.kind == lane.kind
                && (o.start() - lane.start()).truncate().length() < 3.0
                && (o.end() - lane.end()).truncate().length() < 3.0
                && angle_diff(o.start_heading() as f64, lane.start_heading() as f64).abs() < 30.0
        })
        .collect()
}

impl<'a> NavFrame<'a> {
    fn clone_ref(&self) -> NavFrame<'a> {
        NavFrame {
            traffic: self.traffic,
            touch: self.touch,
            players: self.players.clone(),
            bus: self.bus,
            heading: self.heading,
            speed_kmh: self.speed_kmh,
            outside_temp: self.outside_temp,
            inside_temp: self.inside_temp,
            line: self.line.clone(),
            terminus: self.terminus.clone(),
            stops: self.stops.clone(),
            delay: self.delay,
            passengers: self.passengers,
            time: self.time,
            weekday: self.weekday,
            date: self.date,
            language: self.language,
            screen: self.screen,
            ui_scale: self.ui_scale,
            follow_window: self.follow_window,
            dt: self.dt,
            paused: self.paused,
            stop_requested: self.stop_requested,
            info_rect: self.info_rect,
            touch_gap: self.touch_gap,
        }
    }
}

pub use omsi_mapdraw::roads::{self, *};
mod line_times;
mod lines_panel;
mod lines_sheet;
mod orient;
mod place;
mod relief;
mod surface;
mod timetable_lines;
pub mod trip_sketch;
pub use omsi_mapdraw as mapmesh;
pub use omsi_mapdraw::style;
mod panel;
mod screen;
pub use screen::Screen;
mod duty;
pub use duty::duty_parts;
mod badge;
mod build;
mod follow;
mod live;
mod live_prediction;
pub use build::{Built, MapGround};
mod city_map;
mod cull;
mod destination;
pub mod directions;
mod remote;
pub use remote::RemoteNav;
mod remote_picture;
pub use city_map::*;
use lines_panel::*;
pub use remote_picture::RemoteFrame;

use crate::live_prediction::LivePredictionState;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "destination/tests.rs"]
mod destination_tests;

fn stop_on_route(
    net: &Network,
    lanes: &[usize],
    from: usize,
    stop: DVec3,
    ok: impl Fn(usize, f32) -> bool,
) -> Option<(usize, f32)> {
    let near = |k: usize| {
        net.lanes
            .get(lanes[k])
            .and_then(|l| l.nearest_point(stop))
            .filter(|&(s, d)| d < 25.0 && ok(k, s))
    };
    let kerb = |k: usize| near(k).filter(|_| passes_on_its_side(net, lanes[k], stop, 25.0));
    let first = (from..lanes.len()).find(|&k| near(k).is_some())?;
    if let Some((s, _)) = kerb(first).filter(|&(_, d)| d < 6.0) {
        return Some((first, s));
    }
    (first..lanes.len().min(first + 60))
        .filter_map(|k| kerb(k).map(|(s, d)| (k, s, d)))
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(k, s, _)| (k, s))
        .or_else(|| near(first).map(|(s, _)| (first, s)))
}
