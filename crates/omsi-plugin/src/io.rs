//! [`PluginIo`]: the game's side of the plugins. The first eight methods are what an OMSI
//! `.opl` plugin needs and every game implements them; the two script texture methods
//! after them serve an `.opl`'s openOMSI-only `[scripttexturelist]`; the rest feed the Lua and WASM
//! plugins' API (`crate::api`) and default to "the game has none of it" - a test's fake
//! game implements what it tests, the real game (omsi-app's `plugins.rs`) all of it.
//!
//! Coordinates are the map's: metres, x east, y north, z up; headings in degrees clockwise
//! from north. Speeds in km/h unless a name says otherwise.

use crate::api::Value;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: String,
    pub down: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// The game's side of a frame.
pub trait PluginIo {
    /// Snapshot of every parsed field of the player's currently loaded HOF.
    fn hof_data(&self) -> Option<Value> {
        None
    }
    /// First exact identifier match; indices follow the zero-based game getters.
    fn hof_terminus(&self, _identifier: &str) -> Option<Value> {
        None
    }
    fn hof_busstop(&self, _identifier: &str) -> Option<Value> {
        None
    }
    fn duty_tour(&self) -> Option<Value> {
        None
    }
    fn timetable_tour(&self, _line: &str, _tour: &str) -> Result<Value, String> {
        Err("timetable unavailable".into())
    }

    /// Read game data directly; never invoke the script VM or its callbacks.
    fn data_query(
        &mut self,
        _query: crate::data::DataQuery,
        _args: &[crate::data::QueryValue],
        _object: Option<i64>,
    ) -> Result<Vec<crate::data::QueryValue>, String> {
        Err("game data queries unavailable".into())
    }
    fn system(&mut self, name: &str) -> Option<f32>;
    fn set_system(&mut self, name: &str, v: f32);
    fn has_vehicle(&self) -> bool;
    fn var(&mut self, name: &str) -> Option<f32>;
    fn set_var(&mut self, name: &str, v: f32);
    fn string(&mut self, name: &str) -> Option<String>;
    fn set_string(&mut self, name: &str, s: &str);
    /// A trigger's key went down (`true`) or came up.
    fn fire(&mut self, trigger: &str, down: bool);
    /// The size of the player's vehicle's `[scripttexture]` number `index` (0-based, as
    /// `[useScriptTexture]` counts), for an `.opl` plugin's `[scripttexturelist]`. None: the
    /// vehicle has no such texture.
    fn script_texture_size(&self, _index: usize) -> Option<(u32, u32)> {
        None
    }
    /// A picture a plugin drew for that texture: `width` x `height` RGBA, top row first,
    /// straight (not premultiplied) alpha. False when it was not taken (no such texture,
    /// or it has another size by now).
    fn set_script_texture(
        &mut self,
        _index: usize,
        _width: u32,
        _height: u32,
        _rgba: &[u8],
    ) -> bool {
        false
    }
    /// Seconds of game time since the last frame (timers).
    fn dt(&self) -> f32 {
        0.0
    }
    /// The player's vehicle's name.
    fn vehicle_name(&self) -> Option<String> {
        None
    }
    /// The player's vehicle's manufacturer and model apart, as its `[friendlyname]` has them
    /// (the name is the two joined).
    fn vehicle_manufacturer_model(&self) -> Option<(String, String)> {
        None
    }
    /// The player's vehicle: x, y, z and heading in degrees.
    fn position(&self) -> Option<[f64; 4]> {
        None
    }
    /// The body of the bus (`section` 0) or of a section coupled behind it (1, 2, ...) as
    /// the last simulation step left it: its origin and its model's axes in the world (right,
    /// forward, up), with the heading, the climb and the lean on the springs in them.
    fn body_frame(&self, _section: usize) -> Option<[f64; 12]> {
        None
    }
    /// Where a point of one of the meshes of the bus (`section` 0) or of a section coupled
    /// behind it (1, 2, ...) is now (map metres): `mesh` is the mesh's file (`sht_bashmak.o3d`,
    /// or a part of its path), the point in that section's model frame as the mesh stands at
    /// rest; the mesh's animations and the section's pose move it.
    fn mesh_point(&self, _mesh: &str, _point: [f32; 3], _section: usize) -> Option<[f64; 3]> {
        None
    }
    /// `body_frame` of one of `others`.
    fn other_body_frame(&mut self, _id: u64, _section: usize) -> Option<[f64; 12]> {
        None
    }
    /// `mesh_point` of one of `others`.
    fn other_mesh_point(
        &mut self,
        _id: u64,
        _mesh: &str,
        _point: [f32; 3],
        _section: usize,
    ) -> Option<[f64; 3]> {
        None
    }
    /// A line of text on the screen for `seconds`.
    fn message(&mut self, _text: &str, _seconds: f32) {}
    /// What the game is doing, as (key, value) pairs for `omsi.info()`: the map, the clock,
    /// the duty, the view... A game works it out once a frame, when first asked.
    fn info(&self) -> Vec<(&'static str, InfoValue)> {
        Vec::new()
    }
    /// One value of [`PluginIo::info`] (a game keeps the frame's table and reads it there).
    fn info_value(&self, key: &str) -> Option<InfoValue> {
        self.info()
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
    }
    /// A game action by its game-menu id (`refuel`, `shot`, ...), run after the frame.
    /// False when the game does not know it.
    fn command(&mut self, _what: &str) -> bool {
        false
    }
    /// The names of the player's bus's script variables and string variables.
    fn var_names(&self) -> (Vec<String>, Vec<String>) {
        (Vec::new(), Vec::new())
    }
    /// Keys pressed (true) and let go since the last frame, by winit's key name.
    fn keys(&self) -> Vec<(String, bool)> {
        Vec::new()
    }
    fn key_events(&self) -> Vec<KeyEvent> {
        let ctrl = self.key_held("ControlLeft") || self.key_held("ControlRight");
        let shift = self.key_held("ShiftLeft") || self.key_held("ShiftRight");
        let alt = self.key_held("AltLeft") || self.key_held("AltRight");
        self.keys()
            .into_iter()
            .map(|(key, down)| KeyEvent {
                key,
                down,
                ctrl,
                shift,
                alt,
            })
            .collect()
    }
    /// The other vehicles within `radius` m of the player's (`omsi.others`): the AI traffic
    /// and the other LAN players' buses.
    fn others(&self, _radius: f64) -> Vec<Other> {
        Vec::new()
    }
    /// A variable of one of [`PluginIo::others`] by its id.
    fn other_var(&mut self, _id: u64, _name: &str) -> Option<f32> {
        None
    }
    /// Writes a variable of one of [`PluginIo::others`] (an AI vehicle's; another player's
    /// bus takes its values from the network again).
    fn set_other_var(&mut self, _id: u64, _name: &str, _v: f32) -> bool {
        false
    }
    /// What happened in the game since the last plugin frame, each sent to the plugins as an
    /// event (`crash`, `pedestrian`, `stops_skipped`, `service`, `trip_done`, `jolt`,
    /// `ticket_sold`, ...): things a plugin could not see by looking, as they are over
    /// before it could look. Every plugin of the frame gets them all.
    fn events(&self) -> Vec<GameEvent> {
        Vec::new()
    }
    /// The same for events whose values are not plain numbers and texts.
    fn events_ex(&self) -> Vec<(&'static str, Vec<Value>)> {
        Vec::new()
    }

