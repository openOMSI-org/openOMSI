/// A route helper's text in letters its font lacks breaks its lines at `@` as OMSI's
/// own text textures do (#1553): two bands of letters, one above the other, no `@`.
#[test]
fn a_long_helper_text_is_made_smaller_before_it_is_narrowed() {
    let tt = omsi_model::TextTexture {
        width: 64,
        height: 128,
        color: [255.0; 3],
        ..Default::default()
    };
    let ink_rows = |text: &str| -> usize {
        let img = helper_text_image(&tt, None, text).expect("drawn with the interface font");
        (0..128)
            .filter(|&y| (0..64).any(|x| img.rgba[(y * 64 + x) * 4 + 3] > 0))
            .count()
    };
    // (#1696: the long name keeps letters of a readable shape: smaller, not only thinner)
    assert!(ink_rows("Łąka Łąka Łąka Łąka Łąka") < ink_rows("Łąka"));
}

#[test]
fn helper_text_breaks_lines_at_the_at_sign() {
    let tt = omsi_model::TextTexture {
        width: 256,
        height: 64,
        color: [255.0; 3],
        ..Default::default()
    };
    let rows = |text: &str| -> Vec<bool> {
        let img = helper_text_image(&tt, None, text).expect("drawn with the interface font");
        (0..64)
            .map(|y| (0..256).any(|x| img.rgba[(y * 256 + x) * 4 + 3] > 0))
            .collect()
    };
    let bands = |r: &[bool]| r.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(r[0]);
    assert_eq!(bands(&rows("Urząd")), 1);
    assert_eq!(bands(&rows("622@Urząd")), 2);
    assert_eq!(bands(&rows("622@Sosnowiec@Urząd")), 3);
}

use super::*;

#[test]
fn far_offset_forest_backdrops_keep_their_owner_tiles_visibility() {
    let rectangle = |x: f32, half_width: f32| MeshData {
        positions: vec![
            glam::Vec3::new(x, -half_width, -80.0),
            glam::Vec3::new(x, half_width, -80.0),
            glam::Vec3::new(x, half_width, 127.0),
            glam::Vec3::new(x, -half_width, 127.0),
        ],
        ..Default::default()
    };
    let loaded = 900.0;
    let forest = rectangle(-1109.0, 693.0);
    for heading in [0.0, 45.0, 225.0] {
        let xf = object_rotation([heading, 0.0, 0.0]);
        assert!(
            stand_in_mesh(&forest, &[], &xf, DVec3::new(6242.0, 3348.0, 70.0), loaded),
            "the distant forest at heading {heading} must not cover a road outside its owner tiles"
        );
    }
    // Ordinary large geometry beside its origin still uses the full view distance.
    assert!(!stand_in_mesh(
        &rectangle(0.0, 693.0),
        &[],
        &Mat4::IDENTITY,
        DVec3::ZERO,
        loaded
    ));
    // A small offset part is not enough to classify an object as a far backdrop.
    assert!(!stand_in_mesh(
        &rectangle(-1109.0, 5.0),
        &[],
        &Mat4::IDENTITY,
        DVec3::ZERO,
        loaded
    ));
    assert!(!stand_in_mesh(
        &forest,
        &[],
        &Mat4::from_scale(glam::Vec3::splat(0.2)),
        DVec3::ZERO,
        loaded
    ));
    // Keep the existing whole-city stand-in rule, even for a centred model.
    assert!(stand_in_mesh(
        &rectangle(0.0, 2000.0),
        &[],
        &Mat4::IDENTITY,
        DVec3::ZERO,
        loaded
    ));
}

/// A block of buildings a few streets across modelled 1.2 km north of its object's origin
/// (as London's Walworth Road junction carries a copy of the Elephant & Castle) is drawn
/// only from the tiles around its object; a kiosk as far off, or the same block beside its
/// origin, keeps the far view.
#[test]
fn a_big_mesh_wholly_far_off_is_a_backdrop_a_small_one_is_not() {
    let block = |y0: f32, w: f32| MeshData {
        positions: vec![
            glam::Vec3::new(-w / 2.0, y0, 0.0),
            glam::Vec3::new(w / 2.0, y0, 0.0),
            glam::Vec3::new(w / 2.0, y0 + w * 0.8, 25.0),
            glam::Vec3::new(-w / 2.0, y0 + w * 0.8, 25.0),
        ],
        ..Default::default()
    };
    let loaded = 900.0;
    let origin = DVec3::new(1500.0, 600.0, 10.0);
    for heading in [0.0, 30.0, 180.0] {
        let xf = object_rotation([heading, 0.0, 0.0]);
        assert!(
            stand_in_mesh(&block(1200.0, 400.0), &[], &xf, origin, loaded),
            "the far block at heading {heading} is a backdrop"
        );
        assert!(
            !stand_in_mesh(&block(1200.0, 20.0), &[], &xf, origin, loaded),
            "a kiosk far off at heading {heading} is not"
        );
    }
    assert!(
        !stand_in_mesh(&block(-50.0, 400.0), &[], &Mat4::IDENTITY, origin, loaded),
        "the block beside its origin is not"
    );
    assert!(
        !stand_in_mesh(&block(600.0, 400.0), &[], &Mat4::IDENTITY, origin, loaded),
        "nor one reaching into the loaded tiles"
    );
}

#[test]
fn a_mirror_takes_the_glass_its_bus_variant_shows() {
    let glass = |uv_area: f32, x: f32, variant: f32| MirrorGlass {
        centre: glam::Vec3::new(x, 0.0, 0.0),
        du: glam::Vec3::X,
        dv: glam::Vec3::Z,
        uv_area,
        uv_w: uv_area,
        uv_h: 1.0,
        verts: Vec::new(),
        tris: Vec::new(),
        mesh: format!("m{x}.o3d"),
        slot: 0,
        part: 0,
        visible: vec![vec![omsi_model::VisibleCond {
            variable: "variant".to_string(),
            lo: variant,
            hi: 0.0,
            range: false,
            not: false,
        }]],
    };
    // two meshes show the mirror under mutually exclusive variants (the Solaris monitors)
    let cands = vec![glass(0.9, 1.0, 1.0), glass(0.4, 2.0, 2.0)];
    let at = |v: f32| pick_mirror_glass(&cands, move |name| (name == "variant").then_some(v));
    // the variant the bus has, though it uses less of the picture
    assert_eq!(at(2.0).unwrap().centre.x, 2.0);
    assert_eq!(at(1.0).unwrap().centre.x, 1.0);
    // a third variant neither mesh has: no glass on this bus at all - the mirror's
    // picture belongs to a variant it does not draw (the Solaris lower-left mirror
    // under `vis_mirror_type` 0, whose only candidate sits on the type-1 mesh)
    assert!(at(3.0).is_none());
    // among shown meshes the larger picture still wins (a bit of housing shares the material)
    let mut small = glass(0.1, 3.0, 2.0);
    small.mesh = "small.o3d".to_string();
    let cands2 = vec![cands[1].clone(), small];
    let picked = pick_mirror_glass(&cands2, |n| (n == "variant").then_some(2.0));
    assert_eq!(picked.unwrap().centre.x, 2.0);
    let mut twin = cands[1].clone();
    twin.part = 1;
    let both = vec![cands[1].clone(), twin];
    assert_eq!(
        shown_mirror_glasses(&both, |n| (n == "variant").then_some(2.0)).len(),
        2
    );
}

/// A route arrow's Cyrillic street name with the stock Latin-only "test" font: drawn
/// with the interface font (it was an empty texture); a Latin one keeps the .oft.
#[test]
fn a_helper_text_the_font_cannot_draw_comes_from_the_interface_font() {
    use omsi_content::font::{Font, FontAtlas, FontChar};
    // a Latin font with its umlauts (`Ä` is `Д` in code page 1251, so one Cyrillic
    // letter alone is "in" the font)
    let chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzÄÖÜäöüß"
        .chars()
        .enumerate()
        .map(|(k, ch)| FontChar {
            ch,
            x0: k as i32 * 4,
            x1: k as i32 * 4 + 3,
            y: 0,
        })
        .collect();
    let font = Font {
        path: PathBuf::new(),
        name: "test".into(),
        bitmap: String::new(),
        alpha: String::new(),
        height: 27,
        gap: 1,
        chars,
    };
    let (aw, ah) = (256u32, 32u32);
    let atlas = FontAtlas::new(
        font,
        aw,
        ah,
        vec![255; (aw * ah * 4) as usize],
        vec![255; (aw * ah * 4) as usize],
    );
    let tt = omsi_model::TextTexture {
        variable: "0".into(),
        font: "test".into(),
        width: 128,
        height: 128,
        full_color: false,
        color: [255.0, 0.0, 0.0],
        orientation: 0,
        grid: 1,
    };
    assert!(helper_text_image(&tt, Some(&atlas), "Bauernhof").is_none());
    assert!(helper_text_image(&tt, Some(&atlas), "  ").is_none());
    for text in ["Улица Ленина", "Булевар ослобођења", "Δ"] {
        let img = helper_text_image(&tt, Some(&atlas), text)
            .unwrap_or_else(|| panic!("{text}: drawn with the .oft"));
        assert_eq!((img.width, img.height), (128, 128));
        let ink: Vec<usize> = (0..128 * 128)
            .filter(|&p| img.rgba[p * 4 + 3] > 128)
            .collect();
        assert!(ink.len() > 40, "{text}: {} pixels", ink.len());
        assert!(
            ink.iter()
                .all(|&p| img.rgba[p * 4..p * 4 + 3] == [255, 0, 0]),
            "{text}: in the texture's colour"
        );
        // centred, and a long name narrowed into the texture
        let rows: Vec<usize> = ink.iter().map(|p| p / 128).collect();
        let (top, bottom) = (*rows.iter().min().unwrap(), *rows.iter().max().unwrap());
        assert!(top > 40 && bottom < 88, "{text}: rows {top}..{bottom}");
    }
    // no font at all (missing from the installation): still readable
    assert!(helper_text_image(&tt, None, "Bauernhof").is_some());
}

#[test]
fn nightlight_follows_the_objects_darkness_threshold() {
    let day = DayKind {
        workday: true,
        ..Default::default()
    };
    let plain = InUse::new(0, 7);
    assert!(plain.lit(12.0 * 3600.0, day, 0.5));
    assert!(!plain.lit(12.0 * 3600.0, day, 0.65));
    let home = InUse::new(2, 7);
    assert!((0.3..=0.75).contains(&home.threshold));
    assert!(!home.lit(3.0 * 3600.0, day, 0.0));
}

