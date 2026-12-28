//! The card that says who drives a bus that is not installed here.

use super::*;

/// How near a player has to come to be told of.
const MET_WITHIN_M: f64 = 250.0;

/// Said once for each player and bus.
#[derive(Default)]
pub struct Told {
    /// Player and bus of each card, taken by the view.
    pub notes: Vec<(String, String)>,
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
            self.notes.push((pose.name.clone(), bus_of(pose)));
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

fn bus_of(pose: &Pose) -> String {
    match pose.bus_name.as_str() {
        "" => spoken_name("", "", std::path::Path::new(&pose.bus)),
        name => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bus_is_named_as_its_game_says_else_by_its_file() {
        let mut pose = Pose {
            bus: "Vehicles/MAN_SD200/MAN_SD77.bus".into(),
            bus_name: "MAN NL 263".into(),
            ..Default::default()
        };
        assert_eq!(bus_of(&pose), "MAN NL 263");
        // (an older game sends no name: its file's)
        pose.bus_name.clear();
        assert_eq!(bus_of(&pose), "MAN SD77");
        assert_eq!(
            spoken_name("MAN", " ", std::path::Path::new("a/NL_202.bus")),
            "MAN NL 202"
        );
    }
}
