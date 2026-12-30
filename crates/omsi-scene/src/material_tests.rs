use super::*;

#[test]
fn null_texture_names() {
    assert!(is_null_texture("null.bmp"));
    assert!(is_null_texture(" NULL.BMP "));
    assert!(is_null_texture("texture\\null.tga"));
    assert!(is_null_texture(""));
    assert!(!is_null_texture("D_Matrix.bmp"));
    assert!(!is_null_texture("nullschild.bmp"));
}

#[test]
fn d3d_material_colours() {
    // a Blender export: grey diffuse with alpha 0, a bogus specular, no emissive
    let m = omsi_o3d::Material {
        diffuse: [0.64, 0.64, 0.64, 0.0],
        specular: [255.0, 255.0, 355.0],
        emissive: [0.0; 3],
        specular_power: 96.0,
        texture: "int_glass.tga".into(),
        metallic_roughness: None,
    };
    let (color, emissive, specular, ambient) = d3d_material(&m, None, true);
    // textured: the texture's alpha alone counts
    assert_eq!(color, [0.64, 0.64, 0.64, 1.0]);
    assert_eq!(emissive, [0.0; 3]);
    assert_eq!(specular, [1.0, 1.0, 1.0, 96.0]);
    // Omsi.exe's o3d slot: a white ambient, whatever the diffuse colour (0x7c62f8)
    assert_eq!(ambient, [1.0; 3]);
    // untextured: the material's alpha
    assert_eq!(d3d_material(&m, None, false).0[3], 0.0);
    // no specular colour, no highlight whatever the power
    let plain = omsi_o3d::Material {
        specular_power: 25.0,
        ..Default::default()
    };
    assert_eq!(d3d_material(&plain, None, true).2[3], 0.0);
    // a lit display: emissive white
    let lcd = omsi_o3d::Material {
        emissive: [1.0; 3],
        ..Default::default()
    };
    assert_eq!(d3d_material(&lcd, None, true).1, [1.0; 3]);
    // [matl_allcolor] replaces the o3d material (the stock lower-deck lighting item)
    let all = [
        1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.24, 0.23, 0.2, 0.0,
    ];
    let (c, e, s, _) = d3d_material(&m, Some(all), true);
    assert_eq!(c, [1.0; 4]);
    // [matl_allcolor]'s own ambient
    let mut dim = all;
    dim[4..7].copy_from_slice(&[0.2, 0.3, 0.4]);
    assert_eq!(d3d_material(&m, Some(dim), true).3, [0.2, 0.3, 0.4]);
    assert_eq!(e, [0.24, 0.23, 0.2]);
    assert_eq!(s[3], 0.0);
}

/// A second `[matl]` of the same slot with `[matl_alpha] 1` makes the slot
/// alpha-tested; a later `[matl_alpha] 0` makes it opaque again,
/// and a later `[matl]` without one keeps the mode.
#[test]
fn later_matl_of_the_same_slot_sets_its_alpha() {
    let mats = [omsi_o3d::Material {
        texture: "Chain.dds".into(),
        ..Default::default()
    }];
    let def = |alpha: Option<i32>| MaterialDef {
        texture: "chain.dds".into(),
        alpha: alpha.unwrap_or(0),
        alpha_set: alpha.is_some(),
        ..Default::default()
    };
    assert_eq!(
        material_alpha(&mats, 0, &[def(None), def(Some(1))]),
        AlphaMode::Test
    );
    assert_eq!(
        material_alpha(&mats, 0, &[def(Some(1)), def(None)]),
        AlphaMode::Test
    );
    assert_eq!(
        material_alpha(&mats, 0, &[def(Some(2)), def(Some(0))]),
        AlphaMode::Opaque
    );
    assert_eq!(
        material_alpha(&mats, 0, &[def(None), def(None)]),
        AlphaMode::Opaque
    );
}