#[test]
fn a_child_naming_a_crossing_light_reads_that_light() {
    // (RefreshAmpelParenting hands any child of a running crossing whose first string
    // is a light index that light's phase, lamp or not, #922)
    let crossings: hashbrown::HashSet<i64> = [7].into_iter().collect();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        light_child_of(&crossings, Some(7), &s(&["2", "x"])),
        Some((7, 2))
    );
    assert_eq!(
        light_child_of(&crossings, Some(7), &s(&[" 0 "])),
        Some((7, 0))
    );
    assert_eq!(
        light_child_of(&crossings, Some(8), &s(&["2"])),
        None,
        "not a crossing with lights"
    );
    assert_eq!(light_child_of(&crossings, None, &s(&["2"])), None);
    assert_eq!(light_child_of(&crossings, Some(7), &s(&["Hbf"])), None);
    assert_eq!(light_child_of(&crossings, Some(7), &s(&["-1"])), None);
}

#[test]
fn traffic_light_program_requires_a_placed_signal() {
    let sco = SceneryObject::parse(&omsi_cfg::CfgFile::from_str(
        "junction.sco",
        "[traffic_lights_group]\n72\n[traffic_light]\nMain\n[phase]\n0\n10\n[phase]\n6\n62\n",
    ));
    assert!(!traffic_light_program_enabled(&sco, false));
    assert!(traffic_light_program_enabled(&sco, true));
    let gate = SceneryObject {
        is_traffic_light: true,
        ..sco
    };
    assert!(traffic_light_program_enabled(&gate, false));
    assert!(!traffic_light_program_enabled(
        &SceneryObject::default(),
        true
    ));
}

#[test]
fn a_crossing_reads_the_programs_of_the_other_times_of_day() {
    let sco = SceneryObject::parse(&omsi_cfg::CfgFile::from_str(
        "junction.sco",
        concat!(
            "[traffic_lights_group]\n72\n[traffic_light]\nMain\n[phase]\n0\n10\n[phase]\n6\n62\n",
            "[traffic_light_time]\n730 900\n[traffic_lights_group]\n90\n[traffic_light]\nMain\n",
            "[phase]\n0\n20\n[phase]\n6\n70\n",
            "[traffic_light_time]\n2200 500\n[traffic_light]\nMain\n[phase]\n9\n0\n",
        ),
    ));
    // the object's own program, run at every other time of day, is untouched
    assert_eq!(sco.traffic_lights_group, Some(72.0));
    assert_eq!(sco.traffic_lights.len(), 1);
    assert_eq!(sco.traffic_lights[0].phases.len(), 2);
    // the windows, with their own group, lights and phases
    assert_eq!(sco.traffic_light_times.len(), 2);
    let rush = &sco.traffic_light_times[0];
    assert_eq!((rush.from, rush.to), (7.0 * 3600.0 + 1800.0, 9.0 * 3600.0));
    assert_eq!(rush.group, Some(90.0));
    assert_eq!(rush.lights.len(), 1);
    assert_eq!(rush.lights[0].phases.len(), 2);
    let night = &sco.traffic_light_times[1];
    assert_eq!((night.from, night.to), (22.0 * 3600.0, 5.0 * 3600.0));
    assert_eq!(
        night.group, None,
        "a window may keep the object's own cycle"
    );
    assert_eq!(night.lights[0].phases.len(), 1);
    // a file with no such line loads as it always did
    let plain = SceneryObject::parse(&omsi_cfg::CfgFile::from_str(
        "j2.sco",
        "[traffic_lights_group]\n72\n[traffic_light]\nMain\n[phase]\n0\n10\n",
    ));
    assert!(plain.traffic_light_times.is_empty());
}

#[test]
fn freetex_without_item_uses_current_base_when_powered() {
    let model = omsi_model::Model::parse(&omsi_cfg::CfgFile::from_str(
        "model.cfg",
        concat!(
            "[mesh]\nLECIP\\bcp_.o3d\n[mouseevent]\nddu_login\n",
            "[matl_change]\nbase_mon.tga\n0\nelec_busbar_main\n",
            "[matl_freetex]\nbase_mon.tga\nBCP_mon_base\n[matl_lightmap]\npmonlm.bmp\n",
            "[matl]\nreg.bmp\n0\n[useTextTexture]\n17\n[matl_alpha]\n2\n[matl_nightmap]\nblack.bmp\n",
            "[matl]\nreg.bmp\n1\n[useTextTexture]\n18\n[matl_alpha]\n2\n[matl_nightmap]\npchangelm.tga\n",
        ),
    ));
    let mats = &model.meshes[0].materials;
    assert!(!mats.iter().any(|m| m.item));
    let plain = mats
        .iter()
        .filter(|m| m.texture == "base_mon.tga")
        .collect();
    assert_eq!(
        free_texture_defs(&[plain]),
        vec![(1, "base_mon.tga".into(), "BCP_mon_base".into())]
    );
    let var = mats
        .iter()
        .find_map(|m| m.change.as_ref().map(|c| c.2.clone()))
        .unwrap();
    let mut slot = VariantSlot {
        mesh: 0,
        slot: 0,
        base: 10,
        item: 10,
        more: Vec::new(),
        var,
        more_vars: Vec::new(),
        entries: Vec::new(),
        tex_var: String::new(),
        free: Vec::new(),
        free_built: HashMap::new(),
        free_lights: None,
        spec: SlotSpec {
            base: freetex_test_look(),
            item: None,
            more: Vec::new(),
        },
        base_tex: None,
        entry_tex: Vec::new(),
        lights: None,
    };
    // A selective free-texture rebuild changes only base; item still holds the placeholder.
    for picture in [20, 30, 20, 10] {
        slot.base = picture;
        assert_eq!(slot.material(|_| Some(0.0)), picture);
        assert_eq!(slot.material(|_| Some(1.0)), picture);
    }
    slot.more_vars.push("other_power".into());
    slot.base = 20;
    assert_eq!(
        slot.material(|n| Some(if n == "other_power" { 1.0 } else { 0.0 })),
        20
    );
    // Explicit items, further items, and texchanges retain their independent materials.
    slot.more_vars.clear();
    slot.spec.item = Some(freetex_test_look());
    slot.item = 40;
    assert_eq!(slot.material(|_| Some(0.0)), 20);
    assert_eq!(slot.material(|_| Some(1.0)), 40);
    slot.more.push(50);
    assert_eq!(slot.material(|_| Some(2.0)), 50);
    slot.spec.item = None;
    slot.more.clear();
    slot.entries = vec![(60, 60), (70, 70)];
    slot.tex_var = "texture_index".into();
    for (index, expected) in [(0.0, 60), (1.0, 70)] {
        for power in [0.0, 1.0] {
            assert_eq!(
                slot.material(|n| Some(if n == "texture_index" { index } else { power })),
                expected
            );
        }
    }
}

fn freetex_test_look() -> Look {
    Look {
        alpha: AlphaMode::Opaque,
        color: [1.0; 4],
        emissive: [0.0; 3],
        unlit: false,
        lit: false,
        diffuse: None,
        transmap: None,
        night: None,
        lightmap: None,
        envmap: None,
        extra: MaterialExtra::default(),
        dyn_tex: DynTex::default(),
    }
}

/// A page's `lit` word is the slot's too: its material is a surface, not the bus's own
/// unlit display. The flag rides down with the `Look` (`DynSlot`s carry it likewise,
/// see `instantiate_vehicle`); without it a script texture stays a display.
#[test]
fn a_lit_pages_slot_is_not_drawn_unlit() {
    let mut look = freetex_test_look();
    look.dyn_tex = DynTex {
        script: Some(3),
        ..DynTex::default()
    };
    assert!(
        look.for_vehicle(&[], &[]).unlit,
        "a script texture is the bus's display"
    );
    look.lit = true;
    assert!(
        !look.for_vehicle(&[], &[]).unlit,
        "the page said lit: a surface"
    );
    // (a slot of no script texture is untouched by either)
    look.dyn_tex = DynTex::default();
    assert!(!look.for_vehicle(&[], &[]).unlit);
}

/// An LED panel's light map is one white pixel; a flipdot's is a picture with dark
/// parts (the Krueger's `vmatrix_leer_LM.bmp`), and does not make an LED panel (#413).
#[test]
fn a_clear_texture_is_an_invisible_cover() {
    assert!(texture_is_clear(&vec![0u8; 64]));
    assert!(texture_is_clear(&vec![5u8; 64]));
    let mut pane = vec![0u8; 64];
    pane[10] = 62;
    assert!(!texture_is_clear(&pane));
    assert!(!texture_is_clear(&[]));
}

#[test]
fn a_livery_tint_on_an_alpha_tested_layer_is_blended_a_cutout_is_not() {
    // GPM C2's `741_vitres.tga`: the windows black at 140, stickers at 255, the rest clear
    let mut vitres = vec![140u8; 64];
    vitres[..8].fill(255);
    vitres[8..16].fill(0);
    assert!(texture_is_tint(&vitres));
    // the model's own layer, black at 39 throughout: all of it under the cut, stays cut
    assert!(!texture_is_tint(&vec![39u8; 64]));
    // a cut-out (a fence, leaves): clear or solid, partial only along its outline
    let mut fence = vec![0u8; 64];
    fence[..40].fill(255);
    fence[40..44].fill(200);
    assert!(!texture_is_tint(&fence));
    // a tint with much under the cut is not blended: the cut would show
    let mut mixed = vec![140u8; 64];
    mixed[..8].fill(60);
    assert!(!texture_is_tint(&mixed));
    assert!(!texture_is_tint(&[]));
}

#[test]
fn a_transmapped_slot_is_see_through_by_its_transmap_not_its_reflection_mask() {
    // the stock Golf 2: diffuse alpha 0 (reflection mask), transmap opaque (#928, #932)
    assert_eq!(
        coverage_texture(Some("Golf2_main1_T.tga"), "Golf2_main1.tga"),
        "Golf2_main1_T.tga"
    );
    assert_eq!(coverage_texture(None, "glass.tga"), "glass.tga");
    assert_eq!(coverage_texture(Some("  "), "glass.tga"), "glass.tga");
    assert_eq!(coverage_texture(Some("\\S:2"), "led.tga"), "led.tga");
}

#[test]
fn a_lamps_lenses_follow_its_alphascale_and_light_map_variables() {
    // three lenses on one mesh, each faded by its colour's variable and lit by its
    // light map (Cheongsan's signals, #826); a fourth slot switched by nothing
    let slots = LampSlots {
        count: 4,
        alpha: vec![(0, "Red".into()), (1, "Yellow".into()), (2, "Green".into())],
        light: vec![
            (0, "Red".into()),
            (1, "Yellow".into()),
            (2, "Green".into()),
            (3, "NoSuchVar".into()),
        ],
        uv: vec![],
        ..Default::default()
    };
    let state = |v: &str| standard_traffic_lamp(v, true, false, false, false);
    let (alpha, light) = slots.values(&state);
    assert_eq!(alpha, vec![1.0, 0.0, 0.0, 1.0]);
    assert_eq!(light, vec![1.0, 0.0, 0.0, 1.0]);
    let state = |v: &str| standard_traffic_lamp(v, false, false, true, false);
    assert_eq!(
        slots.values(&state),
        (vec![0.0, 0.0, 1.0, 1.0], vec![0.0, 0.0, 1.0, 1.0])
    );
    // a light map without a variable is always on
    let plain = LampSlots {
        count: 1,
        alpha: vec![],
        light: vec![(0, String::new())],
        uv: vec![],
        ..Default::default()
    };
    assert_eq!(plain.values(&|_| Some(0.0)).1, vec![1.0]);
}

