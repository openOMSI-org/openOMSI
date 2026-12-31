//! A vehicle's passenger cabin as the people use it: doors, places, the path network of
//! every section joined into one, and the buses of this frame (`BusNow`).

use super::*;

#[path = "cabin_air.rs"]
mod cabin_air;
#[path = "drawn_bus.rs"]
mod drawn_bus;
pub use cabin_air::CabinAir;
pub use drawn_bus::DrawnBus;

/// An `[entry]` or `[exit]` of a cabin, in the bus frame.
#[derive(Debug, Clone)]
pub struct Door {
    /// The door's path point (the threshold) and its index.
    pub inside: Vec3,
    pub point: Option<usize>,
    /// Where somebody stands just outside, at ground level.
    pub outside: Vec3,
    /// +1 on the right side of the bus, -1 on the left.
    pub side: f32,
    /// Direction along the bus (+1 forwards) in which the queue at this door runs.
    pub queue_dir: f32,
    /// A passenger who still has to buy a ticket may board here (no `{noticketsale}`).
    pub sells: bool,
    /// `{withbutton}`: a door the passenger opens with the request button, worth walking to
    /// while it is still shut.
    pub button: bool,
    /// Where people getting off wait for the door to open: the path point next to it.
    pub wait: Vec3,
    /// The sections it belongs to that people walk between (see `Cabin::groups`).
    pub group: usize,
    /// The section of the cabin it is in (0 the front one, see `Cabin::parts`) and its number
    /// among that section's own `[entry]`s or `[exit]`s: a car that runs its own scripts
    /// (the NF6D's middle part) opens it by its own `PAX_Entry<n>_Open`, counted from 0.
    pub part: (usize, usize),
}

impl Door {
    /// Somebody standing at `p` (bus frame) is in the doorway (`PAX_Entry<n>_Busy`,
    /// `PAX_Exit<n>_Busy`, #720): within a body's width of the way through the door, from
    /// its threshold point across the bus side to the step outside - where a door's light
    /// barrier sees them. Not the queue waiting outside a shut door, nor the deck above it.
    /// It ends 0.4 m out from the bus side, clear of the line 0.5 m out that the people
    /// walking along a bus keep to (`clamp_x`), so they do not set it as they pass.
    pub fn in_doorway(&self, p: Vec3) -> bool {
        const BODY: f32 = 0.3;
        if p.z > self.inside.z + 1.0 {
            return false;
        }
        let a = self.inside.truncate();
        let b = glam::Vec2::new(self.outside.x - self.side * (DOOR_OUT - 0.1), self.inside.y);
        let ab = b - a;
        let t = if ab.length_squared() > 1e-6 {
            ((p.truncate() - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a + ab * t - p.truncate()).length() < BODY
    }
}

#[derive(Debug, Clone)]
pub struct Seat {
    /// The `[passpos]` point: a seated passenger's hip, a standing one's feet.
    pub pos: Vec3,
    /// The floor in front of it, where the feet go (and where a seated passenger stands
    /// before sitting down and after getting up).
    pub floor: Vec3,
    pub rot: f32,
    pub seated: bool,
    /// The `[passpos]`'s seat height (+0x20; 0: a standing place).
    pub height: f32,
    /// Its number for the scripts (`GetHumanCountOnSeat`): Omsi.exe's place in the file
    /// among the `[passpos]` and `[drivpos]`, the sections behind counted on after those
    /// in front (0x7d39a4 asks the next one for a number past its own places).
    pub omsi_seat: usize,
    /// openOMSI's variables of the place (#721): the one that switches it on and off, and the
    /// one its occupancy is written into.
    pub switch_var: Option<String>,
    pub taken_var: Option<String>,
    /// The sections it lies in that people walk between (see `Cabin::groups`).
    pub group: usize,
    /// A wheelchair bay (`{wheelchair}` on a standing `[passpos]`): a wheelchair
    /// user's place - where the cabin declares any bay they take nothing else - and
    /// a pram's until a wheelchair user needs it. Nobody else takes it.
    pub wheelchair: bool,
    /// A preferential seat: `{preferential}` on a seated `[passpos]` (see `reserve_place_as`).
    pub preferential: bool,
    /// The section of the cabin it is in (0 the front one, see `Cabin::parts`).
    pub part: usize,
}

/// How a wheelchair gets into an accessible bus (`[accessible_ramp]` in the `.bus`
/// file): level boarding, or the mod's own ramp or lift, which its script deploys and
/// reports ready (`PAX_Ramp_Ready`) before anybody crosses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RampMode {
    #[default]
    StepFree,
    Ramp,
    Lift,
}

impl RampMode {
    /// The `[accessible_ramp]` value: 1 a ramp, 2 a lift, 0 (and anything else, warned
    /// about) step-free.
    pub fn from_declared(v: i32) -> RampMode {
        match v {
            1 => RampMode::Ramp,
            2 => RampMode::Lift,
            0 => RampMode::StepFree,
            other => {
                log::warn!(
                    "[accessible_ramp] {other}: not 0 (step-free), 1 (ramp) or 2 (lift); \
                     taken as step-free"
                );
                RampMode::StepFree
            }
        }
    }

    /// Whether crossing waits for the script's `PAX_Ramp_Ready`.
    pub fn needs_ready(self) -> bool {
        self != RampMode::StepFree
    }
}

/// A checked `[wheelchair_path]`: the path points from the accessible door to the bay
/// it serves (`bay`, an index into `Cabin::seats`), and that door among the cabin's
/// entries and exits (either may be absent where the mod declares the door in one list
/// only; that direction then keeps its ordinary choice).
#[derive(Debug, Clone)]
pub struct WheelchairPath {
    pub bay: usize,
    pub points: Vec<usize>,
    pub entry: Option<usize>,
    pub exit: Option<usize>,
}

/// Whether a vehicle whose `.bus` file does not declare `[accessible]` counts as
/// wheelchair-accessible on the declaration alone. Decided 2026-12-21: it does not -
/// a wheelchair user lets such a bus go, unless its accessibility system is complete
/// and working already (the stock `ramplift.osc` chain, a working manual ramp: see
/// `access_signals`), which is recognised with no declaration. Flip this one line
/// to change the default for undeclared vehicles with no complete system.
pub const ACCESSIBLE_WHEN_UNDECLARED: bool = false;

/// The `[accessible]` declaration of a train of sections as one word: any section
/// declaring `1` makes it accessible, else any declaring `0` is the author's word,
/// else nothing is declared.
pub fn declared_accessible<'a>(declared: impl Iterator<Item = &'a Option<bool>>) -> Option<bool> {
    let mut any_false = false;
    for d in declared {
        match d {
            Some(true) => return Some(true),
            Some(false) => any_false = true,
            None => {}
        }
    }
    any_false.then_some(false)
}

/// The accessibility of a train of sections from their `[accessible]` declarations: one
/// section declaring itself accessible (the one with the accessible door and bay, on an
/// articulated bus often the rear one) makes the bus accessible; sections declaring
/// only `0`, or none declaring anything, follow `ACCESSIBLE_WHEN_UNDECLARED`.
pub fn accessible_declared<'a>(declared: impl Iterator<Item = &'a Option<bool>>) -> bool {
    let mut any = false;
    for d in declared {
        match d {
            Some(true) => return true,
            Some(false) => any = true,
            None => {}
        }
    }
    if any {
        false
    } else {
        ACCESSIBLE_WHEN_UNDECLARED
    }
}

/// A `[wheelchair_path]` as its section declared it, before checking: its points (the
/// merged cabin's, none where the file names a point the section's paths do not have),
/// the section's door points, and its bays (indices into the cabin's seats).
struct RawWheelchairPath {
    points: Vec<Option<usize>>,
    doors: Vec<usize>,
    bays: Vec<usize>,
}