    // --- the player's bus ---------------------------------------------------------------
    /// The bus's velocity in the world, m/s (x east, y north, z up).
    fn bus_velocity(&self) -> Option<[f64; 3]> {
        None
    }
    /// Its acceleration in its own frame, m/s² without gravity: across (right +), along
    /// (forward +), up.
    fn bus_acceleration(&self) -> Option<[f64; 3]> {
        None
    }
    /// Heading, pitch (nose up +) and bank (right side down +), degrees.
    fn bus_orientation(&self) -> Option<[f64; 3]> {
        None
    }
    fn bus_mass(&self) -> Option<f64> {
        None
    }
    /// The bus's odometer and the kilometres driven this session.
    fn bus_km(&self) -> Option<(f64, f64)> {
        None
    }
    /// Each door leaf's position, front to back (0 shut, 1 open), as the scripts' `door_<n>`.
    fn bus_doors(&self) -> Vec<f32> {
        Vec::new()
    }
    /// Whether any door is open, by the passengers' flags where the bus has them.
    fn bus_doors_open(&self) -> Option<bool> {
        None
    }
    /// The doorways the door keys work (front to back).
    fn bus_door_count(&self) -> usize {
        0
    }
    /// Press and let go the key of doorway `n` (1..), or of all doors (0).
    fn bus_door_key(&mut self, _n: usize) -> bool {
        false
    }
    /// 0 off, 1 left, 2 right, 3 hazard lights.
    fn bus_indicator(&self) -> Option<u8> {
        None
    }
    fn bus_set_indicator(&mut self, _want: u8) -> bool {
        false
    }
    /// 0 off, 1 side lights, 2 dipped, 3 high beam.
    fn bus_headlights(&self) -> Option<u8> {
        None
    }
    /// The brightest passenger-room light, 0..1.
    fn bus_interior_light(&self) -> Option<f32> {
        None
    }
    fn bus_set_interior_light(&mut self, _on: bool) -> bool {
        false
    }
    /// The engine: running, its rpm where the bus shows one, and the electrics on.
    fn bus_engine(&self) -> Option<(bool, Option<f32>, bool)> {
        None
    }
    /// The automatic start-up (or shut-down) of the bus; what it says it does.
    fn bus_start_up(&mut self) -> Option<String> {
        None
    }
    /// The gear engaged (-1 reverse, 0 neutral), where the bus has one.
    fn bus_gear(&self) -> Option<f32> {
        None
    }
    /// Put a manual gearbox's lever in `gear` (-1 reverse, 0 neutral).
    fn bus_shift(&mut self, _gear: i32) -> bool {
        false
    }
    /// The dirt on the bus, 0..1.
    fn bus_dirt(&self) -> Option<f32> {
        None
    }
    /// Crashes of the bus, the energy of the last (J) and the minutes a repair would take.
    fn bus_damage(&mut self) -> Option<(u32, f32, Option<f32>)> {
        None
    }
    /// What the bus drives with: throttle, brake, clutch (0..1) and steering (-1..1, right +).
    fn bus_controls(&self) -> Option<[f32; 4]> {
        None
    }
    /// The speed the cruise control holds (km/h), while it is on.
    fn bus_cruise(&self) -> Option<f32> {
        None
    }
    /// Cruise control on at `kmh` (`None`: off); false where there is no bus, or `kmh` or the
    /// bus's speed is below 5 km/h.
    fn bus_set_cruise(&mut self, _kmh: Option<f32>) -> bool {
        false
    }
    /// Where the player's rail vehicle is on its track (None: not on rails).
    fn bus_track(&self) -> Option<TrackPos> {
        None
    }
    /// The front wheels' angle and the most they turn, degrees (right +).
    fn bus_steer(&self) -> Option<(f32, f32)> {
        None
    }
    /// A key action of the vehicle (`[vehicles]` of keyboard.cfg: `horn`,
    /// `parking_brake_toggle`, `kw_scheinwerfer_toggle`, ...), down or up.
    fn bus_action(&mut self, _name: &str, _down: bool) -> bool {
        false
    }
    /// Parts coupled behind the bus (an articulated bus's rear counts).
    fn bus_trailers(&self) -> Option<usize> {
        None
    }
    /// The destinations of the bus's depot file and the one shown (an index into them).
    fn bus_destinations(&self) -> (Vec<Terminus>, Option<i64>) {
        (Vec::new(), None)
    }
    fn bus_set_destination(&mut self, _index: usize) -> bool {
        false
    }
    /// Set the line (route) shown, as typed into the IBIS.
    fn bus_set_line(&mut self, _line: &str) -> bool {
        false
    }
    /// The fleet number and the `.bus` file (relative to the game folder).
    fn bus_ident(&self) -> Option<(String, String)> {
        None
    }
    /// Passengers aboard: all, seated, standing.
    fn bus_passengers(&self) -> Option<(usize, usize, usize)> {
        None
    }
    /// The tickets on sale and the one a passenger at the desk asks for.
    fn bus_tickets(&self) -> (Vec<Ticket>, Option<(String, f32)>) {
        (Vec::new(), None)
    }
    /// Tickets sold this session and the money taken.
    fn bus_sales(&self) -> Option<(u32, f64)> {
        None
    }
    fn bus_wheels(&self) -> Vec<Wheel> {
        Vec::new()
    }
    /// The names of the bus's script triggers.
    fn bus_triggers(&self) -> Vec<String> {
        Vec::new()
    }
    /// Play the bus's own sound of this trigger (an event name of its sound files).
    fn bus_sound(&mut self, _event: &str) -> bool {
        false
    }