#[test]
fn a_scenery_objects_script_drives_its_emissive_slot_with_a_fade() {
    // slot 1 shines by `lamp_on`, fading in over 0.5 s; slot 0 is not driven
    let slots = LampSlots {
        count: 2,
        emit: vec![EmitSlot {
            slot: 1,
            level: Some("lamp_on".into()),
            fade: [0.5, 0.0],
            ..Default::default()
        }],
        ..Default::default()
    };
    let off = |_: &str| Some(0.0);
    let on = |_: &str| Some(1.0);
    let e = &slots.emit[0];
    assert_eq!(e.target(&off), 0.0);
    let half = e.step(0.0, 0.5, &on);
    assert!((half - (1.0 - (-1.0f32).exp())).abs() < 1e-5, "{half}");
    assert_eq!(e.step(half, 0.1, &off), 0.0, "no fade down: off at once");
    assert_eq!(
        slots.emit_values(&[1.0], &on),
        vec![1.0, omsi_model::slot_value(1.0, None)]
    );
    // a variable the object does not have leaves it at full
    assert_eq!(e.target(&|_| None), 1.0);
}

#[test]
fn a_scenery_objects_texcoordtrans_variables_scroll_its_slots() {
    let slots = LampSlots {
        count: 3,
        uv: vec![
            (1, None, Some("water_y".into())),
            (2, Some("0.25".into()), Some("nope".into())),
        ],
        ..Default::default()
    };
    let value = |v: &str| v.parse::<f32>().ok().or((v == "water_y").then_some(0.4));
    assert_eq!(
        slots.uv_values(&value),
        vec![[0.0, 0.0], [0.0, 0.4], [0.25, 0.0]]
    );
    assert!(
        LampSlots {
            count: 2,
            ..Default::default()
        }
        .uv_values(&value)
        .is_empty()
    );
    let both = LampSlots {
        count: 1,
        uv: vec![
            (0, Some("0.25".into()), None),
            (0, None, Some("water_y".into())),
        ],
        ..Default::default()
    };
    assert_eq!(both.uv_values(&value), vec![[0.25, 0.4]]);
}

/// A season's snow textures are told by their folder, whatever its case (#879).
#[test]
fn snow_pictures_are_the_winter_snow_folders() {
    assert!(is_snow_picture(Path::new(
        "/omsi/Texture/WinterSnow/gras.bmp"
    )));
    assert!(is_snow_picture(Path::new(
        "/omsi/Sceneryobjects/Buildings_RW1HH/texture/Wintersnow/wall.jpg"
    )));
    assert!(!is_snow_picture(Path::new("/omsi/Texture/Winter/gras.bmp")));
    assert!(!is_snow_picture(Path::new(
        "/omsi/Texture/WinterSnow_gras.bmp"
    )));
}

#[test]
fn only_a_white_light_map_makes_an_led_panel() {
    assert!(is_white_lightmap(&[255, 255, 255, 255]));
    assert!(is_white_lightmap(&[250, 248, 255, 0, 255, 255, 255, 255]));
    assert!(!is_white_lightmap(&[
        255, 255, 255, 255, 127, 127, 127, 255
    ]));
    assert!(!is_white_lightmap(&[0, 0, 0, 255]));
    assert!(!is_white_lightmap(&[]));
}

#[test]
#[ignore = "requires the installed SOR NB content in OMSI_TEST_CONTENT"]
fn installed_sor_ois_retains_powered_freetex() {
    let root = PathBuf::from(
        omsi_cfg::flags::OMSI_TEST_CONTENT
            .live_os()
            .expect("set OMSI_TEST_CONTENT to the OMSI content root"),
    );
    let model = omsi_model::Model::load(&root.join("Vehicles/SOR NB/model/1_2011.cfg")).unwrap();
    let definitions: Vec<_> = model
        .meshes
        .iter()
        .flat_map(|mesh| {
            let plain: Vec<_> = mesh.materials.iter().filter(|m| !m.item).collect();
            let items: Vec<_> = mesh.materials.iter().filter(|m| m.item).collect();
            free_texture_defs(&[plain, items])
        })
        .filter(|(_, _, var)| var == "mypoldisplej")
        .collect();
    assert!(!definitions.is_empty());
    assert!(
        definitions
            .iter()
            .any(|(halves, key, _)| halves & 2 != 0 && key.eq_ignore_ascii_case("cerna.bmp")),
        "{definitions:?}"
    );
    println!("SOR NB OIS: {definitions:?}");
}

#[test]
fn powered_terminal_freetex_is_kept_and_replaces_its_black_nightmap() {
    // The vehicle's OIS declares the free texture in the powered item, not in
    // the base [matl]. The black key is also used as its self-lit night map.
    let model = omsi_model::Model::parse(&omsi_cfg::CfgFile::from_str(
        "model.cfg",
        concat!(
            "[mesh]\nterminal.o3d\n[matl]\nblack.bmp\n0\n",
            "[matl_change]\nblack.bmp\n0\npower\n[matl_item]\n",
            "[matl_nightmap]\nblack.bmp\n[matl_freetex]\nblack.bmp\nscreen\n",
        ),
    ));
    let mats = &model.meshes[0].materials;
    let plain: Vec<&MaterialDef> = mats.iter().filter(|m| !m.item).collect();
    let items: Vec<&MaterialDef> = mats.iter().filter(|m| m.item).collect();
    assert_eq!(
        free_texture_defs(&[plain, items]),
        vec![(0b10, "black.bmp".into(), "screen".into())]
    );
    let base = freetex_test_look();
    let mut powered = base.clone();
    powered.night = Some(10);
    let spec = SlotSpec {
        base,
        item: Some(powered),
        more: Vec::new(),
    };
    let changed = spec.with_freetex(Some(10), 20, true, 0b10);
    assert_eq!(changed.base.diffuse, None); // unpowered remains black
    assert_eq!(changed.item.as_ref().unwrap().diffuse, Some(20));
    assert_eq!(changed.item.as_ref().unwrap().night, Some(20));
    assert_eq!(spec.item.as_ref().unwrap().night, Some(10)); // reusable template
}

/// Two items of one `[matl_change]`, the second swapping its night map through a free
/// texture of its own, under a slot whose plain material shows a free picture: every half
/// keeps the slot's picture, and only the second item gets the swapped night map.
#[test]
fn each_half_of_a_slot_gets_the_free_textures_its_records_list() {
    let model = omsi_model::Model::parse(&omsi_cfg::CfgFile::from_str(
        "model.cfg",
        concat!(
            "[mesh]\ndash.o3d\n[matl]\nstripe.bmp\n0\n[matl_freetex]\nstripe.bmp\nstripe_picture\n",
            "[matl_change]\nstripe.bmp\n0\nstripe_state\n",
            "[matl_item]\n[matl_lightmap]\nstripe_lm.bmp\nstripe_lit\n",
            "[matl_item]\n[matl_nightmap]\nwhite_px.bmp\n[matl_freetex]\nwhite_px.bmp\nstripe_night\n",
        ),
    ));
    let mats = &model.meshes[0].materials;
    let plain: Vec<&MaterialDef> = mats.iter().filter(|m| !m.item).collect();
    let items: Vec<&MaterialDef> = mats.iter().filter(|m| m.item).collect();
    let defs = free_texture_defs(&[plain, vec![items[0]], vec![items[1]]]);
    assert_eq!(
        defs,
        vec![
            (0b111, "stripe.bmp".into(), "stripe_picture".into()),
            (0b100, "white_px.bmp".into(), "stripe_night".into())
        ]
    );
    let base = freetex_test_look();
    let mut lit = base.clone();
    lit.lightmap = Some(30);
    let mut night = base.clone();
    night.night = Some(11);
    let spec = SlotSpec {
        base,
        item: Some(lit),
        more: vec![night],
    };
    // stripe.bmp (10) shows picture 20, white_px.bmp (11) picture 21
    let both = spec
        .with_freetex(Some(10), 20, true, defs[0].0)
        .with_freetex(Some(11), 21, false, defs[1].0);
    assert_eq!(both.base.diffuse, Some(20));
    assert_eq!(
        (
            both.item.as_ref().unwrap().diffuse,
            both.item.as_ref().unwrap().night
        ),
        (Some(20), None)
    );
    assert_eq!(
        (both.more[0].diffuse, both.more[0].night),
        (Some(20), Some(21))
    );
}

#[test]
fn freetex_preserves_other_stages_and_per_vehicle_script_textures() {
    let mut base = freetex_test_look();
    base.night = Some(10);
    base.lightmap = Some(11);
    base.transmap = Some((10, true));
    base.envmap = Some((12, 0.5));
    let mut item = base.clone();
    item.diffuse = Some(99); // a script texture is not the file being replaced
    let spec = SlotSpec {
        base,
        item: Some(item),
        more: Vec::new(),
    };
    let changed = spec.with_freetex(Some(10), 20, true, 0b11);
    assert_eq!(changed.base.diffuse, Some(20));
    assert_eq!(changed.base.night, Some(20));
    assert_eq!(changed.base.lightmap, Some(11));
    assert_eq!(changed.base.transmap, Some((20, true)));
    assert_eq!(changed.base.envmap, Some((12, 0.5)));
    assert_eq!(changed.item.as_ref().unwrap().diffuse, Some(99));
    let missing_key = spec.with_freetex(None, 21, true, 0b10);
    assert_eq!(missing_key.item.as_ref().unwrap().night, Some(10));
    assert_eq!(missing_key.item.as_ref().unwrap().diffuse, Some(99));
}

