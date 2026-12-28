use super::*;
use crate::timetable_run::tests::script_test_vehicle;

const VARS: &str = "door_all\ndoor_open_supervisor\ndoor_nopress_state\ndoorTarget_01\ndoorTarget_23\ndoor_0\ndoor_1\ndoor_2\ndoor_3\nDoorOpen_Unlocked\nCG_active\nPAX_Entry0_Req\nPAX_Exit2_Req\nPAX_Entry0_Open\nPAX_Exit2_Open\ncalls\nreleased\nAI_Scheduled_AtStation\n";
const KEYS: &str = "
{trigger:synthetic_interlock}
    1 (S.L.DoorOpen_Unlocked) (S.L.door_open_supervisor)
    0 (S.L.door_nopress_state)
{end}
{trigger:door_all}
    (L.L.calls) 1 + (S.L.calls)
    (L.L.DoorOpen_Unlocked)
    {if}
        (L.L.doorTarget_01) ! (S.L.doorTarget_01) (S.L.doorTarget_23)
    {endif}
{end}
{trigger:door_all_off}
    (L.L.released) 1 + (S.L.released)
{end}
";
const FRAME: &str = "
{frame}
    (L.L.doorTarget_01) (L.L.door_0) >
    {if}
        (L.L.door_0) 0.05 + 1 min
    {else}
        (L.L.door_0) 0.05 - 0 max
    {endif}
    (S.L.door_0) (S.L.door_1) (S.L.door_2) (S.L.door_3)
    0.8 > (S.L.PAX_Entry0_Open) (S.L.PAX_Exit2_Open)
{end}
";

fn bus(frame: &str) -> VehicleInstance {
    let mut v = script_test_vehicle(&format!("{KEYS}{frame}"), VARS, "");
    v.trigger("synthetic_interlock");
    v
}

fn service() -> BusService {
    let mut s = BusService::new(vec![
        Stop::from_tuple((0, 10.0, 0.0, 100.0, 1, 0.0)),
        Stop::from_tuple((0, 80.0, 0.0, 150.0, 2, 0.0)),
    ]);
    s.set_phase(Phase::Boarding);
    s.leave_at = 100.0;
    s.boarding = 5.0;
    s
}

fn steps(s: &mut BusService, v: &mut VehicleInstance, n: usize, request: &str) {
    let net = service_network();
    let mut st = AiState::new(0, 0.0, 1, &LAWS);
    st.speed = 0.0;
    for _ in 0..n {
        if !request.is_empty() {
            v.set_var(request, 1.0);
        }
        s.step(
            &mut st,
            v,
            &service_context(&net, 90.0, 0.1),
            &mut Berths::default(),
        );
        v.update_ai(
            0.1,
            &crate::vehicle::AiFrame {
                at_station: s.at_station() as i32,
                ..Default::default()
            },
        );
    }
}

#[test]
fn a_manual_bus_serves_requests_through_its_own_switch() {
    for request in ["PAX_Entry0_Req", "PAX_Exit2_Req"] {
        let mut v = bus(FRAME);
        let mut s = service();
        steps(&mut s, &mut v, 45, request);
        assert_eq!(v.var("calls"), Some(1.0));
        assert_eq!(v.var("released"), Some(1.0));
        assert_eq!(v.pax_open("Entry", 0), Some(1.0));
        assert_eq!(v.pax_open("Exit", 2), Some(1.0));
        s.set_phase(Phase::Closing);
        steps(&mut s, &mut v, 16, "");
        assert_eq!(s.phase, Phase::Closing);
        steps(&mut s, &mut v, 8, "");
        assert_eq!(v.var("calls"), Some(2.0));
        assert_eq!(v.var("released"), Some(2.0));
        assert_eq!(v.door_anim(3), Some(0.0));
        assert_eq!(s.phase, Phase::Running);
    }
}

#[test]
fn scheduled_scripts_keep_control_even_when_their_doors_take_time() {
    for block in ["frame_ai", "frame"] {
        let frame = format!(
            "{{{block}}}\n (L.L.AI_Scheduled_AtStation) 1 =\n {{if}}\n (L.L.door_0) 0.02 + 1 min (S.L.door_0)\n {{endif}}\n{{end}}\n"
        );
        let mut v = bus(&frame);
        steps(&mut service(), &mut v, 60, "PAX_Entry0_Req");
        assert_eq!(v.var("calls"), Some(0.0));
        assert_eq!(v.door_anim(0), Some(1.0));
    }
}