/// The `[wheelchair_path]`s that hold up, each tied to the bay nearest its last point.
/// One that does not is warned about with its reason and dropped: its bay stays
/// reservable, and a wheelchair user then walks the ordinary path network to it, so a
/// broken declaration never strands anybody - it only loses the dedicated way in.
fn checked_wheelchair_paths(
    raw: Vec<RawWheelchairPath>,
    points: &[Vec3],
    seats: &[Seat],
    entries: &[Door],
    exits: &[Door],
) -> Vec<WheelchairPath> {
    let mut out = Vec::new();
    for path in raw {
        let reject = |why: &str| {
            log::warn!("[wheelchair_path] {:?} ignored: {why}", path.points);
        };
        if path.points.len() < 2 {
            reject("fewer than two path points (the door and the bay at least)");
            continue;
        }
        let Some(pts) = path.points.iter().copied().collect::<Option<Vec<usize>>>() else {
            reject("a path point the section's paths.cfg does not have");
            continue;
        };
        if !path.doors.contains(&pts[0]) {
            reject("its first point is no [entry] or [exit] of its section");
            continue;
        }
        let at = |i: usize| points[i];
        if pts.iter().any(|&i| !at(i).is_finite()) {
            reject("a path point that is not finite");
            continue;
        }
        // (the points are the cabin's own, so they lie inside it by construction; what
        // a declaration can still get wrong is a jump across the saloon, through the
        // seats and the walls between)
        if pts.windows(2).any(|w| at(w[0]).distance(at(w[1])) > 3.0) {
            reject("consecutive points more than 3 m apart");
            continue;
        }
        let last = at(*pts.last().unwrap());
        let bay = path
            .bays
            .iter()
            .copied()
            .filter(|&k| seats[k].pos.distance(last) <= 1.5)
            .min_by(|&a, &b| {
                seats[a]
                    .pos
                    .distance(last)
                    .total_cmp(&seats[b].pos.distance(last))
            });
        let Some(bay) = bay else {
            reject("its last point is within 1.5 m of no {wheelchair} bay of its section");
            continue;
        };
        out.push(WheelchairPath {
            bay,
            entry: entries.iter().position(|d| d.point == Some(pts[0])),
            exit: exits.iter().position(|d| d.point == Some(pts[0])),
            points: pts,
        });
    }
    out
}

/// The ramp declaration of a train of sections: the mode of the first section that
/// declares itself accessible and declares a mode, else step-free; the platform mesh
/// and the trigger of that section, else of the first accessible section declaring
/// each, else the default trigger.
fn ramp_declaration(parts: &[TrainPart<'_>]) -> (RampMode, Option<String>, String, bool) {
    let accessible = |def: &omsi_vehicle::Vehicle| def.accessible == Some(true);
    let source = parts
        .iter()
        .find(|(def, ..)| accessible(def) && def.accessible_ramp.is_some())
        .or_else(|| parts.iter().find(|(def, ..)| accessible(def)))
        .or_else(|| parts.first());
    let mode = source
        .and_then(|(def, ..)| def.accessible_ramp)
        .map(RampMode::from_declared)
        .unwrap_or_default();
    let pick = |get: &dyn Fn(&omsi_vehicle::Vehicle) -> &Option<String>| {
        source.and_then(|(def, ..)| get(def).clone()).or_else(|| {
            parts
                .iter()
                .filter(|(def, ..)| accessible(def))
                .find_map(|(def, ..)| get(def).clone())
        })
    };
    let platform = pick(&|def| &def.accessible_platform);
    let declared_trigger = pick(&|def| &def.accessible_ramp_trigger);
    let trigger_declared = declared_trigger.is_some();
    let trigger = declared_trigger.unwrap_or_else(|| "ramplift_wunsch".to_string());
    (mode, platform, trigger, trigger_declared)
}

/// Where a passenger stands at the cash desk, its path point, and the heading (bus
/// frame) they face: between the desk top, where the money goes, and the driver.
fn cabin_desk(
    data: &PassengerCabin,
    points: &[Vec3],
    entries: &[Door],
) -> Option<(Vec3, Option<usize>, f64)> {
    data.ticket_sales.first().map(|ts| {
        let top = Vec3::from(ts.pos);
        let by_point = usize::try_from(ts.path_point)
            .ok()
            .and_then(|i| points.get(i).map(|p| (i, *p)))
            .filter(|(_, p)| (top.truncate() - p.truncate()).length() < 3.0);
        let (stand, pi) = match by_point {
            Some((i, p)) => (p, Some(i)),
            None => {
                // no usable path point: the nearest one on the entry floor, else the floor by the desk
                let floor = entries.first().map(|e| e.inside.z).unwrap_or(0.4);
                let near = points
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| (p.z - floor).abs() < 0.6)
                    .min_by(|a, b| {
                        (a.1.truncate() - top.truncate())
                            .length()
                            .total_cmp(&(b.1.truncate() - top.truncate()).length())
                    });
                match near {
                    Some((i, p)) => (*p, Some(i)),
                    None => (Vec3::new(top.x + 0.4, top.y, floor), None),
                }
            }
        };
        let target = match data.driver_positions.first() {
            Some(d) => (top + Vec3::from(d.pos)) * 0.5,
            None => top,
        };
        let d = target - stand;
        let face = if d.truncate().length() > 0.05 {
            (d.x as f64).atan2(d.y as f64).to_degrees()
        } else {
            -90.0
        };
        (stand, pi, face)
    })
}

/// The cabin's places, from every section's `[passpos]` in the unfolded frame.
pub(super) fn cabin_seats(
    places: &[(omsi_vehicle::cabin::PassPos, Vec3, usize, usize, usize)],
) -> Vec<Seat> {
    places
        .iter()
        .map(|(p, offset, omsi_seat, group, part)| {
            let pos = Vec3::from(p.pos) + *offset;
            let seated = p.height > 0.01;
            if p.wheelchair && seated {
                log::warn!(
                    "{{wheelchair}} on a seated [passpos] (seat height {}): ignored - a \
                     wheelchair bay is a standing place, seat height 0",
                    p.height
                );
            }
            if p.preferential && !seated {
                log::warn!("{{preferential}} on a standing [passpos]: ignored, it marks a seat");
            }
            let floor = if seated {
                let r = p.rot.to_radians();
                Vec3::new(
                    pos.x + r.sin() * SEAT_FRONT,
                    pos.y + r.cos() * SEAT_FRONT,
                    pos.z - p.height,
                )
            } else {
                pos
            };
            Seat {
                pos,
                floor,
                rot: p.rot,
                seated,
                height: p.height,
                omsi_seat: *omsi_seat,
                switch_var: p.switch_var.clone(),
                taken_var: p.taken_var.clone(),
                group: *group,
                wheelchair: p.wheelchair && !seated,
                preferential: p.preferential && seated,
                part: *part,
            }
        })
        .collect()
}