    // --- traffic and people -------------------------------------------------------------
    fn traffic_list(&self) -> Vec<AiCar> {
        Vec::new()
    }
    /// Cars driving, timetable buses, cars asleep out of range, parked cars.
    fn traffic_counts(&self) -> Option<[usize; 4]> {
        None
    }
    /// How many cars the traffic keeps around the camera, and the share of cars that do not
    /// run to a timetable.
    fn traffic_density(&self) -> Option<(usize, f32)> {
        None
    }
    fn traffic_set_density(&mut self, _cars: Option<usize>, _share: Option<f32>) -> bool {
        false
    }
    fn traffic_remove(&mut self, _id: u64) -> bool {
        false
    }
    /// Put an extra AI bus on trip `trip` (from 1 in the tour's order) of `line`/`tour` at
    /// the trip's beginning, using the tour's vehicle from the ailists: its id, or why it
    /// could not be put on the road.
    fn traffic_spawn_on_trip(
        &mut self,
        _line: &str,
        _tour: &str,
        _trip: usize,
    ) -> Result<u64, String> {
        Err("AI traffic spawning unavailable".into())
    }
    /// Remove every car that does not run to a timetable; how many went.
    fn traffic_clear(&mut self) -> Option<usize> {
        None
    }
    /// The timetable buses on the road.
    fn traffic_buses(&self) -> Vec<AiBus> {
        Vec::new()
    }
    /// The traffic light the player's bus comes to within `reach` m.
    fn traffic_light_ahead(&self, _reach: f64) -> Option<Light> {
        None
    }
    /// The traffic light at the start of the lane the player's bus is on.
    fn traffic_light_entered(&self) -> Option<EnteredLight> {
        None
    }
    /// Walking, waiting at stops, riding a bus.
    fn people_counts(&self) -> Option<[usize; 3]> {
        None
    }
    fn people_list(&self) -> Vec<Person> {
        Vec::new()
    }
    /// The stops people wait at near the camera.
    fn people_stops(&self) -> Vec<PaxStop> {
        Vec::new()
    }
    /// The people setting (0..3, 1 the map's own).
    fn people_density(&self) -> Option<f32> {
        None
    }
    fn people_set_density(&mut self, _v: f32) -> bool {
        false
    }
    /// The passengers who decided about their ticket for the player's bus since the last
    /// frame (the `passenger_ticket` event, an `.opl`'s `AccessTicketRequest`). Their request
    /// at the cash desk waits for the end of this frame.
    fn ticket_asks(&self) -> Vec<TicketAsk> {
        Vec::new()
    }
    /// Change a passenger's ticket (`by`: the plugin's name); the reason when nothing was
    /// changed.
    fn people_set_ticket(
        &mut self,
        _id: u32,
        _change: &TicketChange,
        _by: &str,
    ) -> Result<(), String> {
        Err("the game has no passengers".into())
    }

    // --- duty and timetable -------------------------------------------------------------
    fn duty(&self) -> Option<Duty> {
        None
    }
    /// The trips of the duty, each with its stops.
    fn duty_trips(&self) -> Vec<Trip> {
        Vec::new()
    }
    /// Skip the next stop; its name.
    fn duty_skip_next(&mut self) -> Option<String> {
        None
    }
    /// Make stop `index` (from 0) of the trip the next one.
    fn duty_skip_to(&mut self, _index: usize) -> bool {
        false
    }
    /// Take a duty: a line, a tour, its trip (from 0 in departure order) and the stop to
    /// start at (from 0 among the stops it calls at).
    fn duty_start(
        &mut self,
        _line: &str,
        _tour: &str,
        _trip: usize,
        _stop: usize,
    ) -> Result<(), String> {
        Err("the game has no timetable".into())
    }
    fn duty_end(&mut self) -> bool {
        false
    }
    /// Plugin `owner` leaves the IBIS of the bus to the driver (`on` false) or gives it back
    /// (`on` true): the game types the duty's trips into it by itself (Shift+U, each new trip)
    /// only while no plugin leaves it to the driver. False without a bus.
    fn duty_set_auto_ibis(&mut self, _owner: u64, _on: bool) -> bool {
        false
    }
    /// Type the trip under way into the bus's IBIS now; false without a duty or a bus.
    fn duty_type_ibis(&mut self) -> bool {
        false
    }
    /// Close the stops of the duty called `stops` (and open the others), with the way round
    /// them (`via`, may be empty); false without a duty.
    fn duty_set_closed_stops(&mut self, _stops: &[String], _via: &str) -> bool {
        false
    }
    fn timetable_lines(&self) -> Vec<Line> {
        Vec::new()
    }
    /// The stops of a tour's trips, or of one trip (from 0 in departure order): (trip,
    /// station, name, departure).
    fn timetable_stops(
        &self,
        _line: &str,
        _tour: &str,
        _trip: Option<usize>,
    ) -> Vec<(usize, usize, String, f64)> {
        Vec::new()
    }
    /// The timetable's stops: (map object id, name).
    fn timetable_stop_names(&self) -> Vec<(i64, String)> {
        Vec::new()
    }