#[test]
fn a_locked_door_waits_and_a_quiet_stop_needs_no_button() {
    let mut v = bus(FRAME);
    let mut s = service();
    steps(&mut s, &mut v, 30, "");
    v.set_var("DoorOpen_Unlocked", 0.0);
    steps(&mut s, &mut v, 10, "PAX_Exit2_Req");
    assert_eq!(v.var("calls"), Some(0.0));
    v.trigger("synthetic_interlock");
    steps(&mut s, &mut v, 1, "");
    assert_eq!(v.var("calls"), Some(1.0));
    assert_eq!(v.pax_open("Exit", 2), Some(0.0));
    steps(&mut s, &mut v, 25, "");
    assert_eq!(v.pax_open("Exit", 2), Some(1.0));
}

#[test]
fn another_stop_gets_its_own_press_but_an_active_release_does_not() {
    let mut v = bus(FRAME);
    let mut s = service();
    steps(&mut s, &mut v, 40, "PAX_Entry0_Req");
    s.set_phase(Phase::Closing);
    steps(&mut s, &mut v, 24, "");
    s.set_phase(Phase::Boarding);
    steps(&mut s, &mut v, 40, "PAX_Exit2_Req");
    assert_eq!(v.var("calls"), Some(3.0));
    let mut v = bus(FRAME);
    v.set_var("CG_active", 1.0);
    steps(&mut service(), &mut v, 50, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(0.0));
}

#[test]
fn a_driver_taking_the_bus_keeps_the_switch_and_the_animated_leaves() {
    let mut v = bus(FRAME);
    let mut s = service();
    steps(&mut s, &mut v, 40, "PAX_Entry0_Req");
    drop(s);
    v.update(0.1);
    assert_eq!(v.door_anim(0), Some(1.0));
    assert!(v.trigger("door_all"));
    assert!(v.trigger("door_all_off"));
    for _ in 0..22 {
        v.update(0.1);
    }
    assert_eq!(v.door_anim(0), Some(0.0));
    assert_eq!(v.var("calls"), Some(2.0));
}

#[test]
fn no_service_no_switch_and_no_press_on_the_wrong_side() {
    let mut v = bus(FRAME);
    for _ in 0..20 {
        v.set_var("PAX_Entry0_Req", 1.0);
        v.update_ai(0.1, &Default::default());
    }
    let mut s = service();
    s.stops.front_mut().unwrap().side = 1.0;
    steps(&mut s, &mut v, 30, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(0.0));
}

#[test]
fn the_rear_leaves_must_also_finish_closing() {
    let mut v = script_test_vehicle(&format!("{KEYS}{FRAME}"), &format!("{VARS}door_7\n"), "");
    v.trigger("synthetic_interlock");
    let mut s = service();
    steps(&mut s, &mut v, 40, "PAX_Entry0_Req");
    v.set_var("door_7", 0.4);
    s.set_phase(Phase::Closing);
    steps(&mut s, &mut v, 45, "");
    assert_eq!(s.phase, Phase::Closing);
    assert_eq!(v.var("calls"), Some(2.0));
    v.set_var("door_7", 0.0);
    steps(&mut s, &mut v, 1, "");
    assert_eq!(s.phase, Phase::Running);
}

#[test]
fn the_starter_leaves_pressure_to_the_script_and_releases_once() {
    use crate::ai_traffic::bus_service::manual_doors::Starter;
    let script = format!(
        "{KEYS}{FRAME}
{{init}}
    300000 (S.L.bremse_p_Tank04)
{{end}}
{{trigger:kw_m_engine_startbutton}}
    (L.L.starts) 1 + (S.L.starts)
{{end}}
{{trigger:kw_m_engine_startbutton_off}}
    (L.L.stops) 1 + (S.L.stops)
{{end}}
"
    );
    let vars = format!("{VARS}bremse_p_Tank04\nelec_busbar_main\nstarts\nstops\nengine_on\n");
    for reason in ["running", "timeout", "takeover", "moving"] {
        let mut v = script_test_vehicle(&script, &vars, "");
        v.set_var("bremse_p_Tank04", 300000.0);
        let mut starter = Starter::for_spawn(&v);
        assert_eq!(v.var("bremse_p_Tank04"), Some(300000.0));
        v.set_var("bremse_p_Tank04", 450000.0);
        v.set_var("elec_busbar_main", 1.0);
        starter.step(&mut v, false, 0.1);
        assert_eq!(v.var("starts"), Some(0.0));
        starter.step(&mut v, true, 0.1);
        assert_eq!(v.var("stops"), Some(0.0));
        match reason {
            "running" => {
                v.set_var("engine_on", 1.0);
                starter.step(&mut v, true, 0.1);
            }
            "timeout" => starter.step(&mut v, true, 2.5),
            "takeover" => starter.release(&mut v),
            _ => starter.step(&mut v, false, 0.1),
        }
        assert_eq!(v.var("stops"), Some(1.0));
        starter.step(&mut v, true, 0.1);
        assert_eq!(v.var("starts"), Some(1.0));
        assert_eq!(v.var("bremse_p_Tank04"), Some(450000.0));
    }
}

