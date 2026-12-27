#[test]
fn the_shoulder_buttons_move_an_automatics_selector() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:automatic_R}\n0 (S.L.antrieb_getr_gangvorwahl)\n{end}\n\
         {trigger:automatic_N}\n1 (S.L.antrieb_getr_gangvorwahl)\n{end}\n\
         {trigger:automatic_D}\n4 (S.L.antrieb_getr_gangvorwahl)\n{end}\n",
        "antrieb_getr_gangvorwahl\n",
        "",
    );
    app.player = Some(crate::spawn::test_player(vehicle, vec![]));
    let mut shift = |up| {
        assert!(app.shift_gear(up));
        let p = app.player.as_ref().unwrap();
        p.vehicle.var("antrieb_getr_gangvorwahl").unwrap()
    };
    let went = [false, true, true, true, false].map(&mut shift);
    assert_eq!(went, [0.0, 1.0, 4.0, 4.0, 1.0]);
    assert_eq!(super::selector_place(None, Some("D")), 2);
}

#[test]
fn the_gear_shown_is_the_one_the_bus_took() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:automatic_D}\n(L.L.Brake) 0.05 >\n{if}\n2 (S.L.antrieb_getr_gangvorwahl)\n{endif}\n{end}\n",
        "antrieb_getr_gangvorwahl\nBrake\n",
        "",
    );
    app.player = Some(crate::spawn::test_player(vehicle, vec![]));
    for (brake, shown) in [(0.0, "N"), (0.5, "D")] {
        let v = &mut app.player.as_mut().unwrap().vehicle;
        v.set_var("antrieb_getr_gangvorwahl", 1.0);
        v.set_var("Brake", brake);
        app.service_msg = None;
        assert!(app.shift_gear(true));
        app.gear_answer(0.05);
        assert!(
            app.service_msg.is_none(),
            "not before the script had its step"
        );
        app.gear_answer(0.06);
        assert_eq!(app.input.touch.gear, Some(shown));
        assert!(app.service_msg.take().unwrap().0.contains(shown));
        app.gear_answer(1.0);
        assert!(app.service_msg.is_none(), "told once");
    }
}
