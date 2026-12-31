use super::*;

fn figure(dir: &std::path::Path) -> Arc<HumanType> {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    std::fs::write(dir.join("coat.bmp"), "not a picture").unwrap();
    let mut ty = HumanType::load(&dir.join("person.hum")).unwrap();
    ty.meshes.push(omsi_sim::human::HumanMesh {
        data: Default::default(),
        materials: vec![omsi_o3d::Material {
            diffuse: [1.0; 4],
            specular: [0.0; 3],
            emissive: [0.0; 3],
            specular_power: 0.0,
            texture: "coat.bmp".into(),
            metallic_roughness: None,
        }],
        bones: Vec::new(),
        skin: Vec::new(),
        alpha: Vec::new(),
        morphs: Vec::new(),
    });
    Arc::new(ty)
}

#[test]
fn nobody_vanishes_while_their_new_clothes_are_read() {
    let dir = std::env::temp_dir().join(format!("openomsi_late_{}", std::process::id()));
    let ty = figure(&dir);
    let key = (Arc::as_ptr(&ty) as usize, 1);
    let mut view = PeopleView::new();
    view.pictures_later = true;
    view.people.insert(
        7,
        PersonView {
            meshes: vec![(5, 3)],
            made_as: (key.0, 0),
            ..Default::default()
        },
    );

    assert!(view.changes_later(7, &ty, 1, &dir));
    assert_eq!(view.people[&7].meshes.len(), 1);
    assert!(view.hidden.is_empty());

    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !view.warm.is_read(key) {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
        view.warm.take_done();
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!view.changes_later(7, &ty, 1, &dir));

    view.retire_meshes(7);
    assert!(view.spare.contains_key(&(key.0, 0, 0)));
}