/// What passengers need to know about one vehicle type's cabin.
pub struct Cabin {
    /// A tram's or a train's: people get into those as soon as they roll slowly, all along
    /// the platform (see `ON_RAILS_SLOW`).
    pub rail: bool,
    /// This bus takes a wheelchair user on: the mod declares it accessible
    /// (`[accessible]` in the `.bus` file of one of its sections), or its
    /// accessibility system is complete and working and was recognised with
    /// no declaration (see `apply_access_signals`). Undeclared with no
    /// complete system, and `[accessible] 0`, do not.
    pub accessible: bool,
    /// How a wheelchair gets in (`[accessible_ramp]` of the section that declares the
    /// bus accessible, the first such section that declares a mode; step-free where
    /// none does).
    pub ramp_mode: RampMode,
    /// The `[mesh_ident]` of the lift platform (`[accessible_platform]`), where declared.
    pub platform_mesh: Option<String>,
    /// The trigger fired to ask for the ramp or lift (`[accessible_ramp_trigger]`,
    /// else the stock MAN NL/NG `ramplift.osc` trigger `ramplift_wunsch`, so a
    /// stock bus answers with no declaration beyond `[accessible]`).
    pub ramp_trigger: String,
    /// The mod named the trigger itself (`[accessible_ramp_trigger]`): the
    /// stock default `ramplift_wunsch` deploys the ramp only, so on a lift
    /// bus it is not fired where the mod did not name it.
    pub ramp_trigger_declared: bool,
    /// The accessibility vocabulary the mod already speaks (`*_pcd_request`,
    /// `klappsitz*`, stock/Brazilian ramp signals), detected when the cabin is
    /// put together; see `access_signals`. Empty until then, and on a bus
    /// showing none of it.
    pub access_signals: super::access_signals::AccessSignals,
    /// The accessible entry/exit where no bay path names one: the entry
    /// nearest the chosen system (the lift's or the ramp's own place,
    /// see `access_signals`), and the exit only where that same door is
    /// declared an exit too, set when the signals are taken in. A
    /// wheelchair user boards and alights by that one door - never by a
    /// stair door that happens to be nearer, and never by the other
    /// system's door.
    pub access_entry: Option<usize>,
    pub access_exit: Option<usize>,
    /// The checked `[wheelchair_path]`s, by the bay each serves. A bay without one is
    /// still reserved for a wheelchair user, who then walks the ordinary path network
    /// to it.
    pub wheelchair_paths: Vec<WheelchairPath>,
    pub data: PassengerCabin,
    pub graph: PathGraph,
    pub links: Vec<(i32, i32, bool)>,
    /// Each link's footstep sounds: its section's `[stepsoundpack]` named by the link's
    /// `[next_stepsound]` (index into `step_packs`), none where the paths.cfg gives none -
    /// Omsi.exe hears no steps there - and on the joint between two sections.
    pub link_pack: Vec<Option<usize>>,
    pub step_packs: Vec<Arc<[String]>>,
    pub entries: Vec<Door>,
    pub exits: Vec<Door>,
    /// Where a passenger stands at the cash desk, its path point, and the heading (bus
    /// frame) they face: between the desk top, where the money goes, and the driver.
    pub desk: Option<(Vec3, Option<usize>, f64)>,
    pub seats: Vec<Seat>,
    /// The sections (one for a rigid bus), front first; everything above is in the
    /// unfolded frame of the front section.
    pub parts: Vec<CabinPart>,
    /// How many groups of sections people walk between (one but where a trailer hangs on
    /// that nobody walks into from the bus, #718), and each path point's group: a passenger
    /// gets in, rides and gets out within one.
    pub groups: usize,
    pub point_group: Vec<usize>,
    /// Each link's room height (`[next_roomheight]`; 2 m before any).
    pub link_room: Vec<f32>,
    /// The routing tables of the path network (sub_72410c).
    pub routes: Vec<Vec<RouteLink>>,
    /// The validators and the cash desk: (path point, device). Omsi.exe keeps one of each,
    /// the last of the file (cabin +0x14/+0x18, +0x28/+0x2c); every `[stamper]` of every
    /// section is kept here, and a passenger stamps at the one nearest the door they came
    /// in by (`Cabin::nearest_stamper`, #722) - with one, that one.
    pub stampers: Vec<(Option<usize>, Vec3)>,
    pub sale: Option<(Option<usize>, Vec3)>,
    /// Where the money goes (+0x38) and where the change is taken from (+0x58), with the
    /// money point's spread.
    pub money_point: Option<Vec3>,
    pub money_var: Option<(Vec3, [f32; 2], Option<String>)>,
    pub change_point: Option<Vec3>,
}

/// The people on each seat by the scripts' numbers (`Seat::omsi_seat`, the `[drivpos]`
/// counted with the `[passpos]`), from the places (indices into `seats`) taken by people
/// sitting there. (Counted by the `[passpos]` alone, every seat of a cabin with the
/// driver's place first was one off: a tip-up seat folded down under the next one.)
pub fn seat_numbers(seats: &[Seat], sitting: impl Iterator<Item = usize>) -> Vec<u32> {
    let n = seats.iter().map(|s| s.omsi_seat + 1).max().unwrap_or(0);
    let mut out = vec![0u32; n];
    for k in sitting {
        if let Some(c) = seats.get(k).and_then(|s| out.get_mut(s.omsi_seat)) {
            *c += 1;
        }
    }
    out
}

/// The places of a bus its scripts have switched off: a `[passpos]` naming a variable of
/// its own that is 0 now (#721), by index into the cabin's.
/// (A place in a section of its own without an entry or without an exit is off too: nobody
/// could get there, or out of it again, #718.)
pub fn places_off(v: &VehicleInstance, cabin: &Cabin) -> Vec<bool> {
    let unreached = |g: usize| {
        cabin.groups > 1
            && (!cabin.entries.iter().any(|e| e.group == g)
                || !cabin.exits.iter().any(|e| e.group == g))
    };
    cabin
        .seats
        .iter()
        .map(|s| {
            s.switch_var
                .as_deref()
                .and_then(|n| v.var(n))
                .is_some_and(|x| x == 0.0)
                || unreached(s.group)
        })
        .collect()
}

/// The occupancy variables of the places of bus `bn` that name one (#721), and whether
/// somebody is on each: a rider at that place (`sitting`: the places of its riders there).
pub fn places_taken(bn: &BusNow, sitting: &[(BusId, usize)]) -> Vec<(String, bool)> {
    places_taken_in(bn, &sitting.iter().copied().collect())
}

pub fn places_taken_in(bn: &BusNow, occupied: &HashSet<(BusId, usize)>) -> Vec<(String, bool)> {
    bn.cabin
        .seats
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            s.taken_var
                .as_ref()
                .map(|n| (n.clone(), occupied.contains(&(bn.id, k))))
        })
        .collect()
}

/// Which doorways of bus `bn` somebody stands in (entries, exits; see `Door::in_doorway`):
/// of the people `at` (inside a bus and where in its frame, or where in the world), its
/// riders and those outside close enough to it.
pub fn doorways_taken(bn: &BusNow, at: &[(Option<BusId>, DVec3)]) -> (Vec<bool>, Vec<bool>) {
    doorways_taken_partitioned(
        bn,
        at.iter()
            .filter_map(|(bus, pos)| (*bus == Some(bn.id)).then_some(pos)),
        at.iter()
            .filter_map(|(bus, pos)| bus.is_none().then_some(pos)),
    )
}

pub fn door_reach(bn: &BusNow) -> f64 {
    // (beyond the bus's own length round its origin nobody outside can be in a doorway)
    bn.half.length()
        + bn.centre.length()
        + bn.trailers
            .iter()
            .map(|t| t.offset.length() as f64)
            .fold(0.0, f64::max)
        + 2.0
}

pub fn doorways_taken_partitioned<'a>(
    bn: &BusNow,
    aboard: impl IntoIterator<Item = &'a DVec3>,
    outside: impl IntoIterator<Item = &'a DVec3>,
) -> (Vec<bool>, Vec<bool>) {
    let mut entries = vec![false; bn.cabin.entries.len()];
    let mut exits = vec![false; bn.cabin.exits.len()];
    let reach = door_reach(bn);
    let mut mark = |local: Vec3| {
        for (k, d) in bn.cabin.entries.iter().enumerate() {
            entries[k] |= d.in_doorway(local);
        }
        for (k, d) in bn.cabin.exits.iter().enumerate() {
            exits[k] |= d.in_doorway(local);
        }
    };
    for pos in aboard {
        mark(pos.as_vec3());
    }
    for pos in outside {
        if (*pos - bn.pos).truncate().length() < reach {
            mark(bn.to_local(*pos));
        }
    }
    (entries, exits)
}

/// A section of an articulated bus in its cabin's unfolded frame.
#[derive(Debug, Clone, Copy)]
pub struct CabinPart {
    /// Where the section's own origin lies.
    pub offset: Vec3,
    /// The unfolded y of the joint in front of it (the front section: none, +inf).
    pub joint_y: f32,
    /// Its model faces the other way from the front section's (a car coupled turned round):
    /// its own points are turned about its origin into the cabin.
    pub turned: bool,
    /// A rail car with a saloon of its own: its people are carried by it alone, up to the
    /// joint, with no blending into the car in front (see [`behind`]).
    pub step: bool,
}

/// One vehicle of a coupled train as a cabin is put together from it: its definition, its
/// origin in the front vehicle's unfolded frame, the unfolded y of its front joint, and
/// whether its model faces the other way from the front vehicle's.
pub type TrainPart<'a> = (&'a omsi_vehicle::Vehicle, Vec3, f32, bool);

