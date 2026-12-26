//! The accessibility vocabulary existing mods already speak, detected so an
//! accessible bus works with the ramp or lift it has instead of only with the
//! new contract: the stock MAN NL/NG `ramplift.osc` (trigger `ramplift_wunsch`,
//! `ramp_pos`, `lift_pos_x`/`lift_pos_z`), the Brazilian manual ramp
//! (`cp_rampa_open`, `cp_rampa_l/r_pos`), request buttons (`*_pcd_request`) and
//! the tip-up seats of the wheelchair area (`klappsitz*`).
//!
//! A bus whose system is complete and working - the stock `ramplift.osc`
//! with its trigger and a ready variable its script writes, or a manual
//! ramp whose mesh is animated by a position its script writes and reports
//! open - is recognised as accessible with no declaration at all: the
//! original M&R buses need no `.bus` edit. Anything less (geometry alone, a
//! request button with no ready report, variables declared but never
//! written, tip-up seats alone) never boards anybody by itself: without
//! `[accessible] 1` a wheelchair user lets such a bus go, and strong signs
//! of it earn one log warning suggesting the declaration. An explicit
//! `[accessible] 0` wins over recognition. On any accessible bus the
//! existing signals are read and fired beside `PAX_Ramp_Ready` and the
//! declared trigger. See docs/MODDING.md, "Accessible buses".

use crate::VehicleType;
use glam::Vec3;

/// What one bus (all its sections) already exposes of the vocabulary above.
#[derive(Debug, Clone, Default)]
pub struct AccessSignals {
    /// Request triggers the mod already has (`*_pcd_request`), fired beside the
    /// declared ramp trigger when a wheelchair user asks to board or get off.
    pub pcd_triggers: Vec<String>,
    /// Tip-up seat triggers of the wheelchair area (`klappsitz*`), fired when
    /// the bay is reserved so the seat folds out of the way. Best-effort: the
    /// mod's script may refuse (its `_pax` occupancy guard), and boarding never
    /// waits on it.
    pub klappsitz_triggers: Vec<String>,
    /// The script numbers (`GetHumanCountOnSeat`) of those tip-up seats, as
    /// their scripts read them (`12 (M.V.GetHumanCountOnSeat) 0 > (L.L.klappsitzR1)`).
    pub tip_up_numbers: Vec<usize>,
    /// Those seats in the cabin, each with the wheelchair bay nearest it (by
    /// index into the cabin's places), set when the cabin takes these
    /// signals: while a wheelchair user holds that bay the seat stays folded
    /// and nobody sits on it (see `PeopleSim::keep_tip_up_seats_folded`).
    pub tip_up_seats: Vec<(usize, usize)>,
    /// The strong signs found, named for the log warning: a ramp/lift script,
    /// its variables, a request button, or ramp/lift geometry. Empty where the
    /// bus shows nothing (a stock SD200/202, a high-floor mod with only the
    /// pram button).
    pub strong: Vec<&'static str>,
    /// A complete, working system, where one section has the whole chain:
    /// request, animation, and a ready variable the script writes. Such a
    /// bus is recognised as accessible where it declares nothing.
    pub complete: Option<CompleteSystem>,
    /// Where the lift system is, where the bus has one: its platform mesh
    /// and the centre of that mesh in its own section's frame. Kept apart
    /// from the ramp's place below - a bus can carry both (the stock MAN:
    /// lift at the front door, ramp at the middle one), and the system
    /// chosen for boarding governs the door, the platform and the ready
    /// report alike; the other system's place is never consulted for it.
    pub lift_place: SystemPlace,
    /// Where the ramp system is, likewise (the stock `Rampe_Main`, a manual
    /// `cp_rampa_*` ramp).
    pub ramp_place: SystemPlace,
    /// Every manual ramp's place, one for each side (`cp_rampa_l`,
    /// `cp_rampa_r`): the Millennium carries a ramp at its left (BRT) doors
    /// and one at its right (street) doors, each moved by its own variable.
    pub manual_ramps: Vec<SystemPlace>,
    /// Those ramps at their doors, set when the cabin takes these signals
    /// where there is more than one (see `Cabin::apply_access_signals`):
    /// each ramp serves its own door, both ways.
    pub ramp_doors: Vec<RampDoor>,
    /// Both stock chains are complete: the lift (boarding, at the front) and
    /// the automatic ramp (`ramp_pos`, at the middle door) - the stock MAN.
    pub stock_ramp_too: bool,
    /// Where the stock lift's script measures the ground its platform drops
    /// to (`x y z (M.V.GetHeightAbovePoint) ... (S.L.lift_pos_z_limit)`,
    /// the stock one just out of the front door), with its section: the
    /// step left under a lowered platform is read there.
    pub lift_probe: Option<(usize, Vec3)>,
    /// The stock MAN's automatic ramp at its own door (the middle one, its
    /// exits), set by the cabin where the lift is the bus's system: each is
    /// crossed at its own door, by whichever the driver puts out, and getting
    /// off asks the ramp out with `ramplift_wunsch` (see `ramp_doors`).
    pub middle_ramp: Option<RampDoor>,
}

/// One manual ramp at its door: the door point, where a wheelchair user
/// crosses it both ways (the entry nearest the ramp; the exit at that same
/// doorway gets off by it too), and the ramp's variable read for its ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RampDoor {
    pub point: usize,
    pub ready_var: Option<&'static str>,
}