#[test]
fn spline_batches_keep_materials_cells_shadows_and_long_segments_separate() {
    use omsi_scenery::sli::SplineTexture;
    let def = |file: &str| Spline {
        textures: vec![SplineTexture {
            file: file.into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let ty = Arc::new(SplineType {
        def: def("curb.dds"),
        dir: PathBuf::new(),
        surf: Vec::new(),
        surface: Vec::new(),
    });
    let other = Arc::new(SplineType {
        def: def("other.dds"),
        dir: PathBuf::new(),
        surf: Vec::new(),
        surface: Vec::new(),
    });
    let other_dir = Arc::new(SplineType {
        def: def("curb.dds"),
        dir: PathBuf::from("another_pack"),
        surf: Vec::new(),
        surface: Vec::new(),
    });
    let mut tested = def("curb.dds");
    tested.textures[0].alpha = 1;
    let tested = Arc::new(SplineType {
        def: tested,
        dir: PathBuf::new(),
        surf: Vec::new(),
        surface: Vec::new(),
    });
    let mut blended = def("curb.dds");
    blended.textures[0].alpha = 2;
    let blended = Arc::new(SplineType {
        def: blended,
        dir: PathBuf::new(),
        surf: Vec::new(),
        surface: Vec::new(),
    });
    let mut compatible = def("curb.dds");
    compatible.path = PathBuf::from("another_profile.sli");
    compatible.textures.push(SplineTexture {
        file: "unused-grass.dds".into(),
        ..Default::default()
    });
    let compatible = Arc::new(SplineType {
        def: compatible,
        dir: PathBuf::new(),
        surf: Vec::new(),
        surface: Vec::new(),
    });
    let mesh = |x: f32, length: f32| {
        Arc::new(MeshData {
            positions: vec![
                glam::Vec3::new(x, 0.0, 0.0),
                glam::Vec3::new(x + length, 0.0, 0.0),
                glam::Vec3::new(x, 1.0, 0.0),
            ],
            normals: vec![glam::Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            one_sided: true,
        })
    };
    let batched = batch_static_splines(vec![
        (
            mesh(1.0, 2.0),
            ty.clone(),
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(5.0, 2.0),
            ty.clone(),
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(9.0, 2.0),
            compatible,
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(49.0, 2.0),
            ty.clone(),
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 2.0),
            other,
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 2.0),
            other_dir,
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 2.0),
            tested,
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 2.0),
            ty.clone(),
            true,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 100.0),
            ty.clone(),
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 100.0),
            ty.clone(),
            false,
            DVec3::ZERO,
            Default::default(),
        ),
        (
            mesh(1.0, 2.0),
            blended.clone(),
            false,
            DVec3::new(1.0, 2.0, 3.0),
            Default::default(),
        ),
        (
            mesh(5.0, 2.0),
            blended,
            false,
            DVec3::new(4.0, 5.0, 6.0),
            Default::default(),
        ),
        // a layer laid on another spline keeps its depth step: not merged with the others
        (
            mesh(13.0, 2.0),
            ty,
            false,
            DVec3::ZERO,
            crate::spline_layers::SplineLayer {
                level: 1,
                on_object: false,
            },
        ),
    ]);
    assert_eq!(batched.len(), 11);
    assert_eq!(batched[8].0.indices.len(), 3);
    assert_eq!(batched[9].0.indices.len(), 3);
    assert_eq!(batched[8].3, DVec3::new(1.0, 2.0, 3.0));
    assert_eq!(batched[9].3, DVec3::new(4.0, 5.0, 6.0));
    assert_eq!(batched[0].0.indices.len(), 9);
    assert_eq!(batched[0].0.ranges, vec![(0, 9, 0)]);
    assert_eq!(batched.iter().filter(|b| b.2).count(), 1);
    assert_eq!((batched[10].0.indices.len(), batched[10].4.level), (3, 1));
    assert!(batched[..10].iter().all(|b| b.4.level == 0));
    assert_eq!(batched.iter().map(|b| b.0.indices.len()).sum::<usize>(), 39);
}

#[test]
fn ground_spline_batches_preserve_faces_and_uvs_with_local_bounds() {
    let mesh = |x: f32, z: f32, length: f32, one_sided: bool| {
        Arc::new(MeshData {
            positions: vec![
                glam::Vec3::new(x, 0.0, z),
                glam::Vec3::new(x + length, 0.0, z),
                glam::Vec3::new(x, 1.0, z),
            ],
            normals: vec![glam::Vec3::Z; 3],
            uvs: vec![glam::Vec2::new(x / 300.0, z / 300.0); 3],
            indices: vec![0, 1, 2],
            ranges: vec![(0, 3, 0)],
            one_sided,
        })
    };
    let a = mesh(1.0, 0.0, 2.0, true);
    let b = mesh(5.0, 0.0, 2.0, true);
    let batched = batch_ground_splines(vec![
        a.clone(),
        b.clone(),
        mesh(49.0, 0.0, 2.0, true),
        mesh(1.0, 49.0, 2.0, true),
        mesh(1.0, 0.0, 2.0, false),
        mesh(1.0, 0.0, 100.0, true),
        mesh(1.0, 0.0, 100.0, true),
    ]);
    assert_eq!(batched.len(), 6);
    let combined = &batched[0];
    assert_eq!(
        combined.positions,
        [a.positions.clone(), b.positions.clone()].concat()
    );
    assert_eq!(
        combined.normals,
        [a.normals.clone(), b.normals.clone()].concat()
    );
    assert_eq!(combined.uvs, [a.uvs.clone(), b.uvs.clone()].concat());
    assert_eq!(combined.indices, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(combined.ranges, vec![(0, 6, 0)]);
    assert_eq!(batched.iter().map(|m| m.indices.len()).sum::<usize>(), 21);
}

/// A light map covers the 3x3 tiles around its own: a lamp's pool in the middle of the
/// picture is in the middle of the tile, one in a neighbour's third is left out, and the
/// tile's edges take the texels a third of the way in.
#[test]
fn a_light_map_is_laid_on_its_middle_third() {
    let n = 12usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let i = (y * n + x) * 4;
            rgba[i] = (x * 20) as u8;
            rgba[i + 1] = (y * 20) as u8;
            rgba[i + 3] = 255;
        }
    }
    // a pool in the western neighbour, left out
    rgba[(6 * n + 1) * 4 + 2] = 255;
    let img = omsi_texture::Image {
        width: n as u32,
        height: n as u32,
        rgba,
        has_alpha: false,
    };
    let own = own_tile_of_light_map(&img);
    assert_eq!((own.width, own.height), (n as u32, n as u32));
    let at = |x: usize, y: usize, c: usize| own.rgba[(y * n + x) * 4 + c] as f32;
    // output texel x samples x = 4 + (x + 0.5) / 3 - 0.5 of the source
    let expect = |x: usize| 20.0 * (4.0 + (x as f32 + 0.5) / 3.0 - 0.5);
    for x in [0, 5, 11] {
        assert!(
            (at(x, 0, 0) - expect(x)).abs() <= 1.0,
            "column {x}: {} against {}",
            at(x, 0, 0),
            expect(x)
        );
        assert!((at(0, x, 1) - expect(x)).abs() <= 1.0, "row {x}");
    }
    assert!((0..n * n).all(|i| own.rgba[i * 4 + 2] == 0));
}

/// A DLC's buildings grouped as "Thüringer Wald" are no plants; trees and hedges are
/// (#1775).
#[test]
fn a_forest_named_map_is_no_plant() {
    let sco = |text: &str| SceneryObject::parse(&omsi_cfg::CfgFile::from_str("haus.sco", text));
    assert!(
        vegetation_give_of(&sco(
            "[groups]\n2\nThüringer Wald\nGebäude\n[mesh]\nhaus.o3d\n"
        ))
        .is_none()
    );
    assert!(
        vegetation_give_of(&sco(
            "[groups]\n2\nThüringer Wald\nBäume\n[mesh]\nbaum.o3d\n"
        ))
        .is_some()
    );
    assert!(vegetation_give_of(&sco("[groups]\n1\nHedges\n[mesh]\nh.o3d\n")).is_some());
    // ("street" holds "tree": OMSI's street objects are no plants)
    assert!(
        vegetation_give_of(&sco(
            "[groups]\n2\nGerman Street Side\nLights\n[mesh]\nlamp.o3d\n"
        ))
        .is_none()
    );
    assert!(
        vegetation_give_of(&sco("[groups]\n2\nTrees LQ\nShrubbery\n[mesh]\ns.o3d\n")).is_some()
    );
    assert!(
        vegetation_give_of(&sco(
            "[groups]\n1\nStreet Side\n[groups]\n1\nPlants\n[mesh]\nt.o3d\n"
        ))
        .is_some()
    );
}

/// A bus bay's lines made as a plain object (NCCR's `Parkbox(bus).sco`: a flat mesh 5 mm
/// over a road at 10 cm) are paint and drawn over the road as the markings are (#1009);
/// a kerb, a sign, a pole, a box under the road, a typed marking and an empty object
/// are not.
#[test]
fn a_flat_plain_object_is_paint_on_the_road() {
    let sco = |text: &str| SceneryObject::parse(&omsi_cfg::CfgFile::from_str("x.sco", text));
    let mesh = |zs: &[f32]| {
        let positions: Vec<glam::Vec3> = zs
            .iter()
            .enumerate()
            .map(|(i, z)| glam::Vec3::new(i as f32, (i % 2) as f32 * 5.0, *z))
            .collect();
        let n = positions.len();
        (
            MeshData {
                positions,
                normals: vec![glam::Vec3::Z; n],
                uvs: vec![glam::Vec2::ZERO; n],
                ranges: vec![(0, 3, 0)],
                indices: vec![0, 1, 2],
                one_sided: true,
            },
            Vec::new(),
            Vec::new(),
        )
    };
    let plain = sco("[mesh]\nParkbox.o3d\n");
    assert!(paint_at_foot(
        &plain,
        &[mesh(&[0.105, 0.105, 0.105, 0.105])]
    ));
    // a slightly sunk plate, and lines raised a little over it
    assert!(paint_at_foot(
        &plain,
        &[mesh(&[-0.04, -0.03, -0.04]), mesh(&[0.0, 0.01, 0.0])]
    ));
    assert!(paint_at_foot(&plain, &[mesh(&[0.2, 0.25, 0.22])]));
    // a kerb stone 30 cm high, a line plate standing upright (Busstop_Lineplate_Bridge,
    // -1 to 15 cm), a pole, a box under the road
    assert!(!paint_at_foot(&plain, &[mesh(&[0.0, 0.3, 0.1])]));
    assert!(!paint_at_foot(&plain, &[mesh(&[-0.01, 0.15, 0.07])]));
    assert!(!paint_at_foot(
        &plain,
        &[mesh(&[0.1, 0.1, 0.1]), mesh(&[0.0, 2.5, 0.0])]
    ));
    assert!(!paint_at_foot(&plain, &[mesh(&[-0.3, -0.1, -0.2])]));
    assert!(!paint_at_foot(&plain, &[]));
    // the typed ones are drawn over the roads as surfaces already
    assert!(!paint_at_foot(
        &sco("[rendertype]\non_surface\n[mesh]\narrow.o3d\n"),
        &[mesh(&[0.11, 0.11, 0.11])]
    ));
    assert!(!paint_at_foot(
        &sco("[surface]\n[mesh]\nplate.o3d\n"),
        &[mesh(&[0.0, 0.0, 0.0])]
    ));
}

