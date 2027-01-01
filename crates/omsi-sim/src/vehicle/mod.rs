//! A road vehicle: its type (definition + compiled scripts + model) and instances.

use crate::anim::{MeshAnimator, pivot_from_mesh};
use crate::host::VehicleHost;
use crate::particles::ParticleSet;
use crate::physics::{Controls, VehiclePhysics};
use anyhow::{Context, Result};
use glam::{DVec3, Mat4, Quat, Vec3, Vec4};
use hashbrown::HashMap;
use omsi_geometry::{MeshData, mesh_from_o3d};
use omsi_model::{MaterialDef, Model};
use omsi_script::{CompileInput, Op, Program, State, Vm, compile};
use omsi_vehicle::Vehicle;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod battery;
pub use battery::{Battery, Charge, Used};
mod coupled;
mod damage;
mod engine_vars;
mod hits;
mod pax_vars;
use engine_vars::Ev;
pub use pax_vars::PaxVars;
mod reload;
pub use damage::{
    BodyMark, BrokenGlass, DamageState, DynamicImpact, VehicleDent, VehicleScratch, VehicleScuff,
    realistic_damage, set_engine_damage, set_lamp_damage, set_realistic_damage,
    set_steering_damage,
};
mod cab_wheel;
pub use cab_wheel::{CAB_WHEEL_MIN_FACTOR, cab_wheel_scale, is_cab_wheel_anim};
mod cabs;
pub use cabs::{cabin_of, part_cab_seat};
mod car_run;
mod car_state;
mod contact;
mod coupling;
pub mod crash_box;
mod device;
use device::Joined;
pub use device::{Fitting, Place};
mod drive;
mod emission;
mod glazed_box;
pub mod road_dirt;
pub use road_dirt::{DirtWeather, RoadDirt};
pub mod wiper_blades;
pub use wiper_blades::WiperSweep;
mod instance;
mod light_emitters;
mod load;
mod looks;
mod panto;
mod part_hits;
mod part_place;
mod peers;
pub use peers::{Blow, Peers, crash_energy, crash_toll, peer_box};
mod pose;
mod program_ids;
mod props;
mod radio;
mod rail;
mod rear_body;
pub mod start_state;
mod stock_ramp;
mod stop_button;
mod sway;
mod track_feel;
mod trailer;
mod trolley;
mod types;
mod update;
mod vars;
mod visuals;
pub(crate) mod weather;

pub use car_run::CarRun;
pub use contact::*;
pub use coupled::load_coupled_types;
pub use coupling::*;
#[cfg(test)]
use drive::*;
pub use looks::Looks;
pub use panto::{Catenary, PantoGear};
pub use pose::*;
pub use program_ids::ScriptedCabinAir;
pub use props::*;
pub use rail::RailEnv;
pub use stop_button::is_stop_button;
pub use sway::SwayRole;
pub use track_feel::BogieGround;
pub use trailer::*;
pub use trolley::{ROPE_RATE, TrolleyGear};
pub use types::*;
pub(crate) use update::NO_FACE_BELOW;
use update::*;
pub use weather::*;

#[cfg(test)]
mod tests;

/// Entries and exits of a vehicle with variables of their own (`PAX_Entry<n>_Open` …
/// `PAX_Exit<n>_Req`): Omsi.exe's eight, and eight more for buses with more doors than
/// that (#719). A cabin's entries and exits past the eighth that the scripts give no
/// variables of their own open with the eighth, as in Omsi.exe, and ask through the eighth's
/// `_Req` (openOMSI's choice: Omsi.exe's request arrays have eight slots and lose them).
pub const PAX_DOORS: usize = 16;