#[test]
fn taking_a_service_off_the_road_releases_its_starter_and_cars_get_no_driver() {
    use crate::ai_traffic::{
        BusSetup, Removal,
        service_tests::{Fixture, road},
    };
    let script = format!(
        "{KEYS}{FRAME}
{{init}}
    300000 (S.L.bremse_p_Tank04)
{{end}}
{{trigger:kw_m_engine_startbutton}}
    1 (S.L.held)
{{end}}
{{trigger:kw_m_engine_startbutton_off}}
    0 (S.L.held)
{{end}}
"
    );
    let vars = format!("{VARS}bremse_p_Tank04\nelec_busbar_main\nheld\n");
    let fixture = Fixture::new();
    for scheduled in [false, true] {
        let mut traffic = road(&fixture);
        let v = script_test_vehicle(&script, &vars, "");
        let setup = scheduled.then(|| BusSetup {
            route: vec![0],
            stops: service().stops.into(),
            number: None,
            hof: None,
            timetable: AiTimetable {
                line: String::new(),
                terminus: String::new(),
                stops: vec![],
            },
        });
        traffic.place_car(
            v,
            LaneKind::Street,
            0,
            10.0,
            fixture.ty.clone(),
            42,
            None,
            Some(1),
            Some(0.0),
            setup,
        );
        let car = &mut traffic.cars[0];
        if scheduled {
            car.vehicle.set_var("elec_busbar_main", 1.0);
            car.bus
                .as_mut()
                .unwrap()
                .starter
                .step(&mut car.vehicle, true, 0.1);
            assert_eq!(car.vehicle.var("held"), Some(1.0));
        } else {
            assert!(car.bus.is_none());
            assert_ne!(car.vehicle.var("bremse_p_Tank04"), Some(850000.0));
        }
        car.prepare_for_player();
        assert_eq!(car.vehicle.var("held"), Some(0.0));
        let car = traffic.take_off(0, Removal::TakenOver);
        assert_eq!(car.vehicle.var("held"), Some(0.0));
        assert_eq!(car.vehicle.var("calls"), Some(0.0));
    }
}

#[test]
fn no_air_or_supervisor_permission_defers_the_press_until_recovery() {
    let mut v = bus(FRAME);
    let mut s = service();
    v.set_var("door_nopress_state", 1.0);
    steps(&mut s, &mut v, 25, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(0.0));
    v.set_var("door_open_supervisor", 0.0);
    v.set_var("door_nopress_state", 0.0);
    steps(&mut s, &mut v, 10, "");
    assert_eq!(v.var("calls"), Some(0.0));
    v.set_var("door_open_supervisor", 1.0);
    steps(&mut s, &mut v, 25, "");
    assert_eq!(v.var("calls"), Some(1.0));
    assert_eq!(v.pax_open("Entry", 0), Some(1.0));
}

#[test]
fn a_declared_but_unwritten_interlock_is_not_a_manual_driver_interface() {
    let keys = KEYS.replace("(S.L.door_open_supervisor)", "");
    let mut v = script_test_vehicle(&format!("{keys}{FRAME}"), VARS, "");
    v.set_var("DoorOpen_Unlocked", 1.0);
    v.set_var("door_open_supervisor", 1.0);
    steps(&mut service(), &mut v, 45, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(0.0));
}

#[test]
fn a_previous_drivers_open_leaves_block_departure_without_a_second_press() {
    let mut v = bus(FRAME);
    let mut s = service();
    v.trigger("door_all");
    v.trigger("door_all_off");
    steps(&mut s, &mut v, 30, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(1.0));
    s.set_phase(Phase::Closing);
    steps(&mut s, &mut v, 40, "");
    assert_eq!(s.phase, Phase::Closing);
    assert_eq!(v.var("calls"), Some(1.0));
    v.trigger("door_all");
    v.trigger("door_all_off");
    steps(&mut s, &mut v, 25, "");
    assert_eq!(s.phase, Phase::Running);
}

#[test]
fn a_running_electric_drive_and_a_native_engine_reader_keep_control() {
    use crate::ai_traffic::bus_service::manual_doors::Starter;
    for native in [true, false] {
        let read = if native { "(L.L.AI_Engine)" } else { "0" };
        let script = format!(
            "{KEYS}{FRAME}
{{init}}
    {read} (S.L.bremse_p_Tank04)
{{end}}
{{trigger:kw_m_engine_startbutton}}
    1 (S.L.held)
{{end}}
{{trigger:kw_m_engine_startbutton_off}}
    0 (S.L.held)
{{end}}
"
        );
        let vars =
            format!("{VARS}AI_Engine\nbremse_p_Tank04\nelec_busbar_main\nheld\ne_motor_on\n");
        let mut v = script_test_vehicle(&script, &vars, "");
        v.set_var("elec_busbar_main", 1.0);
        v.set_var("e_motor_on", if native { 0.0 } else { 1.0 });
        let mut starter = Starter::for_spawn(&v);
        starter.step(&mut v, true, 0.1);
        assert_eq!(v.var("held"), Some(0.0));
        assert!(matches!(starter, Starter::Off));
    }
}