    // --- the map ------------------------------------------------------------------------
    fn map_info(&self) -> Option<MapInfo> {
        None
    }
    fn map_tiles(&self) -> Vec<Tile> {
        Vec::new()
    }
    /// The tile of a map point and the metres in it (the map's own tile size and, on a
    /// `[worldcoordinates]` map, its scale).
    fn map_tile_at(&self, _x: f64, _y: f64) -> Option<((i32, i32), (f64, f64))> {
        None
    }
    /// The map point of a place in a tile.
    fn map_from_tile(&self, _tx: i32, _ty: i32, _lx: f64, _ly: f64) -> Option<(f64, f64)> {
        None
    }
    /// The bus stops of the tiles loaded.
    fn map_stops(&self) -> Vec<MapStop> {
        Vec::new()
    }
    /// A map object's place by its id: x, y, z, heading.
    fn map_object(&self, _id: i64) -> Option<[f64; 4]> {
        None
    }
    /// The objects within `r` m of x, y: (id, [x, y, z, heading]).
    fn map_objects_near(&self, _x: f64, _y: f64, _r: f64) -> Vec<(i64, [f64; 4])> {
        Vec::new()
    }
    /// The ground at x, y: the road or the terrain, and the terrain alone (loaded tiles).
    fn map_ground(&self, _x: f64, _y: f64) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn map_entrypoints(&self) -> Vec<Entry> {
        Vec::new()
    }
    /// Move the player's bus (z 0: onto the highest ground there).
    fn map_teleport(&mut self, _at: [f64; 3], _heading: f64) -> bool {
        false
    }
    fn map_teleport_entry(&mut self, _index: usize) -> bool {
        false
    }
    /// Put the bus on the street nearest to x, y, along it.
    fn map_place_on_road(&mut self, _x: f64, _y: f64) -> bool {
        false
    }
    /// The traffic lane nearest to x, y.
    fn map_lane(&self, _x: f64, _y: f64) -> Option<Lane> {
        None
    }

    // ---- scenery objects driven by `[lua_script]` (`object.*`)
    /// Whether object `id` is driven by the plugin of that name.
    fn object_owned_by(&self, _id: i64, _plugin: &str) -> bool {
        false
    }
    /// The objects the plugin drives that are loaded now.
    fn object_list(&self, _plugin: &str) -> Vec<i64> {
        Vec::new()
    }
    fn object_info(&self, _id: i64) -> Option<ObjectInfo> {
        None
    }
    fn object_var(&mut self, _id: i64, _name: &str) -> Option<f32> {
        None
    }
    fn object_set_var(&mut self, _id: i64, _name: &str, _v: f32) -> bool {
        false
    }
    fn object_str(&mut self, _id: i64, _name: &str) -> Option<String> {
        None
    }
    fn object_set_str(&mut self, _id: i64, _name: &str, _v: &str) -> bool {
        false
    }
    fn object_trigger(&mut self, _id: i64, _name: &str) -> bool {
        false
    }
    /// The mesh files of an object, in order.
    fn object_meshes(&self, _id: i64) -> Vec<String> {
        Vec::new()
    }
    /// Put a transform on a mesh (`None` takes it off); false for an unknown object or mesh.
    fn object_set_mesh(&mut self, _id: i64, _mesh: &str, _t: Option<MeshTransform>) -> bool {
        false
    }
    /// Show or hide a mesh whatever the model says (`None`: as the model says).
    fn object_set_visible(&mut self, _id: i64, _mesh: &str, _v: Option<bool>) -> bool {
        false
    }

    // ---- the game's insides: every object, the bus's geometry (`scene.*`, `bus.mesh_*`)
    /// The scenery objects within `r` m of x, y, with their files where the game knows them.
    fn scene_objects(&self, x: f64, y: f64, r: f64) -> Vec<SceneObject> {
        self.map_objects_near(x, y, r)
            .into_iter()
            .map(|(id, p)| SceneObject {
                id,
                file: None,
                pos: [p[0], p[1], p[2]],
                heading: p[3],
                scripted: false,
            })
            .collect()
    }
    /// The player's bus's meshes, in the order of its model.
    fn bus_meshes(&self) -> Vec<BusMesh> {
        Vec::new()
    }
    /// The geometry of mesh `index` of the player's bus as drawn (its own frame, metres).
    fn bus_mesh_get(&self, _index: usize) -> Option<MeshGeometry> {
        None
    }
    /// The size of the player's bus or of a section behind it, and its driver's eye.
    fn bus_body(&self, _section: usize) -> Option<BusBody> {
        None
    }
    /// What a ray first meets of the player's bus.
    fn bus_raycast(&mut self, _ray: BusRay) -> Option<BusHit> {
        None
    }
    /// Draw mesh `index` of the player's bus with this geometry instead (a copy of the bus's
    /// own: other buses of the type keep theirs). Collision dents go on from it.
    fn bus_mesh_set(&mut self, _index: usize, _g: MeshGeometry) -> Result<(), String> {
        Err("this game cannot change a bus's meshes".into())
    }
    /// Mesh `index` as the model has it again.
    fn bus_mesh_reset(&mut self, _index: usize) -> bool {
        false
    }