/// A door as `Cabin::load_train` gathers it: merged path point or -1, sells tickets,
/// `{withbutton}`, half width of the section, group, part (see `Door::part`).
type EntryPoint = (i32, bool, bool, f32, usize, (usize, usize));

/// A section cabin's links to the vehicle in front and to the one behind (`[linkToNextVeh]`,
/// `[linkToPrevVeh]`): the other way round in a car coupled turned round.
fn front_and_rear(cab: &PassengerCabin, turned: bool) -> (Option<i32>, Option<i32>) {
    match turned {
        true => (cab.link_to_prev_veh, cab.link_to_next_veh),
        false => (cab.link_to_next_veh, cab.link_to_prev_veh),
    }
}

/// A point of a section's own model frame in the cabin's axes (turned round about its
/// origin where the section is).
pub fn turn_point(p: Vec3, turned: bool) -> Vec3 {
    if turned {
        Vec3::new(-p.x, -p.y, p.z)
    } else {
        p
    }
}

/// A place of a section's cabin turned round with it (see [`turn_point`]): it faces the
/// other way too.
fn turn_place(p: &omsi_vehicle::cabin::PassPos, turned: bool) -> omsi_vehicle::cabin::PassPos {
    let mut p = p.clone();
    if turned {
        p.pos = turn_point(Vec3::from(p.pos), true).into();
        p.rot += 180.0;
    }
    p
}

/// The sections of `v` passengers can walk through, front first: the vehicle and every coupled
/// part behind it. A part coupled the wrong way round (hung on by its back) is turned round into
/// the cabin.
pub fn train_parts(v: &VehicleInstance) -> Vec<TrainPart<'_>> {
    let lead_turn = crate::vehicle::body_reversed(&v.ty.def, false);
    let mut out: Vec<TrainPart<'_>> = vec![(&v.ty.def, Vec3::ZERO, f32::INFINITY, false)];
    let (mut origin, mut prev_turned) = (Vec3::ZERO, false);
    // where the body in front ends at the back (unfolded y), by its bounding box
    let mut rear_edge = body_edges(&v.ty.def, origin, prev_turned).map(|e| e.0);
    for t in &v.trailers {
        let turned = crate::vehicle::body_reversed(&t.ty.def, t.reversed) != lead_turn;
        let (back, front) = t.couplings();
        let joint = origin + turn_point(back, prev_turned);
        origin = joint - turn_point(front, turned);
        let edges = body_edges(&t.ty.def, origin, turned);
        // Cars joined along the track (a tram's) have their couplings at their middles, and a
        // joint there would put the front half of the rear car in the front one's frame: the
        // joint of their saloons is where their bodies meet. (The same where a rail car's
        // joint lies inside the car in front: the couplings of a rail train are distances
        // along the track - the KT8C5's front car declares its rear coupling at its front
        // bogie, 3.29 m ahead of its middle - and a joint there carried the whole front car's
        // people in the frame of the car behind, which swings out of the front car's in a bend.)
        let joint_y = match (rear_edge, edges) {
            (Some(rear), Some((_, front_edge)))
                if joint.y < front_edge - 0.5
                    || (t.ty.def.is_rail() && joint.y > rear + 0.5) =>
            {
                (rear + front_edge) * 0.5
            }
            _ => joint.y,
        };
        rear_edge = edges.map(|e| e.0);
        out.push((&t.ty.def, origin, joint_y, turned));
        prev_turned = turned;
    }
    out
}

/// Where the doors of `v` are, just outside them, as each of its sections has them in its own
/// frame (the front one first).
pub fn door_points(v: &VehicleInstance) -> Vec<Vec<Vec3>> {
    let parts = train_parts(v);
    let Some(c) = Cabin::load_train(&parts) else {
        return Vec::new();
    };
    let doors = || c.entries.iter().chain(&c.exits).map(|d| d.outside);
    parts
        .iter()
        .map(|(_, offset, _, turned)| doors().map(|d| turn_point(d - *offset, *turned)).collect())
        .collect()
}

/// The back and front ends (unfolded y) of a body by its bounding box, `None` without one.
fn body_edges(def: &omsi_vehicle::Vehicle, origin: Vec3, turned: bool) -> Option<(f32, f32)> {
    let bb = def.bounding_box?;
    let centre = origin.y + if turned { -bb[4] } else { bb[4] };
    Some((centre - bb[1] * 0.5, centre + bb[1] * 0.5))
}

impl Cabin {
    /// The open entry beside entry `k`, itself shut: the other wing of a double door, whose
    /// wings have a path point each.
    pub fn open_wing_beside(&self, k: usize, open: &[bool]) -> Option<usize> {
        const WINGS_APART: f32 = 1.2;
        let is_open = |j: usize| open.get(j).copied().unwrap_or(false);
        let own = self.entries.get(k).filter(|_| !is_open(k))?;
        self.entries.iter().enumerate().position(|(j, d)| {
            is_open(j)
                && d.part.0 == own.part.0
                && d.side == own.side
                && d.inside.distance(own.inside) < WINGS_APART
        })
    }

