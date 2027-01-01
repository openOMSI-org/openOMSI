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

    assert!(!view.anybody_waits());
    assert!(view.changes_later(7, &ty, 1, &dir));
    assert!(view.anybody_waits());
    assert_eq!(view.people[&7].meshes.len(), 1);
    assert!(view.hidden.is_empty());

    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while view.changes_later(7, &ty, 1, &dir) {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
        view.warm.take_done();
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(view.warm.ready.contains(&key));

    view.retire_meshes(7);
    assert!(!view.anybody_waits());
    assert!(view.spare.contains_key(&(key.0, 0, 0)));
}

#[test]
fn a_figure_still_being_read_holds_nobody_back_for_long() {
    let dir = std::env::temp_dir().join(format!("openomsi_late_group_{}", std::process::id()));
    let (read, unread) = (figure(&dir.join("read")), figure(&dir.join("unread")));
    let mut view = PeopleView::new();
    let until = Instant::now() + Duration::from_secs(20);
    while !view.pictures_read(&read, 0, &dir) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
        view.warm.take_done();
    }
    let both = || {
        vec![
            (7, unread.clone(), 0, DVec3::ZERO),
            (8, read.clone(), 0, DVec3::ZERO),
        ]
    };
    let mut entering = |now| {
        let (who, share) = view.entering(both(), now, &dir);
        (who.iter().map(|w| w.0).collect::<Vec<_>>(), share)
    };

    let start = Instant::now();
    assert_eq!(entering(start), (vec![], None));
    assert_eq!(entering(start + WAIT_FOR_ALL), (vec![8], None));
    assert_eq!(entering(start + WAIT_FOR_ALL), (vec![8], Some(FRAME_SHARE)));
    let _ = std::fs::remove_dir_all(&dir);
}
