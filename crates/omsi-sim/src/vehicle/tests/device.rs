use super::*;

/// A box of 0.2 m about `at`, in the axes of an `.obj` (y up, z backward).
fn cube(at: [f32; 3]) -> String {
    let mut s = String::new();
    for i in 0..8 {
        let c = [0, 1, 2].map(|k| at[k] + if i >> k & 1 == 1 { 0.1 } else { -0.1 });
        s += &format!("v {} {} {}\n", c[0], c[1], -c[2]);
    }
    s + "f 1 2 3\nf 4 5 6\nf 6 7 8\nf 1 7 8\n"
}

struct Pack(PathBuf);

impl Pack {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("omsi_device_{tag}_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("bus")).unwrap();
        std::fs::create_dir_all(dir.join("printer")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        write(
            "bus/a.bus",
            "[model]\nmodel.cfg\n[varnamelist]\n1\nv.txt\n[script]\n1\ns.osc\n",
        );
        write("bus/v.txt", "bus_time\n");
        write(
            "bus/s.osc",
            "{frame}\n(L.L.bus_time) 1 + (S.L.bus_time)\n0 0 0 0 7 (M.V.STSetColor)\n{end}\n",
        );
        write(
            "bus/model.cfg",
            "[scripttexture]\n8\n8\n[LOD]\n0.1\n[mesh]\nbody.obj\n[mesh]\nold.obj\n\
             [mesh]\nold_key.obj\n[LOD]\n0\n[mesh]\nbody.obj\n",
        );
        let far = cube([0.0, 0.0, 8.0]) + "f 9 10 16\n";
        write("bus/body.obj", &(cube([0.0; 3]) + &far));
        write("bus/old.obj", &cube([0.5, 1.0, 5.0]));
        write(
            "bus/old_key.obj",
            "v 0.5 1 -5\nv 0.51 1 -5\nv 0.5 1.01 -5\nf 1 2 3\n",
        );
        write(
            "printer/p.device",
            "[friendlyname]\nACME\nP1\n\n[model]\nmodel.cfg\n[varnamelist]\n1\nv.txt\n\
             [script]\n1\ns.osc\n",
        );
        write("printer/v.txt", "printer_time\n");
        write(
            "printer/s.osc",
            "{frame}\n(L.L.printer_time) 1 + (S.L.printer_time)\n\
             0 255 10 20 30 (M.V.STSetColor)\n{end}\n",
        );
        write(
            "printer/model.cfg",
            "[scripttexture]\n4\n4\n[LOD]\n0\n[mesh]\ncase.obj\n[mouseevent]\nprinter_key\n",
        );
        write("printer/case.obj", &cube([3.0, 3.0, 3.0]));
        Pack(dir)
    }

    fn load(&self, places: &[Place]) -> VehicleType {
        let fitted: Vec<Fitting> = (places.iter())
            .map(|place| Fitting {
                device: self.0.join("printer/p.device"),
                place: *place,
                hidden: vec!["old.obj".into()],
            })
            .collect();
        VehicleType::load_fitted(&self.0, &self.0.join("bus/a.bus"), &fitted).unwrap()
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Where the middle of the device's case stands in the bus.
fn case_at(v: &mut VehicleInstance) -> Vec3 {
    let mut xf: Vec<Mat4> = v.animators.iter().map(|a| a.settled(&[])).collect();
    crate::anim::apply_parents(&v.animators, &mut xf);
    let i = v.ty.meshes.len() - 1;
    let (lo, hi) = v.ty.mesh_boxes[i];
    xf[i].transform_point3((lo + hi) * 0.5)
}

#[test]
fn a_device_joins_the_bus_in_its_place() {
    let pack = Pack::new("joins");
    let place = Place {
        pos: [0.5, 5.0, 1.0],
        turn: 30.0,
        tilt: 10.0,
    };
    let ty = pack.load(&[place]);
    assert!(ty.program.errors.is_empty(), "{:?}", ty.program.errors);
    let files: Vec<&str> = (ty.meshes.iter())
        .map(|m| ty.model.meshes[m.def_index].file.as_str())
        .collect();
    assert_eq!(
        files,
        ["body.obj", "old.obj", "old_key.obj", "", "case.obj"]
    );
    assert!(ty.meshes[1].data.positions.is_empty(), "taken out");
    assert!(!ty.meshes[4].data.positions.is_empty());
    let far = &ty.model.meshes[ty.lod_meshes[0].def_index];
    assert_eq!(far.file, "body.obj");
    assert_eq!(ty.model.script_textures, [(8, 8), (4, 4)]);

    let mut v = VehicleInstance::new(Arc::new(ty), VehicleHost::default());
    assert!((case_at(&mut v) - Vec3::new(0.5, 5.0, 1.0)).length() < 1e-4);
    let moved = Place {
        pos: [-0.2, 4.0, 1.5],
        ..place
    };
    v.place_device(0, &pack.0.join("printer/p.device"), &moved);
    assert!((case_at(&mut v) - Vec3::new(-0.2, 4.0, 1.5)).length() < 1e-4);

    let (ty, mut vm) = (v.ty.clone(), Vm::new());
    vm.run_frame(&ty.program, &mut v.state, &mut v.host);
    assert_eq!(
        (v.var("bus_time"), v.var("printer_time")),
        (Some(1.0), Some(1.0))
    );
    assert_eq!(v.host.script_textures[0].color, [0, 0, 7, 0]);
    assert_eq!(v.host.script_textures[1].color, [10, 20, 30, 255]);
}

#[test]
fn a_device_fitted_twice_runs_once_and_stands_in_both_places() {
    let pack = Pack::new("twice");
    let at = |y| Place {
        pos: [0.5, y, 1.0],
        ..Default::default()
    };
    let ty = pack.load(&[at(5.0), at(2.0)]);
    assert!(ty.program.errors.is_empty(), "{:?}", ty.program.errors);
    assert_eq!(ty.model.script_textures.len(), 2, "one set of displays");
    let mut v = VehicleInstance::new(Arc::new(ty), VehicleHost::default());
    let plain = VehicleType::load(&pack.0, &pack.0.join("bus/a.bus")).unwrap();
    assert_ne!(v.ty.made_of(), plain.made_of(), "not shared on the GPU");
    let (_, corner) = v.ty.model_box().unwrap();
    assert!(corner.x < 1.0, "the case was made at 3 m");
    v.place_device(0, &pack.0.join("printer/p.device"), &at(6.0));
    assert!((case_at(&mut v) - Vec3::new(0.5, 2.0, 1.0)).length() < 1e-4);
    v.place_device(1, &pack.0.join("printer/p.device"), &at(3.0));
    assert!((case_at(&mut v) - Vec3::new(0.5, 3.0, 1.0)).length() < 1e-4);
    v.place_device(1, &pack.0.join("printer/other.device"), &at(7.0));
    assert!((case_at(&mut v) - Vec3::new(0.5, 3.0, 1.0)).length() < 1e-4);
    let (ty, mut vm) = (v.ty.clone(), Vm::new());
    vm.run_frame(&ty.program, &mut v.state, &mut v.host);
    assert_eq!(v.var("printer_time"), Some(1.0));
}

#[test]
fn a_device_that_is_gone_leaves_the_bus_as_it_was() {
    let pack = Pack::new("gone");
    std::fs::remove_file(pack.0.join("printer/p.device")).unwrap();
    let ty = pack.load(&[Place::default()]);
    assert_eq!(ty.meshes.len(), 3);
    assert!(!ty.meshes[1].data.positions.is_empty());
    assert!(ty.def.devices.is_empty());
}

#[test]
fn a_printer_is_taken_out_with_its_keys_and_the_body_stays() {
    let pack = Pack::new("parts");
    let ty = VehicleType::load(&pack.0, &pack.0.join("bus/a.bus")).unwrap();
    let (files, middle) = ty.part_to_take_out(1).unwrap();
    assert_eq!(files, ["old.obj", "old_key.obj"]);
    assert!((Vec3::from(middle) - Vec3::new(0.5, 5.0, 1.0)).length() < 1e-4);
    assert!(ty.part_to_take_out(0).is_none());
}
