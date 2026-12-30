//! OMSI 2's object complexity limit (options, *Max. complexity*): the decoration a slower PC
//! does without.
//!
//! An object says how much it matters twice: its `.sco` in `[complexity]` and its record on
//! the map in the first line (0 the most important, up to 3). Omsi.exe leaves out a record
//! above the map's limit when it reads the tile (0x792aaf, 0x7932d4, 0x794566) and does not
//! draw an object above the object limit (0x78e74d, 0x78ea32, 0x78ed9f, 0x78ff73). Here one
//! limit stands for both, and what the game itself needs of an object is never left out.

use super::staging::{ObjectType, StagedObject};

/// Every object is shown: no content says more than 3.
pub const ALL: u8 = 3;

/// How much an object can be done without: the higher of what its file and its record say.
fn level(complexity: i32, detail: u8) -> u8 {
    (complexity.clamp(0, ALL as i32) as u8).max(detail.min(ALL))
}

/// Something of the object is more than a picture: a road or the ground, a stop, a signal,
/// a sound, a place people wait or fill up at.
fn needed(ot: &ObjectType) -> bool {
    let s = &ot.sco;
    s.surface
        || s.render_type.is_ground_layer()
        || !ot.holes.is_empty()
        || !s.paths.is_empty()
        || !s.spline_helpers.is_empty()
        || !s.traffic_lights.is_empty()
        || s.switch.is_some()
        || s.is_bus_stop
        || s.is_entry_point
        || s.is_car_park
        || s.is_traffic_light
        || s.is_signal
        || s.is_help_arrow
        || s.is_depot
        || s.is_petrol_station
        || s.passenger_cabin.is_some()
        || s.sound.is_some()
        || !s.trigger_boxes.is_empty()
}

/// Whether the object is left out of the picture (and not run into) at this limit. Its place
/// is still known: what hangs on it stands where it stood. A car on a parking space has a
/// setting of its own, the number of parked cars.
pub(super) fn left_out(o: &StagedObject, limit: u8) -> bool {
    limit < ALL && !o.parked && level(o.ot.sco.complexity, o.detail) > limit && !needed(&o.ot)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::staging::Placement;
    use super::super::*;
    use super::*;

    /// An object type of nothing but its file.
    pub(crate) fn object_type(sco: SceneryObject) -> ObjectType {
        ObjectType {
            sco,
            model: Model::default(),
            meshes: Vec::new(),
            mesh_def_index: Vec::new(),
            sound_path: Default::default(),
            model_dir: Default::default(),
            mesh_visible: Vec::new(),
            mesh_pivots: Vec::new(),
            mesh_shadow: Vec::new(),
            mesh_casts: Vec::new(),
            has_mouse_events: false,
            program: None,
            lower_lods: Vec::new(),
            lod0_min: 0.0,
            paint_scheme_count: 0,
            dynamic_textures: Vec::new(),
            holes: Vec::new(),
            deform: None,
            collision: None,
            collision_materials: Vec::new(),
            paint: false,
            camera: Default::default(),
            collision_shape: Default::default(),
            embedded_lights: Default::default(),
            mesh_spheres: Default::default(),
            crash_box: Default::default(),
            crossing_meshes: Default::default(),
            flats: Default::default(),
            house: Default::default(),
        }
    }

    fn object(sco: SceneryObject, detail: u8) -> StagedObject {
        let ot = Arc::new(object_type(sco));
        StagedObject {
            ot,
            id: 1,
            place: Placement::Ground {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                rot: [0.0; 3],
            },
            rules: Vec::new(),
            extra: Vec::new(),
            lamp_parent: None,
            parked: false,
            map_object: true,
            detail,
            instance: 0,
            key: 1,
        }
    }

    fn marked(complexity: i32) -> SceneryObject {
        SceneryObject {
            complexity,
            ..Default::default()
        }
    }

    /// The object's file and its record on the map each say how little it matters; the
    /// higher number counts, and at the highest limit nothing is left out.
    #[test]
    fn decoration_above_the_limit_is_left_out() {
        for (complexity, detail, limit, out) in [
            (0, 0, 0, false),
            (1, 0, 0, true),
            (1, 0, 1, false),
            (0, 2, 1, true),
            (2, 1, 2, false),
            (3, 0, 2, true),
            (9, 200, ALL, false),
            (-4, 0, 0, false),
        ] {
            assert_eq!(
                left_out(&object(marked(complexity), detail), limit),
                out,
                "complexity {complexity}, record {detail}, limit {limit}"
            );
        }
    }

    /// A stop, a road, a waiting place and a sound source stay whatever they are marked.
    #[test]
    fn what_the_game_needs_always_stays() {
        let stop = SceneryObject {
            is_bus_stop: true,
            ..marked(3)
        };
        let road = SceneryObject {
            surface: true,
            ..marked(3)
        };
        let bench = SceneryObject {
            passenger_cabin: Some("cabin.cfg".into()),
            ..marked(3)
        };
        let fountain = SceneryObject {
            sound: Some("water.cfg".into()),
            ..marked(3)
        };
        for sco in [stop, road, bench, fountain] {
            assert!(!left_out(&object(sco, 3), 0));
        }
        let mut car = object(marked(0), 3);
        car.parked = true;
        assert!(
            !left_out(&car, 0),
            "parked cars have a setting of their own"
        );
    }
}
