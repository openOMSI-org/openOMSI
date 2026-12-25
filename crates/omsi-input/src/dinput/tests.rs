use super::*;

const GUID: &str = "11111111-2222-3333-4444-555555555555";

#[test]
fn only_the_g923_has_its_force_flipped() {
    assert!(force_flipped_for(Some((0x046D, 0xC266)))); // G923 PlayStation/PC
    assert!(force_flipped_for(Some((0x046D, 0xC26E)))); // G923 Xbox
    assert!(!force_flipped_for(Some((0x046D, 0xC24F)))); // G29
    assert!(!force_flipped_for(Some((0x044F, 0xB66E)))); // Thrustmaster T300
    assert!(!force_flipped_for(Some(VJOY_HARDWARE_ID)));
    assert!(!force_flipped_for(None));
}

#[test]
fn failed_opens_back_off_to_half_a_minute() {
    let secs: Vec<u64> = (0..8).map(|t| retry_delay(t).as_secs()).collect();
    assert_eq!(secs, [1, 2, 4, 8, 16, 30, 30, 30]);
}

#[test]
fn disappearing_device_releases_buttons_and_hats() {
    let mut state = RawState::default();
    state.buttons[7] = 0x80;
    state.pov[1] = 9000;
    let events = state_release_events("wheel", GUID, &state);
    assert!(events.contains(&("wheel".to_string(), GUID.to_string(), 7, false)));
    assert!(events.contains(&(
        "wheel".to_string(),
        GUID.to_string(),
        crate::controllers::HAT_BUTTONS + 5,
        false
    )));
    assert_eq!(events.len(), 2);
}

#[test]
fn poll_failure_never_reads_stale_state_and_retries_after_acquire() {
    let calls = RefCell::new(Vec::new());
    let mut attempt = 0;
    let result = read_with_recovery(
        || {
            calls.borrow_mut().push("poll");
            attempt += 1;
            if attempt == 1 {
                return Err("poll lost");
            }
            calls.borrow_mut().push("state");
            Ok(42)
        },
        || {
            calls.borrow_mut().push("acquire");
            true
        },
    );
    assert_eq!(result, Ok(42));
    assert_eq!(*calls.borrow(), ["poll", "acquire", "poll", "state"]);
}

#[test]
fn state_failure_and_poll_failure_share_bounded_recovery() {
    for stage in ["poll", "state"] {
        let mut reads = 0;
        let mut acquires = 0;
        let result: Result<(), _> = read_with_recovery(
            || {
                reads += 1;
                Err(stage)
            },
            || {
                acquires += 1;
                true
            },
        );
        assert_eq!(result, Err(stage));
        assert_eq!((reads, acquires), (2, 1));
    }
    let mut reads = 0;
    let result: Result<(), _> = read_with_recovery(
        || {
            reads += 1;
            Err("lost")
        },
        || false,
    );
    assert_eq!(result, Err("lost"));
    assert_eq!(reads, 1);
}

#[test]
fn hotplug_targets_exact_device_path_even_with_the_same_product() {
    let removed = vec!["hid#vid_046d&pid_c29b#first".to_string()];
    assert!(removed_path(Some("HID#VID_046D&PID_C29B#FIRST"), &removed));
    assert!(!removed_path(
        Some("hid#vid_046d&pid_c29b#second"),
        &removed
    ));
    assert!(!removed_path(Some("hid#keyboard"), &removed));
    assert!(!removed_path(None, &removed));
}

#[test]
fn invalid_state_releases_shared_wheel_shifter_and_cannot_drive() {
    let mut state = RawState::default();
    state.axes[0] = RANGE;
    state.axes[1] = RANGE;
    state.buttons[0] = 0x80; // wheel rim
    state.buttons[8] = 0x80; // G27-style shifter in the same device
    state.buttons[127] = 0x80;
    state.pov[3] = 18000;
    let mut valid = true;
    let mut events = Vec::new();
    assert_eq!(
        state_axes(&state, valid, &[true; 8], &[(-RANGE, RANGE); 8])[0],
        (0, 1.0)
    );
    invalidate_state("G27", GUID, &mut state, &mut valid, &mut events);
    assert!(!valid);
    assert!(state_axes(&state, valid, &[true; 8], &[(-RANGE, RANGE); 8]).is_empty());
    assert_eq!(events.len(), 4);
    for button in [0, 8, 127] {
        assert!(events.contains(&("G27".into(), GUID.to_string(), button, false)));
    }
    invalidate_state("G27", GUID, &mut state, &mut valid, &mut events);
    assert_eq!(events.len(), 4); // no repeated releases
    // The first valid reconnect sample compares against an empty snapshot.
    assert_eq!(state.buttons[8], 0);
}

