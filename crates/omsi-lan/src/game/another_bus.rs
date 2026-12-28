//! The card that says who drives a bus that is not installed here.

use super::*;

/// How near a player has to come to be told of.
const MET_WITHIN_M: f64 = 250.0;

/// Said once for each player and bus.
#[derive(Default)]
pub struct Told {
    /// The cards' texts, taken by the view.
    pub notes: Vec<String>,
    said: hashbrown::HashSet<(u32, String)>,
}

impl Told {
    pub(super) fn met(
        &mut self,
        rv: &RemoteVehicle,
        pose: &Pose,
        player: Option<&omsi_sim::VehicleInstance>,
    ) {
        let at = DVec3::new(pose.x, pose.y, pose.z);
        if rv.fallback
            && rv.read_failed.is_none()
            && player.is_some_and(|p| p.position.distance(at) < MET_WITHIN_M)
            && self.said.insert((pose.id, pose.bus.clone()))
        {
            self.notes.push(note(pose));
        }
    }
}

/// A bus's name as its maker and type give it, its file's where it says no type.
pub(super) fn spoken_name(maker: &str, type_name: &str, file: &std::path::Path) -> String {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let kind = match type_name.trim() {
        "" => &*stem,
        t => t,
    };
    format!("{maker} {kind}")
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// In English, for the game to translate.
fn note(pose: &Pose) -> String {
    let bus = match pose.bus_name.as_str() {
        "" => spoken_name("", "", std::path::Path::new(&pose.bus)),
        name => name.to_string(),
    };
    let player = &pose.name;
    format!("{player} drives {bus}, which you do not have: another bus is shown in its place")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_whose_bus_is_not_here_is_named_with_that_bus() {
        let mut pose = Pose {
            name: "Ada".into(),
            bus: "Vehicles/MAN_SD200/MAN_SD77.bus".into(),
            bus_name: "MAN NL 263".into(),
            ..Default::default()
        };
        assert!(note(&pose).starts_with("Ada drives MAN NL 263, which"));
        // (an older game sends no name: its file's)
        pose.bus_name.clear();
        assert!(note(&pose).starts_with("Ada drives MAN SD77, which"));
        assert_eq!(
            spoken_name("MAN", " ", std::path::Path::new("a/NL_202.bus")),
            "MAN NL 202"
        );
    }
}