#[test]
#[ignore = "requires a graphics adapter; checks road marking composition"]
fn painted_spline_stays_above_roads_and_below_raised_surfaces() {
    let def = omsi_scenery::sli::Spline::parse(&omsi_cfg::CfgFile::from_str(
        "synthetic.sli",
        "[texture]\nasphalt.dds\n[matl_alpha]\n2\n[texture]\nline.dds\n[matl_alpha]\n2\n\
             [profile]\n0\n[profilepnt]\n-4.3\n0.1\n0\n1\n[profilepnt]\n4.3\n0.1\n1\n1\n\
             [profile]\n1\n[profilepnt]\n-0.11\n0.105\n0\n1\n[profilepnt]\n0.11\n0.105\n1\n1\n",
    ));
    for msaa in [1, 4] {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut renderer = pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            omsi_render::RenderOptions {
                msaa,
                ssao: false,
                shadow_size: 1024,
                fxaa: false,
                render_scale: 1.0,
                ..Default::default()
            },
        ))
        .expect("test renderer");
        let mut scene = renderer.new_scene();
        let plane = |half_width: f32| MeshData {
            positions: vec![
                glam::Vec3::new(-half_width, -1000.0, 0.0),
                glam::Vec3::new(half_width, -1000.0, 0.0),
                glam::Vec3::new(half_width, 1000.0, 0.0),
                glam::Vec3::new(-half_width, 1000.0, 0.0),
            ],
            normals: vec![glam::Vec3::Z; 4],
            uvs: vec![glam::Vec2::ZERO; 4],
            ranges: vec![(0, 6, 0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            one_sided: false,
        };
        let mut combined = plane(1000.0);
        let stripe = plane(0.11);
        combined
            .positions
            .extend(stripe.positions.iter().map(|p| *p + glam::Vec3::Z * 0.005));
        combined.normals.extend(stripe.normals);
        combined.uvs.extend(stripe.uvs);
        combined
            .indices
            .extend(stripe.indices.iter().map(|i| i + 4));
        combined.ranges.push((6, 6, 1));
        let (road_data, line_data) = split_spline_paint(&combined, &def);
        let road_mesh = renderer.add_mesh(&mut scene, &road_data);
        let line_mesh = renderer.add_mesh(&mut scene, &line_data);
        let blue = renderer.add_material_extra(
            &mut scene,
            None,
            AlphaMode::Blend,
            [0.0, 0.0, 1.0, 1.0],
            true,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                no_z_write: true,
                ..Default::default()
            },
        );
        let red = renderer.add_material_extra(
            &mut scene,
            None,
            AlphaMode::Blend,
            [1.0, 0.0, 0.0, 1.0],
            true,
            None,
            None,
            None,
            None,
            [0.0; 3],
            MaterialExtra {
                no_z_write: true,
                ..Default::default()
            },
        );
        let green = renderer.add_material(
            &mut scene,
            None,
            AlphaMode::Opaque,
            [0.0, 1.0, 0.0, 1.0],
            true,
        );
        let road = renderer.add_surface_instance(
            &mut scene,
            road_mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![blue],
        );
        scene.instances[road].render_phase = RenderPhase::Spline;
        scene.instances[road].blend_sort_origin = Some(DVec3::ZERO);
        let line = renderer.add_surface_instance(
            &mut scene,
            line_mesh,
            DVec3::ZERO,
            Mat4::IDENTITY,
            vec![blue, red],
        );
        scene.instances[line].render_phase = RenderPhase::BeforeNormal;
        scene.instances[line].blend_sort_origin = Some(DVec3::new(0.0, 0.01, 0.0));
        let bridge = renderer.add_surface_instance(
            &mut scene,
            road_mesh,
            DVec3::new(0.0, 0.0, 0.03),
            Mat4::IDENTITY,
            vec![green],
        );
        scene.instances[bridge].render_phase = RenderPhase::Surface;
        let lighting = omsi_render::Lighting {
            shadows: false,
            fog_density: 0.0,
            ..Default::default()
        };
        for y in [-20.0, 20.0] {
            let camera = omsi_render::Camera {
                position: DVec3::new(0.0, y, 2.0),
                yaw: if y < 0.0 { 0.0 } else { 180.0 },
                pitch: -(2.0f32 / 20.0).atan().to_degrees(),
                roll: 0.0,
                fov_deg: 60.0,
                near: 0.1,
                far: 2000.0,
            };
            for raised in [false, true] {
                renderer.set_params(&mut scene, bridge, &[], raised, &[]);
                let rgba = renderer
                    .render_to_image(&mut scene, 129, 129, &camera, &lighting)
                    .unwrap();
                let pixel = &rgba[(64 * 129 + 64) * 4..][..3];
                let wanted = if raised { 1 } else { 0 };
                assert!(
                    pixel[wanted] > 200 && pixel[2] < 20 && pixel[1 - wanted] < 20,
                    "msaa {msaa}, camera y {y}, raised {raised}: {pixel:?}"
                );
            }
        }
    }
}

#[test]
fn only_flat_blended_ground_strips_draw_after_the_roads() {
    use omsi_scenery::sli::{Spline, SplineProfile, SplineProfilePoint, SplineTexture};
    let line = Spline {
        textures: vec![SplineTexture {
            alpha: 2,
            ..Default::default()
        }],
        profiles: vec![SplineProfile {
            texture: 0,
            points: vec![
                SplineProfilePoint {
                    x: -0.11,
                    z: 0.1,
                    ..Default::default()
                },
                SplineProfilePoint {
                    x: 0.11,
                    z: 0.1,
                    ..Default::default()
                },
            ],
        }],
        ..Default::default()
    };
    assert_eq!(spline_render_phase(&line), RenderPhase::BeforeNormal);
    let mut road = line.clone();
    road.profiles[0].points[0].x = -4.3;
    road.profiles[0].points[1].x = 4.3;
    assert_eq!(spline_render_phase(&road), RenderPhase::Spline);
    let mut solid = line.clone();
    solid.textures[0].alpha = 0;
    assert_eq!(spline_render_phase(&solid), RenderPhase::Spline);
    // cut-out dashes lying on the road are paint as well, the top of a kerb is not (#1694)
    let mut dashes = line.clone();
    dashes.textures[0].alpha = 1;
    for p in &mut dashes.profiles[0].points {
        p.z = 0.002;
    }
    assert_eq!(spline_render_phase(&dashes), RenderPhase::BeforeNormal);
    let mut kerb_top = dashes.clone();
    for p in &mut kerb_top.profiles[0].points {
        p.z = 0.15;
    }
    assert_eq!(spline_render_phase(&kerb_top), RenderPhase::Spline);
    // cut-out dashes 5 mm over the driving surface their spline declares are paint as well:
    // Road-hog123's British markings, 0.105 over a 0.100 [heightprofile] (#2853)
    let mut raised = dashes.clone();
    for p in &mut raised.profiles[0].points {
        p.z = 0.105;
    }
    assert_eq!(
        spline_render_phase(&raised),
        RenderPhase::Spline,
        "without a surface under it"
    );
    raised
        .height_profiles
        .push(omsi_scenery::sli::HeightProfile {
            x0: -0.15,
            x1: 0.15,
            z0: 0.1,
            z1: 0.1,
        });
    assert_eq!(spline_render_phase(&raised), RenderPhase::BeforeNormal);
    // a surface that does not reach under the whole strip does not count
    let mut narrow = raised.clone();
    narrow.height_profiles[0].x1 = 0.0;
    assert_eq!(spline_render_phase(&narrow), RenderPhase::Spline);
    // nor one far below it: a strip 15 cm over the surface is still a kerb top
    let mut high = raised.clone();
    for p in &mut high.profiles[0].points {
        p.z = 0.25;
    }
    assert_eq!(spline_render_phase(&high), RenderPhase::Spline);
    let mut fence = line.clone();
    fence.profiles[0].points[1].z = 1.0;
    assert_eq!(spline_render_phase(&fence), RenderPhase::Spline);
    let mut wire = line.clone();
    for p in &mut wire.profiles[0].points {
        p.z = 5.0;
    }
    assert_eq!(spline_render_phase(&wire), RenderPhase::Spline);
    let mut mixed = line.clone();
    mixed.profiles.push(road.profiles[0].clone());
    assert_eq!(spline_render_phase(&mixed), RenderPhase::Spline);
    let mut traffic = line.clone();
    traffic.paths.push(Default::default());
    assert_eq!(spline_render_phase(&traffic), RenderPhase::Spline);
    let mut rail = line.clone();
    rail.rail_enh.push(Default::default());
    assert_eq!(spline_render_phase(&rail), RenderPhase::Spline);
    let mut unused = line;
    unused.textures.push(SplineTexture::default());
    assert_eq!(
        spline_render_phase(&unused),
        RenderPhase::BeforeNormal,
        "an unused opaque texture does not change a painted strip"
    );
    assert_eq!(spline_render_phase(&Spline::default()), RenderPhase::Spline);
}

#[test]
fn mixed_spline_keeps_asphalt_and_painted_ranges_apart() {
    let def = omsi_scenery::sli::Spline::parse(&omsi_cfg::CfgFile::from_str(
        "mixed.sli",
        "[texture]\nasphalt.dds\n[matl_alpha]\n2\n[texture]\nline.dds\n[matl_alpha]\n2\n\
             [profile]\n0\n[profilepnt]\n-2.15\n0.1\n0\n1\n[profilepnt]\n2.15\n0.1\n1\n1\n\
             [profile]\n1\n[profilepnt]\n1.23\n0.105\n0\n1\n[profilepnt]\n1.45\n0.105\n1\n1\n",
    ));
    let src = MeshData {
        positions: vec![
            glam::Vec3::ZERO,
            glam::Vec3::X,
            glam::Vec3::Y,
            glam::Vec3::Z,
            glam::Vec3::ONE,
            glam::Vec3::new(1.0, 1.0, 0.0),
        ],
        normals: vec![glam::Vec3::Z; 6],
        uvs: vec![glam::Vec2::ZERO; 6],
        indices: vec![0, 1, 2, 3, 4, 5],
        ranges: vec![(0, 3, 0), (3, 3, 1)],
        one_sided: true,
    };
    let (road, paint) = split_spline_paint(&src, &def);
    assert_eq!(road.ranges.iter().map(|r| r.2).collect::<Vec<_>>(), vec![0]);
    assert_eq!(
        paint.ranges.iter().map(|r| r.2).collect::<Vec<_>>(),
        vec![1]
    );
    assert_eq!(road.indices.len(), 3);
    assert_eq!(paint.indices.len(), 3);
    assert_eq!(paint.positions, src.positions[3..]);
    assert_eq!(paint.normals, src.normals[3..]);
    assert_eq!(paint.uvs, src.uvs[3..]);
    assert!(road.one_sided && paint.one_sided);
}