/// One accessibility system's place on the bus: the mesh it moves and where
/// that mesh stands, in the frame of the section (`part`) that carries it.
#[derive(Debug, Clone, Default)]
pub struct SystemPlace {
    /// The platform/ramp mesh's `[mesh_ident]`, where a mesh animated by
    /// the system's own variables names one (the stock `hublift_2`): the
    /// platform a recognised lift carries its passenger on, with nothing
    /// declared.
    pub platform_mesh: Option<String>,
    /// The centre of the system's animated mesh, in its section's frame:
    /// the accessible door is the entry nearest it (see
    /// `Cabin::apply_access_signals`, which carries it into the cabin
    /// frame by the section's offset).
    pub at: Option<Vec3>,
    /// The centre of the platform mesh itself, likewise: where they stand on it.
    pub platform_at: Option<Vec3>,
    /// The section carrying the system (0 the front one).
    pub part: usize,
    /// The manual ramp's position variable that moves this mesh (a
    /// `cp_rampa_*` one): its ready is read from that ramp alone. The
    /// Millennium carries a ramp at each side, each opening only with its
    /// own doors, and the other side's ramp standing out never reports
    /// this door's ramp ready.
    pub ready_var: Option<&'static str>,
}

/// A complete accessibility system a bus already has (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompleteSystem {
    /// The stock ramp: `ramplift.osc`, `ramplift_wunsch`, `ramp_pos` written.
    StockRamp,
    /// The stock lift: `ramplift.osc`, `ramplift_wunsch`, `lift_pos_x` and
    /// `lift_pos_z` written.
    StockLift,
    /// A manual ramp (the Brazilian `cp_rampa_*`): its mesh is animated by
    /// a position variable the script writes, and `cp_rampa_open` is written
    /// to report it open. The driver drags it out; boarding waits for the
    /// report, as with any ramp.
    ManualRamp,
}

impl CompleteSystem {
    /// How the system is named in the log.
    pub fn label(self) -> &'static str {
        match self {
            CompleteSystem::StockRamp => "the stock ramplift.osc ramp (ramplift_wunsch, ramp_pos)",
            CompleteSystem::StockLift => {
                "the stock ramplift.osc lift (ramplift_wunsch, lift_pos_x/lift_pos_z)"
            }
            CompleteSystem::ManualRamp => "a working manual ramp (cp_rampa_*)",
        }
    }

    /// Whether crossing waits on a lift rather than a ramp.
    pub fn is_lift(self) -> bool {
        self == CompleteSystem::StockLift
    }
}

impl AccessSignals {
    /// The complete system this bus is recognised by, where it declares
    /// nothing: an explicit `[accessible]`, `1` or `0`, is the author's word
    /// and needs no recognition (and `0` is never overruled by it).
    pub fn recognised(&self, declared: Option<bool>) -> Option<CompleteSystem> {
        declared.is_none().then_some(self.complete).flatten()
    }

    /// Whether the bus looks accessible enough to warn about where it declares
    /// nothing and is not recognised: strong signs, but no complete system.
    /// A declared `[accessible]`, `1` or `0`, earns no warning.
    pub fn warn_undeclared(&self, declared: Option<bool>) -> bool {
        declared.is_none() && self.complete.is_none() && !self.strong.is_empty()
    }

    /// Whether a wheelchair user picks their door among the bus's systems
    /// (`PeopleSim::pick_ramp_door`): a ramp at each side, or the stock
    /// MAN's lift and middle ramp. Otherwise the one system's door is theirs.
    pub fn picks_door(&self) -> bool {
        self.ramp_doors.len() > 1 || self.middle_ramp.is_some()
    }

    /// The ramp's ready signals (`ramp_ready_signals`), a manual ramp read
    /// at the ramp's own place alone.
    pub fn ramp_ready(&self, var: impl Fn(&str) -> Option<f32>) -> bool {
        ramp_ready_signals(var, self.ramp_place.ready_var)
    }
}

/// The ramp's ready signals, in the order they are believed: the new
/// contract first, then the stock ramp and the Brazilian manual ramp. Any
/// one of them reporting ready is enough; a variable the vehicle does not
/// declare is never invented, and one declared but never written stays at
/// 0 and reports nothing, so the wait still times out as before. The
/// lift's variables are not read here at all: a lift standing down never
/// reports a ramp ready, and a ramp standing open never reports a lift
/// ready (`lift_at` is the lift's own report, read only in lift mode).
///
/// `side`: the manual ramp at the accessible door (`SystemPlace::ready_var`),
/// whose position alone (and its `_pos1` twin) is read; None reads every
/// `cp_rampa_*` position, where no ramp mesh says which.
pub fn ramp_ready_signals(var: impl Fn(&str) -> Option<f32>, side: Option<&str>) -> bool {
    if var("PAX_Ramp_Ready").is_some_and(|x| x > 0.5) {
        return true;
    }
    if var("ramp_pos").is_some_and(|x| x >= 0.995) {
        return true;
    }
    // the manual ramp fully out: `cp_rampa_open` alone is not ready - the
    // Millennium writes it from 0.2 of travel, a ramp still mostly folded
    MANUAL_RAMP_POS
        .iter()
        .filter(|n| side.is_none_or(|s| manual_ramp_side(n) == manual_ramp_side(s)))
        .any(|n| var(n).is_some_and(|x| x >= 0.95))
}

/// The manual ramps' position variables (the script writes `_pos1` and
/// copies it to `_pos`, which the mesh follows).
pub(super) const MANUAL_RAMP_POS: [&str; 4] = [
    "cp_rampa_l_pos",
    "cp_rampa_r_pos",
    "cp_rampa_l_pos1",
    "cp_rampa_r_pos1",
];

/// Which ramp a `cp_rampa_*` position belongs to: `cp_rampa_l` or `cp_rampa_r`.
fn manual_ramp_side(name: &str) -> &str {
    name.get(..10).unwrap_or(name)
}

