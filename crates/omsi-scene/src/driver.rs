//! The driver of the player's bus: a person on the bus's `[drivpos]` with both hands on the
//! steering wheel, turning it as the wheel turns - seen from outside, from the passengers'
//! places and in the mirrors, left out of the driver's own view (the cab view shows him
//! only in the mirrors, as OMSI does).
//!
//! OMSI keeps driver figures of its own among the people (`Humans/*/..._driver.hum`, which
//! the passenger crowd leaves out). The wheel is the mesh the model turns with
//! `Axle_Steering_*` by a large factor (the LiAZ's -1680, the MANs' 1450); its turning axis
//! is its `[newanim]` origin frame, its rim the farthest ring of its vertices round that
//! axis and its centre the middle of that ring on the axis (the origin is often the foot of
//! the column: the Urbino's lies 12 cm under the hub, and the hands held the air under and
//! past the rim). Both hands hold the rim at ten to two, closed round it in fists whose
//! wrists continue the forearms (the hand turned onto a fixed frame on the rim bent the
//! wrists sharply), and turn with it, the wheel's angle read from its own animation
//! variable. Turned out of its reach a hand lets go and takes the rim again further back
//! while the other holds on, as drivers shuffle a bus's wheel through their hands; held
//! still, the wheel gets the hands back at their rest. (Before, the hands stopped at the
//! end of a small range and the rim slid on through them: the wheel seemed to turn by
//! itself under hands frozen in the air.)
//!
//! Manual buses also get their gear lever worked by the driver (`find_shifter`). The lever is
//! the mesh near the seat that a gear/shift/"Antrieb" variable animates (or, failing that, one whose
//! file name says so; `OMSI_DRIVER_SHIFTER=<part of a variable or file name>` forces it); its
//! knob is the far end of the mesh from its turning axis, and the hand that works it is the
//! one on the lever's side of the seat, so left- and right-hand-drive buses alike get the
//! right one. When the lever moves (or the clutch goes down) that hand lets go of the rim,
//! reaches over, rides the knob through the shift (a short push of its own when the model's
//! lever does not move) and goes back to the rim, the other hand keeping the wheel meanwhile.
//! With the bus stopped the hand waits on the knob and the other one holds the wheel; it goes
//! back to the rim when the bus moves off, or when the wheel is turned too far for one hand.
//! A bus with no lever (an automatic's selector is buttons, too small to be taken for one) gets
//! both hands on the wheel, always; `OMSI_DRIVER_SHIFTER=off` does that for any bus.
//!
//! The seat is slid up until the hands reach the wheel and then a little further, until the
//! elbows are bent as a driver's are at a wheel (an arm stretched out straight meant the seat
//! was too far back: the hands had just reached the rim). A hand turned out of its reach lets go
//! a moment before it gets there, the sooner the faster the wheel turns; with the other hand at
//! the gear lever the lone hand pushes the wheel round as far as it can and then takes it again
//! further back (palming it), rather than letting the rim slide through it.

use cab_fold::{fold_head, omsi_seat_fold};
use glam::{DVec3, Mat4, Vec3};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene, TextureId};
use omsi_sim::human::{
    Activity, HumanType, Pose, PoseInput, curl_hands, grip_centres, hand_slot, is_hand, skin,
    skin_from, slots_from_omsi,
};
use omsi_sim::human_omsi::{AnimInput, OmsiAnim};
use std::sync::Arc;

mod cab_fold;
mod car;
pub mod character;
mod person_frame;
mod read_ahead;
mod rig;
mod steer;
mod types;
mod wave;
pub use car::{DriverCar, PartCar, SnapshotBus};
use types::type_in;
pub use types::{cached_type, driver_type, named_type, player_type};

use rig::*;
use steer::{Hand, RANGE, SteerState, continuous_roll, frame_quat, slerp_frame, smooth};

/// Time constant (s) the fist roll eases with.
const ROLL_EASE: f32 = 0.12;
/// How fast the wrists' targets are moved so that the fists hold the rim (time constant, s)
/// and the most they move for it in a frame (m).
const FIX_EASE: f32 = 0.25;
const FIX_STEP: f32 = 0.002;
/// Time constant (s) a stale grip offset relaxes toward zero while a hand is repositioning.
const FIX_RELAX: f32 = 0.22;
/// Time constant (s) a hand turns into the frame its hold asks for.
const FRAME_EASE: f32 = 0.07;
/// Slower orientation easing (s) for the relaxed resting hand during one-hand steering.
const REST_FRAME_EASE: f32 = 0.16;
/// Position low-pass time constant (s) for the resting hand so it never twitches.
const REST_POS_EASE: f32 = 0.15;
/// Safety gap (m) kept between the open palm's skin and the wheel's front surface so tilted
/// wrists or multifunction spokes never slice through the hand.
const PALM_CLEAR: f32 = 0.010;
/// Extra lift (m) along `+axis` while transitioning between closed fist and open palm so the
/// hand arches over the rim instead of slicing diagonally through it.
const PALM_ARC_LIFT: f32 = 0.055;
/// Lifted off the rim while moving to its new hold (m).
const LIFT: f32 = 0.08;
/// The rim does not run exactly across the fist where the forearm comes along it: the hand
/// holds it diagonally (the rim from the base of the forefinger to the heel of the hand)
/// with up to this angle (degrees) between the rim and the knuckles, the wrist straight.
const DIAGONAL: f32 = 40.0;
/// A hip over the seat point stands this far in front of it (the feet under the knees).
const SEAT_FRONT: f32 = 0.34;
/// Radius the fingers close round: the rim's own (measured, see `find_wheel`; this one when
/// there is no wheel) and the fingers' half thickness.
const GRIP_RADIUS: f32 = 0.026;
const FINGER_HALF: f32 = 0.009;
/// The most the seat is slid forward to bring the hands to the wheel (m); what is still
/// missing is made up by leaning forward. Slid further, the driver sat in front of his seat
/// (the interior mirror showed the seat empty).
const SLIDE_MAX: f32 = 0.10;
/// A driver at a wheel does not hold his arms out straight: the seat is slid up (and then the
/// body leaned forward by at most `LEAN_COMFORT` degrees) until the wrist is this fraction of
/// the arm's length from the shoulder (1 is an arm stretched out, 0.9 an elbow bent about 130
/// degrees); `UPPER_ARM` is the shoulder-to-elbow length (m) of the stock figure.
const ARM_RATIO: f32 = 0.98;
const LEAN_COMFORT: f32 = 2.0;
const UPPER_ARM: f32 = 0.30;
/// What a gear lever measures (m, the diagonal of its parts' box): less is a button or a
/// switch (an automatic's selector), more a panel.

/// Time (s) the hand takes to reach the gear lever from the rim, and to come back.
const REACH_TIME: f32 = 0.22;
/// ... and when a gear is being engaged: the hand is on its way the moment the lever moves.
const REACH_FAST: f32 = 0.12;
const BACK_TIME: f32 = 0.25;
/// The hand stays on the knob this long (s) after the lever (or the clutch) last moved.
const HOLD_AFTER: f32 = 0.08;
/// Length (s) and reach (m) of the push the hand makes when the model's lever does not move
/// by itself, and the travel (m) of the lever from which that push fades out.
const STROKE_TIME: f32 = 0.45;
const STROKE: f32 = 0.035;
const STROKE_FADE: f32 = 0.025;
/// Speeds (m/s) below which the bus counts as stopped (for `STOP_AFTER` s) and above which
/// it counts as moving again.
const STOP_SPEED: f32 = 0.25;
const GO_SPEED: f32 = 0.8;
const STOP_AFTER: f32 = 0.6;
/// The lever's knob moves faster than this (m/s): a gear is being engaged.
const LEVER_MOVING: f32 = 0.015;
/// A shift waits at most this long (s) for the other hand to finish a regrip.
const SHIFT_WAIT: f32 = 2.0;
/// The lever must be within this reach (m) of the driver's shoulder.
const LEVER_REACH: f32 = 1.1;
/// Variables that may carry the gear (watched for changes when the lever has no variable of
/// its own) and the clutch pedal (the hand starts for the lever as the pedal goes down).
const GEAR_VARS: &[&str] = &["Gear", "Gearbox_Gear", "Gear_Selected", "Gang", "Antrieb"];
const CLUTCH_VARS: &[&str] = &["Clutch", "Clutch_Pedal", "Kupplung"];