/// Motion state handed to `VehicleInstance::update_ai`.
#[derive(Debug, Clone, Copy, Default)]
pub struct AiFrame {
    /// m/s
    pub speed: f32,
    /// Distance travelled so far (m), drives the wheel rotation.
    pub odometer: f32,
    /// Front wheel angle of the bicycle model through the `[rot_pnt_long]` line (deg,
    /// positive = right); each wheel's own angle follows from it.
    pub steer_deg: f32,
    /// 0 none, 1 left, 2 right, 3 both (hazard warning).
    pub blinker: i32,
    pub brake: bool,
    pub lights: bool,
    /// `AI_Light` 2, which the scripts take for the high beam.
    pub high_beam: bool,
    /// `AI_Scheduled_AtStation` as OMSI hands it to the script: 1 = standing at a stop, open
    /// the doors; -1 = time to go, close them (the script answers with 0 once they are
    /// shut); 0 = not at a stop (a script still closing its doors is told -1 until it
    /// answers, see `VehicleInstance::station_released`).
    pub at_station: i32,
    /// `AI_Scheduled_AtStation_Side`: which side's doors a bus standing at its stop opens -
    /// 0 = the side the map lays its road on, 1 = the other, 2 = both. AiList vehicles whose
    /// model has doors on both sides read it (Urumqi61's `[AI]YoungMan*`: the BRT platforms
    /// lie left, the ordinary stops right) and a script without the variable opens the right
    /// side, which is OMSI's default too. 0 when the vehicle is not at a stop.
    pub at_station_side: f32,
    /// `TrafficPriorityWarningNeeded`: a vehicle with right of way (`TrafficPriority`) has
    /// something in its way that is to be warned - the stock ambulance's script sounds its
    /// siren for the next 30 m on it.
    pub priority_warning: bool,
    /// `AI_Engine` -1: a timetable bus standing at a stop for its departure with time to
    /// spare switches its engine off (the stock AI scripts: engine off, parking brake on),
    /// and on again 20 s before it leaves (Omsi.exe 0x7d9128).
    pub engine_off: bool,
}

