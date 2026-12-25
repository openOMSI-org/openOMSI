use super::{door_keys, tests::program};
use crate::VehicleType;

fn vehicle(src: &str, leaves: &[(&str, f32)]) -> VehicleType {
    let vars = "a\nb\nc\nd\ne\nswitch\nbremse_halte_sw\nCG_active\ndoor_0\ndoor_1\ndoorTarget_0\ndoorTarget_1\ndoorTarget_01\ndoorTarget_23\ndoorTarget_34\ndoorTarget_45\ndoorTarget_67\npending\nclosing\n";
    let mut ty = VehicleType {
        def: Default::default(),
        model: Default::default(),
        model_dir: Default::default(),
        program: program(src, vars).into(),
        meshes: vec![],
        lod_meshes: vec![],
        paint_schemes: vec![],
        texchanges: vec![],
        wheel_meshes: vec![],
        suspension_axles: vec![],
        missing_packs: vec![],
        mesh_bounds: vec![],
        mesh_boxes: vec![],
    };
    for (i, &(leaf, y)) in leaves.iter().enumerate() {
        ty.model.meshes.push(omsi_model::MeshDef {
            animations: vec![omsi_model::Animation {
                variable: leaf.into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        ty.meshes.push(crate::vehicle::VehicleMesh {
            def_index: i,
            data: omsi_geometry::MeshData {
                positions: vec![glam::Vec3::Y * y],
                ..Default::default()
            },
            file: Default::default(),
            stamp: 0,
            materials: vec![],
            overrides: vec![],
            pivot: glam::Mat4::IDENTITY,
            viewpoint: 0,
            skin: vec![],
            keep_winding: false,
        });
    }
    ty
}

const BRAKE: &str = "{trigger:bus_dooraft}\n(L.L.bremse_halte_sw) ! (S.L.bremse_halte_sw)\n{end}\n";
const FRONT: &str = "{trigger:bus_doorfront0}
(L.L.door_0) ! (L.L.door_1) ! && {if} 1 (S.L.a) (S.L.b) {endif}
{end}
{trigger:bus_doorfront0_off}
0 (S.L.a) (S.L.b)
{end}
{trigger:bus_doorfront1}
1 (S.L.c)
{end}
{trigger:bus_doorfront1_off}
0 (S.L.c)
{end}
";
const FRAME: &str = "{frame}
(M.L.handle)
{end}
{macro:handle}
(L.L.a) {if} 0 (S.L.a) (M.L.left) {endif}
(L.L.b) {if} 0 (S.L.b) (M.L.right) {endif}
1 (L.L.c) && {if} 0 (S.L.c) (M.L.middle) {endif}
(L.L.d) {if} 0 (S.L.d) (M.L.rear) {endif}
(L.L.e) {if} 0 (S.L.e) (M.L.last) {endif}
(L.L.pending) (S.L.doorTarget_23)
{end}
{macro:left}
1 (S.L.doorTarget_0)
{end}
{macro:right}
1 (S.L.doorTarget_1)
{end}
{macro:middle}
(L.L.pending) ! (S.L.pending)
{end}
{macro:rear}
1 (S.L.doorTarget_45)
{end}
{macro:last}
1 (S.L.doorTarget_67)
{end}
";
const MORE: &str = "{trigger:bus_doorfront2}
1 (S.L.d)
{end}
{trigger:bus_doorfront2_off}
0 (S.L.d)
{end}
";
const LEAVES: &[(&str, f32)] = &[
    ("door_0", 5.),
    ("door_1", 4.),
    ("door_2", 1.),
    ("door_3", 0.),
];

#[test]
fn three_indirect_buttons_and_a_stop_brake() {
    let ty = vehicle(
        &format!("{FRONT}{MORE}{BRAKE}{{trigger:CG_active}}\n1 (S.L.CG_active)\n{{end}}\n{FRAME}"),
        LEAVES,
    );
    assert_eq!(
        door_keys(&ty),
        [["bus_doorfront0"], ["bus_doorfront1"], ["bus_doorfront2"]]
    );
}

#[test]
fn four_indirect_buttons_even_with_no_rear_meshes() {
    let ty = vehicle(
        &format!(
            "{FRONT}{MORE}{{trigger:bus_doorfront3}}\n1 (S.L.e)\n{{end}}\n{{trigger:bus_doorfront3_off}}\n0 (S.L.e)\n{{end}}\n{FRAME}"
        ),
        &[],
    );
    assert_eq!(
        door_keys(&ty),
        [
            ["bus_doorfront0"],
            ["bus_doorfront1"],
            ["bus_doorfront2"],
            ["bus_doorfront3"]
        ]
    );
}

#[test]
fn stop_brake_is_not_an_extra_door_and_release_still_works() {
    let ty = vehicle(
        &format!("{BRAKE}{{trigger:CG_active}}\n1 (S.L.CG_active)\n{{end}}\n"),
        &[],
    );
    assert!(door_keys(&ty).is_empty());
    let bus = crate::VehicleInstance::new(ty.into(), crate::VehicleHost::new(Default::default()));
    assert_eq!(bus.door_release_trigger(), Some("CG_active"));
    assert!(bus.ty.program.trigger("bus_dooraft").is_some());
}

#[test]
fn a_real_rear_trigger_stays_available() {
    let ty = vehicle(
        "{trigger:bus_dooraft}\n1 (S.L.bremse_halte_sw) (S.L.doorTarget_23)\n{end}\n",
        LEAVES,
    );
    assert_eq!(door_keys(&ty), [["bus_dooraft"]]);
}

#[test]
fn crossway_combined_name_does_not_span_two_doorways() {
    let ty = vehicle(
        "{trigger:bus_doorfront0}\n1 (S.L.doorTarget_0) (S.L.doorTarget_01)\n{end}\n{trigger:bus_doorfront1}\n1 (S.L.doorTarget_1)\n{end}\n",
        &[("door_0", 4.), ("door_1", -2.)],
    );
    assert_eq!(door_keys(&ty), [["bus_doorfront0"], ["bus_doorfront1"]]);
}

#[test]
fn ambiguous_shared_or_recursive_handlers_preserve_the_pair() {
    for body in [
        "(L.L.switch) {if} 1 (S.L.doorTarget_23) {else} 1 (S.L.doorTarget_45) {endif}",
        "(M.L.middle)",
        "1 (S.L.doorTarget_1)",
        "1 (S.L.doorTarget_01)",
        "(M.L.left)",
    ] {
        let ty = vehicle(
            &format!(
                "{FRONT}{}",
                FRAME.replace("(L.L.pending) ! (S.L.pending)", body)
            ),
            LEAVES,
        );
        assert_eq!(
            door_keys(&ty),
            [["bus_doorfront0", "bus_doorfront1"]],
            "{body}"
        );
    }
}

#[test]
fn open_and_close_are_not_fired_together() {
    let ty = vehicle(
        "{trigger:bus_doorfront0}\n1 (S.L.doorTarget_0)\n{end}\n{trigger:bus_doorfront1}\n0 (S.L.doorTarget_0)\n{end}\n",
        LEAVES,
    );
    assert_eq!(door_keys(&ty), [["bus_doorfront0", "bus_doorfront1"]]);
}

#[test]
fn an_exact_copy_of_the_release_is_not_a_fourth_button() {
    let ty = vehicle(
        "{trigger:bus_dooraft}\n(L.L.CG_active) ! (S.L.CG_active)\n{end}\n{trigger:CG_active}\n(L.L.CG_active) ! (S.L.CG_active)\n{end}\n",
        LEAVES,
    );
    assert!(door_keys(&ty).is_empty());
}

#[test]
fn stock_brake_release_without_a_separate_switch_is_preserved() {
    assert_eq!(door_keys(&vehicle(BRAKE, LEAVES)), [["bus_dooraft"]]);
}

#[test]
fn one_leaf_per_button_does_not_make_two_doors() {
    let single = FRONT
        .replace(" (S.L.b)", "")
        .replace("(L.L.door_1) ! &&", "");
    let frame = FRAME.replace("doorTarget_23", "doorTarget_1");
    assert_eq!(
        door_keys(&vehicle(&format!("{single}{frame}"), LEAVES)),
        [["bus_doorfront0", "bus_doorfront1"]]
    );
}

#[test]
fn a_different_close_trigger_keeps_its_own_key() {
    let ty = vehicle(
        "{trigger:bus_doorfront0}\n1 (S.L.doorTarget_0)\n{end}\n{trigger:bus_doorfront1}\n1 (S.L.closing)\n{end}\n",
        LEAVES,
    );
    assert_eq!(door_keys(&ty), [["bus_doorfront0"], ["bus_doorfront1"]]);
}

#[test]
fn shared_release_that_also_moves_a_leaf_stays_available() {
    let code = "(L.L.CG_active) ! (S.L.CG_active) (S.L.doorTarget_23)";
    let ty = vehicle(
        &format!(
            "{{trigger:bus_dooraft}}\n{code}\n{{end}}\n{{trigger:CG_active}}\n{code}\n{{end}}\n"
        ),
        &[],
    );
    assert_eq!(door_keys(&ty), [["bus_dooraft"]]);
}

#[test]
fn uncertain_button_flags_or_conflicting_writes_keep_the_original_pair() {
    for s in [
        format!("{}{FRAME}", FRONT.replace("0 (S.L.c)", "1 (S.L.c)")),
        format!(
            "{FRONT}{}",
            FRAME.replace("(M.L.middle)", "1 (S.L.doorTarget_45) (M.L.middle)")
        ),
        format!("{FRONT}{}", FRAME.replace("doorTarget_23", "doorTarget_34")),
    ] {
        let ty = vehicle(&s, LEAVES);
        assert_eq!(door_keys(&ty), [["bus_doorfront0", "bus_doorfront1"]]);
    }
}