    // ---- the bus's motion, service and controls (`bus.set_velocity`, `bus.service`, ...)
    /// The bus's body moves at `velocity` (map frame, m/s; `add`: on top of how it moves)
    /// and turns at `spin` (its own frame: pitch, roll, yaw rates, rad/s), from this step on.
    fn bus_set_motion(
        &mut self,
        _velocity: Option<[f64; 3]>,
        _add: bool,
        _spin: Option<[f64; 3]>,
    ) -> bool {
        false
    }
    /// A workshop service at once: `refuel`, `wash` or `repair`; what the script reports
    /// afterwards (the tank's content, the dirt left), or None when the bus has no such.
    fn bus_service(&mut self, _what: &str) -> Option<f64> {
        None
    }
    fn bus_set_dirt(&mut self, _dirt: f32) -> bool {
        false
    }
    /// Pedals and steering held at these values (None: the driver's) for `seconds`.
    fn bus_hold_controls(&mut self, _c: HeldControls) -> bool {
        false
    }
    /// The player drives another bus (a vehicle file under the game folder), with that paint.
    fn bus_change(&mut self, _file: &str, _paint: Option<&str>) -> Result<(), String> {
        Err("this game cannot change the bus".into())
    }
    /// Puts scenery object `id` (any object a tile places) at `pos` turned to `heading`
    /// (degrees), hides or shows it, or (`reset`) back as the map has it; on this game only,
    /// until the tile is unloaded and loaded again with the edit kept for this run.
    fn object_edit(
        &mut self,
        _id: i64,
        _pos: Option<[f64; 3]>,
        _heading: Option<f64>,
        _hidden: Option<bool>,
        _reset: bool,
    ) -> bool {
        false
    }
    /// Where a ray from `from` along `dir` first meets the ground (loaded tiles), within
    /// `max` metres.
    fn scene_raycast(&self, _from: [f64; 3], _dir: [f64; 3], _max: f64) -> Option<[f64; 3]> {
        None
    }
    /// How far the first solid thing is in a strip `[width, height]` towards `heading` (degrees).
    fn scene_clearance(
        &self,
        _from: [f64; 3],
        _heading: f64,
        _reach: f64,
        _strip: [f64; 2],
    ) -> Option<f64> {
        None
    }
    /// A person appears at `pos` facing `heading`, and walks to `to` if given (then stands);
    /// its id (as `people.list` gives them).
    fn people_spawn(
        &mut self,
        _pos: [f64; 3],
        _heading: f64,
        _to: Option<[f64; 3]>,
    ) -> Option<i64> {
        None
    }
    /// An AI car on the street lane nearest `pos`, of a traffic type whose file names `model`
    /// (any without), at about `speed` km/h; its id (as `traffic.list` gives them).
    fn traffic_spawn(
        &mut self,
        _pos: [f64; 3],
        _model: Option<&str>,
        _speed: Option<f32>,
    ) -> Option<u64> {
        None
    }
    /// The vehicles installed: (file under the game folder, name).
    fn vehicle_files(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    // --- time and weather ---------------------------------------------------------------
    fn clock(&self) -> Option<Clock> {
        None
    }
    fn set_time(&mut self, _seconds: f64) -> bool {
        false
    }
    fn set_date(&mut self, _y: i32, _m: u32, _d: u32) -> bool {
        false
    }
    fn time_speed(&self) -> Option<f64> {
        None
    }
    fn set_time_speed(&mut self, _x: f64) -> bool {
        false
    }
    fn paused(&self) -> bool {
        false
    }
    fn set_paused(&mut self, _on: bool) -> bool {
        false
    }
    /// The season's texture folder (none: the base textures) and whether snow lies.
    fn season(&self) -> Option<(Option<String>, bool)> {
        None
    }
    fn weather(&self) -> Option<Weather> {
        None
    }
    fn set_weather(&mut self, _w: &WeatherChange) -> Result<(), String> {
        Err("the game has no weather".into())
    }
    /// The weather files installed: (file, name).
    fn weather_presets(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Change to a weather file (None: the map's own) over `seconds`.
    fn set_weather_preset(&mut self, _file: Option<&str>, _seconds: f32) -> Result<(), String> {
        Err("the game has no weather".into())
    }

    // --- camera and input ---------------------------------------------------------------
    fn camera(&self) -> Option<Camera> {
        None
    }
    /// Switch the view: driver, pax, outside, free, map, ego, or a `view_*` action.
    fn set_view(&mut self, _name: &str) -> bool {
        false
    }
    /// Place the free camera (the view becomes `free`).
    fn set_free_camera(&mut self, _at: [f64; 3], _yaw: f32, _pitch: f32) -> bool {
        false
    }
    /// The zoom of the current view (its field of view times this).
    fn set_zoom(&mut self, _k: f32) -> bool {
        false
    }
    /// Turn the head (driver, passenger view) or the outside camera: yaw, pitch degrees.
    fn set_look(&mut self, _yaw: f32, _pitch: f32) -> bool {
        false
    }
    /// Whether a key is held now (winit's name: `KeyW`, `ShiftLeft`).
    fn key_held(&self, _name: &str) -> bool {
        false
    }
    fn keys_held(&self) -> Vec<String> {
        Vec::new()
    }
    fn mouse(&self) -> Option<Mouse> {
        None
    }
    fn controllers(&self) -> Vec<Controller> {
        Vec::new()
    }
    /// Key bindings: (action, key) of the game's (`vehicle` false) or the vehicles' keys.
    fn bindings(&self, _vehicle: bool) -> Vec<(String, String)> {
        Vec::new()
    }

    // --- sound --------------------------------------------------------------------------
    /// Play a WAV file; its voice id.
    fn sound_play(&mut self, _file: &Path, _s: &Sound) -> Option<u64> {
        None
    }
    fn sound_set(&mut self, _id: u64, _s: &Sound) -> bool {
        false
    }
    fn sound_stop(&mut self, _id: u64) {}
    fn sound_playing(&self, _id: u64) -> bool {
        false
    }
    /// The game's volume setting, 0..1.
    fn volume(&self) -> Option<f32> {
        None
    }

    // --- the game -----------------------------------------------------------------------
    /// The settings a plugin may read: graphics, language, interface size, units...
    fn settings(&self) -> Vec<(&'static str, InfoValue)> {
        Vec::new()
    }
    /// This session's counts as the personnel file has them.
    fn stats(&self) -> Vec<(&'static str, InfoValue)> {
        Vec::new()
    }
    /// Take a screenshot (the next frame); the file it goes to.
    fn screenshot(&mut self) -> Option<String> {
        None
    }
    /// A notification card of the game: kind 0 info, 1 warning, 2 alert.
    fn notify(&mut self, _text: &str, _kind: u8, _seconds: f32) -> bool {
        false
    }
    /// A game action of keyboard.cfg's `[game]` (`sim_pause`, `view_set_map`, ...).
    fn game_action(&mut self, _name: &str) -> bool {
        false
    }
    fn fps(&self) -> Option<f32> {
        None
    }
    fn menu_open(&self) -> bool {
        false
    }

    // --- LAN ----------------------------------------------------------------------------
    /// This game in a LAN session: (host, own id, own name).
    fn lan(&self) -> Option<(bool, u32, String)> {
        None
    }
    /// The host's name and world as announced on joining, with the live session clock in
    /// [`LanSessionInfo::time`], or None outside a connected LAN session.
    fn lan_session(&self) -> Option<LanSessionInfo> {
        None
    }
    fn lan_players(&self) -> Vec<LanPlayer> {
        Vec::new()
    }
    /// Send a plugin's message to player `to` (the same plugin there gets it).
    fn lan_send(&mut self, _plugin: &str, _to: u32, _text: &str) -> Result<(), String> {
        Err("no LAN session".into())
    }
    /// A line in the session's chat.
    fn lan_chat(&mut self, _text: &str) -> Result<(), String> {
        Err("no LAN session".into())
    }
}

/// One of [`PluginIo::events`]: an event of that name, called with these values.
#[derive(Debug, Clone, PartialEq)]
pub struct GameEvent {
    pub name: &'static str,
    pub args: Vec<InfoValue>,
}

/// One of [`PluginIo::others`].
#[derive(Debug, Clone, PartialEq)]
pub struct Other {
    /// Stable while the vehicle is there: AI cars by their id, LAN players by theirs.
    pub id: u64,
    /// "ai" or "player".
    pub kind: &'static str,
    /// Manufacturer and type, as `omsi.vehicle()` gives the player's.
    pub name: String,
    /// x, y, z and heading in degrees, as `omsi.position()`.
    pub pos: [f64; 4],
}

/// A value of [`PluginIo::info`] or of an event.
#[derive(Debug, Clone, PartialEq)]
pub enum InfoValue {
    Num(f64),
    Text(String),
    Bool(bool),
    Nil,
}

/// A destination of the bus's depot file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Terminus {
    pub code: i64,
    /// What the display shows.
    pub name: String,
    /// The bus lets everybody out there (no destination of its own).
    pub all_exit: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ticket {
    pub name: String,
    pub price: f32,
    pub day_ticket: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wheel {
    pub axle: usize,
    /// 0 left, 1 right.
    pub side: usize,
    pub rpm: f32,
    pub radius: f32,
    pub suspension: f32,
    pub driven: bool,
}

/// An AI vehicle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiCar {
    pub id: u64,
    /// "car", "taxi", "bus", "truck", "timetable_bus", "tram", "bicycle", "plane".
    pub kind: &'static str,
    pub name: String,
    pub pos: [f64; 4],
    pub speed_kmh: f64,
    pub max_speed_kmh: f64,
    /// Why it waits or slows: "lead", "light", "yield", "people", ... ("" driving freely).
    pub why: &'static str,
    /// Seconds it has stood still.
    pub standing: f32,
    pub braking: bool,
    /// 0 none, 1 left, 2 right.
    pub blinker: u8,
    /// The line of a timetable bus.
    pub line: Option<String>,
    /// Its `[boundingbox]`: width, length, height and the box centre's offset from the
    /// vehicle's origin (x right, y forward, z up), in metres, as the .bus/.ovh gives it, or
    /// the collision code's default when it gives none.
    pub bounding_box: [f32; 6],
    /// The box comes from the default, not the vehicle's file.
    pub box_default: bool,
    /// The heading the box's axes follow (the body's; the path's `heading` + 180 for a
    /// vehicle driven backwards along its file's axis).
    pub box_heading: f64,
}

/// Where a rail vehicle is on its track, along the track rather than in x and y (#3969).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackPos {
    /// An index into the map's lanes.
    pub lane: usize,
    pub s: f32,
    pub lane_length: f32,
    pub forward: bool,
    /// Net metres along the tracks since it was put on them: backing up takes them off,
    /// below zero too.
    pub travelled: f64,
}

/// A timetable bus on the road.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiBus {
    pub id: u64,
    pub line: String,
    pub tour: String,
    pub trip: String,
    pub terminus: String,
    pub departure: f64,
    pub next_stop_id: Option<i64>,
    pub at_stop: bool,
    pub trip_done: bool,
    pub delay: f64,
    pub x: f64,
    pub y: f64,
    pub number: String,
}

/// A traffic light ahead.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Light {
    /// "red", "red_yellow", "green", "green_yellow", "yellow", "dark".
    pub aspect: &'static str,
    /// Seconds to its next change.
    pub change_in: f32,
    /// Metres from the bus to it.
    pub distance: f64,
}

