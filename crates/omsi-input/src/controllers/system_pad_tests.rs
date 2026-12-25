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

fn press(c: &mut Controllers, button: gilrs::Button, down: bool) -> Vec<(String, bool)> {
    let name = c.devices.connected()[0].name.clone();
    let event = (name, None, button, None, down);
    c.devices.pad_buttons.push(event);
    c.preset_buttons();
    std::mem::take(&mut c.actions)
}

#[test]
fn the_horn_stops_when_a_menu_opens() {
    let mut c = xbox(0.0, 0.0, Vec::new());
    c.poll();
    let horn = |down| vec![("horn".to_string(), down)];
    assert_eq!(press(&mut c, gilrs::Button::LeftThumb, true), horn(true));
    c.pad_taken = crate::pad_now::REPORT;
    assert!(press(&mut c, gilrs::Button::South, true).is_empty());
    c.set_editing(true);
    c.poll();
    assert_eq!(std::mem::take(&mut c.actions), horn(false));
    assert!(press(&mut c, gilrs::Button::LeftThumb, false).is_empty());
}

#[test]
fn a_tap_pauses_and_holding_opens_the_quick_menu() {
    use gilrs::Button::Select;
    let mut c = xbox(0.0, 0.0, Vec::new());
    c.poll();
    assert!(press(&mut c, Select, true).is_empty());
    let pause = |down| ("sim_pause".to_string(), down);
    assert_eq!(press(&mut c, Select, false), [pause(true), pause(false)]);
    press(&mut c, Select, true);
    std::thread::sleep(std::time::Duration::from_millis(650));
    c.preset_buttons();
    let opened = std::mem::take(&mut c.actions);
    assert_eq!(opened.first(), Some(&("open_menue".to_string(), true)));
    assert!(press(&mut c, Select, false).is_empty());
}

#[test]
fn the_quick_menu_has_its_buttons_and_the_bus_the_others() {
    use gilrs::Button::{DPadLeft, RightTrigger};
    let mut c = xbox(0.0, 0.0, Vec::new());
    c.poll();
    c.pad_taken = crate::pad_now::QUICK_MENU;
    assert!(press(&mut c, DPadLeft, true).is_empty());
    assert_eq!(
        press(&mut c, RightTrigger, true),
        [("gear_up".to_string(), true)]
    );
    let name = c.devices.connected()[0].name.clone();
    for (n, button) in [(3, DPadLeft), (4, RightTrigger)] {
        let event = (name.clone(), None, button, Some(n), true);
        c.devices.pad_buttons.push(event);
    }
    assert!(c.taken(&name, None, 3) && !c.taken(&name, None, 4));
    c.pad_taken = &[];
    assert!(!c.taken(&name, None, 3));
}
