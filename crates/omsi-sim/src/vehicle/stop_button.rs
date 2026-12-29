//! The stop buttons a rider presses, told by the names OMSI's buses give them.

use super::{VehicleMesh, VehicleType};
use omsi_model::Model;

/// Whether `event` is a passenger's stop button: `int_haltewunsch`, `door_haltewunsch_2`,
/// `door_halt_kinderwagen`, `door_rampenwunsch`. The cab's own switches (`cp_haltewunsch_2`)
/// are the driver's.
pub fn is_stop_button(event: &str) -> bool {
    let e = event.trim().to_ascii_lowercase();
    let asks = ["wunsch", "door_halt", "stoprequest", "stop_request"];
    !e.starts_with("cp_") && asks.iter().any(|a| e.contains(a))
}

/// Whether `m` is one: a type loaded for the AI keeps it whole, for the player who rides along
/// to press.
pub(super) fn is_stop_button_mesh(model: &Model, m: &VehicleMesh) -> bool {
    let def = model.meshes.get(m.def_index);
    def.and_then(|d| d.mouse_event.as_deref())
        .is_some_and(is_stop_button)
}

impl VehicleType {
    /// Whether it was loaded for the AI, most of its meshes let go.
    pub fn is_ai_copy(&self) -> bool {
        (0..self.meshes.len()).any(|i| self.mesh_dropped(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_passengers_buttons_are_theirs() {
        for theirs in [
            "int_haltewunsch",
            "door_haltewunsch_2",
            "Door_Halt_Kinderwagen",
            "door_rampenwunsch",
        ] {
            assert!(is_stop_button(theirs), "{theirs}");
        }
        for the_drivers in [
            "cp_haltewunsch_2",
            "cp_haltewunsch_deaktiviert",
            "drb_halt_next",
        ] {
            assert!(!is_stop_button(the_drivers), "{the_drivers}");
        }
    }

    /// The traffic's buses let their meshes go; without its points and its bounds nothing is
    /// found under the cursor, and the button cannot be pressed.
    #[test]
    fn a_bus_loaded_for_the_ai_keeps_its_stop_buttons() {
        let dir = std::env::temp_dir().join(format!("oo_stop_button_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let x =
            "xof 0303txt 0032\nMesh m {\n 3;\n 0;0;0;,\n 1;0;0;,\n 0;1;0;;\n 1;\n 3;0,1,2;;\n}\n";
        std::fs::write(dir.join("a.x"), x).unwrap();
        std::fs::write(dir.join("a.bus"), "[model]\r\nmodel.cfg\r\n").unwrap();
        let mesh = |event: &str| format!("[mesh]\r\na.x\r\n\r\n[mouseevent]\r\n{event}\r\n\r\n");
        let model = mesh("door_haltewunsch_2") + &mesh("cp_haltewunsch") + "[mesh]\r\na.x\r\n";
        std::fs::write(dir.join("model.cfg"), model).unwrap();
        let load = |ai: bool| VehicleType::load_with(&dir, &dir.join("a.bus"), !ai, &[]).unwrap();
        let (ai, own) = (load(true), load(false));
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!((ai.meshes.len(), own.meshes.len()), (3, 3));
        let whole = |t: &VehicleType| {
            [0, 1, 2].map(|i| !t.meshes[i].data.positions.is_empty() && t.mesh_bounds[i].1 > 0.0)
        };
        assert_eq!(whole(&ai), [true, false, false]);
        assert_eq!(whole(&own), [true; 3]);
        assert!(ai.is_ai_copy() && !own.is_ai_copy());
    }
}
