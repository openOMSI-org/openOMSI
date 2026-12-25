//! A bus's accessibility state this frame, read from its scripts' variables:
//! whether the chosen ramp or lift is ready, where the lift platform stands,
//! and where its mesh is (see `access` for the passenger's side of it).

use super::*;

/// One accessibility variable of `v`, from the bay's section where it runs
/// its own scripts, else the leading vehicle. Only a variable the script
/// writes reports anything: declared and never written, it stands at 0,
/// which taken for a report would read as a lift limit of nothing (flush)
/// or a ramp shut - a decorative system reports nothing, and times out.
pub(super) fn access_var(v: &VehicleInstance, cabin: &Cabin, name: &str) -> Option<f32> {
    let part = cabin
        .seats
        .iter()
        .find(|s| s.wheelchair)
        .map(|s| s.part)
        .unwrap_or(0);
    let read = |name: &str| {
        if part > 0 {
            if let Some(car) = v.trailers.get(part - 1) {
                let p = &car.ty.program;
                if p.var(name).is_some_and(|id| p.stores(id)) {
                    if let Some(x) = car.run.as_deref().and_then(|run| run.own(name)) {
                        return Some(x);
                    }
                }
            }
        }
        v.ty.program
            .var(name)
            .is_some_and(|id| v.ty.program.stores(id))
            .then(|| v.var(name))
            .flatten()
    };
    read(name)
}

/// How far `v`'s lift and ramps are out by its scripts (0: all of them put away; each 0 to 1
/// on its way out; how far the lift is down says nothing more, and moves with the suspension).
pub fn ramp_travel(v: &VehicleInstance) -> f32 {
    let out = |name: &str| {
        let p = &v.ty.program;
        let stored = p.var(name).is_some_and(|id| p.stores(id));
        let x = v.var(name).filter(|_| stored).unwrap_or(0.0);
        if x.is_finite() { x.abs() } else { 0.0 }
    };
    ["lift_pos_x", "ramp_pos"].map(out).iter().sum::<f32>()
        + super::access_signals::MANUAL_RAMP_POS
            .map(out)
            .iter()
            .sum::<f32>()
}

/// Whether `v`'s chosen system is ready to board by: step-free always; a
/// lift only fully out and down (or flush) by its own variables, a ramp
/// only by the ramp signals - the stock MAN carries both, and neither
/// system's state reports the other ready. `PAX_Ramp_Ready` is the mod's
/// word only where the lift reports nothing of its own (no `lift_pos_*`);
/// where it does, its stages govern over the word.
pub fn ramp_ready_of(v: &VehicleInstance, cabin: &Cabin) -> bool {
    if !cabin.ramp_mode.needs_ready() {
        return true;
    }
    if cabin.ramp_mode == RampMode::Lift {
        return match lift_at_of(v, cabin) {
            Some(at) => matches!(
                at,
                super::access_signals::LiftAt::Down | super::access_signals::LiftAt::Flush
            ),
            None => access_var(v, cabin, "PAX_Ramp_Ready").is_some_and(|x| x > 0.5),
        };
    }
    cabin.access_signals.ramp_ready(|n| access_var(v, cabin, n))
}

/// Where the lift platform stands, where the bus reports it (`lift_pos_x/z`).
pub fn lift_at_of(v: &VehicleInstance, cabin: &Cabin) -> Option<super::access_signals::LiftAt> {
    if cabin.ramp_mode != RampMode::Lift {
        return None;
    }
    let ground = lift_ground(v, cabin);
    super::access_signals::lift_at_over(|name| access_var(v, cabin, name), ground)
}

/// How high the lift's platform stands over the ground at rest: read where the script
/// measures the drop (the stock lift's point just out of its door), else under the
/// platform mesh.
fn lift_ground(v: &VehicleInstance, cabin: &Cabin) -> Option<f32> {
    let place = &cabin.access_signals.lift_place;
    let at = match cabin.access_signals.lift_probe {
        Some((part, at)) => (part == 0).then_some(at),
        None => (place.part == 0).then_some(place.at).flatten(),
    };
    at.zip(v.host.ground_probe.as_ref())
        .map(|(at, probe)| probe(at.x, at.y, at.z))
}