#[test]
fn an_ajar_unpressurised_leaf_can_reseat_before_the_first_press() {
    let mut v = bus(FRAME);
    let mut s = service();
    v.set_var("door_nopress_state", 1.0);
    v.set_var("door_0", 1.0);
    steps(&mut s, &mut v, 12, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(0.0));
    v.set_var("door_nopress_state", 0.0);
    steps(&mut s, &mut v, 4, "");
    assert!(v.door_anim(0).unwrap() > 0.0);
    assert_eq!(v.var("calls"), Some(0.0));
    steps(&mut s, &mut v, 32, "");
    assert_eq!(v.var("calls"), Some(1.0));
    assert_eq!(v.pax_open("Entry", 0), Some(1.0));
}

#[test]
fn a_delayed_target_takes_priority_even_during_pressure_recovery() {
    let mut v = bus(FRAME);
    let mut s = service();
    v.set_var("door_nopress_state", 1.0);
    steps(&mut s, &mut v, 14, "PAX_Entry0_Req");
    v.set_var("doorTarget_01", 1.0);
    steps(&mut s, &mut v, 2, "");
    v.set_var("door_nopress_state", 0.0);
    steps(&mut s, &mut v, 28, "");
    assert_eq!(v.var("calls"), Some(0.0));
    assert_eq!(v.pax_open("Entry", 0), Some(1.0));
}

#[test]
fn a_jammed_leaf_never_releases_the_bus_or_repeats_the_close() {
    let mut v = bus(FRAME);
    let mut s = service();
    steps(&mut s, &mut v, 35, "PAX_Entry0_Req");
    s.set_phase(Phase::Closing);
    for _ in 0..440 {
        v.set_var("door_3", 0.3);
        steps(&mut s, &mut v, 1, "");
    }
    assert!(!s.door_failure());
    for _ in 0..30 {
        v.set_var("door_3", 0.3);
        steps(&mut s, &mut v, 1, "");
    }
    assert!(s.door_failure());
    assert_eq!(s.phase, Phase::Closing);
    assert_eq!(v.var("calls"), Some(2.0));
}

#[test]
fn an_unanswered_open_command_expires_without_a_second_press() {
    let keys = KEYS.replace("(L.L.DoorOpen_Unlocked)", "0");
    let mut v = script_test_vehicle(&format!("{keys}{FRAME}"), VARS, "");
    v.trigger("synthetic_interlock");
    let mut s = service();
    s.leave_at = 90.0;
    steps(&mut s, &mut v, 530, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(1.0));
    assert!(s.door_failure());
    assert_eq!(s.phase, Phase::Closing);
}

#[test]
fn a_late_open_target_is_closed_once_before_departure() {
    let mut v = bus(FRAME);
    let mut s = service();
    steps(&mut s, &mut v, 10, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(1.0));
    v.set_var("doorTarget_01", 0.0);
    v.set_var("doorTarget_23", 0.0);
    s.set_phase(Phase::Closing);
    steps(&mut s, &mut v, 30, "");
    assert_eq!(s.phase, Phase::Closing);
    v.set_var("doorTarget_01", 1.0);
    steps(&mut s, &mut v, 20, "");
    assert_eq!(v.var("calls"), Some(2.0));
    assert_eq!(s.phase, Phase::Running);
}

#[test]
fn an_entry_declaration_alone_is_not_a_passenger_controller() {
    let mut v = bus(&FRAME.replace("(S.L.PAX_Entry0_Open)", ""));
    steps(&mut service(), &mut v, 30, "PAX_Entry0_Req");
    assert_eq!(v.var("calls"), Some(0.0));
}

#[test]
fn resuming_service_after_manual_operation_uses_a_fresh_request() {
    let mut v = bus(FRAME);
    let mut s = service();
    steps(&mut s, &mut v, 40, "PAX_Entry0_Req");
    v.trigger("door_all");
    v.trigger("door_all_off");
    v.set_var("PAX_Entry0_Req", 0.0);
    for _ in 0..22 {
        v.update(0.1);
    }
    s.restart(service().stops.into(), false);
    assert!(!s.door_failure());
    s.set_phase(Phase::Boarding);
    s.leave_at = 100.0;
    steps(&mut s, &mut v, 30, "");
    assert_eq!(v.var("calls"), Some(2.0));
    steps(&mut s, &mut v, 30, "PAX_Exit2_Req");
    assert_eq!(v.pax_open("Exit", 2), Some(1.0));
    assert_eq!(v.var("calls"), Some(3.0));
}