    /// The cabin of a train of vehicles (see [`train_parts`]): the front one's, with the
    /// sections behind joined on that have a cabin and a path network. A part without them
    /// between two cars (a bogie frame) is passed over: the cars behind it are entered by
    /// their own doors.
    pub fn load_train(parts: &[TrainPart<'_>]) -> Option<Cabin> {
        let (lead, _, _, _) = parts.first()?;
        let load_cabin = |def: &omsi_vehicle::Vehicle| -> Option<PassengerCabin> {
            let rel = def.passenger_cabin.as_ref()?;
            PassengerCabin::load(&omsi_cfg::resolve_path(def.dir(), rel))
                .map_err(|e| log::warn!("{e}"))
                .ok()
        };
        let load_paths = |def: &omsi_vehicle::Vehicle| {
            def.paths.as_ref().and_then(|rel| {
                omsi_vehicle::VehiclePaths::load(&omsi_cfg::resolve_path(def.dir(), rel))
                    .map_err(|e| log::warn!("{e}"))
                    .ok()
            })
        };
        let data = load_cabin(lead)?;
        let mut points: Vec<Vec3> = Vec::new();
        let mut links: Vec<(i32, i32, bool)> = Vec::new();
        let mut link_pack: Vec<Option<usize>> = Vec::new();
        let mut link_room: Vec<f32> = Vec::new();
        let mut step_packs: Vec<Arc<[String]>> = Vec::new();
        // (merged path point or -1, sells tickets, {withbutton}, half width of the section,
        // group)
        let mut entry_points: Vec<EntryPoint> = Vec::new();
        let mut exit_points: Vec<(i32, f32, usize, (usize, usize))> = Vec::new();
        let mut places: Vec<(omsi_vehicle::cabin::PassPos, Vec3, usize, usize, usize)> = Vec::new();
        let mut raw_paths: Vec<RawWheelchairPath> = Vec::new();
        let mut group = 0usize;
        let mut point_group: Vec<usize> = Vec::new();
        // (the script seat numbers of the sections in front)
        let mut seat_base = 0usize;
        let mut cabin_parts: Vec<CabinPart> = Vec::new();
        // the parts passed over (`cabin_parts` counts as the train's vehicles do)
        let mut passed: Vec<usize> = Vec::new();
        // (per section: a rail car with a saloon of its own, see below)
        let mut rail_own: Vec<bool> = Vec::new();
        // (the rearmost and the foremost unfolded y of what each section has: its path points
        // and places)
        let mut extents: Vec<Option<(f32, f32)>> = Vec::new();
        let mut stampers: Vec<(Option<usize>, Vec3)> = Vec::new();
        // the point of the section in front that leads on to the next one, and that one as
        // its cabin gives it (`[linkToPrevVeh]`)
        let mut rear_link: Option<usize> = None;
        let mut rear_declared: Option<usize> = None;
        for (k, (def, offset, joint_y, turned)) in parts.iter().enumerate() {
            let turned = *turned;
            let place = |p: Vec3| turn_point(p, turned) + *offset;
            let cab = if k == 0 {
                Some(data.clone())
            } else {
                load_cabin(def)
            };
            let Some(cab) = cab else {
                passed.push(k);
                cabin_parts.push(CabinPart {
                    offset: *offset,
                    joint_y: *joint_y,
                    turned,
                    step: false,
                });
                extents.push(None);
                rail_own.push(false);
                (rear_link, rear_declared) = (None, None);
                continue;
            };
            // a part nobody gets into, sits in or walks through (a tram's bogie, listed behind
            // its car with the stub cabin `passengercabin_other.cfg`) ends the train's
            // saloons: its frame would otherwise carry the people near it. (A joint section
            // with no doors or seats but its `[linkToPrevVeh]` / `[linkToNextVeh]`, the CAF
            // Urbos's, is walked through.)
            let walkable = cab.link_to_next_veh.is_some() || cab.link_to_prev_veh.is_some();
            if k > 0
                && !walkable
                && cab.entries.is_empty()
                && cab.exits.is_empty()
                && cab.pass_positions.is_empty()
            {
                break;
            }
            let (own, own_links, own_steps, own_packs, own_rooms): (
                Vec<Vec3>,
                Vec<(i32, i32, bool)>,
                Vec<i32>,
                Vec<Vec<String>>,
                Vec<f32>,
            ) = match load_paths(def) {
                Some(p) => (
                    p.points.iter().map(|q| place(Vec3::from(q.pos))).collect(),
                    p.links,
                    p.link_step_sound,
                    p.step_sound_packs,
                    p.link_room_height,
                ),
                None => (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()),
            };
            let base = points.len();
            let valid = |i: i32| (i >= 0 && (i as usize) < own.len()).then_some(base + i as usize);
            let end = |front: bool| {
                (0..own.len())
                    .filter(|i| own[*i].x.abs() < 0.6)
                    .max_by(|a, b| {
                        if front {
                            own[*a].y.total_cmp(&own[*b].y)
                        } else {
                            own[*b].y.total_cmp(&own[*a].y)
                        }
                    })
                    .map(|i| base + i)
            };
            let mut step = false;
            if k > 0 {
                // through the joint: from the front section's [linkToPrevVeh] point to this
                // one's [linkToNextVeh] point (the frontmost aisle point when it has none). A
                // trailer's hitch (`[coupling_front_character]` type 0, a lorry's coupling) is
                // no bellows: walked through only where both cabins give those points, as
                // Omsi.exe joins coupled cabins (0x7d172c) - joined at the aisle's ends, the
                // passengers of a bus walked through its back wall into the trailer behind
                // (two cars back to back: walked between only where both cabins give a link;
                // a rail car is no bellows either: the T5C5's two cars have separate saloons)
                let hitch = turned
                    || def.is_rail()
                    || def.coupling_front_character.is_some_and(|c| c[3] == 0.0);
                let front = front_and_rear(&cab, turned)
                    .0
                    .and_then(valid)
                    .or_else(|| if hitch { None } else { end(true) });
                match (if hitch { rear_declared } else { rear_link }, front) {
                    (Some(a), Some(b)) => {
                        links.push((a as i32, b as i32, false));
                        link_pack.push(None);
                        link_room.push(2.0);
                    }
                    // no way through: a section of its own, which people get into and out
                    // of by its own doors and ride in (#718; it stayed empty)
                    _ if !own.is_empty() => {
                        group += 1;
                        step = def.is_rail();
                    }
                    // nowhere to walk in it
                    _ => {
                        passed.push(k);
                        cabin_parts.push(CabinPart {
                            offset: *offset,
                            joint_y: *joint_y,
                            turned,
                            step: false,
                        });
                        extents.push(None);
                        rail_own.push(false);
                        (rear_link, rear_declared) = (None, None);
                        continue;
                    }
                }
            }
            // A rail car with a saloon of its own carries its people alone, linked to the car in
            // front by a walkway or not (the KT8C5's modules are linked, the T5C5's cars are
            // not): its people stay in its frame up to the joint, and never ride in the frame
            // of the neighbouring car, which swings out of it in a bend.
            let own_saloon = k > 0 && def.is_rail() && !own.is_empty();
            if own_saloon {
                step = true;
            }
            rail_own.push(own_saloon);
            points.extend(own.iter().copied());
            point_group.extend(std::iter::repeat_n(group, own.len()));
            links.extend(
                own_links
                    .iter()
                    .map(|(a, b, o)| (a + base as i32, b + base as i32, *o)),
            );
            let pack_base = step_packs.len();
            link_pack.extend((0..own_links.len()).map(|i| {
                let n = own_steps.get(i).copied().unwrap_or(-1);
                (n >= 0 && (n as usize) < own_packs.len()).then(|| pack_base + n as usize)
            }));
            step_packs.extend(own_packs.into_iter().map(Arc::from));
            link_room
                .extend((0..own_links.len()).map(|i| own_rooms.get(i).copied().unwrap_or(2.0)));
            rear_declared = front_and_rear(&cab, turned).1.and_then(valid);
            rear_link = rear_declared.or_else(|| end(false));
            let half = def
                .bounding_box
                .map(|b| b[0] * 0.5)
                .unwrap_or_else(|| own.iter().map(|p| p.x.abs()).fold(1.2, f32::max));
            let shift = |i: i32| valid(i).map(|m| m as i32).unwrap_or(-1);
            entry_points.extend(cab.entries.iter().enumerate().map(|(n, e)| {
                (
                    shift(e.path_point),
                    !e.no_ticket_sale,
                    e.with_button,
                    half,
                    group,
                    (cabin_parts.len(), n),
                )
            }));
            exit_points.extend(
                cab.exits
                    .iter()
                    .enumerate()
                    .map(|(n, e)| (shift(*e), half, group, (cabin_parts.len(), n))),
            );
            let place_base = places.len();
            places.extend(cab.pass_positions.iter().map(|p| {
                (
                    turn_place(p, turned),
                    *offset,
                    seat_base + p.file_index,
                    group,
                    cabin_parts.len(),
                )
            }));
            // this section's `[wheelchair_path]`s, with its doors and bays to check them
            // against once every section is in (the points already the merged cabin's)
            if !cab.wheelchair_paths.is_empty() {
                let doors: Vec<usize> = cab
                    .entries
                    .iter()
                    .map(|e| e.path_point)
                    .chain(cab.exits.iter().copied())
                    .filter_map(valid)
                    .collect();
                let bays: Vec<usize> = cab
                    .pass_positions
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.wheelchair && p.height <= 0.01)
                    .map(|(n, _)| place_base + n)
                    .collect();
                raw_paths.extend(cab.wheelchair_paths.iter().map(|path| RawWheelchairPath {
                    points: path.iter().map(|i| valid(*i)).collect(),
                    doors: doors.clone(),
                    bays: bays.clone(),
                }));
            }
            stampers.extend(
                cab.stampers
                    .iter()
                    .map(|st| (valid(st.path_point), place(Vec3::from(st.pos)))),
            );
            seat_base += cab.pass_positions.len() + cab.driver_positions.len();
            extents.push(
                own.iter()
                    .map(|p| p.y)
                    .chain(
                        cab.pass_positions
                            .iter()
                            .map(|p| place(Vec3::from(p.pos)).y),
                    )
                    .fold(None, |e: Option<(f32, f32)>, y| {
                        Some(e.map_or((y, y), |(lo, hi)| (lo.min(y), hi.max(y))))
                    }),
            );
            cabin_parts.push(CabinPart {
                offset: *offset,
                joint_y: *joint_y,
                turned,
                step,
            });
        }
        // (nobody is ever in a part passed over: the car in front of it reaches to the one
        // behind it, and those at the end of the train are left out)
        while passed.last() == Some(&(cabin_parts.len() - 1)) {
            passed.pop();
            cabin_parts.pop();
            extents.pop();
            rail_own.pop();
        }
        for &k in passed.iter().rev() {
            cabin_parts[k].joint_y = cabin_parts[k + 1].joint_y;
        }
        // The saloon of a rail car with one of its own ends where the saloon is, not where a
        // bounding box says: the T5c5k_2.bus carries the bogie's (2.8 m long), which put the
        // joint 3 m inside the rear car and had the people at its door nearest the front car
        // ride along with the front car. Halfway between the last point of the saloon in front
        // and the first of this one, where they leave a gap.
        for j in 1..cabin_parts.len() {
            if !cabin_parts[j].step {
                continue;
            }
            if let (Some((rear, _)), Some((_, front))) = (extents[j - 1], extents[j]) {
                // (a saloon joined to the one in front by a walkway too: the joint lies
                // between the two saloons whether a gap is left or not)
                if rear > front || rail_own[j] {
                    cabin_parts[j].joint_y = (rear + front) * 0.5;
                }
            }
        }
        let graph = PathGraph::new(points.clone(), &links);
        // (the side of the road the stops are on: where a door's own point does not tell)
        let kerb = if LEFT_HAND.load(std::sync::atomic::Ordering::Relaxed) {
            -1.0f32
        } else {
            1.0
        };
        // (path point, sells tickets, button, half width, group, part)
        let door = |(pp, sells, button, half_width, group, part): EntryPoint| -> Door {
            let point = (pp >= 0 && (pp as usize) < points.len()).then_some(pp as usize);
            let inside =
                point
                    .map(|i| points[i])
                    .unwrap_or(Vec3::new(kerb * (half_width - 0.1), 4.0, 0.4));
            // A door's side is the side of its entry point; one in the middle of the aisle
            // (or none) is taken to open to the kerb - on the left where the traffic keeps
            // left. (Always the right: a UK bus whose entry point lies on the aisle had the
            // people come to its door from the road side, round the bus.)
            let side = if inside.x.abs() < 0.6 {
                kerb
            } else if inside.x >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let outside = Vec3::new(side * (half_width + DOOR_OUT), inside.y, 0.0);
            // the aisle point next to the door: its neighbour nearest the middle
            let wait_point = point
                .and_then(|i| {
                    graph
                        .neighbours(i)
                        .into_iter()
                        .min_by(|a, b| points[*a].x.abs().total_cmp(&points[*b].x.abs()))
                })
                .filter(|&w| (points[w].x - inside.x).abs() > 0.3);
            // (no aisle point linked beside the door - the W906's door steps lead straight on
            // along it: the nearest path point off the door's line, else a step inwards)
            let wait = wait_point.map(|w| points[w]).unwrap_or_else(|| {
                points
                    .iter()
                    .filter(|p| {
                        (p.x - inside.x).abs() > 0.3
                            && (p.truncate() - inside.truncate()).length() < 1.2
                            && (p.z - inside.z).abs() < 0.6
                    })
                    .min_by(|a, b| {
                        (a.truncate() - inside.truncate())
                            .length()
                            .total_cmp(&(b.truncate() - inside.truncate()).length())
                    })
                    .copied()
                    .unwrap_or(Vec3::new(inside.x - side * 0.7, inside.y, inside.z))
            });
            Door {
                inside,
                point,
                outside,
                side,
                queue_dir: -1.0,
                sells,
                button,
                wait,
                group,
                part,
            }
        };
        let mut entries: Vec<Door> = entry_points.iter().map(|e| door(*e)).collect();
        let exits: Vec<Door> = exit_points
            .iter()
            .map(|&(pp, half, g, part)| door((pp, false, false, half, g, part)))
            .collect();
        // two leaves of one door: the queue of the front leaf runs forwards, the other's back,
        // so that the two lines do not stand in each other
        for i in 0..entries.len() {
            let partner = (0..entries.len()).find(|&j| {
                j != i
                    && entries[j].side == entries[i].side
                    && (entries[j].inside.y - entries[i].inside.y).abs() < 1.4
            });
            entries[i].queue_dir = match partner {
                Some(j) if entries[j].inside.y < entries[i].inside.y => 1.0,
                _ => -1.0,
            };
        }
        let desk = cabin_desk(&data, &points, &entries);
        let seats = cabin_seats(&places);
        let wheelchair_paths =
            checked_wheelchair_paths(raw_paths, &points, &seats, &entries, &exits);
        let (ramp_mode, platform_mesh, ramp_trigger, ramp_trigger_declared) =
            ramp_declaration(parts);
        let routes = build_routes(graph.points.len(), &links);
        let point_of = |i: i32| usize::try_from(i).ok().filter(|i| *i < graph.points.len());
        let sale = data
            .ticket_sales
            .last()
            .map(|st| (point_of(st.path_point), Vec3::from(st.pos)));
        let money_point = data.money_points.last().map(|m| Vec3::from(m.pos));
        let money_var = data
            .money_points
            .last()
            .map(|m| (Vec3::from(m.pos), m.var, m.parent.clone()));
        let change_point = data.change_points.last().map(|m| Vec3::from(m.pos));
        Some(Cabin {
            rail: lead.is_rail(),
            accessible: accessible_declared(parts.iter().map(|(def, ..)| &def.accessible)),
            ramp_mode,
            platform_mesh,
            ramp_trigger,
            ramp_trigger_declared,
            access_signals: Default::default(),
            access_entry: None,
            access_exit: None,
            wheelchair_paths,
            data,
            graph,
            links,
            link_pack,
            step_packs,
            entries,
            exits,
            desk,
            seats,
            parts: cabin_parts,
            groups: group + 1,
            point_group,
            link_room,
            routes,
            stampers,
            sale,
            money_point,
            money_var,
            change_point,
        })
    }