/// The lane the bus is on, where a traffic light stands at its start.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EnteredLight {
    pub lane: usize,
    pub red: bool,
    /// Far enough along the lane to tell it from the others that start at the same line.
    pub clear: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Person {
    pub id: u32,
    pub pos: [f64; 3],
    /// "strolling", "idle", "standing", "waiting", "to_bus", "boarding", "riding", "seated",
    /// "leaving", "to_stop".
    pub state: &'static str,
    /// In the player's bus.
    pub aboard: bool,
    /// In a bus of the AI.
    pub in_ai_bus: Option<u64>,
    pub stop: Option<i64>,
    pub destination: Option<String>,
    /// The name of the ticket they ask (or asked) for at the cash desk.
    pub ticket: Option<String>,
    /// 0 none, 1..3 how bad the ride was (3: they leave).
    pub complaint: u8,
    /// Age in years (the `.hum`'s `[age]`, else 40).
    pub age: f32,
    /// The figure's `.hum` file name and its voice folder (`[voice]`).
    pub model: String,
    pub voice: String,
    /// The name of the stop they wait at or boarded at (the timetable's).
    pub stop_name: Option<String>,
    /// A passenger's ticket: none for a pedestrian.
    pub pax_ticket: Option<PaxTicket>,
    /// A plugin's own text kept with the person (`people.set_ticket`'s `tag`).
    pub tag: Option<String>,
}