#[test]
fn transmap_mask_does_not_make_opaque_body_blend() {
    let mats = [omsi_o3d::Material {
        texture: "body.tga".into(),
        ..Default::default()
    }];
    let defs = [
        MaterialDef {
            texture: "body.tga".into(),
            index: 0,
            alpha: 0,
            transmap: Some("body_mask.tga".into()),
            ..Default::default()
        },
        MaterialDef {
            texture: "body.tga".into(),
            index: 0,
            alpha: 0,
            alphascale: Some("Rain_Window_Front_Wetness".into()),
            ..Default::default()
        },
    ];
    let alpha = material_alpha(&mats, 0, &defs);
    assert_eq!(alpha, AlphaMode::Opaque);
    assert_eq!(Renderer::clamp_slot_alpha(0.35, alpha, false), 1.0);
}

#[test]
fn blended_body_alpha_repair_does_not_touch_glass() {
    assert!(is_vehicle_body_material(
        "12m/wagenkasten_embl_eev.o3d",
        "01white_FL.tga",
        true,
        false,
        false,
        true
    ));
    assert!(is_vehicle_body_material(
        "A21_EEV/body.o3d",
        "a21_body.png",
        true,
        false,
        false,
        true
    ));
    assert!(is_vehicle_body_material(
        "Exterior/unnamed_shell.o3d",
        "paint.tga",
        true,
        false,
        false,
        true
    ));
    assert!(!is_vehicle_body_material(
        "A21/windows.o3d",
        "a21_body_windows.png",
        true,
        false,
        false,
        false
    ));
    assert!(!is_vehicle_body_material(
        "Exterior/unnamed_window.o3d",
        "glass.tga",
        true,
        false,
        false,
        true
    ));
    assert!(!is_vehicle_body_material(
        "12m/wagenkasten.o3d",
        "01white_FL.tga",
        true,
        true,
        false,
        true
    ));
    assert!(!is_vehicle_body_material(
        "12m/wagenkasten.o3d",
        "01white_FL.tga",
        true,
        false,
        true,
        true
    ));
}

/// The ICU400 controller's screen layer: a script texture as its transmap declares one.
#[test]
fn script_transmap_is_declared() {
    let text = "[mesh]\nscreen.o3d\n\n[matl]\nScreen.dds\n0\n[matl_transmap]\n\\S:1\n[alphascale]\nsignController_alphaScale\n[matl_alpha]\n2\n\n[matl]\nPlain.dds\n0\n";
    let m = omsi_model::Model::parse(&omsi_cfg::CfgFile::from_str("model.cfg", text));
    let mats = &m.meshes[0].materials;
    let screen = mats.iter().find(|d| d.texture == "Screen.dds").unwrap();
    let plain = mats.iter().find(|d| d.texture == "Plain.dds").unwrap();
    assert_eq!(screen.transmap.as_deref(), Some("\\S:1"));
    assert!(material_extra(&[screen], None, None, [0.0; 4]).transmap_declared);
    assert!(!material_extra(&[plain], None, None, [0.0; 4]).transmap_declared);
}