/// The gear lever of a manual bus, as found in its model (`find_shifter`).
struct Shifter {
    /// The lever mesh (index into the vehicle's meshes).
    mesh: usize,
    /// Variables watched for gear changes: the lever's own and any gear variable the
    /// vehicle has.
    vars: Vec<String>,
    /// The clutch pedal's variable, if the vehicle has one.
    clutch: Option<String>,
    /// Where the hand holds the knob, and the lever's axis (foot to knob), at rest, model
    /// frame.
    grab: Vec3,
    axis: Vec3,
    /// The hand that works it (0 left, 1 right): the one on the lever's side of the seat.
    hand: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum ShiftPhase {
    /// The hand is on the rim.
    Away,
    /// On its way to the knob.
    Reach,
    /// On the knob.
    Hold,
    /// On its way back to the rim.
    Back,
}

struct ShiftState {
    phase: ShiftPhase,
    /// 0 hand on the rim .. 1 hand on the knob (linear, eased where it is used).
    w: f32,
    /// How long (s) the hand takes over the way to the knob this time.
    reach: f32,
    /// The bus has stood still long enough (hysteresis on its speed).
    stopped: bool,
    still_for: f32,
    /// Time (s) the stopped bus's hand stays off the lever after the wheel was turned too
    /// far for one hand.
    cool: f32,
    last_pos: Option<glam::DVec3>,
    last_knob: Option<Vec3>,
    last_vars: Vec<f32>,
    last_clutch: f32,
    was_active: bool,
    /// Time (s) since the lever or the clutch last moved.
    idle: f32,
    /// A shift is under way and the hand has not started for the lever yet.
    pending: bool,
    waiting: f32,
    /// Progress (0..1) of the driver's own push on the knob; 1 when there is none.
    stroke: f32,
    /// Where the knob was when the shift began and how far it has moved since.
    event_from: Vec3,
    event_travel: f32,
}

impl Default for ShiftState {
    fn default() -> Self {
        ShiftState {
            phase: ShiftPhase::Away,
            w: 0.0,
            reach: REACH_TIME,
            stopped: false,
            still_for: 0.0,
            cool: 0.0,
            last_pos: None,
            last_knob: None,
            last_vars: Vec::new(),
            last_clutch: 0.0,
            was_active: false,
            idle: 10.0,
            pending: false,
            waiting: 0.0,
            stroke: 1.0,
            event_from: Vec3::ZERO,
            event_travel: 0.0,
        }
    }
}

struct Wheel {
    /// The steering wheel mesh (index into the vehicle's meshes).
    mesh: usize,
    /// Its `[newanim]` (index among the mesh's), variable and factor: the wheel's angle in
    /// degrees is their product (the factor as the bus has it now, see
    /// `DriverCar::anim_factor`: the player's own may be scaled by `cab_wheel_rotation`).
    anim: usize,
    var: String,
    factor: f32,
    /// The turning axis, pointing at the driver.
    axis: Vec3,
    /// Centre, axis (towards the driver) and the rim's up and right in the wheel's plane,
    /// at rest, in the model frame; the rim radius the hands hold.
    centre: Vec3,
    up: Vec3,
    right: Vec3,
    radius: f32,
    /// Outer edge of the rim ring from the turning axis (m).
    outer: f32,
    /// The rim's own thickness (its tube's radius, m).
    tube: f32,
    /// Front face clearance of the rim/spokes/buttons ahead of `centre` along `axis` (m).
    front: f32,
}

pub struct DriverFigure {
    ty: Arc<HumanType>,
    /// The figure's meshes with the fingers closed round the rim (`curl_hands`).
    curled: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    /// Wrist to knuckles (m).
    knuckles: f32,
    /// Measured distance (m) from each hand's bone mid-plane to its palm skin in rest pose.
    palm_thick: [f32; 2],
    /// Where the closed fingers hold their bar, rest frame (see `grip_centres`), and how far
    /// the wrists' targets are moved (person frame) so that the bar they hold is the rim:
    /// the hand does not always turn as far as the grip asks (its bend at the wrist is
    /// limited), and the fingers closed round the air beside the rim.
    grip_rest: [Option<Vec3>; 2],
    grip_fix: [Vec3; 2],
    /// The radius the fingers are closed round (the rim's tube and the fingers' half
    /// thickness) that `curled` and `grip_rest` are made for.
    grip_radius: f32,
    pose: Pose,
    meshes: Vec<(MeshId, usize)>,
    /// The textures and materials made for it (let go of in `release`).
    own: (Vec<TextureId>, Vec<MaterialId>),
    skins: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    /// Hip point, floor point in front of the seat, heading (model frame).
    hip: Vec3,
    floor: Vec3,
    heading: f32,
    /// The seat's four `[interiorlight]`s (see `PassPos::illumination`): the lamps that
    /// light the figure, as Omsi.exe lights a seated person (0x62f7b8).
    lamps: [i32; 4],
    wheel: Option<Wheel>,
    /// The sign that turns the wheel variable's angle into the angle seen from the seat
    /// (found by comparing it with the mesh as turned; 0 until then).
    sign: f32,
    /// Extra forward lean that brings the hands to the rim (degrees, see SLIDE_MAX), and
    /// what it is with the hands at their places.
    lean: f32,
    base_lean: f32,
    /// Whether hands/arms should remain visible in cab (first-person) view behind settings.
    pub show_hands_in_cab: bool,
    /// The body drawn in the cab view too, only the head folded away (#3893): the camera is
    /// at the eyes, the rest of the seated figure sits clear of it.
    pub show_body_in_cab: bool,
    /// Whether large or fast turns switch to one-hand open-palm steering (off keeps both hands).
    pub one_hand_steer: bool,
    /// Sits as Omsi.exe seats its people, instead of holding the wheel.
    original_pose: bool,
    /// That seated figure was skinned with its head folded (the cab view with the body).
    omsi_folded: bool,
    /// The coupled part whose cab the figure sits in (the NF6D's rear cab, see
    /// `VehicleInstance::active_cab`); None at the leading vehicle's wheel.
    pub cab: Option<usize>,
    shown: bool,
    /// Posed at least once (the first pose is settled, not eased in from standing).
    settled: bool,
    /// Time since the figure was last posed (s), while only the mirrors show it.
    owed: f32,
    /// How far the seat is slid forward so that the hands reach the rim (m): a figure of
    /// the stock size on the LiAZ's `[drivpos]` sat 0.7 m behind its wheel with its arms
    /// stretched out in the air.
    slide: f32,
    /// Where each hand holds the rim, or is on its way to (see `steer.rs`).
    steer: SteerState,
    /// The wheel's angle seen from the seat (degrees, clockwise).
    theta: f32,
    /// The elbows as last posed (model frame): the forearms the hands continue.
    elbows: Option<[Vec3; 2]>,
    /// How each hand lies now (wrist to knuckles, palm; model frame), eased.
    frames: [Option<(Vec3, Vec3)>; 2],
    /// Smoothed wrist target (model frame) for resting transitions so the free hand never twitches.
    rest_wrist: [Option<Vec3>; 2],
    /// How far each fist is rolled round the rim (degrees), eased.
    rolls: [Option<f32>; 2],
    /// Per mesh and vertex, the hand it belongs to (0 left, 1 right, -1 none), and a
    /// scratch copy of a mesh with a hand opening.
    hand_of: Vec<Vec<i8>>,
    /// Per mesh and vertex, the arm (upper arm and forearm) it belongs to (0 left, 1 right,
    /// -1 none): used to fold each upper arm onto its own elbow in the cab view.
    arm_of: Vec<Vec<i8>>,
    blend: (Vec<Vec3>, Vec<Vec3>),
    /// The gear lever, when the bus's model has one near the seat, and what the hand
    /// working it is doing.
    shifter: Option<Shifter>,
    shift: ShiftState,
    wave: wave::Wave,
}

/// The upper-arm and forearm bone slots of each side (0 left, 1 right) in `Posed::bones`,
/// numbered as in `omsi_sim::human` (thighs 0-1, shins 2-3, upper arms 4-5, forearms 6-7).
const UPPER_ARM_SLOT: [usize; 2] = [4, 5];
const FORE_ARM_SLOT: [usize; 2] = [6, 7];

/// Where the hands go this frame (model frame): the wrists, how each hand lies (wrist to
/// knuckles, the way the palm faces) and the points of the rim they hold.
struct Targets {
    grips: [Vec3; 2],
    frames: [(Vec3, Vec3); 2],
    tubes: [Vec3; 2],
}

impl DriverFigure {
    /// Sit back on the seat with the hands off the wheel (OMSI 2's driver) or lean to hold it
    /// (openOMSI's); the figure is seated again when this changes.
    pub fn set_original_pose(&mut self, on: bool) {
        if self.original_pose == on {
            return;
        }
        self.original_pose = on;
        self.grip_fix = [Vec3::ZERO; 2];
        self.pose = Pose::new(0x5eed_d71e);
        self.settled = false;
        self.slide = 0.0;
        self.lean = 0.0;
        self.base_lean = 0.0;
        self.steer.reset();
        self.elbows = None;
        self.frames = [None; 2];
        self.rest_wrist = [None; 2];
        self.rolls = [None; 2];
    }