/// Fire a queued accessibility trigger on `v` (the player's bus or a
/// timetable bus). A `klappsitz*` tip-up seat's trigger is a toggle in every
/// mod read (the stock NG heritage the Brazilian buses keep: 1 down, 0
/// folded, and `<name>_pax` set while a seated passenger holds it down), so
/// it is fired only while that seat stands down and nobody holds it -
/// folding the bay's seats never puts one down. A seat whose state the
/// script does not report is left as it is.
pub fn fire_access_trigger(v: &mut crate::VehicleInstance, trigger: &str) {
    if trigger.to_ascii_lowercase().starts_with("klappsitz") {
        let read = |name: &str| {
            let lead = &v.ty.program;
            lead.var(name)
                .is_some_and(|id| lead.stores(id))
                .then(|| v.var(name))
                .flatten()
                .or_else(|| {
                    v.trailers.iter().find_map(|car| {
                        let p = &car.ty.program;
                        p.var(name)
                            .is_some_and(|id| p.stores(id))
                            .then(|| car.run.as_deref().and_then(|run| run.own(name)))
                            .flatten()
                    })
                })
        };
        let down = read(trigger).is_some_and(|x| x > 0.5);
        let held = read(&format!("{trigger}_pax")).is_some_and(|x| x > 0.5);
        if !down || held {
            return;
        }
    }
    v.trigger(trigger);
}

/// Where a lift platform stands: fully out and down at the ground, fully
/// out and up at the floor, flush with both where the ground stands at
/// the floor's height, or anywhere between (in transit, or stowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiftAt {
    Down,
    Up,
    /// Fully out with the ground at the floor (`lift_pos_z` and its limit
    /// both at about nothing - kneeling on high ground, a raised
    /// platform): down and up are the same place, so boarding and
    /// alighting may both cross, and nobody waits for a descent the
    /// script has nowhere to make.
    Flush,
    /// Fully out and as low as it goes, short of the ground: the stock lift
    /// drops at most `LIFT_DROP_MAX`, and a bus not knelt stands higher, so a
    /// step is left under the platform's edge - one a wheelchair does not
    /// take. Nobody crosses off it or onto it there; the platform holds
    /// whoever stands on it until the bus kneels and it reaches the ground.
    Stepped,
    Moving,
}

/// How far the stock lift's platform drops at most (`ramplift.osc` caps
/// `lift_pos_z_limit` at 0.3 m).
pub const LIFT_DROP_MAX: f32 = 0.3;
/// The gap under the platform's edge its flap still bridges (the stock
/// flap tilts at most 10 degrees over 0.227 m): anything more is a step.
pub const LIFT_STEP_BRIDGED: f32 = 0.04;

/// The lift's place from its variables, where it reports them: down is
/// fully out (`lift_pos_x` 0..1) with `lift_pos_z` at its limit (the
/// ground the script measures under the platform, at most 0.3; where the
/// script does not report its limit, down is taken as past 0.2 of
/// travel); up is fully out with `lift_pos_z` back at the floor. A limit
/// of nearly nothing is flush, above. Anything else is in transit -
/// nobody crosses onto or off a platform that is still moving, and
/// whoever stands on it is carried.
pub fn lift_at(var: impl Fn(&str) -> Option<f32>) -> Option<LiftAt> {
    lift_at_over(var, None)
}

/// `lift_at`, knowing how high the platform's floor stands over the ground
/// at rest (`ground`, `GetHeightAbovePoint` at the platform): where the
/// script's limit is its cap rather than the ground and the platform's
/// edge stays more than `LIFT_STEP_BRIDGED` over it, the platform is down
/// as far as it goes and still a step short (`LiftAt::Stepped`). Not
/// known: down at the limit, as before.
pub fn lift_at_over(var: impl Fn(&str) -> Option<f32>, ground: Option<f32>) -> Option<LiftAt> {
    let x = var("lift_pos_x")?;
    let z = var("lift_pos_z")?;
    if x < 0.995 {
        return Some(LiftAt::Moving);
    }
    match var("lift_pos_z_limit") {
        Some(limit) if limit <= 0.02 && z <= 0.02 && z >= limit - 0.01 => {
            return Some(LiftAt::Flush);
        }
        _ => {}
    }
    if z <= 0.01 {
        return Some(LiftAt::Up);
    }
    match var("lift_pos_z_limit") {
        Some(limit) if z >= limit - 0.01 => {
            let capped = limit >= LIFT_DROP_MAX - 0.005;
            let step = ground.is_some_and(|h| h - z > LIFT_STEP_BRIDGED);
            Some(if capped && step {
                LiftAt::Stepped
            } else {
                LiftAt::Down
            })
        }
        None if z >= 0.2 => Some(LiftAt::Down),
        _ => Some(LiftAt::Moving),
    }
}

/// Whether a mesh file name is ramp or lift geometry (`Elevador.o3d`,
/// `Piso_Rampa_L.o3d`, the stock `Rampe_*`/`Hublift_*`). Geometry alone proves
/// nothing works - it only feeds the warning.
/// The seat numbers a script's tip-up seats are read by: a number put
/// before `(M.V.GetHumanCountOnSeat)` and, before the next such reading,
/// one of the tip-up seat variables `triggers` names (or its `_pax`). The
/// stock scripts read the seat, then put the seat down for whoever sits.
/// The point a lift script measures its platform's drop at: the three
/// numbers before the `(M.V.GetHeightAbovePoint)` whose reading is stored in
/// `lift_pos_z_limit` (the stock `1.567 4.824 0.382`).
fn lift_probe_point(lines: &[String]) -> Option<Vec3> {
    let tokens: Vec<&str> = lines
        .iter()
        .flat_map(|l| l.split('\'').next().unwrap_or("").split_whitespace())
        .collect();
    let mut at = None;
    for (k, tok) in tokens.iter().enumerate() {
        if tok.eq_ignore_ascii_case("(M.V.GetHeightAbovePoint)") {
            let n = |j: usize| k.checked_sub(j).and_then(|j| tokens[j].parse::<f32>().ok());
            at = n(3)
                .zip(n(2))
                .zip(n(1))
                .map(|((x, y), z)| Vec3::new(x, y, z));
        } else if tok.eq_ignore_ascii_case("(S.L.lift_pos_z_limit)") {
            return at;
        } else if tok.starts_with("(S.") || tok.starts_with("{") {
            at = None;
        }
    }
    None
}

