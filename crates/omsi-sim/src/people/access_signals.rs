//! The accessibility vocabulary existing mods already speak, detected so an
//! accessible bus works with the ramp or lift it has instead of only with the
//! new contract: the stock MAN NL/NG `ramplift.osc` (trigger `ramplift_wunsch`,
//! `ramp_pos`, `lift_pos_x`/`lift_pos_z`), the Brazilian manual ramp
//! (`cp_rampa_open`, `cp_rampa_l/r_pos`), request buttons (`*_pcd_request`) and
//! the tip-up seats of the wheelchair area (`klappsitz*`).
//!
//! Detection never makes a bus accessible by itself: without `[accessible] 1`
//! a wheelchair user still lets it go (see `cabin::ACCESSIBLE_WHEN_UNDECLARED`).
//! It does two things: on a bus declared accessible, the existing signals are
//! read and fired beside `PAX_Ramp_Ready` and the declared trigger; on a bus
//! declaring nothing, strong signals earn one log warning suggesting the mod
//! declare `[accessible] 1`, so its author finds out wheelchair users are
//! waiting for a bus that looks ready for them. See docs/MODDING.md,
//! "Accessible buses".

use crate::VehicleType;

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
}

impl AccessSignals {
    /// Whether the bus looks accessible enough to warn about where it declares
    /// nothing. A declared `[accessible]`, `1` or `0`, is the author's word
    /// either way and earns no warning.
    pub fn warn_undeclared(&self, declared: Option<bool>) -> bool {
        declared.is_none() && !self.strong.is_empty()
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
    if var("ramp_pos").is_some_and(|x| x >= 0.99) {
        return true;
    }
    if var("cp_rampa_open").is_some_and(|x| x > 0.5) {
        return true;
    }
    if ["cp_rampa_l_pos", "cp_rampa_r_pos", "cp_rampa_l_pos1", "cp_rampa_r_pos1"]
        .iter()
        .any(|n| var(n).is_some_and(|x| x >= 0.9))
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
    if x < 0.99 {
        return false;
    }
    match (var("lift_pos_z"), var("lift_pos_z_limit")) {
        (Some(z), Some(limit)) => limit <= 0.03 || z >= limit - 0.03,
        (Some(z), None) => z >= 0.2,
        _ => false,
    }
}

/// Whether a mesh file name is ramp or lift geometry (`Elevador.o3d`,
/// `Piso_Rampa_L.o3d`, the stock `Rampe_*`/`Hublift_*`). Geometry alone proves
/// nothing works - it only feeds the warning.
fn ramp_mesh(file: &str) -> bool {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file).to_ascii_lowercase();
    ["elevador", "rampa", "rampe", "hublift", "lift"]
        .iter()
        .any(|w| name.contains(w))
}

/// Detect the signals of a train from its sections' types: compiled script
/// triggers and variables, the scripts the `.bus` files name, and model mesh
/// names. Read once, when the cabin is put together.
pub fn detect(types: &[&VehicleType]) -> AccessSignals {
    let mut out = AccessSignals::default();
    let mut strong = |out: &mut AccessSignals, sign: &'static str| {
        if !out.strong.contains(&sign) {
            out.strong.push(sign);
        }
    };
    for ty in types {
        let program = &ty.program;
        let has_var = |n: &str| program.var(n).is_some();
        let writes = |n: &str| program.var(n).is_some_and(|id| program.stores(id));
        if ty
            .def
            .scripts
            .scripts
            .iter()
            .any(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("ramplift.osc")))
        {
            strong(&mut out, "the stock ramplift.osc");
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
        assert!(ready(&[("cp_rampa_open", 1.0)]), "the manual ramp open");
        assert!(ready(&[("cp_rampa_l_pos", 0.95)]));
        assert!(ready(&[("cp_rampa_r_pos1", 1.0)]));
        assert!(
            ready(&[("lift_pos_x", 1.0), ("lift_pos_z", 0.28), ("lift_pos_z_limit", 0.3)]),
            "the stock lift out and down at the ground"
        );
        assert!(
            ready(&[("lift_pos_x", 1.0), ("lift_pos_z", 0.0), ("lift_pos_z_limit", 0.02)]),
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
        assert!(!ready(&[("cp_rampa_l_pos", 0.2)]));
        assert!(
            !ready(&[("lift_pos_x", 1.0), ("lift_pos_z", 0.0), ("lift_pos_z_limit", 0.3)]),
            "out but still up at the floor: not at the ground"
        );
        assert!(
            !ready(&[("lift_pos_x", 0.5), ("lift_pos_z", 0.3), ("lift_pos_z_limit", 0.3)]),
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
    fn ramp_geometry_is_recognised_by_name() {
        assert!(ramp_mesh("1724\\Interior\\Elevador.o3d"));
        assert!(ramp_mesh("BRT/F/Interior/Piso_Rampa_L.o3d"));
        assert!(ramp_mesh("Generic/Hublift_1.o3d"));
        assert!(!ramp_mesh("Interior/Banco_Cadeirante.o3d"));
        assert!(!ramp_mesh("Body.o3d"));
    }
}