    /// The driver for the player's bus, when it has a `[drivpos]` and a driver figure is
    /// installed.
    /// `pick` chooses among the map's drivers (`drivers.txt`): 0 for the player, a vehicle's
    /// own number for the traffic.
    pub fn new(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        pick: u64,
    ) -> Option<DriverFigure> {
        let ty = driver_type(world, pick)?;
        Self::new_with(world, renderer, scene, v, ty)
    }

    /// The driver as another game has them (LAN): the figure it names by its `.hum` file
    /// (`hum`: relative to the installation, as `omsi_net::human_path` checked the name that
    /// came over the network), else one of the map's as `new` picks.
    pub fn new_named(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        hum: Option<&str>,
        pick: u64,
    ) -> Option<DriverFigure> {
        let named = hum.and_then(|rel| named_type(&world.root, rel));
        let ty = named.or_else(|| driver_type(world, pick))?;
        Self::new_with(world, renderer, scene, v, ty)
    }

    /// The player's own figure (see [`player_type`]).
    pub fn new_player(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
    ) -> Option<DriverFigure> {
        Self::new_with(world, renderer, scene, v, player_type(world)?)
    }

    fn new_with(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        ty: Arc<HumanType>,
    ) -> Option<DriverFigure> {
        let seat = seat_of(v)?;
        let mut meshes = Vec::new();
        let mut own = (Vec::new(), Vec::new());
        let dirs = ty.texture_dirs(&world.root);
        for hm in &ty.meshes {
            let mut mats = Vec::new();
            for (k, m) in hm.materials.iter().enumerate() {
                let look: Vec<&std::path::Path> = dirs.iter().map(|p| p.as_path()).collect();
                let tex = omsi_texture::find_texture(&m.texture, &look).and_then(|path| {
                    if let Some(img) = character::picture(&path) {
                        return Some(renderer.add_texture_data(scene, &img));
                    }
                    let t = world
                        .textures
                        .get_gpu_fast(&path)
                        .map(|(img, _)| renderer.add_texture_data(scene, &img));
                    world.textures.release(&path);
                    t
                });
                own.0.extend(tex);
                let alpha = match hm.alpha.get(k).copied().unwrap_or(0) {
                    1 => AlphaMode::Test,
                    2 => AlphaMode::Blend,
                    _ => AlphaMode::Opaque,
                };
                mats.push(renderer.add_material(scene, tex, alpha, [1.0; 4], false));
            }
            own.1.extend_from_slice(&mats);
            let id = renderer.add_mesh(scene, &hm.data);
            let inst = renderer.add_instance(scene, id, v.position(), Mat4::IDENTITY, mats);
            // (hidden until `update` has posed and placed it: drawn as loaded, the figure
            // stood in the file's T-pose at the bus's origin, in the middle of the aisle)
            renderer.set_params(scene, inst, &[], false, &[]);
            meshes.push((id, inst));
        }
        let curled = curl_hands(&ty, GRIP_RADIUS);
        let knuckles = (ty.joints.finger - ty.joints.hand)
            .length()
            .clamp(0.12, 0.3)
            * 0.58;
        let hand_of = ty
            .meshes
            .iter()
            .map(|m| {
                m.skin
                    .iter()
                    .map(|inf| {
                        (0..2)
                            .find(|&side| is_hand(inf, side))
                            .map(|side| side as i8)
                            .unwrap_or(-1)
                    })
                    .collect()
            })
            .collect();
        let arm_of: Vec<Vec<i8>> = ty
            .meshes
            .iter()
            .map(|m| {
                m.skin
                    .iter()
                    .map(|inf| {
                        (0..2)
                            .find(|&side| {
                                let w: f32 = (0..inf.n.max(1) as usize)
                                    .filter(|&j| {
                                        let s = inf.slot[j] as usize;
                                        s == UPPER_ARM_SLOT[side] || s == FORE_ARM_SLOT[side]
                                    })
                                    .map(|j| if inf.n <= 1 { 1.0 } else { inf.weight[j] })
                                    .sum();
                                w > 0.5
                            })
                            .map(|side| side as i8)
                            .unwrap_or(-1)
                    })
                    .collect()
            })
            .collect();
        let grip_rest = grip_centres(&ty, GRIP_RADIUS);
        let palm_thick = measure_palm_thick(&ty);
        let mut f = DriverFigure {
            ty,
            curled,
            knuckles,
            palm_thick,
            grip_rest,
            grip_fix: [Vec3::ZERO; 2],
            grip_radius: GRIP_RADIUS,
            pose: Pose::new(0x5eed_d71e),
            meshes,
            own,
            skins: Vec::new(),
            hip: Vec3::ZERO,
            floor: Vec3::ZERO,
            heading: 0.0,
            lamps: [-1; 4],
            wheel: None,
            sign: 0.0,
            lean: 0.0,
            base_lean: 0.0,
            show_hands_in_cab: false,
            show_body_in_cab: false,
            one_hand_steer: false,
            original_pose: false,
            omsi_folded: false,
            shown: false,
            settled: false,
            owed: 0.0,
            slide: 0.0,
            steer: SteerState::default(),
            theta: 0.0,
            elbows: None,
            frames: [None; 2],
            rest_wrist: [None; 2],
            rolls: [None; 2],
            hand_of,
            arm_of,
            blend: Default::default(),
            shifter: None,
            shift: ShiftState::default(),
            wave: Default::default(),
            cab: None,
        };
        f.seat_in(v, seat);
        Some(f)
    }

    /// Put the figure into (another) vehicle's driver's seat: `false` when it has none.
    /// The traffic keeps a few figures and moves them from bus to bus.
    pub fn attach(&mut self, v: &impl DriverCar) -> bool {
        match seat_of(v) {
            Some(seat) => {
                self.seat_in(v, seat);
                true
            }
            None => false,
        }
    }

    fn seat_in(&mut self, v: &impl DriverCar, seat: omsi_vehicle::cabin::PassPos) {
        let hip = Vec3::from(seat.pos);
        let r = seat.rot.to_radians();
        self.hip = hip;
        self.floor = Vec3::new(
            hip.x + r.sin() * SEAT_FRONT,
            hip.y + r.cos() * SEAT_FRONT,
            hip.z - seat.height.max(0.3),
        );
        self.heading = seat.rot;
        self.lamps = seat.illumination;
        self.wheel = find_wheel(v, hip);
        self.shifter = find_shifter(v, hip, seat.rot);
        self.shift = ShiftState::default();
        self.wave = Default::default();
        let r = self
            .wheel
            .as_ref()
            .map(|w| w.tube + FINGER_HALF)
            .unwrap_or(GRIP_RADIUS);
        if (r - self.grip_radius).abs() > 1e-4 {
            self.curled = curl_hands(&self.ty, r);
            self.grip_rest = grip_centres(&self.ty, r);
            self.grip_radius = r;
        }
        self.sign = 0.0;
        self.grip_fix = [Vec3::ZERO; 2];
        self.pose = Pose::new(0x5eed_d71e);
        self.settled = false;
        self.slide = 0.0;
        self.lean = 0.0;
        self.base_lean = 0.0;
        self.steer.reset();
        self.elbows = None;
        self.frames = [None; 2];
        self.rest_wrist = [None; 2];
        self.rolls = [None; 2];
        if let Some(sh) = &self.shifter {
            log::debug!(
                "driver: gear lever (mesh {}, vars {:?}) worked with the {} hand",
                sh.mesh,
                sh.vars,
                if sh.hand == 0 { "left" } else { "right" }
            );
        }
        log::debug!(
            "driver: {} on [drivpos] ({:.2}, {:.2}, {:.2}){}",
            self.ty
                .def
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            hip.x,
            hip.y,
            hip.z,
            self.wheel
                .as_ref()
                .map(|w| format!(
                    ", hands on the wheel (rim {:.2} m at ({:.2}, {:.2}, {:.2}))",
                    w.radius, w.centre.x, w.centre.y, w.centre.z
                ))
                .unwrap_or_else(|| ", no steering wheel found: hands on the lap".into())
        );
    }