    /// Take in the accessibility vocabulary the bus already speaks, detected
    /// from its sections' types (`access_signals::detect`), once, when the
    /// cabin is put together - the cabin is cached, so the log lines below
    /// are said once per vehicle. A complete system on a bus declaring
    /// nothing is recognised as accessible, with its ramp or lift mode
    /// inferred and no bay invented (the standing place by a door is used,
    /// as on a declared bus with no bay). Strong signs of an incomplete
    /// system earn one warning suggesting `[accessible] 1`. An explicit
    /// `[accessible] 0` is never overruled.
    pub fn apply_access_signals(
        &mut self,
        signals: super::access_signals::AccessSignals,
        declared: Option<bool>,
        ramp_declared: bool,
        name: &str,
    ) {
        if let Some(system) = signals.recognised(declared) {
            self.accessible = true;
            if !ramp_declared {
                self.ramp_mode = if system.is_lift() {
                    RampMode::Lift
                } else {
                    RampMode::Ramp
                };
            }
            log::info!(
                "{name}: recognised as wheelchair-accessible by {} - no [accessible] declared, none needed",
                system.label()
            );
        } else if signals.warn_undeclared(declared) {
            log::warn!(
                "{name}: shows {} but declares no [accessible] and has no complete                  ramp/lift system, so wheelchair users let it go; declare [accessible] 1                  (and a bay) if it is meant to take them",
                signals.strong.join(", ")
            );
        } else if declared == Some(true) && !ramp_declared {
            // declared accessible with a complete system but no mode: wait for
            // its ramp or lift rather than boarding step-free through it
            if let Some(system) = signals.complete {
                self.ramp_mode = if system.is_lift() {
                    RampMode::Lift
                } else {
                    RampMode::Ramp
                };
            }
        }
        // Both stock systems complete: whichever the driver puts out is taken, each at its
        // own door, a bus declaring `[accessible_ramp] 1` included - it left the lift at the
        // front lowered for nobody, and boarded there as soon as the middle ramp was out.
        if signals.stock_ramp_too && self.ramp_mode == RampMode::Ramp {
            self.ramp_mode = RampMode::Lift;
            self.platform_mesh = None;
            // (the trigger named is the ramp's: not for asking the lift out)
            self.ramp_trigger_declared = false;
        }
        // The chosen system governs the whole crossing: its platform, its
        // door, and (below) its trigger. A bus carrying both systems -
        // the stock MAN's front lift and middle ramp - boards by the one
        // the mode names, and the other's place is never consulted.
        let place = match self.ramp_mode {
            RampMode::Lift => Some(&signals.lift_place),
            RampMode::Ramp => Some(&signals.ramp_place),
            RampMode::StepFree => None,
        };
        if let Some(place) = place {
            if self.platform_mesh.is_none() {
                self.platform_mesh = place.platform_mesh.clone();
            }
            if let Some(at) = place.at {
                // the system's centre, carried from its section's frame
                // into the cabin's
                let at = self
                    .parts
                    .get(place.part)
                    .map(|part| turn_point(at, part.turned) + part.offset)
                    .unwrap_or(at);
                let nearest = |doors: &[Door]| {
                    doors
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            a.inside.distance(at).total_cmp(&b.inside.distance(at))
                        })
                        .map(|(k, _)| k)
                };
                // Where they board is where they get off: one physical
                // door, the entry nearest the system, and the exit only
                // where that door is declared an exit too. The stock MAN
                // declares entries at the front (the lift) and exits at
                // the middle (the ramp): the nearest exit sent alighting
                // to the ramp door. With no exit there, alighting is by
                // the entry door itself (see `access`).
                // Where the system stands at a doorway declared an exit only (a ramp at the
                // middle door), it is that door both ways: never an entry it does not serve.
                self.access_entry =
                    nearest(&self.entries).filter(|&k| !self.exit_serves(at, &self.entries[k]));
                self.access_exit = match self.access_entry {
                    Some(k) => {
                        let door = &self.entries[k];
                        self.exits.iter().position(|e| {
                            (door.point.is_some() && e.point == door.point)
                                || e.inside.distance(door.inside) < 0.9
                        })
                    }
                    None => nearest(&self.exits),
                };
            }
        }
        // the stock default trigger deploys the stock ramp only: on a lift
        // bus whose mod did not name a trigger, firing it would ask the
        // other system out while boarding by this one
        if self.ramp_mode == RampMode::Lift && !self.ramp_trigger_declared {
            self.ramp_trigger.clear();
        }
        let mut signals = signals;
        signals.tip_up_seats = self.tip_up_seats(&signals.tip_up_numbers);
        if self.ramp_mode == RampMode::Ramp && signals.manual_ramps.len() > 1 {
            signals.ramp_doors = self.ramp_doors(&signals.manual_ramps);
        }
        if self.ramp_mode == RampMode::Lift && signals.stock_ramp_too {
            signals.middle_ramp = self.middle_ramp(&signals.ramp_place);
        }
        self.access_signals = signals;
    }

    /// A manual ramp at each side, each at the door nearest it (the entry,
    /// else the exit): the Millennium's left ramp at its BRT door, its right
    /// one at the street door. Where two ramps come to one door, one is kept.
    fn ramp_doors(
        &self,
        ramps: &[super::access_signals::SystemPlace],
    ) -> Vec<super::access_signals::RampDoor> {
        let mut out: Vec<super::access_signals::RampDoor> = Vec::new();
        for ramp in ramps {
            let Some(at) = ramp.at else {
                continue;
            };
            let at = self
                .parts
                .get(ramp.part)
                .map(|part| turn_point(at, part.turned) + part.offset)
                .unwrap_or(at);
            let nearest = |doors: &[Door]| {
                doors
                    .iter()
                    .filter(|d| d.point.is_some())
                    .min_by(|a, b| a.inside.distance(at).total_cmp(&b.inside.distance(at)))
                    .and_then(|d| d.point)
            };
            let entry = nearest(&self.entries).filter(|point| {
                !self
                    .entries
                    .iter()
                    .any(|d| d.point == Some(*point) && self.exit_serves(at, d))
            });
            if let Some(point) = entry.or_else(|| nearest(&self.exits))
                && !out.iter().any(|d| d.point == point)
            {
                out.push(super::access_signals::RampDoor {
                    point,
                    ready_var: ramp.ready_var,
                });
            }
        }
        out
    }

    /// The seats the tip-up seat scripts read (by script number), each with
    /// the wheelchair bay nearest it.
    fn tip_up_seats(&self, numbers: &[usize]) -> Vec<(usize, usize)> {
        let bays: Vec<usize> = (0..self.seats.len())
            .filter(|&k| self.seats[k].wheelchair)
            .collect();
        (0..self.seats.len())
            .filter(|&k| self.seats[k].seated && numbers.contains(&self.seats[k].omsi_seat))
            .filter_map(|k| {
                let at = self.seats[k].floor;
                let bay = bays.iter().copied().min_by(|&a, &b| {
                    self.seats[a]
                        .floor
                        .distance(at)
                        .total_cmp(&self.seats[b].floor.distance(at))
                })?;
                Some((k, bay))
            })
            .collect()
    }

    /// Every point of the path network (Omsi.exe's list +0xc of the paths).
    pub fn all_points(&self) -> Vec<Option<usize>> {
        (0..self.graph.points.len()).map(Some).collect()
    }

    /// Whether the cabin declares a wheelchair bay (`{wheelchair}`): where it does, a
    /// wheelchair user takes a bay and nothing else; where it does not, an accessible
    /// bus keeps the old behaviour (a standing place by a door).
    pub fn has_bay(&self) -> bool {
        self.seats.iter().any(|s| s.wheelchair)
    }

    /// The checked `[wheelchair_path]` serving place `seat`, where one was declared.
    pub fn bay_path(&self, seat: usize) -> Option<&WheelchairPath> {
        self.wheelchair_paths.iter().find(|p| p.bay == seat)
    }

    /// The path point of the accessible door for place `seat`: the bay
    /// path's door, else the door by the chosen system. Boarding and
    /// alighting are by this one door, in reverse, by the same system -
    /// entry, exit, or both as the cabin declares it.
    pub fn accessible_door_point(&self, seat: Option<usize>) -> Option<usize> {
        if let Some(path) = seat.and_then(|k| self.bay_path(k)) {
            return path.points.first().copied();
        }
        self.access_entry
            .and_then(|k| self.entries.get(k))
            .and_then(|d| d.point)
            .or_else(|| {
                self.access_exit
                    .and_then(|k| self.exits.get(k))
                    .and_then(|d| d.point)
            })
    }

    /// The entry a wheelchair user with place `seat` boards by: the entry
    /// at the accessible door point, where that door is declared an
    /// entry. None: the door is exit-only, or no restriction.
    pub fn accessible_entry(&self, seat: Option<usize>) -> Option<usize> {
        match self.accessible_door_point(seat) {
            Some(point) => self.entries.iter().position(|d| d.point == Some(point)),
            None => self.access_entry,
        }
    }

    /// The exit they get off by, likewise: the exit at the same door
    /// point they boarded by, where that door is declared an exit. None:
    /// they get off by the entry door itself - never by a nearer stair
    /// door, and never by the other system's door.
    pub fn accessible_exit(&self, seat: Option<usize>) -> Option<usize> {
        match self.accessible_door_point(seat) {
            Some(point) => self.exits.iter().position(|d| d.point == Some(point)),
            None => self.access_exit,
        }
    }
}