#[test]
fn material_extra_from_commands() {
    let glass = MaterialDef {
        texture: "wischwasser.tga".into(),
        alpha: 2,
        no_z_write: true,
        no_z_check: true,
        ..Default::default()
    };
    let decal = MaterialDef {
        texture: "bw_jul_mod5.bmp".into(),
        z_bias: 16,
        ..Default::default()
    };
    let e = material_extra(
        &[&glass, &decal],
        Some(7),
        Some((3, 0.1)),
        [0.2, 0.2, 0.2, 10.0],
    );
    assert!(e.no_z_write && !e.no_z_check);
    assert_eq!(e.z_bias, 16);
    assert_eq!(e.env_mask, Some(7));
    assert_eq!(e.specular, [0.2, 0.2, 0.2, 10.0]);
    assert_eq!(e.bump, Some((3, 0.1)));
    assert_eq!(
        material_extra(&[], None, None, [0.0; 4]),
        MaterialExtra::default()
    );
    // a factor of 0 moves nothing: no bump map to sample
    assert_eq!(
        material_extra(&[], None, Some((3, 0.0)), [0.0; 4]).bump,
        None
    );
    // [matl_texadress_border]: the colour in bytes, as 0..1
    let roller = MaterialDef {
        texture: "rlb_512.tga".into(),
        tex_address: omsi_model::TexAddress::Border,
        border_color: [255.0, 255.0, 255.0, 0.0],
        ..Default::default()
    };
    assert_eq!(
        material_extra(&[&roller], None, None, [0.0; 4]).border,
        Some([1.0, 1.0, 1.0, 0.0])
    );
    let clamped = MaterialDef {
        tex_address: omsi_model::TexAddress::Clamp,
        ..roller.clone()
    };
    assert_eq!(
        material_extra(&[&roller, &clamped], None, None, [0.0; 4]).border,
        None
    );
    // the slot's last addressing command decides how its textures repeat
    use omsi_render::TexAddressing as R;
    let mirror = MaterialDef {
        tex_address: omsi_model::TexAddress::Mirror,
        ..roller.clone()
    };
    let once = MaterialDef {
        tex_address: omsi_model::TexAddress::MirrorOnce,
        ..roller.clone()
    };
    let plain = MaterialDef::default();
    assert_eq!(tex_addressing([&plain].into_iter()), R::Wrap);
    assert_eq!(
        tex_addressing([&clamped, &mirror, &plain].into_iter()),
        R::Mirror
    );
    assert_eq!(tex_addressing([&mirror, &once].into_iter()), R::MirrorOnce);
    assert_eq!(tex_addressing([&once, &roller].into_iter()), R::Clamp);
}

#[test]
fn a_scenery_night_map_has_a_free_texture_of_its_own() {
    let model = omsi_model::Model::parse(&omsi_cfg::CfgFile::from_str(
        "sign.cfg",
        "[mesh]\nsign.o3d\n[matl]\nday.bmp\n0\n[matl_nightmap]\nnight.bmp\n\
         [matl_freetex]\nday.bmp\npicture\n[matl_freetex]\nNight.bmp\npicture_n\n\
         [matl]\nother.bmp\n0\n[matl_freetex]\nother.bmp\nthird\n",
    ));
    let mats = &model.meshes[0].materials;
    let found: Vec<_> = scenery_freetexes(mats)
        .map(|(order, at, key, var)| (order, var, scenery_freetex_stages(&mats[at], key)))
        .collect();
    assert_eq!(
        found,
        [
            (0, "picture", (true, false)),
            (1, "picture_n", (false, true)),
            (2, "third", (true, false)),
        ]
    );
}