/// With `OMSI_DEBUG_PAX`: log the player's bus's lift and ramp each time they get somewhere,
/// so that a log tells what a wheelchair user who does not cross was waiting for.
pub(super) fn log_state(v: &VehicleInstance, cabin: &Cabin, entries: &[bool], exits: &[bool]) {
    if !super::debug_pax() || !cabin.accessible || !cabin.ramp_mode.needs_ready() {
        return;
    }
    thread_local!(static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
    // (in tenths of the way out and 5 cm of the way down: a line a step, not one a frame)
    let var = |name: &str, step: f32| match access_var(v, cabin, name) {
        Some(x) => format!("{:.2}", (x / step + 1e-3).floor() * step),
        None => "-".to_string(),
    };
    let state = format!(
        "{:?} {:?}, lift out {} down {}, ramp out {} ready {:?}, entries open {entries:?}, exits open {exits:?}",
        cabin.ramp_mode,
        lift_at_of(v, cabin),
        var("lift_pos_x", 0.1),
        var("lift_pos_z", 0.05),
        var("ramp_pos", 0.1),
        ramp_doors_ready_of(v, cabin),
    );
    LAST.with_borrow_mut(|last| {
        if *last != state {
            // (these two breathe with the suspension: told, but no line of their own)
            log::info!(
                "access: {state}, the way down {:?}, ground {:?} under it",
                access_var(v, cabin, "lift_pos_z_limit"),
                lift_ground(v, cabin)
            );
            *last = state;
        }
    });
}

/// The lift platform's transform in the cabin frame: the mesh the mod names with
/// `[accessible_platform]`, looked for in the bay's section first, then the leading
/// vehicle, then the sections behind (their transforms carried into the unfolded
/// cabin frame by their part's offset, turned round where the section is).
pub fn ramp_anchor_of(v: &VehicleInstance, cabin: &Cabin) -> Option<Mat4> {
    let name = cabin.platform_mesh.as_deref()?;
    let find = |ty: &crate::VehicleType, transforms: &[Mat4]| {
        ty.meshes.iter().enumerate().find_map(|(i, mesh)| {
            let ident = ty.model.meshes.get(mesh.def_index)?.mesh_ident.as_deref()?;
            ident
                .eq_ignore_ascii_case(name)
                .then(|| transforms.get(i).copied())
                .flatten()
        })
    };
    let bay_part = cabin
        .seats
        .iter()
        .find(|s| s.wheelchair)
        .map(|s| s.part)
        .unwrap_or(0);
    let mut order: Vec<usize> = vec![bay_part, 0];
    order.extend(1..=v.trailers.len());
    order.dedup();
    for part in order {
        let found = if part == 0 {
            find(&v.ty, &v.mesh_transforms)
        } else {
            v.trailers.get(part - 1).and_then(|car| {
                let local = find(&car.ty, &car.mesh_transforms)?;
                let cp = cabin.parts.get(part)?;
                let turn = if cp.turned {
                    Mat4::from_rotation_z(std::f32::consts::PI)
                } else {
                    Mat4::IDENTITY
                };
                Some(Mat4::from_translation(cp.offset) * turn * local)
            })
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Each ramp of a bus with one at each side ready by its own variable
/// (`AccessSignals::ramp_doors`, in that order), then the stock MAN's middle
/// ramp (`middle_ramp`); empty where the bus has one system, whose ready is
/// `ramp_ready_of`.
pub(super) fn ramp_doors_ready_of(v: &VehicleInstance, cabin: &Cabin) -> Vec<bool> {
    cabin
        .access_signals
        .ramp_doors
        .iter()
        .chain(&cabin.access_signals.middle_ramp)
        .map(|d| {
            super::access_signals::ramp_ready_signals(|n| access_var(v, cabin, n), d.ready_var)
        })
        .collect()
}
