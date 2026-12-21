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
    /// The strong signs found, named for the log warning: a ramp/lift script,
    /// its variables, a request button, or ramp/lift geometry. Empty where the
    /// bus shows nothing (a stock SD200/202, a high-floor mod with only the
    /// pram button).
    pub strong: Vec<&'static str>,
    /// A complete, working system, where one section has the whole chain:
    /// request, animation, and a ready variable the script writes. Such a
    /// bus is recognised as accessible where it declares nothing.
    pub complete: Option<CompleteSystem>,
    /// The lift platform mesh's `[mesh_ident]`, where a mesh animated by
    /// `lift_pos_x`/`lift_pos_z` names one (the stock `hublift_2`): the
    /// platform a recognised lift carries its passenger on, with nothing
    /// declared.
    pub platform_mesh: Option<String>,
    /// Where the ramp/lift system is in the cabin frame (the centre of its
    /// animated mesh): the accessible door is the entry/exit nearest it.
    pub system_at: Option<Vec3>,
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
}

/// The ready signals, in the order they are believed: the new contract first,
/// then the stock ramp, the Brazilian manual ramp, and the stock lift. Any one
/// of them reporting ready is enough; a variable the vehicle does not declare
/// is never invented, and one declared but never written stays at 0 and
/// reports nothing, so the wait still times out as before.
pub fn ramp_ready_signals(var: impl Fn(&str) -> Option<f32>) -> bool {
    if var("PAX_Ramp_Ready").is_some_and(|x| x > 0.5) {
        return true;
    }
    if var("ramp_pos").is_some_and(|x| x >= 0.995) {
        return true;
    }
    // the manual ramp fully out: `cp_rampa_open` alone is not ready - the
    // Millennium writes it from 0.2 of travel, a ramp still mostly folded
    if [
        "cp_rampa_l_pos",
        "cp_rampa_r_pos",
        "cp_rampa_l_pos1",
        "cp_rampa_r_pos1",
    ]
    .iter()
    .any(|n| var(n).is_some_and(|x| x >= 0.95))
    {
        return true;
    }
    // the stock lift at the ground: fully out (`lift_pos_x` 0..1) and fully
    // down (`lift_pos_z` 0..`lift_pos_z_limit`, the limit the script measures
    // from the ground under the platform, at most 0.3). Where the script does
    // not report its limit, down is taken as past 0.2 of travel; a limit of
    // nearly nothing (high ground) counts as down where it stands.
    let Some(x) = var("lift_pos_x") else {
        return false;
    };
    if x < 0.995 {
        return false;
    }
    match (var("lift_pos_z"), var("lift_pos_z_limit")) {
        (Some(z), Some(limit)) => z >= limit - 0.01,
        (Some(z), None) => z >= 0.2,
        _ => false,
    }
}

/// Where a lift platform stands: fully out and down at the ground, fully
/// out and up at the floor, or anywhere between (in transit, or stowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiftAt {
    Down,
    Up,
    Moving,
}

/// The lift's place from its variables, where it reports them: down is the
/// boarding-ready place above; up is fully out with `lift_pos_z` back at
/// the floor. Anything else is in transit - nobody crosses onto or off a
/// platform that is still moving, and whoever stands on it is carried.
pub fn lift_at(var: impl Fn(&str) -> Option<f32>) -> Option<LiftAt> {
    let x = var("lift_pos_x")?;
    let z = var("lift_pos_z")?;
    if x < 0.995 {
        return Some(LiftAt::Moving);
    }
    if z <= 0.01 {
        return Some(LiftAt::Up);
    }
    match var("lift_pos_z_limit") {
        Some(limit) if z >= limit - 0.01 => Some(LiftAt::Down),
        None if z >= 0.2 => Some(LiftAt::Down),
        _ => Some(LiftAt::Moving),
    }
}

/// Whether a mesh file name is ramp or lift geometry (`Elevador.o3d`,
/// `Piso_Rampa_L.o3d`, the stock `Rampe_*`/`Hublift_*`). Geometry alone proves
/// nothing works - it only feeds the warning.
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
            // the stock MAN carries both: a lift at the front door and a
            // ramp at the middle one. The lift is the recognised system -
            // its platform cycle is the one boarding waits on - so it wins
            // where both chains are complete.
            if writes("lift_pos_x") && writes("lift_pos_z") {
                out.complete.get_or_insert(CompleteSystem::StockLift);
            } else if writes("ramp_pos") {
                out.complete.get_or_insert(CompleteSystem::StockRamp);
            }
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
            out.complete.get_or_insert(CompleteSystem::ManualRamp);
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
        // the platform/ramp mesh itself: animated by the system's own
        // variables, named for the anchor, placed for the accessible door
        for (i, mesh) in ty.model.meshes.iter().enumerate() {
            let animated = mesh.animations.iter().any(|a| match out.complete {
                Some(CompleteSystem::StockLift) => {
                    ["lift_pos_x", "lift_pos_z"].contains(&a.variable.as_str())
                }
                Some(CompleteSystem::StockRamp) => a.variable == "ramp_pos",
                _ => {
                    ["lift_pos_x", "lift_pos_z", "ramp_pos"].contains(&a.variable.as_str())
                        || a.variable.starts_with("cp_rampa_")
                }
            });
            if animated && ramp_mesh(&mesh.file) {
                if out.platform_mesh.is_none() {
                    out.platform_mesh = mesh.mesh_ident.clone();
                }
                if out.system_at.is_none() {
                    out.system_at = ty.meshes.iter().enumerate().find_map(|(j, m)| {
                        (m.def_index == i)
                            .then(|| ty.mesh_bounds.get(j))
                            .flatten()
                            .filter(|(_, r)| *r > 0.0)
                            .map(|(centre, _)| m.pivot.transform_point3(*centre))
                    });
                }
            }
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
        if ty.model.meshes.iter().any(|m| ramp_mesh(&m.file)) {
            strong(&mut out, "ramp or lift geometry");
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
        ramp_ready_signals(|n| map.get(n).copied())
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
        assert!(
            ready(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.3),
                ("lift_pos_z_limit", 0.3)
            ]),
            "the stock lift out and down at the ground"
        );
        assert!(
            ready(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.02),
                ("lift_pos_z_limit", 0.02)
            ]),
            "high ground: the platform is down where it stands"
        );
        assert!(ready(&[("lift_pos_x", 1.0), ("lift_pos_z", 0.25)]));
    }

    #[test]
    fn no_signal_no_ready() {
        assert!(!ready(&[]), "nothing declared, nothing invented");
        assert!(!ready(&[("PAX_Ramp_Ready", 0.0)]));
        assert!(!ready(&[("ramp_pos", 0.5)]), "halfway down is not down");
        assert!(!ready(&[("cp_rampa_open", 0.0)]), "declared, never written");
        assert!(!ready(&[("cp_rampa_l_pos", 0.9)]), "not fully out yet");
        assert!(!ready(&[("cp_rampa_l_pos", 0.2)]));
        assert!(
            !ready(&[
                ("lift_pos_x", 1.0),
                ("lift_pos_z", 0.0),
                ("lift_pos_z_limit", 0.3)
            ]),
            "out but still up at the floor: not at the ground"
        );
        assert!(
            !ready(&[
                ("lift_pos_x", 0.5),
                ("lift_pos_z", 0.3),
                ("lift_pos_z_limit", 0.3)
            ]),
            "down but not out"
        );
        assert!(!ready(&[("lift_pos_x", 1.0)]), "no height reported");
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
}
