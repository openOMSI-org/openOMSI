use super::*;
use omsi_model::{LightEnh2, MeshDef, Model};
use omsi_sim::VehicleHost;

fn car(lights: Vec<LightEnh2>) -> VehicleInstance {
    let mut model = Model::default();
    model.meshes.push(MeshDef {
        light_enh_2: lights,
        ..Default::default()
    });
    let ty = std::sync::Arc::new(VehicleType {
        def: omsi_vehicle::Vehicle {
            bounding_box: Some([1.8, 4.5, 1.6, 0.0, 0.2, 0.8]),
            ..Default::default()
        },
        model,
        model_dir: Default::default(),
        program: Default::default(),
        meshes: Vec::new(),
        lod_meshes: Vec::new(),
        paint_schemes: Vec::new(),
        texchanges: Vec::new(),
        wheel_meshes: Vec::new(),
        suspension_axles: Vec::new(),
        missing_packs: Vec::new(),
        mesh_bounds: Vec::new(),
        mesh_boxes: Vec::new(),
    });
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.position = DVec3::new(1000.0, 2000.0, 30.0);
    v
}

fn light(x: f32, z: f32, color: [f32; 3]) -> LightEnh2 {
    LightEnh2 {
        pos: [x, 0.0, z],
        color,
        ..Default::default()
    }
}

#[test]
fn the_lamps_are_the_cars_own_or_on_its_roof() {
    let blue = [0.0, 0.0, 255.0];
    let own = car(vec![
        light(-0.5, 1.7, blue),
        light(-0.5, 1.7, blue),
        light(0.5, 1.7, blue),
        light(0.8, 0.7, [215.0, 215.0, 255.0]),
        light(0.3, 0.6, blue),
    ]);
    let at = lamps(&own.ty);
    assert_eq!(at, [Vec3::new(-0.5, 0.0, 1.7), Vec3::new(0.5, 0.0, 1.7)]);
    let at = lamps(&car(vec![]).ty);
    assert_eq!(at.len(), 2);
    assert!(at.iter().all(|p| (p.z - 1.65).abs() < 1e-3 && p.y == 0.2));
}

#[test]
fn they_flash_in_turns_and_light_the_street_at_night_only() {
    let v = car(vec![]);
    let mut b = Beacons::default();
    let (mut left, mut right) = (0, 0);
    for k in 0..100 {
        let (mut coronas, mut lights) = (Vec::new(), Vec::new());
        b.push(
            &mut coronas,
            &mut lights,
            [(3, &v)].into_iter(),
            k as f32 * 0.01,
            0.0,
        );
        assert!(lights.is_empty(), "by day");
        let on = |k: usize| coronas[2 * k].brightness > 1.0;
        assert!(!(on(0) && on(1)));
        left += on(0) as u32;
        right += on(1) as u32;
    }
    assert!(left > 15 && right > 15, "{left} {right}");
    let (mut coronas, mut lights) = (Vec::new(), Vec::new());
    b.push(&mut coronas, &mut lights, [(3, &v)].into_iter(), 2.0, 1.0);
    assert_eq!(lights.len(), 1);
    b.push(&mut coronas, &mut lights, std::iter::empty(), 2.1, 1.0);
    assert!(b.cars.is_empty(), "the call is over");
}

#[test]
fn a_car_whose_own_blue_lights_shine_gets_none() {
    let v = car(vec![light(0.0, 1.7, [0.0, 0.0, 255.0])]);
    let mut b = Beacons::default();
    let mut shown = |time: f32, own: f32| {
        let (mut coronas, mut lights) = (Vec::new(), Vec::new());
        coronas.push(Corona {
            position: v.position + DVec3::Z * 1.7,
            color: [0.0, 0.0, 1.0],
            brightness: own,
            ..Default::default()
        });
        b.push(&mut coronas, &mut lights, [(3, &v)].into_iter(), time, 1.0);
        coronas.len() - 1
    };
    assert_eq!(shown(10.0, 1.0), 0);
    assert_eq!(shown(10.5, 0.0), 0, "its own are between two flashes");
    assert_eq!(shown(11.5, 0.0), 2, "they went out");
}