/// A `[variable_terrainlightmap]` tile's light map is baked as Omsi.exe bakes it: over the
/// tile and its neighbours, north up, colour x min(1, (core / distance)^2) from the lamp's
/// own height, added up, held at 1 and truncated, nothing beyond 15.96 cores.
#[test]
fn a_light_map_is_baked_from_the_lamps_round_the_tile() {
    let ts = tile_size();
    let origin = DVec3::new(10.0 * ts, -4.0 * ts, 0.0);
    let texel = 3.0 * ts / 256.0;
    let at = |img: &omsi_texture::Image, c: usize, r: usize| {
        let i = (r * 256 + c) * 4;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
    };
    // texel (c, r) lies at x = (3c / 256 - 1) ts, y = (2 - 3r / 256) ts
    let world = |c: usize, r: usize| {
        (
            origin.x + c as f64 * texel - ts,
            origin.y + 2.0 * ts - r as f64 * texel,
        )
    };
    let lamp = |c: usize, r: usize, height: f32, color: [f32; 3], radius: f32| {
        let (x, y) = world(c, r);
        BakeLamp {
            x,
            y,
            height,
            color,
            radius,
        }
    };
    // a lamp at the ground over a texel of the tile's own third: its full colour there
    let img = bake_light_map(&[lamp(100, 120, 0.0, [0.5, 0.25, 1.0], 3.0)], origin);
    assert_eq!(at(&img, 100, 120), [127, 63, 255]);
    // six metres up with a three metre core: a quarter of it under it (63.75 → 63)
    let img = bake_light_map(&[lamp(100, 120, 6.0, [1.0, 1.0, 1.0], 3.0)], origin);
    assert_eq!(at(&img, 100, 120), [63, 63, 63]);
    // north is the top row: a lamp in the northern neighbour lights a row above the
    // tile's third, and two of them add up to white, not beyond
    let img = bake_light_map(
        &[
            lamp(128, 40, 0.0, [0.75, 0.0, 0.0], 3.0),
            lamp(128, 40, 0.0, [0.75, 0.0, 0.0], 3.0),
        ],
        origin,
    );
    assert_eq!(at(&img, 128, 40), [255, 0, 0]);
    assert_eq!(at(&img, 128, 128), [0, 0, 0]);
    // a bright lamp lights up to 15.96 cores along an axis and no further
    let core = 2.0;
    let near = (15.9 * core / texel as f32).floor() as usize;
    let img = bake_light_map(&[lamp(128, 128, 0.0, [100.0, 0.0, 0.0], core)], origin);
    assert!(at(&img, 128 + near, 128)[0] > 0);
    assert!(at(&img, 128, 128 - near)[0] > 0);
    assert_eq!(at(&img, 128 + near + 1, 128)[0], 0);
    assert_eq!(at(&img, 128, 128 - near - 1)[0], 0);
}

#[test]
fn scenery_render_types_map_to_the_cpp_pass_order() {
    use omsi_scenery::sco::RenderType as ScoPhase;
    for (source, expected) in [
        (ScoPhase::PreSurface, RenderPhase::PreSurface),
        (ScoPhase::Surface, RenderPhase::Surface),
        (ScoPhase::OnSurface, RenderPhase::OnSurface),
        (ScoPhase::BeforeNormal, RenderPhase::BeforeNormal),
        (ScoPhase::Normal, RenderPhase::Normal),
        (ScoPhase::AfterNormal, RenderPhase::AfterNormal),
        (ScoPhase::AfterVehicles, RenderPhase::AfterVehicles),
    ] {
        assert_eq!(scenery_render_phase(source), expected);
    }
}

/// A film modelled as a copy of the floor's faces with a slot of its own is an overlay;
/// a panel beside the floor, sharing one edge with it, is not.
#[test]
fn a_copy_of_another_slots_faces_is_an_overlay() {
    let v = glam::Vec3::new;
    let mesh = MeshData {
        positions: vec![
            v(0.0, 0.0, 0.0),
            v(4.0, 0.0, 0.0),
            v(4.0, 2.0, 0.0),
            v(0.0, 2.0, 0.0),
            v(4.0, 0.0, 1.0),
            v(0.0, 0.0, 1.0),
        ],
        // slot 0 the floor, slot 1 the film over it (the same corners), slot 2 a wall
        // standing on the floor's front edge
        indices: vec![0, 1, 2, 0, 2, 3, 0, 1, 2, 0, 2, 3, 0, 1, 4, 0, 4, 5],
        ranges: vec![(0, 6, 0), (6, 6, 1), (12, 6, 2)],
        ..Default::default()
    };
    assert!(slot_overlays_another(&mesh, 1));
    assert!(!slot_overlays_another(&mesh, 2));
}

/// A path's trafficdensity rules per group: the last of each, and traffic on the lane
/// while any group drives there (a path without a rule for the first group has its
/// medium density).
#[test]
fn path_densities_per_group() {
    let rule = |path: i32, value: f64, extra: f64| omsi_map::MapRule {
        path_index: path,
        kind: "trafficdensity".into(),
        value,
        extra,
        ..Default::default()
    };
    let rules = [
        rule(0, 0.0, 0.0),
        rule(0, 1.0, 4.0),
        rule(0, 0.5, 4.0),
        rule(1, 2.0, 0.0),
    ];
    assert_eq!(path_densities(&rules, 0), (0.5, vec![(0, 0.0), (4, 0.5)]));
    assert_eq!(path_densities(&rules, 1), (2.0, vec![(0, 2.0)]));
    assert_eq!(
        path_densities(&[rule(2, 0.3, 4.0)], 2),
        (1.0, vec![(4, 0.3)])
    );
    assert_eq!(path_densities(&[], 0), (1.0, vec![]));
}

/// A wire strung 5.5 m over its spline is no ground; a wall standing on it, or a
/// catenary spline that has a track bed at the bottom, is.
#[test]
fn only_splines_all_overhead_leave_the_ground() {
    use omsi_scenery::sli::{Spline, SplineProfile, SplineProfilePoint};
    let prof = |zs: &[f32]| SplineProfile {
        texture: 0,
        points: zs
            .iter()
            .map(|&z| SplineProfilePoint {
                x: z,
                z,
                ..Default::default()
            })
            .collect(),
    };
    let def = |ps: Vec<SplineProfile>| Spline {
        profiles: ps,
        ..Default::default()
    };
    assert!(overhead_only(&def(vec![
        prof(&[5.5, 5.6]),
        prof(&[2.0, 2.0])
    ])));
    assert!(!overhead_only(&def(vec![prof(&[0.0, 2.4])])));
    assert!(!overhead_only(&def(vec![
        prof(&[5.5, 5.6]),
        prof(&[-0.2, 0.0])
    ])));
    assert!(!overhead_only(&def(vec![])));
}

/// The car park's first string picks the list; anything that is no number is list 0.
#[test]
fn a_car_park_picks_its_parklist_by_its_first_string() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(parklist_index(&s(&[])), 0);
    assert_eq!(parklist_index(&s(&["2", "x"])), 2);
    assert_eq!(parklist_index(&s(&[" 1 "])), 1);
    assert_eq!(parklist_index(&s(&["Taxi"])), 0);
}