#[test]
fn scenery_freetex_name_resolution() {
    // 1. Script variable takes precedence when available
    let mut prog = omsi_script::Program::default();
    prog.declare_str_var("Textur");
    let script = omsi_sim::scenery::SceneryInstance::new(
        Arc::new(prog),
        &[],
        omsi_sim::SimClock::default(),
        &["from_script.bmp".into()],
    );
    let from_strings = vec!["from_strings.bmp".to_string()];
    let name = resolve_scenery_freetex_name("Textur", 0, Some(&script), None, &from_strings);
    assert_eq!(name, Some("from_script.bmp"));

    // 2. Fallback to strings by explicit numeric index (e.g. var = "1")
    let strings = vec!["zero.bmp".to_string(), "\"quoted_one.bmp\"".to_string()];
    let name = resolve_scenery_freetex_name("1", 0, None, None, &strings);
    assert_eq!(name, Some("quoted_one.bmp"));

    // 3. Fallback to strings by freetex declaration order
    let name_first = resolve_scenery_freetex_name("Textur", 0, None, None, &strings);
    assert_eq!(name_first, Some("zero.bmp"));
    let name_second = resolve_scenery_freetex_name("Textur2", 1, None, None, &strings);
    assert_eq!(name_second, Some("quoted_one.bmp"));

    // 4. Returns None when no matching string exists
    let name_empty = resolve_scenery_freetex_name("Missing", 0, None, None, &[]);
    assert_eq!(name_empty, None);

    // 5. A string variable the object declares owns the slot: an empty one means the
    //    slot has no picture of its own, never another variable's placement string.
    //    (A bus stop sign's route number stood in a `[matl_freetex]` slot this way,
    //    #1756.)
    let mut prog2 = omsi_script::Program::default();
    prog2.declare_str_var("Textur");
    let empty_script = omsi_sim::scenery::SceneryInstance::new(
        Arc::new(prog2),
        &[],
        omsi_sim::SimClock::default(),
        &[String::new()],
    );
    assert_eq!(
        resolve_scenery_freetex_name("Textur", 0, Some(&empty_script), None, &strings),
        None
    );
    // a variable the object does not declare keeps the positional fallback
    assert_eq!(
        resolve_scenery_freetex_name("Textur2", 0, Some(&empty_script), None, &strings),
        Some("zero.bmp")
    );
}

/// `[matl_glow] <texture> <value>`: the material is its own light - the strength the
/// shader reads is the .cfg value x0.25 (the `Led glow` setting's own levels), the mask is
/// bound in the light map's slot, and the last command of the slot wins, as the other
/// `[matl_*]` commands do. A `[matl_lightmap]` keeps the slot: no glow then.
#[test]
fn matl_glow_gives_a_material_its_own_light() {
    let plain = MaterialDef {
        texture: "body.dds".into(),
        ..Default::default()
    };
    assert_eq!(material_extra(&[&plain], None, None, [0.0; 4]).glow, 0.0);
    assert_eq!(glow_mask(&[&plain]), None);
    let lit = MaterialDef {
        texture: "body.dds".into(),
        glow: Some(("mask.png".into(), 20.0)),
        ..Default::default()
    };
    assert_eq!(material_extra(&[&lit], None, None, [0.0; 4]).glow, 5.0);
    assert_eq!(glow_mask(&[&lit]), Some("mask.png"));
    // 6 is the `Led glow` slider's own default level
    let softer = MaterialDef {
        texture: "body.dds".into(),
        glow: Some(("soft.png".into(), 6.0)),
        ..Default::default()
    };
    assert_eq!(
        material_extra(&[&lit, &softer], None, None, [0.0; 4]).glow,
        1.5
    );
    assert_eq!(glow_mask(&[&lit, &softer]), Some("soft.png"));
    // a negative value lights nothing (it is not a light that can be subtracted)
    let odd = MaterialDef {
        texture: "body.dds".into(),
        glow: Some(("m.png".into(), -3.0)),
        ..Default::default()
    };
    assert_eq!(material_extra(&[&odd], None, None, [0.0; 4]).glow, 0.0);
    // the light map keeps its slot
    let mapped = MaterialDef {
        lightmap: Some(("l.bmp".into(), "lights".into())),
        ..lit.clone()
    };
    assert_eq!(material_extra(&[&mapped], None, None, [0.0; 4]).glow, 0.0);
    assert_eq!(glow_mask(&[&mapped]), None);
    assert!(own_light_slot(&[&mapped]) && own_light_slot(&[&lit]) && !own_light_slot(&[&plain]));
}

/// A text texture keeps its slot's glow: a route arrow whose caption slot is emissive shows
/// its street name at night, a plain sign's slot gives none, and the two do not share one
/// material.
#[test]
fn a_text_texture_glows_as_its_slot_does() {
    let lit = omsi_o3d::Material {
        emissive: [0.8, 0.8, 0.6],
        ..Default::default()
    };
    let plain = omsi_o3d::Material::default();
    assert_eq!(text_emissive(&[], Some(&lit)), [0.8, 0.8, 0.6]);
    assert_eq!(text_emissive(&[], Some(&plain)), [0.0; 3]);
    assert_eq!(text_emissive(&[], None), [0.0; 3]);
    assert_ne!(
        text_material_key("k".into(), &[], Some(&lit)),
        text_material_key("k".into(), &[], Some(&plain))
    );
}