    /// Hide the figure (kept for another bus).
    pub fn hide(&mut self, renderer: &Renderer, scene: &mut Scene) {
        for (_, inst) in &self.meshes {
            renderer.set_params(scene, *inst, &[], false, &[]);
        }
        self.shown = false;
    }

    /// Take the figure out of the picture for good, and off the card.
    pub fn release(self, renderer: &Renderer, scene: &mut Scene) {
        for (mesh, inst) in self.meshes {
            renderer.set_params(scene, inst, &[], false, &[]);
            renderer.remove_instance(scene, inst);
            renderer.free_mesh(scene, mesh);
        }
        for m in self.own.1 {
            renderer.free_material(scene, m);
        }
        for t in self.own.0 {
            renderer.free_texture(scene, t);
        }
    }

    pub fn follow(&self, renderer: &Renderer, scene: &mut Scene, position: DVec3, body: Mat4) {
        if !self.shown || !self.settled {
            return;
        }
        let h = self.heading.to_radians();
        let at = position + body.transform_point3(self.anchor()).as_dvec3();
        let xf = body * Mat4::from_rotation_z(-h);
        for (_, inst) in &self.meshes {
            renderer.set_transform(scene, *inst, at, xf);
        }
    }

    /// Where the figure's own origin stands in the vehicle: `[seatheight]` under the seat when it
    /// sits as in OMSI, else the floor at its feet.
    fn anchor(&self) -> Vec3 {
        if self.original_pose {
            return self.hip - Vec3::Z * self.ty.def.seat_height;
        }
        let h = self.heading.to_radians();
        self.floor + Vec3::new(h.sin(), h.cos(), 0.0) * self.slide
    }

    fn sit_as_omsi(&mut self, renderer: &Renderer, scene: &mut Scene, fold: bool) {
        let mut anim = OmsiAnim::default();
        anim.advance(
            &self.ty.omsi,
            &AnimInput {
                kind: 2,
                room_height: 50.0,
                seat_height: self.hip.z - self.floor.z,
                ..Default::default()
            },
        );
        let bones = slots_from_omsi(&anim.bones(&self.ty.omsi));
        self.skins
            .resize_with(self.ty.meshes.len(), Default::default);
        for (k, m) in self.ty.meshes.iter().enumerate() {
            let (pos, nrm) = &mut self.skins[k];
            skin(m, &bones, pos, nrm);
            if fold {
                fold_head(m, pos);
            }
            renderer.update_mesh(scene, self.meshes[k].0, pos, nrm, &m.data.uvs);
        }
        self.settled = true;
        self.omsi_folded = fold;
    }

