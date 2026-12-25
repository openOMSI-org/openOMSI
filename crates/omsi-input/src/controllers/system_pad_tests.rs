use super::hot_reload_tests::no_hardware;
use super::*;

fn xbox(left: f32, right: f32, cfg: Vec<DeviceCfg>) -> Controllers {
    let mut devices = no_hardware();
    devices.system = crate::mac_game_controller::GcPads::snapshot(|pad| unsafe {
        pad.leftTrigger().setValue(left);
        pad.rightTrigger().setValue(right);
    });
    Controllers::with_devices(devices, cfg)
}

#[test]
fn the_right_trigger_is_the_throttle() {
    let out = xbox(0.0, 1.0, Vec::new()).poll();
    assert_eq!((out.throttle, out.brake), (Some(1.0), Some(0.0)));
}

#[test]
fn a_saved_mapping_of_the_triggers_stays_as_it_is() {
    let mut saved = DeviceCfg {
        name: "Xbox Controller".into(),
        second: "0".into(),
        ..Default::default()
    };
    saved.axes[4] = Some((Func::Throttle, false));
    saved.axes[5] = Some((Func::Brake, false));
    let out = xbox(1.0, 0.0, vec![saved]).poll();
    assert_eq!((out.throttle, out.brake), (Some(1.0), Some(0.0)));
}

#[test]
fn the_pedals_are_let_go_in_the_background() {
    let mut c = xbox(0.4, 1.0, Vec::new());
    c.devices.system.let_go();
    let out = c.poll();
    assert_eq!((out.throttle, out.brake), (Some(0.0), Some(0.0)));
}