#[test]
fn a_text_texture_writes_depth_as_its_slot_does() {
    let sheet = MaterialDef {
        alpha: 2,
        alpha_set: true,
        no_z_write: true,
        ..Default::default()
    };
    let solid = MaterialDef {
        no_z_write: false,
        ..sheet.clone()
    };
    assert!(text_extra(&[&sheet]).no_z_write);
    assert!(!text_extra(&[&solid]).no_z_write);
    assert_ne!(
        text_material_key("k".into(), &[&sheet], None),
        text_material_key("k".into(), &[&solid], None)
    );
}

/// A `[matl_alpha] 2` slot's picture decides how the slot is drawn: nothing to blend by
/// (opaque), a cut-out (the parked HK buses' bodies, drawn alpha-tested so the object writes
/// depth), or real partial transparency (a soft shadow blob, a translucent side: a blend).
#[test]
fn a_pictures_alpha_decides_how_a_blend_is_drawn() {
    use super::staging::{BlendFade, picture_blend_fade};
    let dir = std::env::temp_dir().join(format!("omsi_blend_fade_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, alphas: &[u8]| {
        let mut b = vec![0u8; 18];
        b[2] = 2; // uncompressed true-colour
        b[12..14].copy_from_slice(&(alphas.len() as u16).to_le_bytes());
        b[14..16].copy_from_slice(&1u16.to_le_bytes());
        b[16] = 32;
        b[17] = 0x08 | 0x20; // 8 alpha bits, top-down
        for &a in alphas {
            b.extend_from_slice(&[10, 20, 30, a]);
        }
        let p = dir.join(name);
        std::fs::write(&p, b).unwrap();
        p
    };
    // 255 throughout: the GG2 signs' pictures, nothing to blend by
    assert_eq!(
        picture_blend_fade(&write("solid.tga", &[255; 64])),
        BlendFade::Solid
    );
    // a cut-out: clear and solid, with one antialiased outline texel (the buses: 0.3-0.5 %
    // of the texels are like it)
    let mut cut = vec![255u8; 64];
    cut[..4].fill(0);
    cut[4] = 128;
    assert_eq!(
        picture_blend_fade(&write("cutout.tga", &cut)),
        BlendFade::Cutout
    );
    // real partial transparency: glass, a feathered road border, a soft shadow blob
    assert_eq!(
        picture_blend_fade(&write("glass.tga", &[128; 64])),
        BlendFade::Partial
    );
    // a missing picture keeps the blend it declared
    assert_eq!(
        picture_blend_fade(&dir.join("absent.tga")),
        BlendFade::Partial
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_a_flat_shadow_mesh_is_drawn_as_a_shadow_blob() {
    use crate::vehicles::shadow_blob;
    use glam::Vec3;
    assert!(shadow_blob(true, &[]));
    assert!(shadow_blob(
        true,
        &[Vec3::new(0.0, 0.0, 0.02), Vec3::new(2.0, 5.0, 0.05)]
    ));
    assert!(!shadow_blob(
        true,
        &[Vec3::new(0.0, 0.0, 0.3), Vec3::new(0.5, 1.7, 1.4)]
    ));
    assert!(!shadow_blob(false, &[]));
}

#[test]
fn portuguese_panes_are_glass() {
    for (mesh, texture) in [
        ("1724\\Vidros\\Vidros.o3d", "vidro.tga"),
        ("1724\\Vidros\\Skin_Vidros.o3d", "Skin_Vidros.png"),
        ("1724\\Vidros\\Janelas_Ac_1L.o3d", "film.tga"),
        ("Exterior\\parabrisa.o3d", "pb.tga"),
        ("Exterior\\para-brisa.o3d", "pb.tga"),
    ] {
        assert!(
            !is_vehicle_body_material(mesh, texture, true, false, false, true),
            "{mesh} {texture}"
        );
    }
    assert!(is_vehicle_body_material(
        "1724\\Carroceria\\Lataria.o3d",
        "Base_Mascara.png",
        true,
        false,
        false,
        true
    ));
}

#[test]
fn reflective_car_body_stays_solid_while_unnamed_pane_on_non_body_mesh_is_see_through() {
    use crate::vehicles::is_reflective_body;
    assert!(is_reflective_body(true, false, false, true, true, false));
    assert!(!is_reflective_body(false, false, false, true, true, false));
    assert!(!is_reflective_body(true, true, false, true, true, false));
    assert!(!is_reflective_body(true, false, true, true, true, false));
}

#[test]
fn envmapped_atlas_window_on_body_named_mesh_is_see_through() {
    use crate::vehicle_materials::{ALPHA_MASK, slot_is_clear_window, slot_is_see_through};
    use crate::vehicles::is_reflective_body;
    use glam::Vec2;
    use omsi_geometry::MeshData;

    let mesh = MeshData {
        positions: vec![],
        normals: vec![],
        uvs: vec![
            Vec2::new(0.1, 0.1),
            Vec2::new(0.1, 0.2),
            Vec2::new(0.2, 0.1),
        ],
        ranges: vec![(0, 3, 0)],
        indices: vec![0, 1, 2],
        ..Default::default()
    };
    let paint = vec![40u8; ALPHA_MASK * ALPHA_MASK];
    let mut atlas = vec![255u8; ALPHA_MASK * ALPHA_MASK];
    for (x, y) in [
        (25, 25),
        (25, 51),
        (51, 25),
        (25, 38),
        (38, 25),
        (38, 38),
        (34, 34),
    ] {
        atlas[y * ALPHA_MASK + x] = 0;
    }

    assert!(slot_is_see_through(&mesh, 0, &paint));
    assert!(!slot_is_clear_window(&mesh, 0, &paint));
    assert!(is_reflective_body(true, false, false, true, true, false));
    assert!(slot_is_see_through(&mesh, 0, &atlas));
    assert!(slot_is_clear_window(&mesh, 0, &atlas));
    assert!(!is_reflective_body(true, false, false, true, true, true));
}

#[test]
fn envmapped_atlas_window_clear_away_from_centroid_stays_see_through() {
    use crate::vehicle_materials::{ALPHA_MASK, slot_is_clear_window, slot_is_see_through};
    use crate::vehicles::is_reflective_body;
    use glam::Vec2;
    use omsi_geometry::MeshData;

    let mesh = MeshData {
        positions: vec![],
        normals: vec![],
        uvs: vec![
            Vec2::new(0.1, 0.1),
            Vec2::new(0.1, 0.2),
            Vec2::new(0.2, 0.1),
        ],
        ranges: vec![(0, 3, 0)],
        indices: vec![0, 1, 2],
        ..Default::default()
    };
    let mut atlas = vec![255u8; ALPHA_MASK * ALPHA_MASK];
    for (x, y) in [(25, 25), (25, 51), (51, 25), (25, 38), (38, 25), (38, 38)] {
        atlas[y * ALPHA_MASK + x] = 0;
    }
    atlas[34 * ALPHA_MASK + 34] = 40;

    assert!(slot_is_see_through(&mesh, 0, &atlas));
    assert!(slot_is_clear_window(&mesh, 0, &atlas));
    assert!(!is_reflective_body(true, false, false, true, true, true));
}

/// The PBR factors (openOMSI) reach the renderer's material: the last of each command of a
/// slot, the base colour from sRGB to linear; a slot without them has none (as before).
#[test]
fn pbr_factors_of_a_slot() {
    let plain = MaterialDef::default();
    assert!(!material_extra(&[&plain], None, None, [0.0; 4]).pbr.any());
    let a = MaterialDef {
        base_color: Some([1.0, 0.5, 0.0]),
        metallic: Some(1.0),
        roughness: Some(0.5),
        ..Default::default()
    };
    let b = MaterialDef {
        roughness: Some(0.1),
        ..Default::default()
    };
    let p = material_extra(&[&a, &b], None, None, [0.0; 4]).pbr;
    assert_eq!(p.metallic, Some(1.0));
    assert_eq!(p.roughness, Some(0.1));
    assert_eq!(p.normal_strength, None);
    let c = p.base_color.unwrap();
    assert_eq!(c[0], 1.0);
    assert!((c[1] - 0.214).abs() < 0.001, "{c:?}");
    assert_eq!(c[2], 0.0);
}

/// `[matl_emissive]` (openOMSI) reaches the renderer's material: none without it; the colour
/// linear, the temperature's colour where one is given, the luminance in radiance units, the
/// texture in the light map's slot unless that holds a light map, driven only without one.
#[test]
fn emission_of_a_slot() {
    assert_eq!(
        material_extra(&[&MaterialDef::default()], None, None, [0.0; 4]).emission,
        None
    );
    let lamp = MaterialDef {
        emission: Some(omsi_model::Emission {
            color: [1.0, 0.5, 0.0],
            strength: 8.0,
            variable: Some("lights_main".into()),
            texture: Some("lamp_e.png".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let e = material_extra(&[&lamp], None, None, [0.0; 4])
        .emission
        .unwrap();
    assert_eq!(e.scale, 8.0);
    assert!(!e.physical && e.textured && e.dimmed && !e.tinted);
    assert!((e.color[1] - 0.214).abs() < 0.001);
    assert_eq!(glow_mask(&[&lamp]), Some("lamp_e.png"));
    let bulb = MaterialDef {
        emission: Some(omsi_model::Emission {
            kelvin: Some(3200.0),
            filament: true,
            nits: Some(2.0e7),
            ..Default::default()
        }),
        ..Default::default()
    };
    let e = material_extra(&[&bulb], None, None, [0.0; 4])
        .emission
        .unwrap();
    assert!(e.physical && e.tinted && e.dimmed && !e.textured);
    assert_eq!(e.scale, 2000.0);
    assert!(e.color[0] > e.color[2]);
    let lit = MaterialDef {
        lightmaps: vec![("l.bmp".into(), "lights".into())],
        lightmap: Some(("l.bmp".into(), "lights".into())),
        ..lamp.clone()
    };
    let e = material_extra(&[&lit], None, None, [0.0; 4])
        .emission
        .unwrap();
    assert!(!e.textured && !e.dimmed);
    assert_eq!(glow_mask(&[&lit]), None);
}

/// The road wheels, and the hubs that hang on them, take no road dirt (#5193).
#[test]
fn a_part_that_rolls_with_a_wheel_is_known() {
    let mesh = |ident: &str, parent: Option<&str>, variable: &str| MeshDef {
        mesh_ident: Some(ident.into()),
        anim_parent: parent.map(Into::into),
        animations: vec![omsi_model::Animation {
            variable: variable.into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let meshes = [
        mesh("tyre", None, "Wheel_Rotation_0_L"),
        mesh("hub", Some("Tyre "), ""),
        mesh("body", None, "Axle_Suspension_0_L"),
        mesh("a", Some("b"), ""),
        mesh("b", Some("a"), ""),
    ];
    let rolls: Vec<bool> = meshes
        .iter()
        .map(|m| crate::vehicles::turns_with_a_wheel(&meshes, m))
        .collect();
    assert_eq!(rolls, [true, true, false, false, false]);
}