    /// Turn the hands with the wheel, pose, skin and place the figure; `show` false hides it,
    /// `mirror_only` keeps it out of the window's picture but in the mirrors (the driver's
    /// own view: OMSI shows the driver in the mirrors while one looks from his seat).
    pub fn update(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        render: &crate::VehicleRender,
        dt: f32,
        show: bool,
        mirror_only: bool,
    ) {
        if show != self.shown {
            for (_, inst) in &self.meshes {
                renderer.set_params(scene, *inst, &[], show, &[]);
            }
            self.shown = show;
        }

        // (in the cab with the hands shown: the figure is drawn in the window's picture too,
        // with everything but the hands folded away, see the skinning below)
        let force_visible_in_cab = mirror_only && (self.show_hands_in_cab || self.show_body_in_cab);
        for (_, inst) in &self.meshes {
            renderer.set_mirror_only(
                scene,
                *inst,
                if force_visible_in_cab {
                    false
                } else {
                    mirror_only
                },
            );
        }

        if !show {
            return;
        }
        if self.original_pose {
            let want = (mirror_only, self.show_body_in_cab);
            if let Some(fold) = omsi_seat_fold(self.settled, self.omsi_folded, want) {
                self.sit_as_omsi(renderer, scene, fold);
            }
            self.place(renderer, scene, v, render);
            return;
        }
        if self.settled {
            self.update_shift(v, dt);
        }
        self.wave.advance(dt);
        if let Some(theta) = self.wheel_angle(v) {
            self.steer_hands(theta, if self.settled { dt } else { 0.0 });
        }
        // the person's own frame: feet at `floor` (slid forward by `slide`), facing `heading`
        let h = self.heading.to_radians();
        let fwd = Vec3::new(h.sin(), h.cos(), 0.0);
        if !self.settled {
            // sat down already when first seen (an offscreen picture is one frame), the
            // seat slid up until the hands reach the rim
            // how much of the lean is for the elbows' sake, not the reach
            let mut comfort_extra = 0.0f32;
            for round in 0..28 {
                let mut p = Pose::new(0x5eed_d71e);
                let targets = self.hand_targets(v, 0.0);
                let try_input = self.pose_input(targets.as_ref(), fwd);
                for _ in 0..90 {
                    p.advance(&self.ty.rig, &try_input, 1.0 / 30.0);
                }
                let posed = p.bones(&self.ty.rig);
                let miss = match (try_input.grips, posed.ok) {
                    (Some(g), true) => (0..2)
                        .map(|k| (posed.wrist[k] - g[k]).length())
                        .fold(0.0f32, f32::max),
                    _ => 0.0,
                };
                // An arm stretched out straight to the rim says the seat is too far back (the
                // hands had just reached it): how far the wrists are from a driver's bent arms.
                let excess = if posed.ok {
                    self.arm_excess(&posed.elbow, &posed.wrist)
                } else {
                    0.0
                };
                if omsi_cfg::flags::OMSI_DEBUG_DRIVER.is_set() {
                    log::info!(
                        "driver settle {round}: excess {excess:.3} slide {:.2} grips {:?} wrists {:?} elbows {:?} neck {:?} hip {:?}",
                        self.slide,
                        try_input.grips,
                        posed.wrist,
                        posed.elbow,
                        posed.neck,
                        posed.hip
                    );
                }
                // the hand's frame follows the forearm: pose again until both settle
                let moved = if posed.ok {
                    self.keep_elbows(&posed.elbow)
                } else {
                    0.0
                };
                let off = match (&targets, posed.ok) {
                    (Some(t), true) => {
                        let tubes = t.tubes.map(|q| self.to_person(q));
                        self.correct_grips(&posed.bones, tubes, 1.0, [true; 2])
                    }
                    _ => 0.0,
                };
                let comfort_left = self.slide < SLIDE_MAX || comfort_extra < LEAN_COMFORT - 0.01;
                let still_posing = miss < 0.02 && off < 0.01 && moved < 0.01;
                if (still_posing && (excess < 0.02 || !comfort_left))
                    || (self.slide >= SLIDE_MAX && self.lean >= 30.0)
                    || round == 27
                {
                    self.pose = p;
                    break;
                }
                if miss >= 0.02 {
                    if self.slide < SLIDE_MAX {
                        self.slide = (self.slide + miss * 0.8).min(SLIDE_MAX);
                    } else {
                        // about 1.1 cm of reach per degree of lean for a seated adult
                        self.lean = (self.lean + (miss / 0.011).max(2.0)).min(30.0);
                    }
                } else if excess >= 0.02 && comfort_left {
                    // reached, but with the arms straighter than a driver holds them: the seat
                    // closer to the wheel first, then a little forward from the hips
                    if self.slide < SLIDE_MAX {
                        self.slide = (self.slide + excess * 0.8).min(SLIDE_MAX);
                    } else {
                        let add = (excess / 0.011)
                            .clamp(1.0, 3.0)
                            .min(LEAN_COMFORT - comfort_extra);
                        self.lean += add;
                        comfort_extra += add;
                    }
                }
                // (else only the fingers' hold or the forearm moved: pose again)
            }
            self.settled = true;
            self.base_lean = self.lean;
            log::debug!(
                "driver: seat slid {:.2} m forward and {:.0} deg of lean to reach the wheel ({:.0} of them for the elbows)",
                self.slide,
                self.lean,
                comfort_extra
            );
            return self.update(renderer, scene, v, render, dt, show, mirror_only);
        }
        self.owed += dt;
        if mirror_only && !force_visible_in_cab && self.owed < 1.0 / 30.0 && !self.skins.is_empty()
        {
            self.place(renderer, scene, v, render);
            return;
        }
        let dt = std::mem::take(&mut self.owed);
        let targets = self.hand_targets(v, dt);
        if let (Some(t), true) = (&targets, omsi_cfg::flags::OMSI_DEBUG_DRIVER.is_set()) {
            log::info!(
                "HANDT {dt:.4} {:?} {:?} {:?} {:?} seen {:.1} {}",
                t.grips[0].to_array(),
                t.frames[0].0.to_array(),
                t.frames[0].1.to_array(),
                t.grips[1].to_array(),
                self.steer.hands[0].seen(self.theta).0,
                self.steer.hands[0].mv.is_some()
            );
        }
        let input = self.pose_input(targets.as_ref(), fwd);
        self.pose.advance(&self.ty.rig, &input, dt);
        let posed = self.pose.bones(&self.ty.rig);
        if posed.ok {
            self.keep_elbows(&posed.elbow);
        }
        if omsi_cfg::flags::OMSI_DEBUG_DRIVER.is_set() {
            log::info!(
                "HANDP {dt:.4} {:?} {:?} {:?} lean {:.2}",
                posed.wrist[0].to_array(),
                posed.elbow[0].to_array(),
                self.grip_fix[0].to_array(),
                self.lean
            );
        }
        if let (Some(t), true) = (&targets, posed.ok) {
            // (drawn this frame as posed; the next frame holds the rim) - a hand on its way
            // to a new hold (or spinning open-palm) relaxes any stale fist-grip offset
            let tubes = t.tubes.map(|q| self.to_person(q));
            let palm_on = self.steer.palm_blend() > 0.05;
            let holding = [0, 1].map(|k| !palm_on && self.steer.hands[k].mv.is_none());
            if dt > 0.0 {
                let relax = (-dt / FIX_RELAX).exp();
                for k in 0..2 {
                    if !holding[k] {
                        self.grip_fix[k] *= relax;
                    }
                }
            }
            let off =
                self.correct_grips(&posed.bones, tubes, 1.0 - (-dt / FIX_EASE).exp(), holding);
            if omsi_cfg::flags::OMSI_DEBUG_DRIVER.is_set() {
                log::info!(
                    "driver: grip off the rim {off:.3} m, fix {:?}",
                    self.grip_fix
                );
            }
        }
        // a hold the arms do not quite reach (the top of a tilted wheel is further off than
        // its sides): lean towards it, and back again when the hands are nearer
        if let (Some(g), true) = (input.grips, posed.ok && dt > 0.0) {
            let miss = (0..2)
                .map(|k| (posed.wrist[k] - g[k]).length())
                .fold(0.0f32, f32::max);
            if miss > 0.015 {
                self.lean = (self.lean + (miss / 0.011) * dt * 4.0)
                    .min(34.0)
                    .min(self.base_lean + 6.0);
            } else if miss < 0.006 {
                self.lean = (self.lean - 4.0 * dt).max(self.base_lean);
            }
        }
        if omsi_cfg::flags::OMSI_DEBUG_DRIVER.is_set() {
            if let Some(g) = input.grips {
                log::info!(
                    "driver: wheel {:.0} deg (sign {}), hands at {:.0} {:.0}{}{}, lean {:.1}, miss {:.3} {:.3}",
                    self.theta,
                    self.sign,
                    self.steer.hands[0].seen(self.theta).0,
                    self.steer.hands[1].seen(self.theta).0,
                    if self.steer.hands[0].mv.is_some() {
                        " (left regrips)"
                    } else {
                        ""
                    },
                    if self.steer.hands[1].mv.is_some() {
                        " (right regrips)"
                    } else {
                        ""
                    },
                    self.lean,
                    (posed.wrist[0] - g[0]).length(),
                    (posed.wrist[1] - g[1]).length()
                );
            }
        }
        if !posed.ok && !self.skins.is_empty() {
            return;
        }
        self.skins
            .resize_with(self.ty.meshes.len(), Default::default);
        let mut open = [0, 1].map(|k| self.steer.open_for(k).max(self.shift_open(k)));
        let waves = &mut open[self.waving_hand()];
        *waves = waves.max(self.wave.raised());
        for (k, m) in self.ty.meshes.iter().enumerate() {
            let (pos, nrm) = &mut self.skins[k];
            if open.iter().any(|&o| o > 0.01) {
                // a hand on its way to a new hold opens its fingers
                let blend = &mut self.blend;
                blend.0.clone_from(&self.curled[k].0);
                blend.1.clone_from(&self.curled[k].1);
                for (i, side) in self.hand_of[k].iter().enumerate() {
                    if *side >= 0 && open[*side as usize] > 0.01 {
                        let o = open[*side as usize];
                        blend.0[i] = blend.0[i].lerp(m.data.positions[i], o);
                        blend.1[i] = blend.1[i].lerp(m.data.normals[i], o).normalize_or_zero();
                    }
                }
                skin_from(m, blend, &posed.bones, pos, nrm);
            } else {
                skin_from(m, &self.curled[k], &posed.bones, pos, nrm);
            }

            // Keep the hands and forearms in the cab. Collapse each upper arm onto its
            // posed elbow so the joining triangles close there instead of stretching back
            // towards the shoulder. Other views use the complete, freshly skinned figure.
            if mirror_only && self.show_body_in_cab {
                fold_head(m, pos);
            } else if mirror_only && self.show_hands_in_cab {
                let (hand_of, arm_of) = (&self.hand_of[k], &self.arm_of[k]);
                let count = pos.len().min(hand_of.len()).min(arm_of.len());
                for i in 0..count {
                    if hand_of[i] >= 0 {
                        continue;
                    }
                    let inf = &m.skin[i];
                    if arm_of[i] >= 0 {
                        let side = arm_of[i] as usize;
                        let upper: f32 = (0..inf.n.max(1) as usize)
                            .filter(|&j| inf.slot[j] as usize == UPPER_ARM_SLOT[side])
                            .map(|j| if inf.n <= 1 { 1.0 } else { inf.weight[j] })
                            .sum();
                        if upper > 0.5 {
                            pos[i] = posed.elbow[side];
                        }
                    } else {
                        let here = pos[i];
                        pos[i] = posed
                            .elbow
                            .iter()
                            .copied()
                            .min_by(|a, b| {
                                a.distance_squared(here)
                                    .total_cmp(&b.distance_squared(here))
                            })
                            .unwrap_or(here);
                    }
                }
            }

            renderer.update_mesh(scene, self.meshes[k].0, pos, nrm, &m.data.uvs);
        }
        self.place(renderer, scene, v, render);
    }

    fn place(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        render: &crate::VehicleRender,
    ) {
        let h = self.heading.to_radians();
        let body = v.body_rotation();
        // (on the sprung seat: the driver rides up and down with it, as the seat's mesh and
        // the driver's eye do, as in OMSI 2, #4353)
        let anchor = self.anchor() + Vec3::Z * v.seat_travel();
        let at = v.position() + body.transform_point3(anchor).as_dvec3();
        let xf = body * Mat4::from_rotation_z(-h);
        // lit by the seat's four lamps as Omsi.exe lights a seated person (0x62f7b8 enables
        // them as Direct3D lights for the figure): the bus meshes' point lights, coloured,
        // falling off with distance and only on the side facing them. (A flat warm term of
        // the lamps' sum lit the figure evenly on every side, glowing in the dark cab.)
        let (first, count) = render
            .seat_lamps(v.ty().model.interior_lights.len(), &self.lamps)
            .unwrap_or((0, 0));
        for (_, inst) in &self.meshes {
            renderer.set_transform(scene, *inst, at, xf);
            renderer.set_interior(scene, *inst, 0.0);
            renderer.set_interior_lamps(scene, *inst, first, count);
        }
    }
}

impl DriverFigure {
    /// The wheel's frame as it stands now (model frame): centre, axis towards the driver, up
    /// and right in its plane. An adjustable column (the SD202's) tilts the whole wheel, and
    /// holds reckoned in the resting frame put the fists beside the tilted rim.
    fn wheel_frame(w: &Wheel, v: &impl DriverCar) -> (Mat4, Vec3, Vec3, Vec3, Vec3) {
        let turn = v.mesh_transform(w.mesh).unwrap_or(Mat4::IDENTITY);
        let centre = turn.transform_point3(w.centre);
        let axis = turn.transform_vector3(w.axis).normalize_or(w.axis);
        let mut up = (Vec3::Z - axis * axis.dot(Vec3::Z)).normalize_or_zero();
        if up.length_squared() < 0.5 {
            up = w.up;
        }
        let right = up.cross(axis).normalize_or(w.right);
        let right = if right.dot(w.right) < 0.0 {
            -right
        } else {
            right
        };
        (turn, centre, axis, up, right)
    }

