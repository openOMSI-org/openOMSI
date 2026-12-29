use glam::Vec3;
use omsi_model::{LightEnh2, MeshDef, Model, Spotlight2, SpotlightCookie};
use omsi_render::PointLight;
use omsi_sim::{VehicleHost, VehicleInstance, VehicleType};

fn lamp(x: f32, y: f32) -> LightEnh2 {
    LightEnh2 {
        pos: [x, y, 0.7],
        dir: [0.0, y.signum(), 0.0],
        color: [255.0, 255.0, 240.0],
        variable: "1".into(),
        factor: 1.0,
        ..Default::default()
    }
}

fn vehicle(lamps: Vec<LightEnh2>, mut model: Model) -> VehicleInstance {
    model.meshes.push(MeshDef {
        light_enh_2: lamps,
        ..Default::default()
    });
    let ty = std::sync::Arc::new(VehicleType {
        def: omsi_vehicle::Vehicle {
            bounding_box: Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]),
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
    VehicleInstance::new(ty, VehicleHost::new(Default::default()))
}

fn hit(v: &mut VehicleInstance, x: f32, y: f32) {
    let push = Vec3::new(0.0, -y.signum(), 0.0);
    v.receive_dynamic_impact(Vec3::new(x, y, 0.7), push, 8.0, 150_000.0);
    let lamps = v.ty.model.meshes.iter().flat_map(|m| &m.light_enh_2);
    let fades = lamps.map(|l| !v.beam_out(0, Vec3::from(l.pos)) as u8 as f32);
    v.light_fade = fades.collect();
    assert!(v.light_fade.contains(&0.0), "the blow broke a lamp");
}

fn beams(v: &VehicleInstance) -> Vec<PointLight> {
    let mut lights = Vec::new();
    super::vehicle_lights(
        v,
        &mut Vec::new(),
        &mut lights,
        true,
        &Default::default(),
        true,
    );
    lights
}

#[test]
fn a_broken_headlamp_takes_its_openomsi_beam_with_it() {
    let values = [
        0.9, 6.0, 0.7, 0.0, 1.0, 0.0, 255.0, 255.0, 240.0, 100.0, 30.0, 70.0,
    ];
    let pair = Model {
        spotlights_2: vec![Spotlight2 {
            values,
            variable: "1".into(),
            mirrored: true,
        }],
        ..Default::default()
    };
    let cookies = Model {
        spotlight_cookies: [0.9, -0.9]
            .map(|x| SpotlightCookie {
                pos: [x, 6.0, 0.7],
                dir: [0.0, 1.0, 0.0],
                color: [255.0; 3],
                range: 100.0,
                width: 60.0,
                height: 30.0,
                variable: "1".into(),
                ..Default::default()
            })
            .to_vec(),
        ..Default::default()
    };
    for model in [pair, cookies] {
        let mut v = vehicle(vec![lamp(0.9, 6.0), lamp(-0.9, 6.0)], model);
        let sound = beams(&v);
        assert!(sound.iter().any(|l| l.position.x > 0.5));
        hit(&mut v, 0.9, 6.0);
        let left = beams(&v);
        assert!(!left.is_empty() && left.len() * 2 == sound.len());
        for l in &left {
            assert!(l.position.x < -0.5, "the broken lamp's beam is out");
            let as_before = |s: &PointLight| {
                s.position == l.position && s.mode == l.mode && s.intensity == l.intensity
            };
            assert!(sound.iter().any(as_before), "the other shines as it did");
        }
    }
}

#[test]
fn a_single_headlamp_keeps_its_light_when_the_tail_lamp_breaks() {
    let light = |v: &VehicleInstance| beams(v).iter().map(|l| l.intensity).sum::<f32>();
    let mut bike = vehicle(vec![lamp(0.0, 6.0), lamp(0.0, -6.0)], Model::default());
    let sound = light(&bike);
    assert!(sound > 0.0);
    hit(&mut bike, 0.0, -6.0);
    assert_eq!(light(&bike), sound);

    let mut car = vehicle(vec![lamp(0.9, 6.0), lamp(-0.9, 6.0)], Model::default());
    let sound = light(&car);
    hit(&mut car, 0.9, 6.0);
    let one = light(&car);
    assert!((one / sound - 0.5).abs() < 0.01, "{one} of {sound}");
}