fn tip_up_numbers(lines: &[String], triggers: &[String]) -> Vec<usize> {
    let tokens: Vec<&str> = lines
        .iter()
        .flat_map(|l| l.split('\'').next().unwrap_or("").split_whitespace())
        .collect();
    let mut out = Vec::new();
    let mut seat: Option<usize> = None;
    for (k, tok) in tokens.iter().enumerate() {
        if tok.eq_ignore_ascii_case("(M.V.GetHumanCountOnSeat)") {
            seat = k
                .checked_sub(1)
                .and_then(|j| tokens[j].parse::<f32>().ok())
                .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                .map(|n| n as usize);
            continue;
        }
        let Some(n) = seat else {
            continue;
        };
        let name = tok
            .strip_prefix('(')
            .and_then(|t| t.strip_suffix(')'))
            .and_then(|t| {
                t.get(4..)
                    .filter(|_| t.get(1..4).is_some_and(|m| m.eq_ignore_ascii_case(".L.")))
            })
            .map(|t| t.strip_suffix("_pax").unwrap_or(t));
        if name.is_some_and(|name| triggers.iter().any(|t| t.eq_ignore_ascii_case(name))) {
            if !out.contains(&n) {
                out.push(n);
            }
            seat = None;
        }
    }
    out
}

fn ramp_mesh(file: &str) -> bool {
    let name = file
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file)
        .to_ascii_lowercase();
    ["elevador", "rampa", "rampe", "hublift", "lift"]
        .iter()
        .any(|w| name.contains(w))
}