/// A bus as the passengers see it this frame.
#[derive(Clone)]
pub struct BusNow {
    pub id: BusId,
    pub next_stop: Option<RequestStop>,
    pub cabin: Arc<Cabin>,
    pub pos: DVec3,
    pub rot: Mat4,
    pub heading: f64,
    /// m/s, forwards.
    pub speed: f64,
    pub entry_open: Vec<bool>,
    pub exit_open: Vec<bool>,
    /// The ramp or lift is ready to cross (`PAX_Ramp_Ready` as the script reports it;
    /// always true step-free, always false where a ramp/lift bus's script never
    /// reports it - its wheelchair users then wait, and give up, rather than cross
    /// onto a ramp that may not be there).
    pub ramp_ready: bool,
    /// Each ramp's own ready where the bus has one at each side
    /// (`ramp_doors_ready_of`): empty, the ramp's is `ramp_ready`.
    pub ramp_doors_ready: Vec<bool>,
    /// The lift platform mesh's transform in the cabin frame this frame
    /// (`[accessible_platform]`), where the mod declares one and it was found.
    pub ramp_anchor: Option<Mat4>,
    /// Where the lift platform stands (`lift_at_of`), on a lift bus that
    /// reports it: down at the ground, up at the floor, or in transit.
    pub lift_at: Option<super::access_signals::LiftAt>,
    /// The doors a walker may use (another player's bus: its doors as they are, while
    /// `entry_open` stays shut for the passengers here); None: as `entry_open`/`exit_open`.
    pub walk_open: Option<(Vec<bool>, Vec<bool>)>,
    pub interior: f32,
    /// The saloon's air and the light outside, for what boarding passengers say.
    pub air: CabinAir,
    /// Half extents across / along and the centre of its bounding box (bus frame).
    pub half: DVec2,
    pub centre: DVec2,
    /// Acceleration of the floor (bus frame: x to the right, y forwards; m/s²).
    pub accel: DVec2,
    /// The sections behind the front one (the cabin's parts after the first).
    pub trailers: Vec<PartFrame>,
    /// The terminus it shows, by name (Omsi.exe's bus +0x7bc). None: "$allexit$" - the
    /// scripts' `target_index_int` names a hof terminus added with `[addterminus_allexit]`
    /// ("Nicht einsteigen", a works trip) - or none; no timetable target has it.
    pub terminus: Option<String>,
    /// Whom it takes on at the stops.
    pub takes: Takes,
    /// The places its scripts have switched off (see `places_off`; empty: none).
    pub places_off: Vec<bool>,
    /// A timetable bus boarding at a stop the passengers' nearby stops do not have (its
    /// tile is not among theirs): the stop its timetable serves, so that its riders still
    /// get off there.
    pub served: Option<i64>,
    /// The IBIS route it is set to (the player's bus; None: no route, or not known).
    pub route: Option<Arc<SetRoute>>,
}