/// What a passenger does about a ticket.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TicketKind {
    /// Nothing (a pass, or no ticket at all).
    #[default]
    None,
    /// Validates one at a validator.
    Stamp,
    /// Buys one at the cash desk.
    Buy,
}

impl TicketKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TicketKind::None => "none",
            TicketKind::Stamp => "stamp",
            TicketKind::Buy => "buy",
        }
    }

    pub fn parse(s: &str) -> Option<TicketKind> {
        [TicketKind::None, TicketKind::Stamp, TicketKind::Buy]
            .into_iter()
            .find(|k| k.as_str().eq_ignore_ascii_case(s.trim()))
    }

    /// `AccessTicketRequest`'s `kind`: 0 nothing, 1 stamp, 2 buy.
    pub fn code(self) -> i32 {
        self as i32
    }

    pub fn from_code(c: i32) -> Option<TicketKind> {
        [TicketKind::None, TicketKind::Stamp, TicketKind::Buy]
            .get(usize::try_from(c).ok()?)
            .copied()
    }
}

/// A passenger's ticket now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaxTicket {
    pub kind: TicketKind,
    /// The ticket of the pack (from 1; 0: none) and the name and price asked for.
    pub index: u8,
    pub name: String,
    pub price: f32,
    /// The voice line a plugin chose for the request (none: `Ticket_<n>_<k>`).
    pub voice: Option<String>,
    /// The plugin that changed the ticket, if one did.
    pub by: Option<String>,
    /// Asked for at the desk already: it cannot be changed any more.
    pub asked: bool,
}

/// A passenger boarding the player's bus, as they decided about their ticket (see
/// [`PluginIo::ticket_asks`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TicketAsk {
    pub person: u32,
    pub age: f32,
    pub kind: TicketKind,
    /// The ticket of the pack (from 1; 0: none fits their age), its name and price.
    pub ticket: u8,
    pub name: String,
    pub price: f32,
    /// The stop they board at: its map object id and its timetable name.
    pub stop: Option<i64>,
    pub stop_name: Option<String>,
    /// The stop they ride to (the timetable's name).
    pub destination: Option<String>,
    /// Where the two are in the duty's trip (from 0), where it has them.
    pub stop_index: Option<usize>,
    pub destination_index: Option<usize>,
}

/// A plugin's change of a passenger's ticket: `None` leaves that part as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TicketChange {
    /// Only before they are in the bus.
    pub kind: Option<TicketKind>,
    /// Another ticket of the pack (from 1; 0: none): its name and price come with it.
    pub ticket: Option<u8>,
    pub name: Option<String>,
    pub price: Option<f32>,
    /// A voice line of the passenger's voice folder said instead of `Ticket_<n>_<k>`.
    pub voice: Option<String>,
    /// A text of the plugin's own kept with the person (empty: none).
    pub tag: Option<String>,
    /// The amount of money the passenger pays (the plugin may change it, or leave it as the ticket's price).
    pub payment: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaxStop {
    pub id: i64,
    pub name: String,
    pub pos: [f64; 3],
    pub waiting: usize,
}

/// A stop of a trip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stop {
    pub id: i64,
    pub name: String,
    /// Seconds since midnight.
    pub arr: f64,
    pub dep: f64,
    pub pos: Option<[f64; 3]>,
    /// False: the bus passes it without stopping.
    pub stops: bool,
    /// Closed today ([`PluginIo::duty_set_closed_stops`]): the bus does not call there.
    pub closed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trip {
    pub name: String,
    pub line: String,
    pub terminus: String,
    pub departure: f64,
    pub end: f64,
    pub stops: Vec<Stop>,
}

/// The player's duty now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Duty {
    pub line: String,
    pub tour: String,
    /// The trip in the duty (from 0) and how many it has.
    pub trip: usize,
    pub trips: usize,
    /// The next stop's index in the trip (from 0).
    pub next: usize,
    pub at_stop: bool,
    pub trip_done: bool,
    /// Seconds late (early negative).
    pub delay: f64,
    /// The trip now.
    pub current: Trip,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub name: String,
    /// The player may drive it.
    pub user_allowed: bool,
    pub tours: Vec<Tour>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tour {
    pub number: String,
    /// It runs today.
    pub today: bool,
    pub trips: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapInfo {
    pub name: String,
    pub friendly_name: String,
    pub path: String,
    pub left_hand_traffic: bool,
    pub tile_size: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub file: String,
    pub loaded: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapStop {
    pub id: i64,
    pub name: String,
    pub pos: [f64; 4],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub index: usize,
    pub name: String,
    pub pos: Option<[f64; 4]>,
}

/// A placed scenery object a Lua script drives (`object.info`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectInfo {
    pub id: i64,
    /// Its type: the `.sco` file's name without the extension.
    pub kind: String,
    pub pos: [f64; 3],
    /// Compass degrees, north 0 and east 90.
    pub heading: f32,
    /// The camera is within the scripts' range: its frames run.
    pub active: bool,
    /// Metres to the listener.
    pub distance: f64,
}

/// What a script puts on one mesh of an object: a move, a turn and a scale in the mesh's own
/// frame (x right, y forward, z up, metres and degrees), about `pivot`.
/// Pedals and steering a plugin holds (`bus.hold_controls`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HeldControls {
    pub throttle: Option<f32>,
    pub brake: Option<f32>,
    pub clutch: Option<f32>,
    pub steering: Option<f32>,
    /// How long, game seconds (0: let go now).
    pub seconds: f32,
}

/// A scenery object placed on the map (`scene.objects`).
#[derive(Debug, Clone, PartialEq)]
pub struct SceneObject {
    pub id: i64,
    /// Its `.sco` file under the game folder, where known.
    pub file: Option<String>,
    pub pos: [f64; 3],
    pub heading: f64,
    /// It has a script or animation the game runs (its `object.var` and friends work).
    pub scripted: bool,
}