    /// How far the wheel is turned, seen from the driver (degrees clockwise): from its
    /// variable (all the turns of a lock to lock), its sign found from the mesh as turned now
    /// (within one turn).
    fn wheel_angle(&mut self, v: &impl DriverCar) -> Option<f32> {
        let w = self.wheel.as_ref()?;
        let (turn, _, _, up, right) = Self::wheel_frame(w, v);
        let up_now = turn.transform_vector3(w.up).normalize_or(w.up);
        let seen = up_now.dot(right).atan2(up_now.dot(up)).to_degrees();
        let by_var =
            v.var(&w.var).unwrap_or(0.0) * v.anim_factor(w.mesh, w.anim).unwrap_or(w.factor);
        if seen.abs() > 10.0 && seen.abs() < 170.0 {
            self.sign = if wrap(by_var - seen).abs() <= wrap(-by_var - seen).abs() {
                1.0
            } else {
                -1.0
            };
        }
        let theta = if self.sign != 0.0 {
            by_var * self.sign
        } else {
            seen
        };
        self.theta = theta.clamp(-3600.0, 3600.0);
        Some(self.theta)
    }

    /// Move the hands with the wheel turned to `theta`: each turns with the rim while it
    /// stays within its range; one turned out of it lets go and takes the rim again further
    /// back while the other holds on (the rim slides through a hand only while the other is
    /// off it); held still a while, the wheel gets its hands back at their rest.
    fn steer_hands(&mut self, theta: f32, dt: f32) {
        // OMSI_DRIVER_HANDS=<left>,<right>: both hands held at these angles (grip close-ups)
        if let Some(a) = omsi_cfg::flags::OMSI_DRIVER_HANDS.var().and_then(|s| {
            let v: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (v.len() == 2).then(|| [v[0], v[1]])
        }) {
            self.steer.hands = [0, 1].map(|k| Hand {
                on_rim: a[k] - theta,
                mv: None,
            });
            self.steer.placed = true;
            return;
        }
        let away = self.away();
        let freeze = self.shift.pending;
        let preferred_palm = self.shifter.as_ref().map(|sh| 1 - sh.hand).unwrap_or(0);
        self.steer
            .update(theta, dt, away, freeze, preferred_palm, self.one_hand_steer);
    }

    /// Where the wrists go and how the hands lie: each fist closed round the rim at the angle
    /// its hand is at, the wrist continuing the forearm; during large or fast turns one hand
    /// opens flat onto the face of the rim and spins smoothly around the circle while the
    /// other rests calmly just off the rim.
    /// `dt` eases each hand's frame towards the one its hold asks for (0 takes it at once).
    fn hand_targets(&mut self, v: &impl DriverCar, dt: f32) -> Option<Targets> {
        let w = self.wheel.as_ref()?;
        let (_, centre, axis, up, right) = Self::wheel_frame(w, v);
        let h = self.heading.to_radians();
        let fwd = Vec3::new(h.sin(), h.cos(), 0.0);
        let seat_right = Vec3::new(h.cos(), -h.sin(), 0.0);
        let mut t = Targets {
            grips: [Vec3::ZERO; 2],
            frames: [(Vec3::ZERO, Vec3::ZERO); 2],
            tubes: [Vec3::ZERO; 2],
        };
        let lever = self.lever_target(v, fwd);
        let palm_w = self.steer.palm_blend();
        let palm_hand = self.steer.palm_hand;
        let extra_front = (w.front - w.tube).max(0.0);
        for k in 0..2 {
            let side = if k == 1 { 1.0 } else { -1.0 };
            let shoulder =
                self.hip + fwd * self.slide + Vec3::Z * 0.55 + seat_right * (0.14 * side);
            let (seen, lift) = self.steer.seen_for(k, self.theta);
            let a = seen.to_radians();
            let radial = (up * a.cos() + right * a.sin()).normalize_or(up);
            let along = (right * a.cos() - up * a.sin()).normalize_or(right);
            let mut tube =
                centre + radial * w.radius + (axis * (LIFT + extra_front) + radial * 0.02) * lift;
            // the forearm: from the elbow as last posed, else from about where it will be
            let elbow = self.elbows.map(|e| e[k]).unwrap_or(
                self.hip + Vec3::Z * 0.2 - fwd * 0.05 + (tube - centre).with_z(0.0) * 0.5,
            );
            let fore = (tube - elbow).normalize_or(fwd);
            // Discontinuity-free fist roll round the rim (see `steer::continuous_roll`).
            let want = continuous_roll(fore, along, radial, axis, self.rolls[k]);
            let roll = match self.rolls[k] {
                Some(r) if dt > 0.0 => r + (want - r) * (1.0 - (-dt / ROLL_EASE).exp()),
                _ => want,
            };
            self.rolls[k] = Some(roll);
            let (sr, cr) = roll.to_radians().sin_cos();
            let across = (radial * cr - axis * sr).normalize_or(radial);
            // the rim held diagonally, the knuckles turned towards the forearm's line
            let dir = turn_towards(across, fore, DIAGONAL.to_radians());
            // a right hand's thumb lies towards the top of the wheel on its right side, a
            // left hand's likewise on its left: the fingers close round the rim the way that
            // puts it there (the other way round was a mirrored hand, the thumb pointing down
            // the rim and the fingers held in over the top)
            let palm = dir.cross(along).normalize_or(-axis);
            let palm = (palm - dir * dir.dot(palm)).normalize_or(palm);
            let (mut dir, mut palm) = (dir, palm);
            // Default closed-fist wrist target on the rim.
            let fist_knuckle = tube - palm * self.grip_radius;
            let mut wrist = fist_knuckle - dir * self.knuckles;
            let mut frame_tau = FRAME_EASE;
            let mut override_wrist = false;
            if palm_w > 1e-4 {
                if k == palm_hand {
                    // Open-palm spin: place the palm contact skin flush in front of the wheel's
                    // true front plane (`w.front`, including spokes and multifunction button
                    // pods) plus the measured hand thickness and a small clearance margin.
                    // Lift in an arc along `+axis` while switching between fist and open palm
                    // so the hand clears the rim instead of slicing diagonally through it.
                    let clear_depth = w.front + self.palm_thick[k] + PALM_CLEAR;
                    let wheel_front = centre + radial * w.radius + axis * w.front;
                    let spin_knuckle = wheel_front + axis * (self.palm_thick[k] + PALM_CLEAR);
                    let reach_from_shoulder = (spin_knuckle - shoulder).normalize_or(fwd);
                    let fore_plane = (reach_from_shoulder - axis * reach_from_shoulder.dot(axis))
                        .normalize_or(up);
                    let spin_palm = -axis;
                    let spin_dir =
                        (fore_plane - spin_palm * fore_plane.dot(spin_palm)).normalize_or(up);
                    let mut spin_wrist = spin_knuckle - spin_dir * (self.knuckles * 0.86);
                    let spin_z = axis.dot(spin_wrist - centre);
                    if spin_z < clear_depth {
                        spin_wrist += axis * (clear_depth - spin_z);
                    }
                    tube = tube.lerp(wheel_front, palm_w);
                    (dir, palm) = slerp_frame(dir, palm, spin_dir, spin_palm, palm_w);
                    let arc_over = (palm_w * std::f32::consts::PI).sin() * PALM_ARC_LIFT;
                    wrist = wrist.lerp(spin_wrist, palm_w) + axis * arc_over;
                    // Hard front-plane clamp while in open-palm spin so tilted wrists never
                    // sink behind the rim or spokes on any steering wheel shape.
                    if palm_w > 0.35 {
                        let min_z = clear_depth;
                        let z = axis.dot(wrist - centre);
                        if z < min_z {
                            wrist += axis * (min_z - z);
                        }
                    }
                    self.rest_wrist[k] = Some(wrist);
                    override_wrist = true;
                } else if lever.map_or(true, |(lh, _, _, _, _)| lh != k)
                    && !(k == self.waving_hand() && self.wave.raised() > 0.0)
                {
                    // Resting hand: anchored to the un-turned wheel frame (`w.outer` and
                    // `w.front`), so it stays clear of the rim, spokes, and button pods on any
                    // wheel size or dish angle, with fingers relaxed forward/downward.
                    let parked_wrist = w.centre + w.right * (side * (w.outer + 0.09))
                        - w.up * (w.radius * 0.66)
                        + w.axis * (w.front + 0.11);
                    let rest_palm = (-Vec3::Z * 0.86 - seat_right * (side * 0.30) + fwd * 0.18)
                        .normalize_or(-Vec3::Z);
                    let rest_dir = (fwd * 0.88 + seat_right * (side * 0.04) - Vec3::Z * 0.34)
                        .normalize_or(fwd);
                    let target_wrist = wrist.lerp(parked_wrist, palm_w)
                        + axis * ((palm_w * std::f32::consts::PI).sin() * (PALM_ARC_LIFT * 0.7));
                    wrist = match self.rest_wrist[k] {
                        Some(prev) if dt > 0.0 => {
                            prev + (target_wrist - prev) * (1.0 - (-dt / REST_POS_EASE).exp())
                        }
                        _ => target_wrist,
                    };
                    self.rest_wrist[k] = Some(wrist);
                    (dir, palm) = slerp_frame(dir, palm, rest_dir, rest_palm, palm_w);
                    frame_tau = REST_FRAME_EASE;
                    override_wrist = true;
                } else {
                    self.rest_wrist[k] = None;
                }
            } else {
                self.rest_wrist[k] = None;
            }
            // The hand that works the gear lever leaves the rim for the knob (a little
            // lifted on the way) and turns into the hold the knob asks for.
            if let Some((lh, e, knob, ldir, lpalm)) = lever {
                if lh == k {
                    tube = tube.lerp(knob, e) + Vec3::Z * (0.04 * (e * std::f32::consts::PI).sin());
                    (dir, palm) = slerp_frame(dir, palm, ldir, lpalm, e);
                    override_wrist = false;
                }
            }
            if k == self.waving_hand() && self.wave.raised() > 0.0 {
                (tube, dir, palm) = self.wave.carry(k, shoulder, fwd, (tube, dir, palm));
                override_wrist = false;
            }
            // the hand turns into its new frame over a moment, not in one frame
            let (dir, palm) = match self.frames[k] {
                Some((d0, p0)) if dt > 0.0 => {
                    slerp_frame(d0, p0, dir, palm, 1.0 - (-dt / frame_tau).exp())
                }
                _ => (dir, palm),
            };
            self.frames[k] = Some((dir, palm));
            t.grips[k] = if override_wrist {
                wrist
            } else {
                let knuckle = tube - palm * self.grip_radius;
                knuckle - dir * self.knuckles
            };
            t.frames[k] = (dir, palm);
            t.tubes[k] = tube;
        }
        Some(t)
    }