pub struct VehicleInstance {
    /// Latest electronic destination selection waiting for the current animation.
    pub(crate) pending_destination: Option<crate::timetable_run::PendingDestination>,
    /// `A_Trans_*` taken over OMSI's frames (see [`OmsiFrames`]).
    a_trans: OmsiFrames,
    pub ty: Arc<VehicleType>,
    pub state: State,
    pub vm: Vm,
    pub host: VehicleHost,
    /// World position of the vehicle origin and heading (degrees, clockwise from north).
    pub position: DVec3,
    pub heading: f64,
    pub pitch: f32,
    /// The driver's seat's travel and speed, and the body's turning last frame (see
    /// `update_driver_seat`).
    seat: (f32, f32, Vec3),
    pub bank: f32,
    pub animators: Vec<MeshAnimator>,
    pub(super) anim_parent_order: Vec<(usize, usize)>,
    /// Indices of meshes with animations or a parent link (static meshes keep `Mat4::IDENTITY`).
    animated_indices: Vec<usize>,
    /// The cab wheel's rotation lock to lock the steering wheel's animations are scaled to
    /// (degrees; 0 = the model's own, see `set_cab_wheel_rotation`).
    cab_wheel_rotation: u32,
    cab_wheel: crate::anim::CabWheel,
    /// The cab's steering wheel turned this far on top of the steering (degrees), shown
    /// only: the road's and the scripts' shaking for a player without a force feedback
    /// wheel (#3555, set by the game every frame).
    pub cab_wheel_shake: f32,
    /// Current mesh-space transforms, parallel to `ty.meshes`.
    pub mesh_transforms: Vec<Mat4>,
    pub mesh_props: Vec<MeshProps>,
    pub physics: VehiclePhysics,
    /// `[texttexture]` states, parallel to `ty.model.text_textures`.
    pub text_textures: Vec<crate::texttex::TextTextureState>,
    pub html_textures: Vec<crate::htmltex::HtmlTexture>,
    /// Ground height query (world x, y → z), set by the world.
    /// Ground height sampler (shared: the script host probes the same one).
    pub ground: Option<std::sync::Arc<dyn Fn(f64, f64) -> Option<f64> + Send + Sync>>,
    /// What the wheels stand on: the highest face at or below a height and the lowest one
    /// above it. Without it the wheels stand on `ground`.
    pub contact: Option<std::sync::Arc<dyn crate::rigid::Ground>>,
    /// Vehicles coupled behind this one.
    pub trailers: Vec<TrailerPart>,
    /// The vehicle's `[smoke]` particle systems (see `crate::particles`).
    pub particles: ParticleSet,
    /// How far each `[light_enh_2]` of the model (in order) has come on: its fading variable
    /// followed with the light's `timeconst` (63 % of the way in that time when switched on,
    /// down to 27 % when switched off, as the stock files document it).
    pub light_fade: Vec<f32>,
    /// The meshes' transforms in the modelled pose, for `[smoothskin]` (made when needed).
    skin_rest: Vec<Mat4>,
    /// What `[smoothskin]` needs of each skinned mesh, worked out once (see [`SkinPlan`]).
    skin_plans: SkinPlans,
    /// Static obstacles; the vehicle's `[boundingbox]` is kept out of them.
    pub collision: Option<Arc<crate::collision::CollisionWorld>>,
    /// Moving obstacles (AI vehicles) for this frame, set by the app.
    pub dynamic_boxes: Vec<crate::collision::Obb>,
    /// Contacts with moving vehicles, handed back to traffic after the player's physics step.
    pub dynamic_impacts: Vec<DynamicImpact>,
    pub peers: Peers,
    /// New dents, scratches and fallen panes waiting for the view (see `damage`).
    marks: std::collections::VecDeque<BodyMark>,
    /// The realistic damage the vehicle carries (see `damage`).
    pub damage: DamageState,
    broken_glass: std::collections::VecDeque<BrokenGlass>,
    /// A collision happened this frame: the `{trigger:collision}` block runs after physics.
    collided: bool,
    /// Energy of the last crash (J), for whoever wants to report it; cleared by the reader.
    pub last_crash: f32,
    /// Faces the wheels cannot climb stop the vehicle (see `RigidBody::wheel_walls`); the
    /// player's bus follows the setting for collisions with objects.
    pub wheel_walls: bool,
    /// The player's articulated bus runs its rear section as a body of its own (see
    /// `rigid::joint`); off, the rear section follows the front (`trailer`'s swing).
    pub rear_section_body: bool,
    /// What the radio plays, cut to what a text display shows (see `show_radio_text`):
    /// `None` leaves the scripts' own texts alone, an empty text is a radio that is off.
    pub radio_text: Option<String>,
    /// The frequency the station is on where the bus is (`94.6 MHz`), where it is known.
    pub radio_frequency: Option<String>,
    /// Crashes so far and the energy of the latest (J), kept for logs and the HUD.
    pub crashes: u32,
    pub last_impact: f32,
    /// Map ids of the `[crashmode_pole]` posts this vehicle has knocked over, and those
    /// knocked this frame with the direction they fall in (the scene lays them down).
    pub knocked: Vec<i64>,
    pub knocked_now: Vec<(i64, DVec3)>,
    /// Moving obstacles (AI cars, by their collision id) in contact last frame: one crash per
    /// contact, not one per frame of it.
    touching: Vec<i64>,
    /// Per axle, the static spring compression and how far the tyre radius exceeds the
    /// unloaded hub height (m): the simple model has no springs, but sits as low.
    rest_sag: Vec<(f32, f32)>,
    /// How far an AI copy has to stand higher for its modelled tyres to touch the road.
    ai_lift: f32,
    /// How dirty the body is (0..1). OMSI reports it to the model as `Dirt_Norm`, where
    /// it scales the alpha of the dirt overlay; the bus wash clears it.
    pub dirt: f32,
    /// The road dirt on the body by where it lands (openOMSI, #1386; see `RoadDirt`): the
    /// enhanced picture's `procedural_dirt`. The bus wash clears it with `dirt`.
    pub road_dirt: RoadDirt,
    /// Whether the enhanced picture lays the road dirt on this vehicle now (set each frame by
    /// `omsi_scene::road_dirt`): then its own dirt overlays are hidden, one of the two showing.
    /// A vehicle past the picture's limit keeps its overlays.
    pub road_dirt_drawn: std::sync::atomic::AtomicBool,
    /// The fields its wiper blades have swept, one per blade (`wiper_blades::blades`): the
    /// road dirt is wiped off the glass there (`WiperSweep`). Empty until the picture draws
    /// its road dirt.
    pub wiper_sweeps: Vec<WiperSweep>,
    /// Rigid-body dynamics (player vehicles); None = simple kinematic model.
    pub rigid: Option<crate::rigid::RigidBody>,
    /// The tyre meshes that are seated on their physical hub (see `seat_wheels`): mesh,
    /// wheel of the rigid body, the mesh's turning centre at rest (model frame). Built on
    /// first use.
    wheel_seats: Option<Vec<(usize, usize, Vec3)>>,
    /// The AI odometer at the last `update_ai` (the wheels roll the difference).
    ai_odometer: f32,
    /// Kilometres driven this session (the odometer's `kmcounter_*`).
    driven_km: f64,
    /// The odometer's start was set from `[kmcounter_init]` (see `update_engine_vars`).
    km_started: bool,
    /// The cabin air as the engine keeps it (°C, g/m³), and the value last written, so that
    /// a bus whose own scripts heat or cool the cabin keeps what they write.
    cabin_air: Option<(f32, f32, f32)>,
    /// An AI vehicle nobody can see (out of the view and away from the mirrors) leaves its
    /// mesh animations and material values as they are: the traffic clears this while it is
    /// out of sight, and the time it missed is made up at once when it comes back. The body,
    /// the coupled parts and the scripts still run every frame.
    pub ai_visuals: bool,
    /// Seconds between the runs of an AI vehicle's script while it is out of sight and far
    /// off (0 = every frame): its animations are not drawn, so the script's results wait
    /// (`TrafficSim::set_visibility`).
    pub ai_script_period: f32,
    /// The stock ramp, worked by the driver of a timetable bus.
    pub stock_ramp: stock_ramp::StockRamp,
    /// How far the track turns away from the car under its front and its rear bogie
    /// (degrees, positive to the right); None for a road vehicle.
    pub bogie_turn: Option<[f32; 2]>,
    ai_visuals_missed: f32,
    /// The coupled parts were moved on in the traffic's step already (`step_ai_trailers`):
    /// the frame's scripts and animations leave them be.
    trailers_stepped: bool,
    /// Variable names (lower case) to their slots; shared with the view's snapshot
    /// (`crate::view_events::CarLooks`), copied only when the vehicle gains a variable.
    var_index: std::sync::Arc<HashMap<String, omsi_script::VarId>>,
    model_only_vars: Vec<String>,
    /// Values chosen over the paint scheme's own `[setvar]`s (`--setvar`): what
    /// `apply_scheme_vars_each_frame` writes for those variables instead of the scheme's.
    scheme_overrides: Vec<(String, f32)>,
    /// Cached resolved `(VarId, value)` pairs for `apply_scheme_vars_each_frame`,
    /// keyed by `(paint_scheme, var_index.len())`.
    scheme_vars_cache: Option<(Option<usize>, usize, Vec<(omsi_script::VarId, f32)>)>,
    /// The values the paint schemes' `[setvar]` variables have without a scheme, put back
    /// when another livery no longer sets them.
    paint_base: Vec<(String, f32)>,
    /// Where each mesh's material properties come from, resolved against `var_index`
    /// (rebuilt when the vehicle gains engine variables).
    props_plan: PropsPlan,
    // cached variable ids for the physics interface
    v_velocity: Option<omsi_script::VarId>,
    v_velocity_ground: Option<omsi_script::VarId>,
    v_n_wheel: Option<omsi_script::VarId>,
    v_m_wheel: Option<omsi_script::VarId>,
    v_throttle: Option<omsi_script::VarId>,
    v_brake: Option<omsi_script::VarId>,
    /// `Brakeforce`: the scripts' brake force for the whole vehicle (N), shared out over its
    /// wheels besides each wheel's own `Axle_Brakeforce_*`.
    v_brakeforce: Option<omsi_script::VarId>,
    v_clutch: Option<omsi_script::VarId>,
    /// `PAX_Entry<n>_Req` and `PAX_Exit<n>_Req` ([`PAX_DOORS`]), and their `_Busy`: set by
    /// the passengers every frame and cleared after the scripts' frame (see
    /// `clear_pax_requests`).
    v_pax_req: Vec<omsi_script::VarId>,
    v_cables: Vec<(omsi_script::VarId, omsi_script::VarId)>,
    v_accel: [Option<omsi_script::VarId>; 3],
    v_wheels: Vec<[[Option<omsi_script::VarId>; 5]; 2]>,
    v_springfactor: Vec<[Option<omsi_script::VarId>; 2]>,
    v_surface: Vec<[Option<omsi_script::VarId>; 2]>,
    /// The passengers' door variables, looked up on first use (see `pax_vars`); made
    /// again when the vehicle gains a variable.
    pax_vars: std::sync::OnceLock<PaxVars>,
    /// The engine's own variables (see `engine_vars`), the same way.
    engine_ids: std::sync::OnceLock<engine_vars::EngineVarIds>,
    /// The train's control cables (see `car_run::Cables`): the head car's `read` variables
    /// take what is on them in `run_control_cables`.
    cables: car_run::Cables,
    /// The train is driven from a cab turned round in it: `train_me_reverse` of every car
    /// is as seen from that end.
    pub(super) turned: bool,
    /// The train is on the rails under the player: each of its cars rocks on its own springs
    /// (see `sway`).
    pub rail_sway: bool,
    /// `retrail`'s working storage for the sway, kept from frame to frame: each part's
    /// roll, and the cars laid so far (their origin behind the vehicle's, their bank).
    /// Untouched while `rail_sway` is off.
    pub(super) sway_rolls: Vec<Option<f32>>,
    pub(super) sway_cars: Vec<(f64, f32)>,
    /// The coupled part (its index in `trailers`) whose driver's cab the player sits in, the
    /// NF6D's rear cab: the keys and switches go to that part's own scripts (see `trigger`).
    /// None in the leading vehicle's cab.
    pub active_cab: Option<usize>,
    /// The program's own variables the engine uses every frame (see `program_ids`).
    program_ids: std::sync::OnceLock<program_ids::ProgramIds>,
    pub(crate) engine_running_plan: std::sync::OnceLock<crate::startup::EngineRunningPlan>,
    glazed_box: std::sync::OnceLock<Option<[f32; 6]>>,
    supply: std::sync::OnceLock<battery::Supply>,
    battery: Battery,
    /// The brakes' force on all wheels in this step, N.
    brake_force: f32,
    bonnet: std::sync::OnceLock<Option<f32>>,
    /// A trolleybus's poles and traction (see `trolley`); None for every other vehicle.
    pub trolley: Option<Box<TrolleyGear>>,
    /// A rail vehicle's pantograph against the wire (see `panto`); None without one.
    panto: Option<Box<PantoGear>>,
    /// The track a rail vehicle runs on (see `rail`); None for a road vehicle.
    rail_env: Option<RailEnv>,
    /// The vehicle's scripts have driven it (else pedals move it, see `rail`).
    rail_scripted: bool,
    rail_out: Option<crate::rail::Outcome>,
    rail_log: f32,
    /// The brake system and the couplings of a rail vehicle whose file describes them.
    rail_brake_sys: Option<crate::rail::brake::BrakeSystem>,
    rail_chain: Option<crate::rail::chain::Chain>,
    /// The train broke in two at a coupling: the brakes are applied.
    rail_broken: bool,
}