#[test]
fn simultaneous_gate_change_releases_before_pressing_in_both_directions() {
    for (old, new) in [(1, 2), (2, 1)] {
        let mut events = vec![
            ("wheel".into(), GUID.to_string(), new, true),
            ("wheel".into(), GUID.to_string(), old, false),
        ];
        order_button_events(&mut events);
        assert_eq!(
            events,
            [
                ("wheel".into(), GUID.to_string(), old, false),
                ("wheel".into(), GUID.to_string(), new, true)
            ]
        );
    }
}

#[test]
fn button_offsets_follow_instances_not_enumeration_order() {
    let objects = [7, 1, 7].map(|n| InputObject {
        guid: GUID_Button,
        ty: DIDFT_BUTTON | (n << 8),
        flags: 0,
    });
    let (format, _, _) = format_objects(&objects);
    assert_eq!(format.iter().map(|o| o.dwOfs).collect::<Vec<_>>(), [55, 49]);
}

/// The window that hears of devices plugged in or out opens (it is a thread's own).
#[test]
fn notification_window_opens() {
    let w =
        std::thread::spawn(|| notification_window().map(|w| unsafe { DestroyWindow(w).is_ok() }))
            .join()
            .unwrap();
    assert_eq!(w, Some(true));
}

#[test]
fn controller_device_filter_accepts_controllers_and_rejects_mice_keyboards_and_vendor_devices() {
    assert!(is_controller_device(DI8DEVTYPE_JOYSTICK, 0, 0));
    assert!(is_controller_device(DI8DEVTYPE_GAMEPAD, 0, 0));
    assert!(is_controller_device(DI8DEVTYPE_DRIVING, 0, 0));
    assert!(is_controller_device(DI8DEVTYPE_FLIGHT, 0, 0));
    assert!(is_controller_device(DI8DEVTYPE_DEVICECTRL, 0, 0));

    assert!(!is_controller_device(DI8DEVTYPE_KEYBOARD, 0, 0));
    assert!(!is_controller_device(DI8DEVTYPE_MOUSE, 0, 0));
    assert!(!is_controller_device(DI8DEVTYPE_SCREENPOINTER, 0, 0));

    // Generic devices (DI8DEVTYPE_DEVICE) with game usages (Arduino button boxes):
    assert!(is_controller_device(DI8DEVTYPE_DEVICE, 0x01, 0x04)); // Joystick
    assert!(is_controller_device(DI8DEVTYPE_DEVICE, 0x01, 0x05)); // Gamepad
    assert!(is_controller_device(DI8DEVTYPE_DEVICE, 0x01, 0x08)); // Multi-axis
    assert!(is_controller_device(DI8DEVTYPE_DEVICE, 0x02, 0x01)); // Simulation controls

    // Generic devices with consumer/vendor/power/undefined usages (Razer, Logitech mice/keyboards macro collections):
    assert!(!is_controller_device(DI8DEVTYPE_DEVICE, 0x0C, 0x01)); // Consumer / media keys
    assert!(!is_controller_device(DI8DEVTYPE_DEVICE, 0x01, 0x80)); // System control
    assert!(!is_controller_device(DI8DEVTYPE_DEVICE, 0x01, 0x00)); // Undefined
    assert!(!is_controller_device(DI8DEVTYPE_DEVICE, 0xFF00, 0x01)); // Vendor specific
}

#[test]
fn button_box_without_axes_formats_successfully() {
    let objects: Vec<InputObject> = (0..16)
        .map(|n| InputObject {
            guid: GUID_Button,
            ty: DIDFT_BUTTON | (n << 8),
            flags: 0,
        })
        .collect();
    let (objs, has_axis, ff_axis) = format_objects(&objects);
    assert_eq!(objs.len(), 16);
    assert_eq!(has_axis, [false; 8]);
    assert_eq!(ff_axis, None);
    for (i, obj) in objs.iter().enumerate() {
        assert_eq!(obj.dwOfs, (48 + i) as u32);
    }
}