/// Detect the signals of a train from its sections' types: compiled script
/// triggers and variables, the scripts the `.bus` files name, and model mesh
/// names. Read once, when the cabin is put together.
pub fn detect(types: &[&VehicleType]) -> AccessSignals {
    let mut out = AccessSignals::default();
    let strong = |out: &mut AccessSignals, sign: &'static str| {
        if !out.strong.contains(&sign) {
            out.strong.push(sign);
        }
    };
    // the complete systems found, one candidate of each kind: which one is
    // chosen is decided once every section has been read, never by the
    // order the sections or their meshes happen to stand in
    let (mut stock_lift, mut stock_ramp, mut manual_ramp) = (false, false, false);
    for ty in types {
        let program = &ty.program;
        let has_var = |n: &str| program.var(n).is_some();
        let writes = |n: &str| program.var(n).is_some_and(|id| program.stores(id));
        let stock_script = ty.def.scripts.scripts.iter().any(|p| {
            p.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("ramplift.osc"))
        });
        if stock_script {
            strong(&mut out, "the stock ramplift.osc");
        }
        // a complete stock system: the script, its request trigger, and a
        // ready variable the script actually writes - the whole chain
        if stock_script && program.triggers.contains_key("ramplift_wunsch") {
            stock_lift |= writes("lift_pos_x") && writes("lift_pos_z");
            stock_ramp |= writes("ramp_pos");
        }
        // a complete manual ramp: a ramp mesh animated by a `cp_rampa_*`
        // position the script writes, and `cp_rampa_open` written to report
        // it. Declared-but-unwritten variables (the VIP6) prove nothing.
        let manual_pos = [
            "cp_rampa_l_pos",
            "cp_rampa_r_pos",
            "cp_rampa_l_pos1",
            "cp_rampa_r_pos1",
        ];
        if writes("cp_rampa_open")
            && ty.model.meshes.iter().any(|m| {
                ramp_mesh(&m.file)
                    && m.animations
                        .iter()
                        .any(|a| manual_pos.contains(&a.variable.as_str()) && writes(&a.variable))
            })
        {
            manual_ramp = true;
        }
        if program.triggers.contains_key("ramplift_wunsch") || writes("ramp_pos") {
            strong(&mut out, "the stock ramp (ramplift_wunsch/ramp_pos)");
        }
        if writes("lift_pos_x") && writes("lift_pos_z") {
            strong(&mut out, "the stock lift (lift_pos_x/lift_pos_z)");
        }
        if has_var("cp_rampa_open")
            || has_var("cp_rampa_l_pos")
            || has_var("cp_rampa_r_pos")
            || has_var("cp_rampa_l_pos1")
            || has_var("cp_rampa_r_pos1")
        {
            strong(&mut out, "a manual ramp (cp_rampa_*)");
        }
        for name in program.triggers.keys() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with("_pcd_request") {
                if !out.pcd_triggers.contains(name) {
                    out.pcd_triggers.push(name.clone());
                }
                strong(&mut out, "a wheelchair request button (*_pcd_request)");
            }
            if lower.starts_with("klappsitz")
                && !lower.ends_with("_pax")
                && !out.klappsitz_triggers.contains(name)
            {
                out.klappsitz_triggers.push(name.clone());
            }
        }
        if !out.klappsitz_triggers.is_empty() {
            for path in &ty.def.scripts.scripts {
                let Ok(f) = omsi_cfg::CfgFile::read(path) else {
                    continue;
                };
                for n in tip_up_numbers(&f.lines, &out.klappsitz_triggers) {
                    if !out.tip_up_numbers.contains(&n) {
                        out.tip_up_numbers.push(n);
                    }
                }
            }
        }
        if ty.model.meshes.iter().any(|m| ramp_mesh(&m.file)) {
            strong(&mut out, "ramp or lift geometry");
        }
    }
    // the stock MAN carries both: a lift at the front door and a ramp at
    // the middle one. The lift is the recognised system - its platform
    // cycle is the one boarding waits on - so it wins where both chains
    // are complete, in whichever section each stands.
    out.stock_ramp_too = stock_lift && stock_ramp;
    out.complete = if stock_lift {
        Some(CompleteSystem::StockLift)
    } else if stock_ramp {
        Some(CompleteSystem::StockRamp)
    } else if manual_ramp {
        Some(CompleteSystem::ManualRamp)
    } else {
        None
    };
    // Each system's place, from the meshes its own variables animate -
    // the lift's from `lift_pos_*`, the ramp's from `ramp_pos` or a
    // `cp_rampa_*` position, never the other way round, so the door and
    // platform taken from here are the chosen system's own. The centre is
    // the mesh box's: the vertices stand in the section's frame already
    // (the mesh's pivot is its animation origin, not a transform to apply
    // again), and the boxes are kept for an AI-loaded type too, where the
    // bounding spheres are let go - a cabin first put together for a
    // timetable bus must name the same accessible door as the player's.
    for (part, ty) in types.iter().enumerate() {
        if out.lift_probe.is_none()
            && ty
                .program
                .var("lift_pos_z_limit")
                .is_some_and(|id| ty.program.stores(id))
        {
            out.lift_probe = ty
                .def
                .scripts
                .scripts
                .iter()
                .filter_map(|path| omsi_cfg::CfgFile::read(path).ok())
                .find_map(|f| lift_probe_point(&f.lines))
                .map(|at| (part, at));
        }
        for (i, mesh) in ty.model.meshes.iter().enumerate() {
            if !ramp_mesh(&mesh.file) {
                continue;
            }
            let animated_by = |vars: &[&str]| {
                mesh.animations
                    .iter()
                    .any(|a| vars.contains(&a.variable.as_str()))
            };
            let centre = || {
                ty.meshes.iter().enumerate().find_map(|(j, m)| {
                    (m.def_index == i)
                        .then(|| ty.mesh_boxes.get(j))
                        .flatten()
                        .filter(|(lo, hi)| hi.x > lo.x || hi.y > lo.y)
                        .map(|(lo, hi)| (*lo + *hi) * 0.5)
                })
            };
            let side = MANUAL_RAMP_POS.iter().copied().find(|n| animated_by(&[n]));
            if let Some(side) = side {
                let known = out.manual_ramps.iter().any(|r| {
                    r.ready_var
                        .is_some_and(|v| manual_ramp_side(v) == manual_ramp_side(side))
                });
                if let (false, Some(at)) = (known, centre()) {
                    out.manual_ramps.push(SystemPlace {
                        platform_mesh: mesh.mesh_ident.clone(),
                        at: Some(at),
                        platform_at: Some(at),
                        part,
                        ready_var: Some(side),
                    });
                }
            }
            let place = if animated_by(&["lift_pos_x", "lift_pos_z"]) {
                &mut out.lift_place
            } else if animated_by(&["ramp_pos"]) || animated_by(&MANUAL_RAMP_POS) {
                &mut out.ramp_place
            } else {
                continue;
            };
            if place.platform_mesh.is_none() {
                place.platform_mesh = mesh.mesh_ident.clone();
                if place.platform_mesh.is_some() {
                    place.platform_at = centre();
                }
            }
            if place.at.is_none() {
                place.at = centre();
                if place.at.is_some() {
                    place.part = part;
                    place.ready_var = side;
                }
            }
        }
    }
    out.pcd_triggers.sort();
    out.klappsitz_triggers.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn ready(vars: &[(&str, f32)]) -> bool {
        let map: HashMap<&str, f32> = vars.iter().copied().collect();
        ramp_ready_signals(|n| map.get(n).copied(), None)
    }

    #[test]
    fn every_ready_signal_is_believed() {
        assert!(ready(&[("PAX_Ramp_Ready", 1.0)]));
        assert!(ready(&[("ramp_pos", 1.0)]), "the stock ramp down");
        assert!(ready(&[("ramp_pos", 0.995)]));
        assert!(
            !ready(&[("cp_rampa_open", 1.0)]),
            "open is written from 0.2 of travel: not ready alone"
        );
        assert!(ready(&[("cp_rampa_l_pos", 0.95)]));
        assert!(ready(&[("cp_rampa_r_pos1", 1.0)]));
        // the lift is not a ramp signal: down at the ground, it still
        // never reports a ramp ready (and `lift_at` below is its report)
        assert!(
            !ready(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.3),
                ("lift_pos_z_limit", 0.3)
            ]),
            "the stock lift down is not the ramp down"
        );
    }

    #[test]
    fn no_signal_no_ready() {
        assert!(!ready(&[]), "nothing declared, nothing invented");
        assert!(!ready(&[("PAX_Ramp_Ready", 0.0)]));
        assert!(!ready(&[("ramp_pos", 0.5)]), "halfway down is not down");
        assert!(!ready(&[("cp_rampa_open", 0.0)]), "declared, never written");
        assert!(!ready(&[("cp_rampa_l_pos", 0.9)]), "not fully out yet");
        assert!(!ready(&[("cp_rampa_l_pos", 0.2)]));
    }

    #[test]
    fn the_warning_needs_strong_signs_and_no_declaration() {
        let mut s = AccessSignals::default();
        assert!(!s.warn_undeclared(None), "a plain old bus stays quiet");
        s.strong.push("a manual ramp (cp_rampa_*)");
        assert!(s.warn_undeclared(None));
        assert!(!s.warn_undeclared(Some(true)), "declared accessible");
        assert!(!s.warn_undeclared(Some(false)), "declared not accessible");
    }

    #[test]
    fn only_a_complete_system_is_recognised_and_zero_wins() {
        let mut s = AccessSignals::default();
        // geometry and a request button alone: strong, but incomplete
        s.strong.push("ramp or lift geometry");
        s.strong.push("a wheelchair request button (*_pcd_request)");
        assert_eq!(s.recognised(None), None, "weak signs never board");
        assert!(s.warn_undeclared(None), "they earn the warning instead");
        // the whole stock chain: recognised with no declaration
        s.complete = Some(CompleteSystem::StockRamp);
        assert_eq!(s.recognised(None), Some(CompleteSystem::StockRamp));
        assert!(
            !s.warn_undeclared(None),
            "recognised, nothing to warn about"
        );
        // an explicit declaration is the author's word either way
        assert_eq!(s.recognised(Some(false)), None, "[accessible] 0 wins");
        assert_eq!(s.recognised(Some(true)), None, "declared needs no help");
        assert!(CompleteSystem::StockLift.is_lift());
        assert!(!CompleteSystem::ManualRamp.is_lift());
    }

    #[test]
    fn ramp_geometry_is_recognised_by_name() {
        assert!(ramp_mesh("1724\\Interior\\Elevador.o3d"));
        assert!(ramp_mesh("BRT/F/Interior/Piso_Rampa_L.o3d"));
        assert!(ramp_mesh("Generic/Hublift_1.o3d"));
        assert!(!ramp_mesh("Interior/Banco_Cadeirante.o3d"));
        assert!(!ramp_mesh("Body.o3d"));
    }

    fn at(vars: &[(&str, f32)]) -> Option<LiftAt> {
        let map: HashMap<&str, f32> = vars.iter().copied().collect();
        lift_at(|n| map.get(n).copied())
    }

    #[test]
    fn the_lift_reports_its_own_stages_and_nothing_else() {
        // boarding: fully out and down at the measured ground
        assert_eq!(
            at(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.3),
                ("lift_pos_z_limit", 0.3)
            ]),
            Some(LiftAt::Down)
        );
        assert_eq!(
            at(&[("lift_pos_x", 1.0), ("lift_pos_z", 0.25)]),
            Some(LiftAt::Down),
            "no limit reported: past 0.2 of travel is down"
        );
        // alighting: fully out and up at the floor
        assert_eq!(
            at(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.0),
                ("lift_pos_z_limit", 0.3)
            ]),
            Some(LiftAt::Up)
        );
        // every stage between is moving: stowed, coming out, descending,
        // rising - and the middle ramp standing open changes none of it
        for vars in [
            vec![("lift_pos_x", 0.0), ("lift_pos_z", 0.0)],
            vec![("lift_pos_x", 0.5), ("lift_pos_z", 0.0)],
            vec![
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.15),
                ("lift_pos_z_limit", 0.3),
            ],
            vec![("lift_pos_x", 0.0), ("lift_pos_z", 0.0), ("ramp_pos", 1.0)],
            vec![
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.0),
                ("lift_pos_z_limit", 0.3),
                ("ramp_pos", 1.0),
            ],
        ] {
            assert_ne!(at(&vars), Some(LiftAt::Down), "{vars:?} is not down");
        }
        assert_eq!(
            at(&[("lift_pos_x", 0.5), ("lift_pos_z", 0.3)]),
            Some(LiftAt::Moving),
            "down but not out"
        );
        assert_eq!(at(&[("lift_pos_x", 1.0)]), None, "no height reported");
        assert_eq!(at(&[("ramp_pos", 1.0)]), None, "the ramp is not the lift");
    }

    #[test]
    fn a_limit_of_nothing_is_flush_not_unreachable() {
        // kneeling on high ground: the script measures no descent, so the
        // platform out at the floor is down and up at once - boarding must
        // not wait for a Down that can never be reported
        for (z, limit) in [(0.0, 0.0), (0.01, 0.01), (0.02, 0.02), (0.0, 0.005)] {
            assert_eq!(
                at(&[
                    ("lift_pos_x", 1.0),
                    ("lift_pos_z", z),
                    ("lift_pos_z_limit", limit)
                ]),
                Some(LiftAt::Flush),
                "z {z} limit {limit}"
            );
        }
        // but flush still has to be fully out, and a real limit still
        // means travelling down to it
        assert_eq!(
            at(&[
                ("lift_pos_x", 0.5),
                ("lift_pos_z", 0.0),
                ("lift_pos_z_limit", 0.0)
            ]),
            Some(LiftAt::Moving)
        );
        assert_eq!(
            at(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.0),
                ("lift_pos_z_limit", 0.1)
            ]),
            Some(LiftAt::Up),
            "10 cm to descend is a descent, not flush"
        );
    }

    #[test]
    fn the_lift_down_a_step_short_of_the_ground_is_no_way_off() {
        let vars = |limit: f32, z: f32| {
            move |n: &str| match n {
                "lift_pos_x" => Some(1.0),
                "lift_pos_z" => Some(z),
                "lift_pos_z_limit" => Some(limit),
                _ => None,
            }
        };
        // not knelt: the script's limit is its cap, the floor 0.45 m up,
        // so 15 cm are left under the platform
        assert_eq!(
            lift_at_over(vars(0.3, 0.3), Some(0.45)),
            Some(LiftAt::Stepped)
        );
        // knelt: the floor 0.32 m up, the flap bridges the 2 cm left
        assert_eq!(lift_at_over(vars(0.3, 0.3), Some(0.32)), Some(LiftAt::Down));
        // the limit under the cap is the ground itself
        assert_eq!(
            lift_at_over(vars(0.24, 0.24), Some(0.24)),
            Some(LiftAt::Down)
        );
        // the ground not known: down at the limit, as before
        assert_eq!(lift_at_over(vars(0.3, 0.3), None), Some(LiftAt::Down));
        assert_eq!(lift_at(vars(0.3, 0.3)), Some(LiftAt::Down));
    }

    /// A vehicle type speaking the stock vocabulary, with the meshes given
    /// as (file, ident, animated by, box centre): an AI-loaded type's
    /// shape, bounding spheres let go and boxes kept.
    fn stock_type(name: &str, meshes: &[(&str, Option<&str>, &str, Vec3)]) -> crate::VehicleType {
        let dir = std::env::temp_dir().join(format!("omsi-accsig-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("ramplift_varlist.txt"),
            "lift_pos_x\nlift_pos_z\nlift_pos_z_limit\nramp_pos\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ramplift.osc"),
            "{trigger:ramplift_wunsch}\n1 (S.L.ramp_pos)\n{end}\n\
             {macro:ramplift_frame}\n0 (S.L.lift_pos_x) 0 (S.L.lift_pos_z)\
             0 (S.L.lift_pos_z_limit)\n{end}\n",
        )
        .unwrap();
        let program = omsi_script::compile(&omsi_script::CompileInput {
            varlists: vec![dir.join("ramplift_varlist.txt")],
            scripts: vec![dir.join("ramplift.osc")],
            ..Default::default()
        });
        std::fs::remove_dir_all(&dir).unwrap();
        let mut def = omsi_vehicle::Vehicle::default();
        def.scripts.scripts = vec![std::path::PathBuf::from("script/ramplift.osc")];
        crate::VehicleType {
            def,
            model: omsi_model::Model {
                meshes: meshes
                    .iter()
                    .map(|(file, ident, var, _)| omsi_model::MeshDef {
                        file: file.to_string(),
                        mesh_ident: ident.map(str::to_string),
                        animations: vec![omsi_model::Animation {
                            variable: var.to_string(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            model_dir: Default::default(),
            program: std::sync::Arc::new(program),
            meshes: meshes
                .iter()
                .enumerate()
                .map(|(i, _)| crate::vehicle::VehicleMesh {
                    def_index: i,
                    data: Default::default(),
                    file: Default::default(),
                    stamp: 0,
                    materials: Vec::new(),
                    overrides: Vec::new(),
                    // a pivot standing somewhere else entirely: the place
                    // is the box centre, never the pivot applied again
                    pivot: glam::Mat4::from_translation(Vec3::new(9.0, 9.0, 9.0)),
                    viewpoint: 0,
                    skin: Vec::new(),
                    keep_winding: false,
                })
                .collect(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: meshes.iter().map(|_| (Vec3::ZERO, 0.0)).collect(),
            mesh_boxes: meshes
                .iter()
                .map(|(_, _, _, c)| (*c - Vec3::splat(0.25), *c + Vec3::splat(0.25)))
                .collect(),
        }
    }

    #[test]
    fn two_stock_systems_keep_their_own_places_whichever_stands_first() {
        // the stock MAN: lift at the front door (y 4.8), ramp at the
        // middle one (y -0.3), ramp mesh first in the model this time
        let man = stock_type(
            "man",
            &[
                (
                    "generic\\Rampe_Main.o3d",
                    None,
                    "ramp_pos",
                    Vec3::new(1.0, -0.3, 0.4),
                ),
                (
                    "generic\\Hublift_2.o3d",
                    Some("hublift_2"),
                    "lift_pos_x",
                    Vec3::new(1.0, 4.8, 0.4),
                ),
            ],
        );
        let sig = detect(&[&man]);
        assert_eq!(sig.complete, Some(CompleteSystem::StockLift));
        assert!(sig.stock_ramp_too, "the middle ramp, for getting off");
        assert_eq!(sig.lift_place.platform_mesh.as_deref(), Some("hublift_2"));
        assert!(
            sig.lift_place
                .at
                .is_some_and(|at| at.distance(Vec3::new(1.0, 4.8, 0.4)) < 1e-5)
        );
        assert!(
            sig.ramp_place
                .at
                .is_some_and(|at| at.distance(Vec3::new(1.0, -0.3, 0.4)) < 1e-5)
        );
        // and across sections: the lift in the rear section still wins,
        // with its part named for the cabin frame
        let front = stock_type(
            "front",
            &[(
                "generic\\Rampe_Main.o3d",
                None,
                "ramp_pos",
                Vec3::new(1.0, -0.3, 0.4),
            )],
        );
        let rear = stock_type(
            "rear",
            &[(
                "generic\\Hublift_2.o3d",
                Some("hublift_2"),
                "lift_pos_z",
                Vec3::new(1.0, 2.0, 0.4),
            )],
        );
        let sig = detect(&[&front, &rear]);
        assert_eq!(sig.complete, Some(CompleteSystem::StockLift));
        assert_eq!(sig.lift_place.part, 1);
        assert!(
            sig.lift_place
                .at
                .is_some_and(|at| at.distance(Vec3::new(1.0, 2.0, 0.4)) < 1e-5)
        );
        assert_eq!(sig.ramp_place.part, 0);
    }

    /// A bus with the tip-up seat trigger the Brazilian mods share: a
    /// toggle, ignored while a seated passenger holds the seat down.
    fn tip_up_bus(name: &str) -> crate::VehicleInstance {
        let dir = std::env::temp_dir().join(format!("omsi-tipup-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("vars.txt"), "klappsitzR1\nklappsitzR1_pax\n").unwrap();
        std::fs::write(
            dir.join("seat.osc"),
            "{trigger:klappsitzR1}\n(L.L.klappsitzR1_pax) !\n{if}\n\
             (L.L.klappsitzR1) ! (S.L.klappsitzR1)\n{endif}\n{end}\n",
        )
        .unwrap();
        let program = omsi_script::compile(&omsi_script::CompileInput {
            varlists: vec![dir.join("vars.txt")],
            scripts: vec![dir.join("seat.osc")],
            ..Default::default()
        });
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let mut ty = stock_type(name, &[]);
        ty.program = std::sync::Arc::new(program);
        crate::VehicleInstance::new(
            std::sync::Arc::new(ty),
            crate::VehicleHost::new(Default::default()),
        )
    }

    #[test]
    fn a_tip_up_seat_is_known_by_the_seat_its_script_reads() {
        let lines: Vec<String> = [
            "'\tKlappsitz durch Fahrgast",
            "    93 (M.V.GetHumanCountOnSeat) (S.L.klappsitz_count1)",
            "    0 (M.V.GetHumanCountOnSeat) 0 >",
            "    (L.L.klappsitzL) ! && ",
            "    {if} 1 (S.L.klappsitzL_pax) (S.L.klappsitzL) {endif}",
            "    96 (M.V.GetHumanCountOnSeat) 0 > (L.L.klappsitzR1) ! &&",
            "    12 (M.V.GetHumanCountOnSeat) 0 = (L.L.klappsitzR1_pax) &&",
            "    40 (M.V.GetHumanCountOnSeat) (S.L.other)",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let triggers = ["klappsitzL".to_string(), "klappsitzR1".to_string()];
        // (93: a count kept, no tip-up seat put down by it; 40: not a tip-up seat)
        assert_eq!(tip_up_numbers(&lines, &triggers), [0, 96, 12]);
    }

    #[test]
    fn the_lift_drop_is_read_where_the_script_measures_it() {
        let lines: Vec<String> = [
            "{macro:lift_calc_z_limit}",
            "'\tx\ty\tz",
            "\t1.567\t4.824\t0.382\t(M.V.GetHeightAbovePoint) 0 max 0.3 min (S.L.lift_pos_z_limit)",
            "\t1.970\t4.824\t0.366\t(M.V.GetHeightAbovePoint) (L.L.lift_pos_z) - (S.L.lift_pos_deckel)",
            "{end}",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            lift_probe_point(&lines),
            Some(Vec3::new(1.567, 4.824, 0.382))
        );
        // a reading stored elsewhere is not the lift's
        let ramp: Vec<String> = ["2.024 -0.363 0.370 (M.V.GetHeightAbovePoint) (S.L.ramp_rot)"]
            .map(String::from)
            .to_vec();
        assert_eq!(lift_probe_point(&ramp), None);
    }

    #[test]
    fn folding_the_bay_never_puts_a_tip_up_seat_down() {
        let mut v = tip_up_bus("folded");
        // folded already: the toggle is not fired, it would put it down
        fire_access_trigger(&mut v, "klappsitzR1");
        assert_eq!(v.var("klappsitzR1"), Some(0.0));
        // down and free: folded
        v.set_var("klappsitzR1", 1.0);
        fire_access_trigger(&mut v, "klappsitzR1");
        assert_eq!(v.var("klappsitzR1"), Some(0.0));
        // down with a passenger on it: left as it is
        v.set_var("klappsitzR1", 1.0);
        v.set_var("klappsitzR1_pax", 1.0);
        fire_access_trigger(&mut v, "klappsitzR1");
        assert_eq!(v.var("klappsitzR1"), Some(1.0));
        // any other trigger is fired as it is
        assert_eq!(v.var("nothing"), None);
        fire_access_trigger(&mut v, "ramplift_wunsch");
    }

    /// The Millennium's two manual ramps, one at each side, each opening
    /// only with its own doors: the accessible door is the first ramp's,
    /// and only that ramp out reports it ready.
    #[test]
    fn a_manual_ramp_at_the_other_side_never_reports_this_one_ready() {
        let brt = stock_type(
            "brt",
            &[
                (
                    "BRT\\F\\Interior\\Piso_Rampa_L.o3d",
                    None,
                    "cp_rampa_l_pos",
                    Vec3::new(-1.2, 2.0, 0.4),
                ),
                (
                    "BRT\\F\\Interior\\Piso_Rampa_R.o3d",
                    None,
                    "cp_rampa_r_pos",
                    Vec3::new(1.2, 4.0, 0.4),
                ),
            ],
        );
        let sig = detect(&[&brt]);
        assert_eq!(sig.ramp_place.ready_var, Some("cp_rampa_l_pos"));
        // both ramps known, each by its own side, for the cabin to put at its door
        let sides: Vec<_> = sig.manual_ramps.iter().map(|r| r.ready_var).collect();
        assert_eq!(sides, [Some("cp_rampa_l_pos"), Some("cp_rampa_r_pos")]);
        let right = sig.manual_ramps[1].at.unwrap();
        assert!(right.distance(Vec3::new(1.2, 4.0, 0.4)) < 1e-4, "{right}");
        let ready = |vars: &[(&str, f32)]| {
            let map: HashMap<&str, f32> = vars.iter().copied().collect();
            sig.ramp_ready(|n| map.get(n).copied())
        };
        assert!(!ready(&[("cp_rampa_r_pos", 1.0), ("cp_rampa_r_pos1", 1.0)]));
        assert!(ready(&[("cp_rampa_l_pos1", 1.0)]));
        assert!(ready(&[("cp_rampa_l_pos", 0.96), ("cp_rampa_r_pos", 0.0)]));
        // no ramp mesh to say which: any side, as before
        assert!(ramp_ready_signals(
            |n| (n == "cp_rampa_r_pos").then_some(1.0),
            None
        ));
    }
}