/// Where a rear section of a bus is this frame, with its place in the cabin.
#[derive(Debug, Clone, Copy)]
pub struct PartFrame {
    pub pos: DVec3,
    pub rot: Mat4,
    pub heading: f64,
    pub offset: Vec3,
    pub joint_y: f32,
    /// The section carries only what lies behind its joint (`CabinPart::step`).
    pub step: bool,
    /// Half extents across / along and the centre of its bounding box (own frame).
    pub half: DVec2,
    pub centre: DVec2,
}

/// The rear sections of `v` that are parts of `cabin`, as they stand now.
pub fn part_frames(v: &VehicleInstance, cabin: &Cabin) -> Vec<PartFrame> {
    cabin
        .parts
        .iter()
        .skip(1)
        .zip(&v.trailers)
        .map(|(cp, t)| {
            let bb =
                t.ty.def
                    .bounding_box
                    .unwrap_or([2.5, 7.0, 3.0, 0.0, 0.0, 1.5]);
            let turn = if cp.turned { -1.0 } else { 1.0 };
            PartFrame {
                pos: t.position,
                rot: if cp.turned {
                    t.body_rotation() * Mat4::from_rotation_z(std::f32::consts::PI)
                } else {
                    t.body_rotation()
                },
                heading: t.heading,
                offset: cp.offset,
                joint_y: cp.joint_y,
                step: cp.step,
                half: DVec2::new(bb[0] as f64 * 0.5, bb[1] as f64 * 0.5),
                centre: DVec2::new(bb[3] as f64, bb[4] as f64) * turn,
            }
        })
        .collect()
}

/// How far into the frame of the section behind joint `t` a cabin point `y` lies: 0 in
/// front of the joint's blend, 1 behind it.
pub fn behind(t: &PartFrame, y: f32) -> f32 {
    if t.step {
        return if y <= t.joint_y { 1.0 } else { 0.0 };
    }
    ((JOINT_BLEND - (y - t.joint_y)) / (2.0 * JOINT_BLEND)).clamp(0.0, 1.0)
}

/// Where a point of a cabin (unfolded frame) is in the world: the front section carries
/// what lies ahead of the first joint, a rear section what lies behind its joint, and near
/// a joint the two are blended, so that somebody walking through the bellows moves on
/// smoothly however far the bus is bent.
pub fn train_point(pos: DVec3, rot: &Mat4, trailers: &[PartFrame], local: Vec3) -> DVec3 {
    let mut here = pos + rot.transform_point3(local).as_dvec3();
    for t in trailers {
        let w = behind(t, local.y);
        if w <= 0.0 {
            break;
        }
        let there = t.pos + t.rot.transform_point3(local - t.offset).as_dvec3();
        here = here.lerp(there, w as f64);
        if w < 1.0 {
            break;
        }
    }
    here
}

fn train_tilt(rot: &Mat4, heading: f64, trailers: &[PartFrame], local: Vec3) -> Mat4 {
    let (mut rot, mut heading) = (*rot, heading);
    for t in trailers {
        if behind(t, local.y) < 0.5 {
            break;
        }
        rot = t.rot;
        heading = t.heading;
    }
    rot * Mat4::from_rotation_z(heading.to_radians() as f32)
}

/// The heading of the floor at a point of a cabin (see [`train_point`]).
pub fn train_heading(heading: f64, trailers: &[PartFrame], local: Vec3) -> f64 {
    let mut here = heading;
    for t in trailers {
        let w = behind(t, local.y);
        if w <= 0.0 {
            break;
        }
        here += crowd::angle_diff(here, t.heading) * w as f64;
        if w < 1.0 {
            break;
        }
    }
    here
}

impl BusNow {
    /// How the floor accelerates as somebody feels it who faces `heading` (degrees, 0 the way
    /// the bus goes, clockwise) in it: to their right, forwards (m/s²).
    pub fn sway_facing(&self, heading: f64) -> glam::Vec2 {
        let (s, c) = heading.to_radians().sin_cos();
        let a = self.accel;
        DVec2::new(a.x * c - a.y * s, a.x * s + a.y * c).as_vec2()
    }

    pub fn world(&self, local: Vec3) -> DVec3 {
        train_point(self.pos, &self.rot, &self.trailers, local)
    }
    /// A world point in the cabin's frame (the inverse of `world`): the front section's,
    /// or a rear section's for a point behind its joint.
    pub fn to_local(&self, w: DVec3) -> Vec3 {
        let mut l = self
            .rot
            .inverse()
            .transform_point3((w - self.pos).as_vec3());
        for t in &self.trailers {
            if l.y > t.joint_y {
                break;
            }
            l = t.rot.inverse().transform_point3((w - t.pos).as_vec3()) + t.offset;
        }
        l
    }
    /// The tilt (pitch and bank, in the world's axes, no heading) of the section a point of
    /// the cabin is in.
    pub fn tilt_at(&self, local: Vec3) -> Mat4 {
        train_tilt(&self.rot, self.heading, &self.trailers, local)
    }

    pub fn follow(
        &self,
        drawn: &DrawnBus,
        local: Vec3,
        position: DVec3,
        heading: f64,
        tilt: Mat4,
    ) -> (DVec3, f64, Mat4) {
        (
            position + (drawn.world(local) - self.world(local)),
            heading + crowd::angle_diff(self.heading_at(local), drawn.heading_at(local)),
            drawn.tilt_at(local) * self.tilt_at(local).inverse() * tilt,
        )
    }
    /// The heading of the section a point of the cabin is in.
    pub fn heading_at(&self, local: Vec3) -> f64 {
        train_heading(self.heading, &self.trailers, local)
    }
    pub fn fwd(&self) -> DVec2 {
        let h = self.heading.to_radians();
        DVec2::new(h.sin(), h.cos())
    }
    /// The bodies people on the ground walk round: the bus and its rear sections.
    pub fn blocks(&self) -> Vec<Block> {
        let block = |pos: DVec3, heading: f64, half: DVec2, centre: DVec2| {
            let h = heading.to_radians();
            let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
            Block {
                center: pos.truncate() + right * centre.x + fwd * centre.y,
                half,
                heading: h,
                vel: fwd * self.speed,
            }
        };
        let mut out = vec![block(self.pos, self.heading, self.half, self.centre)];
        out.extend(
            self.trailers
                .iter()
                .map(|t| block(t.pos, t.heading, t.half, t.centre)),
        );
        out
    }
}