/// A driver that keeps its own range for an axis is read in it: Fanatec's pedals at 0..RANGE
/// gave half travel at rest (#521).
#[test]
fn an_axis_is_read_in_the_range_the_driver_reports() {
    assert_eq!(axis_value(RANGE, (-RANGE, RANGE)), 1.0);
    assert_eq!(axis_value(-RANGE / 2, (-RANGE, RANGE)), -0.5);
    assert_eq!(axis_value(0, (0, RANGE)), -1.0);
    assert_eq!(axis_value(RANGE, (0, RANGE)), 1.0);
    // (the middle of 0..65535 is 32767.5)
    assert!(axis_value(32_767, (0, 65_535)).abs() < 1e-4);
    assert_eq!(axis_value(70_000, (0, 65_535)), 1.0);
    assert_eq!(axis_value(RANGE / 2, (0, 0)), 0.5);
}

/// The forces go to X when the driver lists Y first: a MOZA R5 Base marks both as having a
/// motor and lists its axes backwards, and its forces went to the pedals' axis.
#[test]
fn the_force_goes_to_the_lowest_axis_with_a_motor_whatever_the_drivers_order() {
    let axis = |guid, n: u32, motor: bool| InputObject {
        guid,
        ty: DIDFT_ABSAXIS | (n << 8),
        flags: if motor { DIDOI_FFACTUATOR } else { 0 },
    };
    // (the order and the flags the MOZA R5 Base reports)
    let moza = [
        axis(GUID_Slider, 2, false),
        axis(GUID_Slider, 6, false),
        axis(GUID_RzAxis, 5, false),
        axis(GUID_RyAxis, 4, false),
        axis(GUID_RxAxis, 3, false),
        axis(GUID_ZAxis, 7, false),
        axis(GUID_YAxis, 1, true),
        axis(GUID_XAxis, 0, true),
    ];
    let (_, has_axis, ff_axis) = format_objects(&moza);
    assert_eq!(has_axis, [true; 8]);
    assert_eq!(ff_axis, Some(0), "X steers");
    // (a wheel whose only motor is on another axis keeps it)
    let (_, _, ff_axis) = format_objects(&[axis(GUID_XAxis, 0, false), axis(GUID_RzAxis, 5, true)]);
    assert_eq!(ff_axis, Some(5 * 4));
}

#[test]
fn xinput_hid_paths_are_detected_by_ig_marker_only() {
    assert!(is_xinput_hid_path(
        r"\\?\hid#vid_045e&pid_028e&ig_00#7&123456&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
    ));
    assert!(is_xinput_hid_path(
        r"\\?\HID#VID_045E&PID_028E&IG_01#8&ABCDEF&0&0000#"
    ));
    assert!(!is_xinput_hid_path(
        r"\\?\hid#vid_046d&pid_c262#6&123456&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}"
    ));
    assert!(!is_xinput_hid_path(""));
}

/// #3861: on a device's first read a button already down (a latching switch left in) is no
/// press; its release later comes. Later reads tell every change, a reopened device's too.
#[test]
fn a_button_down_at_the_first_read_is_no_press() {
    let (idle, mut down) = (RawState::default(), RawState::default());
    down.buttons[3] = 0x80;
    down.pov[0] = 0;
    assert!(state_change_events("wheel", "g", &idle, &down, true).is_empty());
    assert_eq!(
        state_change_events("wheel", "g", &down, &idle, false),
        [
            ("wheel".to_string(), "g".to_string(), 3, false),
            (
                "wheel".to_string(),
                "g".to_string(),
                crate::controllers::HAT_BUTTONS,
                false
            )
        ]
    );
    assert_eq!(
        state_change_events("wheel", "g", &idle, &down, false),
        [
            ("wheel".to_string(), "g".to_string(), 3, true),
            (
                "wheel".to_string(),
                "g".to_string(),
                crate::controllers::HAT_BUTTONS,
                true
            )
        ]
    );
}

#[test]
fn a_press_shorter_than_a_frame_is_not_lost() {
    let item = |ofs, data, sequence| DIDEVICEOBJECTDATA {
        dwOfs: ofs,
        dwData: data,
        dwSequence: sequence,
        ..Default::default()
    };
    let mut state = RawState::default();
    state.buttons[2] = 0x80;
    let data = [
        item(0, 900, 1),
        item(49, 0x80, 1),
        item(50, 0, 1),
        item(49, 0, 2),
        item(32, 9000, 3),
        item(32, u32::MAX, 4),
    ];
    let events = buffered_events("pad", GUID, &mut state, &data);
    let moved: Vec<_> = events.iter().map(|e| (e.2, e.3)).collect();
    let right = crate::controllers::HAT_BUTTONS + 1;
    assert_eq!(
        moved,
        [
            (2, false),
            (1, true),
            (1, false),
            (right, true),
            (right, false)
        ],
        "in their order, a released gear before the next one"
    );
    assert!(state_change_events("pad", GUID, &state, &RawState::default(), false).is_empty());
}