    /// The pose input of the driver at the wheel (the grips in the person's frame).
    fn pose_input(&self, targets: Option<&Targets>, fwd: Vec3) -> PoseInput<'static> {
        let h = self.heading.to_radians();
        let turn_person = move |d: Vec3| {
            Vec3::new(
                d.x * h.cos() - d.y * h.sin(),
                d.x * h.sin() + d.y * h.cos(),
                d.z,
            )
        };
        let floor = self.floor + fwd * self.slide;
        let hip = self.hip + fwd * self.slide;
        PoseInput {
            activity: Activity::Sit,
            origin: floor.as_dvec3(),
            heading: self.heading as f64,
            frame: 1,
            seat: Some(self.to_person(hip)),
            look: Some(self.to_person(hip + fwd * 20.0 + Vec3::Z * 0.4)),
            grips: targets.map(|t| [0, 1].map(|k| self.to_person(t.grips[k]) + self.grip_fix[k])),
            grip_frames: targets.map(|t| t.frames.map(|(d, p)| (turn_person(d), turn_person(p)))),
            grip_lean: self.lean,
            ..Default::default()
        }
    }

    /// Move the wrists' targets by `gain` of what separates the bar the posed fingers hold
    /// from the rim (`tubes`, person frame); the largest distance left.
    fn correct_grips(
        &mut self,
        bones: &[glam::Affine3A],
        tubes: [Vec3; 2],
        gain: f32,
        which: [bool; 2],
    ) -> f32 {
        let mut worst = 0.0f32;
        for k in (0..2).filter(|&k| which[k]) {
            let Some(rest) = self.grip_rest[k] else {
                continue;
            };
            let Some(b) = bones.get(hand_slot(k)) else {
                continue;
            };
            let held = Vec3::from(b.transform_point3a(rest.into()));
            let err = tubes[k] - held;
            if !err.is_finite() {
                continue;
            }
            worst = worst.max(err.length());
            // (a few millimetres a frame at most: a larger step read as the hand jumping)
            let step = err * gain;
            let step = if gain < 1.0 {
                step.clamp_length_max(FIX_STEP)
            } else {
                step
            };
            let fix = self.grip_fix[k] + step;
            self.grip_fix[k] = fix.clamp_length_max(0.15);
        }
        worst
    }
}

impl DriverFigure {
    /// Which hands are off at the gear lever (and so hold nothing).
    /// How far the wrists are (m, the worst of the two) from where a driver's would be: the
    /// shoulder-to-wrist distance over what an arm bent as a driver holds it allows
    /// (`ARM_RATIO` of its length). The shoulders are taken from the hip and the lean; the
    /// elbows and wrists are as posed (person frame).
    fn arm_excess(&self, elbow: &[Vec3], wrist: &[Vec3]) -> f32 {
        let h = self.heading.to_radians();
        let fwd = Vec3::new(h.sin(), h.cos(), 0.0);
        let hip = self.to_person(self.hip + fwd * self.slide);
        let l = self.lean.to_radians();
        let up = Vec3::new(0.0, l.sin(), l.cos());
        let mut worst = 0.0f32;
        for k in 0..2 {
            if k >= elbow.len() || k >= wrist.len() {
                continue;
            }
            let side = if k == 1 { 1.0 } else { -1.0 };
            let shoulder = hip + up * 0.55 + Vec3::new(0.14 * side, 0.0, 0.0);
            let arm = UPPER_ARM + (wrist[k] - elbow[k]).length();
            let excess = (wrist[k] - shoulder).length() - ARM_RATIO * arm;
            if excess.is_finite() {
                worst = worst.max(excess);
            }
        }
        worst
    }

    fn away(&self) -> [bool; 2] {
        let mut a = [false; 2];
        if let Some(sh) = &self.shifter {
            a[sh.hand] = self.shift.w > 0.0;
        }
        a[self.waving_hand()] |= self.wave.raised() > 0.0;
        a
    }

    /// How far the fingers of hand `k` are open on their way to the knob and back (0 closed).
    fn shift_open(&self, k: usize) -> f32 {
        match &self.shifter {
            Some(sh) if sh.hand == k && self.shift.w > 0.0 && self.shift.w < 1.0 => {
                0.45 * (smooth(self.shift.w) * std::f32::consts::PI).sin().powi(2)
            }
            _ => 0.0,
        }
    }