/// One mesh of the player's bus (`bus.meshes`).
#[derive(Debug, Clone, PartialEq)]
pub struct BusMesh {
    pub index: usize,
    /// Its `.o3d` file.
    pub file: String,
    pub vertices: usize,
    pub triangles: usize,
    /// A plugin changed its geometry.
    pub changed: bool,
    /// Drawn now for who is inside the bus.
    pub inside: bool,
    /// A switch, a lever, a page to press.
    pub clickable: bool,
    /// Shows one of the bus's mirrors or cameras.
    pub mirror: bool,
}

/// `bus.body`: a section's collision box in its model's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusBody {
    pub size: [f32; 3],
    pub middle: [f32; 3],
    /// Coupled back to front.
    pub turned: bool,
    pub eye: Option<[f32; 3]>,
}

/// A ray of `bus.raycast`, in the section's model frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusRay {
    pub from: [f32; 3],
    pub dir: [f32; 3],
    pub max: f32,
    pub section: usize,
    pub inside: bool,
    pub glass: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusHit {
    pub distance: f32,
    pub mesh: usize,
    pub normal: [f32; 3],
}

/// A mesh's geometry: positions, normals and texture coordinates per vertex, three indices
/// per triangle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeshGeometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshTransform {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: [f32; 3],
    pub pivot: [f32; 3],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lane {
    pub index: usize,
    pub distance: f64,
    pub speed_limit_kmh: f32,
    pub name: String,
    pub has_light: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Clock {
    /// Seconds since midnight.
    pub time: f64,
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub day_of_year: i32,
    /// 0 Monday .. 6 Sunday.
    pub weekday: i32,
    /// Seconds played (never wraps).
    pub run_time: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Weather {
    pub name: String,
    pub visibility_m: f32,
    pub wind_dir: f32,
    pub wind_ms: f32,
    pub temperature: f32,
    /// g/m³ and per cent.
    pub humidity_abs: f32,
    pub humidity_rel: f32,
    pub pressure: f32,
    pub clouds: String,
    pub cloud_base_m: f32,
    /// 0 none, 1 rain, 2 snow; 0..1.
    pub precip_kind: i32,
    pub precip_rate: f32,
    pub snow_cover: bool,
    pub snow_on_road: bool,
    /// How wet the roads are, 0..1.
    pub wetness: f32,
    /// A change of weather is coming in.
    pub changing: bool,
    /// The weather follows a real station (METAR): it cannot be set.
    pub locked: bool,
}

/// What `weather.set` changes (none: left as it is).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WeatherChange {
    pub visibility_m: Option<f32>,
    pub wind_dir: Option<f32>,
    pub wind_ms: Option<f32>,
    pub temperature: Option<f32>,
    pub pressure: Option<f32>,
    pub clouds: Option<String>,
    pub cloud_base_m: Option<f32>,
    pub precip_kind: Option<i32>,
    pub precip_rate: Option<f32>,
    pub snow_cover: Option<bool>,
    pub snow_on_road: Option<bool>,
    pub wetness: Option<f32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Camera {
    pub view: String,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// Vertical field of view, degrees.
    pub fov: f32,
    pub in_cab: bool,
    pub zoom: f32,
    /// The head turned (driver, passenger) or the outside camera swung: yaw, pitch.
    pub look: (f32, f32),
    /// The picture's size in pixels.
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mouse {
    /// Pixels of the window.
    pub x: f32,
    pub y: f32,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Controller {
    pub name: String,
    pub gamepad: bool,
    /// Each axis, -1..1 or 0..1 as the device gives it.
    pub axes: Vec<f32>,
    pub buttons: usize,
}

/// How a plugin's sound plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub volume: f32,
    pub pitch: f32,
    pub looping: bool,
    /// None: everywhere alike (2D).
    pub at: Option<[f64; 3]>,
    /// It moves with the player's bus (`at` then is the bus's place).
    pub on_bus: bool,
    /// Metres it is heard at full volume.
    pub range: f32,
}

impl Default for Sound {
    fn default() -> Sound {
        Sound {
            volume: 1.0,
            pitch: 1.0,
            looping: false,
            at: None,
            on_bus: false,
            range: 5.0,
        }
    }
}

/// The host's name and world as it announced them to this player on joining, for
/// [`PluginIo::lan_session`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LanSessionInfo {
    pub host: String,
    /// Map file relative to the game root.
    pub map: String,
    /// `YYYY-MM-DD` from the host's announcement.
    pub date: String,
    /// Seconds since midnight on the live session clock, the same on host and clients.
    pub time: f64,
    /// Weather file, empty for the map's default.
    pub weather: String,
    /// `spring`, `summer`, `autumn`, `winter`, or a phase such as `autumn-late`.
    pub season: String,
}

impl LanSessionInfo {
    /// Keep what a plugin reads short, single-line and finite: the words come from a
    /// network packet, not from the plugin's own files.
    pub fn new(
        host: &str,
        map: &str,
        date: &str,
        time: f64,
        weather: &str,
        season: &str,
    ) -> LanSessionInfo {
        fn text(s: &str, max: usize) -> String {
            s.chars()
                .map(|c| if c == '|' || c.is_control() { ' ' } else { c })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(max)
                .collect()
        }
        LanSessionInfo {
            host: text(host, 80),
            map: text(map, 260),
            date: text(date, 10),
            time: if time.is_finite() {
                time.rem_euclid(86_400.0)
            } else {
                0.0
            },
            weather: text(weather, 260),
            season: text(season, 16),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LanPlayer {
    pub id: u32,
    pub name: String,
    pub host: bool,
    /// The `.bus` file (empty: no vehicle).
    pub bus: String,
    pub line: String,
    pub tour: String,
    pub pos: [f64; 4],
    pub speed_kmh: f32,
    pub on_foot: bool,
    pub passengers: u32,
}