/// A chrono scenario's `parklist_p.txt` stands in for the map's on its dates; a list the
/// scenario does not have still comes from the map, and the newest scenario wins (#2315).
#[test]
fn the_newest_chrono_with_a_parking_list_gives_it() {
    let map = std::env::temp_dir().join(format!("omsi-scene-parklist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&map);
    let (old, euro) = (map.join("Chrono").join("A"), map.join("Chrono").join("B"));
    for d in [&old, &euro] {
        std::fs::create_dir_all(d).unwrap();
    }
    for d in [&map, &old, &euro] {
        std::fs::write(d.join("parklist_p.txt"), "x.sco\n").unwrap();
    }
    std::fs::write(map.join("parklist_p_1.txt"), "y.sco\n").unwrap();
    let dirs = vec![old.clone(), euro.clone()];
    assert_eq!(
        parklist_file(&map, &dirs, "parklist_p.txt"),
        Some(euro.join("parklist_p.txt"))
    );
    assert_eq!(
        parklist_file(&map, &dirs, "parklist_p_1.txt"),
        Some(map.join("parklist_p_1.txt"))
    );
    assert_eq!(
        parklist_file(&map, &[], "parklist_p.txt"),
        Some(map.join("parklist_p.txt"))
    );
    let _ = std::fs::remove_dir_all(&map);
}

/// A `[terrainmapping]` slot (TH_Wald's Fels01: rock in slot 0, grass top in slot 1)
/// leaves the object's own mesh and comes back in tile space, where the ground under the
/// placed object is: turned a quarter, 10 m into a tile whose corner is at 300/600.
#[test]
fn terrain_mapped_slots_split_off_in_tile_space() {
    let mut src = MeshData::default();
    for p in [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 2.0],
        [3.0, 0.0, 2.0],
        [0.0, 3.0, 2.0],
    ] {
        src.positions.push(glam::Vec3::from_array(p));
        src.normals.push(glam::Vec3::Z);
        src.uvs.push(glam::Vec2::ZERO);
    }
    src.indices = vec![0, 1, 2, 3, 4, 5];
    src.ranges = vec![(0, 3, 0), (3, 3, 1)];
    src.one_sided = true;
    let origin = DVec3::new(300.0, 600.0, 0.0);
    let pos = DVec3::new(310.0, 620.0, 5.0);
    let xf = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let (rest, ground) = split_terrain_mapped(&src, &[1], pos, xf, origin);
    assert_eq!(rest.ranges, vec![(0, 3, 0)]);
    assert_eq!(ground.ranges, vec![(0, 3, 0)]);
    assert!(ground.one_sided);
    assert_eq!(ground.positions, src.positions[3..6].to_vec());
    // (3, 0) turned a quarter is (0, 3): 10/23 m into the tile
    let uv = ground.uvs[1] * tile_size() as f32;
    assert!((uv - glam::Vec2::new(10.0, 23.0)).length() < 1e-3, "{uv:?}");
    let (_, none) = split_terrain_mapped(&src, &[2], pos, xf, origin);
    assert!(none.is_empty() && none.ranges.is_empty());
}

/// The Spandau neon lamp (Streetobjects_RUE/neonlight_M_whip_S.sco) declares its glow
/// after the far mesh of `[LOD] 0`: it still glows, near or far.
#[test]
fn lights_of_lower_lods_count() {
    let text = "[LOD]\n0.15\n[mesh]\nnear.o3d\n[LOD]\n0\n[mesh]\nfar.o3d\n[light_enh_2]\n-2.965\n0\n7.170\n-0.3817\n0\n-1.5344\n-1.5344\n0\n0.3817\n0\n1\n230\n230\n255\n2.0\n120\n200\nNightlightA\n0.8\n0.5\n1\n1\n0.2\nlichteffekt1.bmp\n";
    let model = Model::parse(&omsi_cfg::CfgFile::from_str("lamp.sco", text));
    assert_eq!(model.lods.len(), 2);
    assert!(model.lod_meshes(0)[0].light_enh_2.is_empty());
    let asked = Mutex::new(Vec::new());
    let coronas = model_lights_faded(
        &model,
        &|_| Mat4::IDENTITY,
        DVec3::new(100.0, 200.0, 30.0),
        &|v| {
            asked.lock().push(v.to_string());
            1.0
        },
        &[],
    );
    // the glow, its star (effect bit 1), the halo round it in fog and (its cone flag set)
    // the light cone it throws there
    assert_eq!(coronas.len(), 4);
    assert!(!coronas[0].beam && !coronas[0].halo && coronas[0].flags & 8 == 0);
    assert!(coronas[1].flags & 8 != 0 && coronas[1].rotating == 2);
    assert!(coronas[2].halo && coronas[3].beam);
    assert_eq!(asked.into_inner(), vec!["NightlightA".to_string()]);
    assert!((coronas[0].position - DVec3::new(97.035, 200.0, 37.17)).length() < 1e-3);
    assert!(
        coronas[0].direction.z < -0.9,
        "points down: {:?}",
        coronas[0].direction
    );
}

#[test]
fn small_instrument_lights_keep_their_small_size() {
    let text = "[mesh]\ndash.o3d\n[light_enh]\n0\n0\n0\n255\n0\n0\n0.01\nspeedo_warn\n0\n";
    let model = Model::parse(&omsi_cfg::CfgFile::from_str("bus.cfg", text));
    let coronas = model_lights_faded(&model, &|_| Mat4::IDENTITY, DVec3::ZERO, &|_| 1.0, &[]);
    // (effect 0: the glow, and the halo it has in fog)
    let glows: Vec<_> = coronas.iter().filter(|c| !c.halo).collect();
    assert_eq!(glows.len(), 1);
    assert!((glows[0].size - 0.005).abs() < 1e-6);
}

/// The MAN NL's stop request lamp (`model_EN92.cfg`): a `[light_enh]` is drawn as
/// Omsi.exe draws a `[light_enh_2]` - its own bitmap, 5 cm towards the viewer, its
/// brightness factor and its effect bits (3: a star, no halo in fog) - not as a bare
/// glow in its dome (#1159).
#[test]
fn a_light_enh_has_its_bitmap_z_offset_factor_and_effects() {
    let dir = std::env::temp_dir().join("openomsi-light-enh-test");
    std::fs::create_dir_all(dir.join("MAN_NL_NG/model")).unwrap();
    std::fs::create_dir_all(dir.join("MAN_NL_NG/Texture")).unwrap();
    std::fs::write(dir.join("MAN_NL_NG/Texture/D92_Haltewunsch.bmp"), b"BM").unwrap();
    let lamp = |factor: &str, effect: &str| {
        format!(
            "[mesh]\npanel.o3d\n[light_enh]\n-0.635\n5.435\n1.288\n255\n150\n0\n0.05\nhaltewunschlampe_all\n{factor}\n0.05\n{effect}\n0.05\nD92_Haltewunsch.bmp\n"
        )
    };
    let path = dir.join("MAN_NL_NG/model/model_EN92.cfg");
    let model = Model::parse(&omsi_cfg::CfgFile::from_str(&path, &lamp("1", "3")));
    let coronas = model_lights_faded(&model, &|_| Mat4::IDENTITY, DVec3::ZERO, &|_| 1.0, &[]);
    assert_eq!(
        coronas.len(),
        2,
        "the glow and its star, no fog halo: {coronas:?}"
    );
    let (glow, star) = (&coronas[0], &coronas[1]);
    assert_ne!(
        glow.texture,
        crate::lights::glow_texture_id(),
        "the lamp's own picture"
    );
    assert_eq!(
        glow.texture,
        crate::lights::corona_texture_id(&dir.join("MAN_NL_NG/model"), "D92_Haltewunsch.bmp")
    );
    assert!((glow.z_offset - 0.05).abs() < 1e-6 && glow.rotating == 2);
    assert!((glow.size - 0.025).abs() < 1e-6 && (glow.brightness - 1.0).abs() < 1e-6);
    // the authored sRGB colour is linear light: 150/255 is 0.305, not 0.588 (#3802)
    assert!(
        (glow.color[0] - 1.0).abs() < 1e-6
            && (glow.color[1] - 0.3049873).abs() < 1e-6
            && glow.color[2] == 0.0,
        "the stop-request lamp must stay orange: {:?}",
        glow.color
    );
    assert!(star.flags & 8 != 0 && (star.size - 0.0625).abs() < 1e-6);
    // the factor scales the lamp (OMSI: variable times factor), effect 0 has the halo
    let model = Model::parse(&omsi_cfg::CfgFile::from_str(&path, &lamp("0.5", "0")));
    let coronas = model_lights_faded(&model, &|_| Mat4::IDENTITY, DVec3::ZERO, &|_| 1.0, &[]);
    assert_eq!(coronas.len(), 2);
    assert!((coronas[0].brightness - 0.5).abs() < 1e-6 && !coronas[0].halo);
    assert!(coronas[1].halo);
    // switched off: nothing
    assert!(model_lights_faded(&model, &|_| Mat4::IDENTITY, DVec3::ZERO, &|_| 0.0, &[]).is_empty());
}

/// London's GarageLights.sco has a `[light_enh_2]` with no height: read on, its values come a
/// line late and it is a yellow glow 120 m across over Lower Marsh. It is not drawn; the
/// two sound lights of the file are.
#[test]
fn a_light_enh_2_left_a_number_short_is_not_drawn() {
    let sound = |x: &str| {
        format!(
            "[light_enh_2]\n{x}\n-0.02046\n0.25409\n-0.07\n0\n-1\n-1\n0\n0.07\n0\n2\n255\n255\n235\n2.0\n120\n200\non\n0.8\n0.5\n1\n1\n0.2\n\n"
        )
    };
    let short = "[light_enh_2]\n0.27022\n-0.02046\n-0.07\n0\n-1\n-1\n0\n0.07\n0\n2\n255\n255\n235\n2.0\n120\n200\non\n0.8\n0.5\n1\n1\n0.2\n\n";
    let text = format!(
        "[mesh]\nGarageLights.o3d\n{}{}{}[shadow]\n",
        sound("-1.25282"),
        sound("-0.343"),
        short
    );
    let model = Model::parse(&omsi_cfg::CfgFile::from_str("GarageLights.sco", &text));
    assert_eq!(model.meshes[0].light_enh_2.len(), 3);
    let coronas = model_lights_faded(&model, &|_| Mat4::IDENTITY, DVec3::ZERO, &|_| 1.0, &[]);
    assert!(
        !coronas.is_empty() && coronas.iter().all(|c| c.size < 10.0),
        "{coronas:?}"
    );
}

/// St-Servan's Eclatec lamp posts declare their lamp with a brightness factor of 0, 7.9 m
/// above an arm the map stacks into masts: Omsi.exe multiplies the brightness by it and
/// leaves the lamp dark, where taken for 1 it floated in the sky over the masts (#3716).
#[test]
fn a_light_enh_2_with_a_factor_of_0_stays_dark() {
    let lamp = |factor: &str| {
        format!(
            "[mesh]\nEclatec_Lexik.o3d\n[light_enh_2]\n0\n-1.6\n7.9\n0\n0\n0\n0\n0\n1\n1\n2\n255\n255\n255\n0.2\n150\n240\nNightlightA\n{factor}\n0.5\n0\n1\n0.5\n\n"
        )
    };
    let coronas = |factor: &str| {
        let model = Model::parse(&omsi_cfg::CfgFile::from_str("lamp.sco", &lamp(factor)));
        model_lights_faded(&model, &|_| Mat4::IDENTITY, DVec3::ZERO, &|_| 1.0, &[]).len()
    };
    assert_eq!(coronas("0"), 0);
    assert!(coronas("1") > 0);
}

/// A bridge deck high over the ground under it (London Bridge over the Thames) is
/// draped by its `[crossing_heightdeformation]` as one lying on the ground is: Omsi.exe
/// does it in the object's own frame, wherever the map puts the object (#961).
#[test]
fn a_crossing_far_over_the_ground_is_draped_by_its_height_field() {
    let dir = std::env::temp_dir().join(format!("openomsi-deck-warp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("global.cfg"), "[name]\nDeck\n").unwrap();
    std::fs::write(
        dir.join("deck.sco"),
        "[surface]\n[mesh]\ndeck.x\n[crossing_heightdeformation]\ndeck_def.x\n",
    )
    .unwrap();
    // a 10 m square deck at 0, and its field 1 m higher at the far end (y up in a .x)
    let quad = |name: &str, far: f32| {
        format!(
            "xof 0303txt 0032\nMesh {name} {{\n 4;\n 0;0;0;,\n 10;0;0;,\n 10;{far};10;,\n 0;{far};10;;\n 2;\n 3;0,2,1;,\n 3;0,3,2;;\n}}\n"
        )
    };
    std::fs::write(dir.join("deck.x"), quad("deck", 0.0)).unwrap();
    std::fs::write(dir.join("deck_def.x"), quad("field", 1.0)).unwrap();
    let world = World::open(&dir, &dir.join("global.cfg"), 20261001).unwrap();
    let ot = world.object_type("deck.sco").expect("the deck loads");
    assert!(ot.deform.is_some());
    let staged = |z: f64| StagedTile {
        tx: 0,
        ty: 0,
        origin: DVec3::ZERO,
        path: dir.join("tile_0_0.map"),
        base_terrain: Terrain::flat(),
        align: Vec::new(),
        hole_rims: Vec::new(),
        water: None,
        bakes_light_map: false,
        splines: Vec::new(),
        meshes: Mutex::new(Some(Vec::new())),
        drive: Vec::new(),
        lanes: Mutex::new(Vec::new()),
        street_points: Vec::new(),
        sound_lines: Vec::new(),
        objects: vec![StagedObject {
            ot: ot.clone(),
            id: 1,
            place: Placement::Ground {
                x: 100.0,
                y: 100.0,
                z,
                rot: [0.0; 3],
            },
            rules: Vec::new(),
            extra: Vec::new(),
            lamp_parent: None,
            parked: false,
            map_object: true,
            instance: 0,
            key: 1,
        }],
        anchors: Vec::new(),
        counts: LoadStats::default(),
        resolved: std::sync::OnceLock::new(),
    };
    // on the ground and 20 m over it, alike
    for z in [0.0, 20.0] {
        let src: HashMap<(i32, i32), Arc<StagedTile>> =
            [((0, 0), Arc::new(staged(z)))].into_iter().collect();
        let warped = world.warp_crossings(&src[&(0, 0)], &src);
        let deck = warped
            .get(&0)
            .unwrap_or_else(|| panic!("the deck {z} m over the ground is draped"));
        let top = deck[0]
            .positions
            .iter()
            .map(|p| p.z)
            .fold(f32::MIN, f32::max);
        assert!(
            (top - 1.0).abs() < 1e-3,
            "its far end is raised by the field: {top}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_retexture_using_the_originals_model_shows_its_own_textures() {
    let dir = std::env::temp_dir().join(format!("openomsi-retexture-{}", std::process::id()));
    for d in ["orig/model", "orig/texture", "retex/model", "retex/texture"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("global.cfg"), "[name]\nRetexture\n").unwrap();
    let plate = "xof 0303txt 0032\nMesh plate {\n 3;\n 0;0;0;,\n 1;0;0;,\n 0;1;0;;\n 1;\n 3;0,1,2;;\n MeshMaterialList {\n  1;\n  1;\n  0;;\n  Material { 1;1;1;1;; 0; 0;0;0;; 0;0;0;; TextureFilename { \"plate.bmp\"; } }\n }\n}\n";
    std::fs::write(dir.join("orig/model/plate.x"), plate).unwrap();
    std::fs::write(dir.join("retex/model/plate.x"), plate).unwrap();
    std::fs::write(dir.join("orig/model/plate.cfg"), "[mesh]\nplate.x\n").unwrap();
    std::fs::write(dir.join("orig/texture/plate.bmp"), b"original").unwrap();
    std::fs::write(dir.join("retex/texture/plate.bmp"), b"retexture").unwrap();
    std::fs::write(dir.join("orig/orig.sco"), "[model]\nmodel\\plate.cfg\n").unwrap();
    std::fs::write(
        dir.join("retex/retex.sco"),
        "[model]\n..\\orig\\model\\plate.cfg\n",
    )
    .unwrap();
    let world = World::open(&dir, &dir.join("global.cfg"), 20261003).unwrap();
    let found = |sco: &str| {
        let ot = world.object_type(sco).expect("the object loads");
        let dirs = ot.texture_dirs(&dir);
        let dirs: Vec<&Path> = dirs.iter().map(|d| d.as_path()).collect();
        omsi_texture::find_texture(&ot.meshes[0].1[0].texture, &dirs)
            .and_then(|p| std::fs::read(p).ok())
    };
    assert_eq!(found("orig/orig.sco").as_deref(), Some(&b"original"[..]));
    // the copy's own `texture` folder, as Omsi.exe takes it, not the model file's
    assert_eq!(found("retex/retex.sco").as_deref(), Some(&b"retexture"[..]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scripted_lamp_channels_override_stock_phases_and_switch_led_materials() {
    // Numazu's pedestrian script shows green at phase 5, where stock car lamps
    // are red/yellow; it also switches the green mesh via its Yellow blink output.
    let stock_green = standard_traffic_lamp("green", true, true, false, false);
    let green = traffic_lamp_value("green", Some(1.0), stock_green);
    assert!(change_picks_item(green));
    let stock_yellow = standard_traffic_lamp("yellow", false, true, false, false);
    let blink_off = traffic_lamp_value("yellow", Some(0.0), stock_yellow);
    assert!(!change_picks_item(blink_off));
    assert!(change_picks_item(traffic_lamp_value(
        "yellow",
        Some(1.0),
        stock_yellow
    )));
    // A missing script keeps the safe stock fallback and unknown channels stay off.
    assert_eq!(traffic_lamp_value("green", None, stock_green), 0.0);
    assert_eq!(traffic_lamp_value("custom_channel", None, None), 0.0);
    assert_eq!(traffic_lamp_value("1", None, None), 1.0);
}

#[test]
fn standard_traffic_lamps_are_state_driven() {
    assert_eq!(
        standard_traffic_lamp("red", true, false, false, false),
        Some(1.0)
    );
    assert_eq!(
        standard_traffic_lamp("YELLOW", false, true, false, false),
        Some(1.0)
    );
    assert_eq!(
        standard_traffic_lamp("green", false, false, true, false),
        Some(1.0)
    );
    assert_eq!(
        standard_traffic_lamp("red", false, true, false, false),
        Some(0.0)
    );
    assert_eq!(
        standard_traffic_lamp("custom_channel", true, true, true, false),
        None
    );
}

#[test]
fn scenery_mouseevent_hit_and_trigger() {
    let dir = std::env::temp_dir().join(format!(
        "openomsi-scenery-mouseevent-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("global.cfg"), "[map]\n0\n0\n0\n").unwrap();
    let world = World::open(&dir, &dir.join("global.cfg"), 20261001).unwrap();

    let mut mesh_data = omsi_geometry::MeshData::default();
    mesh_data.positions = vec![
        glam::Vec3::new(-1.0, 5.0, -1.0),
        glam::Vec3::new(1.0, 5.0, -1.0),
        glam::Vec3::new(1.0, 5.0, 1.0),
        glam::Vec3::new(-1.0, 5.0, 1.0),
    ];
    mesh_data.indices = vec![0, 1, 2, 0, 2, 3];

    let mut model = omsi_model::Model::default();
    let mut mdef = omsi_model::MeshDef::default();
    mdef.mouse_event = Some("toggle_switch".to_string());
    model.meshes.push(mdef);

    let mut prog = omsi_script::Program::default();
    let var_id = prog.declare_var("Switch");
    prog.blocks.push(omsi_script::compile::Block {
        name: "toggle_switch".into(),
        ops: vec![
            omsi_script::Op::Load(var_id),
            omsi_script::Op::Not,
            omsi_script::Op::Store(var_id),
        ],
        ..Default::default()
    });
    prog.triggers.insert("toggle_switch".into(), 0);
    prog.blocks.push(omsi_script::compile::Block {
        name: "toggle_switch_drag".into(),
        ops: vec![
            omsi_script::Op::LoadSys(omsi_script::SysVar::MouseX),
            omsi_script::Op::Store(var_id),
        ],
        ..Default::default()
    });
    prog.triggers.insert("toggle_switch_drag".into(), 1);
    prog.blocks.push(omsi_script::compile::Block {
        name: "toggle_switch_off".into(),
        ops: vec![omsi_script::Op::Push(0.0), omsi_script::Op::Store(var_id)],
        ..Default::default()
    });
    prog.triggers.insert("toggle_switch_off".into(), 2);

    let inst = omsi_sim::scenery::SceneryInstance::new(
        Arc::new(prog),
        &[],
        omsi_sim::SimClock::default(),
        &[],
    );

    let ot = Arc::new(ObjectType {
        sco: omsi_scenery::sco::SceneryObject::default(),
        sound_path: Default::default(),
        model,
        model_dir: dir.clone(),
        meshes: vec![(mesh_data, Vec::new(), Vec::new())],
        mesh_visible: vec![None],
        mesh_def_index: vec![0],
        mesh_pivots: vec![glam::Mat4::IDENTITY],
        mesh_shadow: vec![false],
        mesh_casts: vec![false],
        has_mouse_events: true,
        embedded_lights: Default::default(),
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
    });

    world.scripted.lock().push(ScriptedObject {
        ty: ot,
        pos: DVec3::ZERO,
        xf: glam::Mat4::IDENTITY,
        instances: vec![0],
        inst,
        controller: None,
        light_index: 0,
        light_parent: None,
        map_id: 42,
        variants: Vec::new(),
        sounds: None,
        tile: (0, 0),
        var_parent: None,
        texts: Vec::new(),
        arrivals: false,
        htmls: Vec::new(),
        alpha_slots: Vec::new(),
        alpha_last: Vec::new(),
        script_lamps: Vec::new(),
    });

    // 1. Raycast towards (0, 1, 0) should hit the quad at (0, 5, 0)
    let hit = world.scenery_object_hit(DVec3::ZERO, glam::Vec3::Y, 50.0, 0.0);
    assert!(hit.is_some(), "scenery object hit should find the switch");
    let h = hit.unwrap();
    assert_eq!(h.map_id, 42);
    assert_eq!(h.event, "toggle_switch");
    assert!((h.t - 5.0).abs() < 1e-3);

    // 2. Raycast in opposite direction should miss
    let miss = world.scenery_object_hit(DVec3::ZERO, -glam::Vec3::Y, 50.0, 0.0);
    assert!(miss.is_none());

    // 3. Test click triggers toggle_switch: Switch was 0, becomes 1 (the simulation's list
    // takes the placed object from the world's inbox first)
    let mut scenery = omsi_sim::scenery::SceneryState::default();
    world.scenery_sync(&mut scenery);
    assert_eq!(scenery.objects()[0].inst.var("Switch"), Some(0.0));
    assert!(world.scenery_object_click(&mut scenery, 42, "toggle_switch"));
    assert_eq!(scenery.objects()[0].inst.var("Switch"), Some(1.0));

    // 4. Test drag triggers toggle_switch_drag with mouse_x
    assert!(world.scenery_object_drag(&mut scenery, 42, "toggle_switch", 0.75, 0.0));
    assert_eq!(scenery.objects()[0].inst.var("Switch"), Some(0.75));

    // 5. Test release triggers toggle_switch_off
    assert!(world.scenery_object_release(&mut scenery, 42, "toggle_switch"));
    assert_eq!(scenery.objects()[0].inst.var("Switch"), Some(0.0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_trees_cards_turn_against_its_object_as_in_omsi() {
    // An object turned 30 degrees clockwise (its x axis towards south-east): Omsi.exe stands
    // the cards of its `[tree]` 30 degrees counter-clockwise, the card along x pointing
    // north-east.
    let card = terrain_paint::tree_card_turn(30.0).transform_vector3(glam::Vec3::X);
    let (s, c) = 30f32.to_radians().sin_cos();
    assert!(
        (card - glam::Vec3::new(c, s, 0.0)).length() < 1e-5,
        "{card:?}"
    );
}

#[test]
fn every_object_a_scenery_step_shows_finds_its_view_behind_a_silenced_one() {
    let ot = Arc::new(ObjectType {
        sco: omsi_scenery::sco::SceneryObject::default(),
        sound_path: Default::default(),
        model: omsi_model::Model::default(),
        model_dir: Default::default(),
        meshes: Vec::new(),
        mesh_visible: Vec::new(),
        mesh_def_index: Vec::new(),
        mesh_pivots: Vec::new(),
        mesh_shadow: Vec::new(),
        mesh_casts: Vec::new(),
        has_mouse_events: false,
        embedded_lights: Default::default(),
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
    });
    let mut set = ScriptedSet::default();
    for (map_id, x) in [
        (1, 0.0),
        (2, 10.0),
        (3, omsi_sim::scenery::SCRIPT_RANGE + 20.0),
    ] {
        set.push(ScriptedObject {
            ty: ot.clone(),
            pos: DVec3::new(x, 0.0, 0.0),
            xf: glam::Mat4::IDENTITY,
            instances: Vec::new(),
            inst: omsi_sim::scenery::SceneryInstance::new(
                Arc::new(omsi_script::Program::default()),
                &[],
                omsi_sim::SimClock::default(),
                &[],
            ),
            controller: None,
            light_index: 0,
            light_parent: None,
            map_id,
            variants: Vec::new(),
            sounds: None,
            tile: (0, 0),
            var_parent: None,
            texts: Vec::new(),
            arrivals: false,
            htmls: Vec::new(),
            alpha_slots: Vec::new(),
            alpha_last: Vec::new(),
            script_lamps: Vec::new(),
        });
    }
    let mut scenery = omsi_sim::scenery::SceneryState::default();
    scenery.take_inbox(&set.inbox);
    let phase = |_: usize, _: usize| (0.0, 0.0);
    let inputs = omsi_sim::scenery::OwnedSceneryInputs::default();
    scenery.step(
        1.0 / 30.0,
        &inputs.as_inputs(&phase),
        &mut Default::default(),
    );
    let map_id = |key: u64| view_of(&set.views, key).map(|i| set.views[i].map_id);
    let found: Vec<(bool, Option<i64>)> = scenery
        .outputs()
        .cmds
        .iter()
        .map(|c| match c {
            omsi_sim::scenery::SceneryCmd::Silence(k) => (false, map_id(*k)),
            omsi_sim::scenery::SceneryCmd::Show(s) => (true, map_id(s.key)),
        })
        .collect();
    assert_eq!(
        found,
        vec![(false, Some(3)), (true, Some(1)), (true, Some(2))]
    );
}