    /// Watches the lever, the clutch and the bus's speed and moves the shifting hand between
    /// the rim and the knob: `Away` -> `Reach` -> `Hold` -> `Back` -> `Away`.
    fn update_shift(&mut self, v: &impl DriverCar, dt: f32) {
        let Some(sh) = self.shifter.as_ref() else {
            return;
        };
        if !(dt > 0.0) {
            return;
        }
        let dt = dt.min(0.1);
        let (hand, grab) = (sh.hand, sh.grab);
        let turn = v.mesh_transform(sh.mesh).unwrap_or(Mat4::IDENTITY);
        let knob = turn.transform_point3(grab);
        let vars: Vec<f32> = sh.vars.iter().map(|n| v.var(n).unwrap_or(0.0)).collect();
        let clutch = sh.clutch.as_ref().and_then(|n| v.var(n)).unwrap_or(0.0);

        // The hand left on the rim: is the wheel being turned too much for one hand?
        let other = 1 - hand;
        let a = self.steer.hands[other].on_rim + self.theta;
        let out = (RANGE[other].0 - a).max(a - RANGE[other].1);
        let busy = self.steer.rate.abs() > 70.0 || out > 5.0;
        let calm = self.steer.rate.abs() < 60.0 && out <= 0.0;
        let hands_free = self.steer.hands[0].mv.is_none() && self.steer.hands[1].mv.is_none();
        // A gear being engaged comes before the wheel: the hand that is to work the lever
        // drops whatever it was doing, only the hand that stays on the rim must not be in
        // the middle of a regrip (or the wheel would be left with no hand at all).
        let other_free = self.steer.hands[other].mv.is_none();

        let st = &mut self.shift;

        // Speed from the position: stopped for a while / moving again (with hysteresis).
        let speed = st
            .last_pos
            .map(|p| ((v.position() - p).length() / dt as f64) as f32)
            .unwrap_or(0.0);
        st.last_pos = Some(v.position());
        if speed < STOP_SPEED {
            st.still_for += dt;
        } else if speed > GO_SPEED {
            st.still_for = 0.0;
            st.stopped = false;
        }
        if st.still_for > STOP_AFTER {
            st.stopped = true;
        }
        st.cool = (st.cool - dt).max(0.0);

        // A gear is being engaged: the knob moves, a watched variable changes.
        let knob_speed = st
            .last_knob
            .map(|k| (knob - k).length() / dt)
            .unwrap_or(0.0);
        st.last_knob = Some(knob);
        let var_moved = st.last_vars.len() == vars.len()
            && st
                .last_vars
                .iter()
                .zip(&vars)
                .any(|(a, b)| (a - b).abs() > 1e-3);
        st.last_vars = vars;
        let clutch_edge = clutch > 0.5 && st.last_clutch <= 0.5;
        st.last_clutch = clutch;
        let active = knob_speed > LEVER_MOVING || var_moved;
        if active || clutch_edge {
            st.idle = 0.0;
            if matches!(st.phase, ShiftPhase::Away | ShiftPhase::Back) {
                st.pending = true;
            }
        } else {
            st.idle += dt;
        }

        // The driver's own push on the knob, for levers that do not move by themselves: it
        // starts with the shift, runs once the hand is on the knob, and fades out by itself
        // as the model's lever moves (the hand follows that instead).
        if active && !st.was_active && st.stroke >= 1.0 {
            st.stroke = 0.0;
            st.event_from = knob;
            st.event_travel = 0.0;
        }
        st.was_active = active;
        if st.stroke < 1.0 {
            st.event_travel = st.event_travel.max((knob - st.event_from).length());
            if st.phase == ShiftPhase::Hold {
                st.stroke += dt / STROKE_TIME;
            }
        }

        let want = (st.stopped && st.cool <= 0.0 && calm) || st.pending;
        // Set when the hand sets out for the knob this frame: whether for a shift.
        let mut start: Option<bool> = None;
        match st.phase {
            ShiftPhase::Away => {
                if want {
                    let go = if st.pending { other_free } else { hands_free };
                    if go {
                        start = Some(st.pending);
                        st.phase = ShiftPhase::Reach;
                        st.pending = false;
                        st.waiting = 0.0;
                    } else {
                        st.waiting += dt;
                        if st.waiting > SHIFT_WAIT {
                            st.pending = false;
                            st.waiting = 0.0;
                        }
                    }
                } else {
                    st.waiting = 0.0;
                }
            }
            ShiftPhase::Reach => {
                st.w = (st.w + dt / st.reach).min(1.0);
                if st.w >= 1.0 {
                    st.phase = ShiftPhase::Hold;
                } else if busy && st.idle > 0.8 {
                    st.phase = ShiftPhase::Back;
                    st.cool = 1.5;
                }
            }
            ShiftPhase::Hold => {
                st.w = 1.0;
                // Very brief hold: hand on knob for minimal time, then back to wheel
                if busy && st.idle > 0.8 {
                    st.phase = ShiftPhase::Back;
                    st.cool = 1.5;
                } else if !st.stopped && st.idle > HOLD_AFTER && st.stroke >= 1.0 {
                    st.phase = ShiftPhase::Back;
                }
            }
            ShiftPhase::Back => {
                if want {
                    start = Some(st.pending);
                    st.phase = ShiftPhase::Reach;
                    st.pending = false;
                } else {
                    st.w = (st.w - dt / BACK_TIME).max(0.0);
                    if st.w <= 0.0 {
                        st.phase = ShiftPhase::Away;
                        st.stroke = 1.0;
                    }
                }
            }
        }
        if let Some(event) = start {
            st.reach = if event { REACH_FAST } else { REACH_TIME };
            // (off the rim from this very frame: no regrip may start for this hand now)
            st.w = st.w.max(0.001);
            // A regrip under way is dropped where the hand is: it goes to the lever from
            // there, the wheel's shuffling not holding it back.
            if self.steer.hands[hand].mv.is_some() {
                let (at, _) = self.steer.hands[hand].seen(self.theta);
                self.steer.hands[hand] = Hand {
                    on_rim: at - self.theta,
                    mv: None,
                };
            }
        }
    }

    /// Where the shifting hand is headed: its side, how far it has got (0..1, eased), the
    /// knob now, and the hand's frame there (wrist to knuckles, palm), or `None` with the
    /// hand on the rim.
    fn lever_target(
        &self,
        v: &impl DriverCar,
        fwd: Vec3,
    ) -> Option<(usize, f32, Vec3, Vec3, Vec3)> {
        let sh = self.shifter.as_ref()?;
        let st = &self.shift;
        if st.w <= 0.0 {
            return None;
        }
        let turn = v.mesh_transform(sh.mesh).unwrap_or(Mat4::IDENTITY);
        let mut knob = turn.transform_point3(sh.grab);
        let axis = turn.transform_vector3(sh.axis).normalize_or(sh.axis);
        if st.stroke < 1.0 {
            let amp = 1.0 - smooth(st.event_travel / STROKE_FADE);
            knob += fwd * (STROKE * amp * (st.stroke.clamp(0.0, 1.0) * std::f32::consts::PI).sin());
        }
        let h = self.heading.to_radians();
        let right = Vec3::new(h.cos(), -h.sin(), 0.0);
        let side = if sh.hand == 1 { 1.0 } else { -1.0 };
        let shoulder = self.hip + fwd * self.slide + Vec3::Z * 0.55 + right * (0.14 * side);
        // The palm lies on the knob's end; the fingers point the way the arm comes from.
        let palm = -axis;
        let reach = knob - shoulder;
        let mut dir = reach - palm * reach.dot(palm);
        if dir.length_squared() < 1e-4 {
            dir = fwd - palm * fwd.dot(palm);
        }
        let dir = dir.normalize_or(fwd);
        Some((sh.hand, smooth(st.w), knob, dir, palm))
    }
}

/// The vehicle's first `[drivpos]` (as the vehicle gives it, see `DriverCar::driver_seat`).
fn seat_of(v: &impl DriverCar) -> Option<omsi_vehicle::cabin::PassPos> {
    v.driver_seat()
}

pub use omsi_sim::vehicle::{cabin_of, part_cab_seat};

/// `a` turned towards `b` by `max` radians at most (both unit vectors).
fn turn_towards(a: Vec3, b: Vec3, max: f32) -> Vec3 {
    let angle = a.angle_between(b);
    if angle <= max || !angle.is_finite() {
        return b;
    }
    let axis = a.cross(b).normalize_or_zero();
    if axis == Vec3::ZERO {
        return a;
    }
    glam::Quat::from_axis_angle(axis, max) * a
}

impl DriverFigure {
    /// Allow photo shutter samples to move the driver with the bus.
    pub fn instances(&self) -> impl Iterator<Item = usize> + '_ {
        self.meshes.iter().map(|m| m.1)
    }

    /// The figure at the wheel (the player's own when getting up).
    pub fn human_type(&self) -> Arc<HumanType> {
        self.ty.clone()
    }
}

fn measure_palm_thick(ty: &HumanType) -> [f32; 2] {
    let rig = &ty.rig;
    let hand_len = (ty.joints.finger - ty.joints.hand)
        .length()
        .clamp(0.12, 0.3);
    let kd = hand_len * 0.58;
    [0, 1].map(|side| {
        let w = rig.wrist[side];
        let side_sign = if side == 0 { -1.0 } else { 1.0 };
        let u = (rig.wrist[side] - rig.elbow[side]).normalize_or(Vec3::X * side_sign);
        let (mut sum_z, mut n, mut min_z) = (0.0f32, 0.0f32, f32::MAX);
        for m in &ty.meshes {
            for (i, inf) in m.skin.iter().enumerate() {
                if !is_hand(inf, side) {
                    continue;
                }
                let v = m.data.positions[i];
                let d = (v - w).dot(u);
                if d > kd {
                    sum_z += v.z;
                    n += 1.0;
                }
                if d >= -0.01 {
                    min_z = min_z.min(v.z);
                }
            }
        }
        if n < 3.0 || !min_z.is_finite() {
            return 0.018;
        }
        (sum_z / n - min_z).clamp(0.014, 0.032)
    })
}

fn wrap(a: f32) -> f32 {
    (a + 540.0).rem_euclid(360.0) - 180.0
}
