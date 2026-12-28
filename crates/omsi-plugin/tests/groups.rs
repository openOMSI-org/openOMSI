//! Every group of the API through Lua, against the fake game: what each function reads and
//! what it asks the game to do.
mod common;

use common::{Game, run};
use omsi_plugin::{
    AiCar, EnteredLight, InfoValue, KeyEvent, LanSessionInfo, Light, TicketAsk, TicketKind,
};

/// Run `body` (Lua) in a plugin's first frame; it reports with `omsi.message`.
fn check(tag: &str, body: &str, g: &mut Game) -> Vec<String> {
    let src = format!(
        "local done = false\nfunction on_frame()\nif done then return end\ndone = true\n{body}\nend"
    );
    run(tag, &src, g, 1);
    std::mem::take(&mut g.messages)
}

#[test]
fn the_bus() {
    let mut g = Game::new();
    let out = check(
        "bus",
        r##"
        local s = omsi.bus.state()
        assert(s.speed == 0 and s.gear == 1 and s.passengers == 3 and s.handbrake == true and s.fuel == 180, "state")
        local vx, vy = omsi.bus.velocity_vector(); assert(vx == 1 and vy == 2)
        local across, along = omsi.bus.acceleration(); assert(along == -1.5)
        assert(select("#", omsi.bus.orientation()) == 3)
        assert(omsi.bus.mass() == 11500 and omsi.bus.odometer() > 1000 and omsi.bus.km_today() == 12.5)
        assert(#omsi.bus.doors() == 2 and omsi.bus.door(1) == false and omsi.bus.doors_open() == false and omsi.bus.door_count() == 2)
        assert(omsi.bus.toggle_door(1))
        assert(omsi.bus.indicator() == "off" and omsi.bus.set_indicator("left") and omsi.bus.indicator() == "left")
        assert(not pcall(omsi.bus.set_indicator, "up"))
        assert(omsi.bus.headlights() == 2 and omsi.bus.interior_light() == 1)
        assert(omsi.bus.set_interior_light(false))
        local running, rpm, elec = omsi.bus.engine(); assert(running == false and elec == true)
        assert(omsi.bus.start_up() == "Starting up" and omsi.bus.engine_running() and omsi.bus.rpm() == 750.5)
        assert(omsi.bus.shift(-1) and omsi.bus.gear() == -1)
        assert(omsi.bus.fuel() == 180 and omsi.bus.dirt() == 0.25)
        local d = omsi.bus.damage(); assert(d.crashes == 1 and d.last_impact_kj == 136 and d.repair_minutes == 30)
        local t, b, c, st = omsi.bus.controls(); assert(t == 0.5 and st == -0.25)
        assert(omsi.bus.steering_angle() == -10)
        assert(omsi.bus.cruise() == nil and not omsi.bus.set_cruise(3) and omsi.bus.set_cruise(50) and omsi.bus.cruise() == 50)
        assert(omsi.bus.set_cruise() and omsi.bus.cruise() == nil)
        local l = omsi.bus.lane(); assert(l.lane == 9 and l.s == 3.5 and l.lane_length == 24 and l.speed_limit == 30 and l.junction == true and l.turn == "right" and l.stop_sign == true and l.traffic_light == false)
        local tr = omsi.bus.track(); assert(tr.lane == 12 and tr.s == 40.5 and tr.lane_length == 120 and tr.forward == true and tr.travelled == 1234.5)
        assert(#omsi.bus.wheels() == 1 and omsi.bus.wheels()[1].radius == 0.5)
        assert(omsi.bus.horn() == false and omsi.bus.sound_horn(true) and omsi.bus.horn() == true)
        assert(omsi.bus.handbrake() == true and omsi.bus.toggle_handbrake())
        assert(omsi.bus.stop_brake() == nil and omsi.bus.kneeling() == nil)
        assert(omsi.bus.action("kw_scheinwerfer_toggle"))
        assert(omsi.bus.trailers() == 0)
        assert(#omsi.bus.destinations() == 2 and omsi.bus.destinations()[2].all_exit)
        local name, i = omsi.bus.destination(); assert(name == "Rathaus" and i == 1)
        assert(omsi.bus.set_destination(2) and not omsi.bus.set_destination(0))
        assert(omsi.bus.set_line("136"))
        assert(omsi.bus.number() == "2711" and omsi.bus.file():find("SD202"))
        local all, seated, standing = omsi.bus.passengers(); assert(all == 3 and seated == 2 and standing == 1)
        assert(omsi.bus.tickets()[1].price == 2.1)
        local tn, tp = omsi.bus.ticket_request(); assert(tn == "Einzelfahrschein")
        local sold, money = omsi.bus.sales(); assert(sold == 4 and money == 8.4)
        assert(omsi.bus.triggers()[1] == "bus_doorfront0")
        assert(omsi.bus.play_sound("ev_horn"))
        local vars = omsi.bus.get_vars({ "Velocity", "nope" }); assert(vars.Velocity == 0 and vars.nope == nil)
        assert(omsi.bus.get_strings().IBIS_terminus_name == "Rathaus")
        assert(omsi.bus.set_vars({ Velocity = 12, nope = 1 }) == 1 and omsi.var("Velocity") == 12)
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
    assert!(g.log.borrow().iter().any(|l| l == "door 1"));
    assert!(g.log.borrow().iter().any(|l| l == "destination 1"));
    assert!(g.log.borrow().iter().any(|l| l == "sound ev_horn"));
}

#[test]
fn duty_and_timetable() {
    let mut g = Game::new();
    let out = check(
        "duty",
        r##"
        assert(omsi.duty.active())
        local d = omsi.duty.get()
        assert(d.line == "136" and d.trip == 1 and d.trips == 4 and d.next_stop.name == "Markt" and d.previous_stop.name == "Zoo" and d.delay == 30)
        assert(omsi.duty.delay() == 30 and not omsi.duty.at_stop())
        local stops = omsi.duty.stops(); assert(#stops == 3 and stops[1].passed and not stops[2].passed and stops[3].x == 900)
        assert(omsi.duty.next_stop().id == 12)
        assert(#omsi.duty.trips() == 1 and omsi.duty.trip_stops(1)[3].name == "Rathaus" and omsi.duty.trip_stops(9) == nil)
        assert(omsi.duty.skip_stop() == "Markt" and omsi.duty.next_stop().name == "Rathaus")
        assert(omsi.duty.skip_to(1) and not omsi.duty.skip_to(10))
        assert(omsi.duty.set_auto_ibis(false) and omsi.duty.type_ibis())
        assert(not omsi.duty.stops()[3].closed and omsi.duty.set_closed_stops({ "Rathaus" }, "via Ring") and omsi.duty.stops()[3].closed)
        assert(not pcall(omsi.duty.set_closed_stops, "Rathaus"))
        local many = {}
        for i = 1, 65 do many[i] = "Stop " .. i end
        local ok, err = pcall(omsi.duty.set_closed_stops, many); assert(not ok and tostring(err):find("at most 64"))
        assert(omsi.duty.set_closed_stops({ "Rathaus" }, "via\nRing" .. string.rep("x", 600)))
        assert(omsi.duty.start("136", "3", 2, 1))
        local ok, why = omsi.duty.start("999", "1"); assert(not ok and why:find("999"))
        local l = omsi.timetable.lines()[1]; assert(l.name == "136" and l.tours[1].today)
        assert(#omsi.timetable.stops("136", "3") == 2 and omsi.timetable.stops("136", "3", 2)[1].trip == 2)
        assert(omsi.timetable.stop_names()[1].id == 11)
        assert(omsi.timetable.buses()[1].delay == 60)
        assert(omsi.duty.finish() and not omsi.duty.active())
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
    assert!(g.log.borrow().iter().any(|l| l == "duty 136/3 1 0"));
    assert!(
        g.log
            .borrow()
            .windows(2)
            .any(|w| w[0] == "auto ibis false" && w[1] == "type ibis")
    );
    assert!(
        g.log
            .borrow()
            .iter()
            .any(|l| l == "closed Rathaus via via Ring")
    );
    // (the way round: one line, clipped to a text's length)
    assert!(
        g.log
            .borrow()
            .iter()
            .any(|l| l.starts_with("closed Rathaus via viaRingxxx")
                && l.chars().count() == "closed Rathaus via ".len() + omsi_plugin::ui::MAX_TEXT)
    );
}

#[test]
fn the_map() {
    let mut g = Game::new();
    let out = check(
        "map",
        r##"
        assert(omsi.map.name() == "Spandau" and omsi.map.info().tile_size == 300)
        assert(omsi.map.tiles()[1].loaded)
        assert(omsi.map.stops()[1].name == "Zoo")
        local x, y, z, h = omsi.map.object(11); assert(h == 90 and omsi.map.object(5) == nil)
        local near = omsi.map.objects_near(0, 0, 50); assert(#near == 2 and near[1].id == 11 and near[2].distance == 10)
        assert(omsi.map.ground(1, 1) == 2.5 and omsi.map.terrain(1, 1) == 2)
        assert(omsi.map.lane(0, 0).speed_limit == 50 and omsi.map.speed_limit() == 50)
        assert(omsi.map.entrypoints()[1].name == "Depot" and omsi.map.entrypoints()[1].index == 1)
        assert(omsi.map.teleport(10, 20, nil, 45) and omsi.position() == 10)
        assert(omsi.map.teleport_to(1) and not omsi.map.teleport_to(2))
        assert(omsi.map.place_on_road(1, 2))
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
}

#[test]
fn traffic_and_people() {
    let mut g = Game::new();
    let out = check(
        "traffic",
        r##"
        local all = omsi.traffic.list(); assert(#all == 2 and all[1].kind == "car" and all[2].line == "137")
        assert(#omsi.traffic.list(100) == 1 and omsi.traffic.list(100)[1].distance == 30)
        assert(omsi.traffic.get(9).kind == "timetable_bus" and omsi.traffic.get(1) == nil)
        assert(omsi.traffic.nearest().id == 7 and omsi.traffic.nearest("timetable_bus").id == 9)
        assert(omsi.traffic.ahead(100).id == 7)
        local b = omsi.traffic.get(7).bounding_box
        assert(math.abs(b.width - 1.8) < 1e-6 and math.abs(b.length - 4.4) < 1e-6 and math.abs(b.cy + 0.6) < 1e-6 and b.heading == 90 and b.default == false)
        local driving, buses = omsi.traffic.counts(); assert(driving == 2 and buses == 1)
        assert(omsi.traffic.density() == 30 and omsi.traffic.set_density(50, 0.5))
        assert(omsi.traffic.remove(7) and not omsi.traffic.remove(7) and omsi.traffic.clear() == 1)
        assert(omsi.traffic.light_ahead() == nil)
        local walking, waiting, riding = omsi.people.counts(); assert(walking == 20 and riding == 3)
        assert(#omsi.people.list() == 2 and #omsi.people.list(10) == 1 and omsi.people.list(10)[1].state == "seated")
        assert(omsi.people.stops()[1].waiting == 5 and omsi.people.waiting(13) == 5 and omsi.people.waiting(1) == 0)
        assert(omsi.people.density() == 1 and omsi.people.set_density(2))
        local others = omsi.others(1000); assert(#others == 0)
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
    assert!(
        g.log
            .borrow()
            .iter()
            .any(|l| l == "density Some(50) Some(0.5)")
    );
}

#[test]
fn time_and_weather() {
    let mut g = Game::new();
    let out = check(
        "world",
        r##"
        assert(omsi.world.time() == 43200 and omsi.world.date().weekday == 4 and omsi.world.date().month == 10)
        assert(omsi.world.play_time() == 10)
        assert(omsi.world.set_time("07:30") and omsi.world.time() == 27000)
        assert(omsi.world.set_time(90000) and omsi.world.time() == 3600)
        assert(not pcall(omsi.world.set_time, "noon"))
        assert(omsi.world.set_date(2027, 1, 2) and omsi.world.date().year == 2027)
        assert(omsi.world.time_speed() == 1 and omsi.world.set_time_speed(100))
        assert(not omsi.world.paused())
        local folder, snow = omsi.world.season(); assert(folder == nil and snow == false)
        assert(omsi.world.sun_altitude() == 35)
        local w = omsi.weather.get(); assert(w.name == "Sunny" and w.precipitation == "none" and w.visibility == 20000)
        assert(omsi.weather.temperature() == 18 and omsi.weather.visibility() == 20000)
        assert(select("#", omsi.weather.wind()) == 2 and omsi.weather.precipitation() == "none")
        assert(omsi.weather.set({ temperature = -5, precipitation = "snow" }))
        assert(omsi.weather.temperature() == -5 and omsi.weather.precipitation() == "snow")
        assert(not pcall(omsi.weather.set, { precipitation = "hail" }))
        assert(omsi.weather.presets()[1].name == "Rain")
        assert(omsi.weather.preset("Weather/Rain.owt") and omsi.weather.get().name == "Weather/Rain.owt")
        assert(omsi.world.pause() and omsi.world.paused())
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
    assert!(g.log.borrow().iter().any(|l| l == "time speed 30"));
}

#[test]
fn camera_input_and_sound() {
    let mut g = Game::new();
    g.held = vec!["ShiftLeft".into()];
    let d = common::dir("media-files");
    let out = {
        let src = r##"
        local done = false
        function on_frame()
          if done then return end
          done = true
          local c = omsi.camera.get(); assert(c.view == "driver" and c.fov == 60 and c.width == 1920)
          assert(omsi.camera.view() == "driver" and select("#", omsi.camera.position()) == 3)
          assert(omsi.camera.set_view("outside") and omsi.camera.view() == "outside")
          assert(omsi.camera.set_free(0, 0, 10, 90, -10) and omsi.camera.view() == "free")
          assert(omsi.camera.set_zoom(2) and omsi.camera.look(10, 5))
          -- a point straight ahead of the camera (yaw 0: north) is in the middle of the screen
          local sx, sy = omsi.camera.project(0, 100, 2); local w, h = omsi.ui.screen()
          assert(math.abs(sx - w / 2) < 0.01 and math.abs(sy - h / 2) < 0.01, sx .. " " .. sy)
          assert(omsi.camera.project(0, -100, 2) == nil)
          assert(omsi.input.key_down("ShiftLeft") and not omsi.input.key_down("KeyA"))
          assert(omsi.input.keys_down()[1] == "ShiftLeft")
          local mx, my, left = omsi.input.mouse(); assert(mx == 200 and left == true)
          assert(omsi.input.controllers()[1].axes[2] == 1)
          assert(omsi.input.bindings()[1].action == "sim_pause" and omsi.input.bindings(true)[1].action == "horn")
          assert(not pcall(omsi.input.hotkey, "Ctrl+", function() end))
          omsi.input.hotkey("Shift+KeyH", function(k) omsi.message("hotkey " .. k) end)
          omsi.input.hotkey("Ctrl+KeyL", function(k) omsi.message("hotkey " .. k) end)
          omsi.on("key", function(key, down, combo) omsi.message("key " .. combo) end)
          local id = omsi.audio.play("ding.wav", { volume = 0.5, on_bus = true })
          assert(id and omsi.audio.playing(id) and omsi.audio.set(id, { volume = 1 }))
          local none, why = omsi.audio.play("../ding.wav"); assert(none == nil and why)
          local none2, why2 = omsi.audio.play("missing.wav"); assert(none2 == nil and why2:find("no file"))
          assert(omsi.audio.stop(id) and not omsi.audio.stop(id))
          assert(omsi.audio.volume() == 0.8)
          omsi.message("ok")
        end
        "##;
        std::fs::create_dir_all(d.join("media")).unwrap();
        std::fs::write(d.join("media/main.lua"), src).unwrap();
        std::fs::write(d.join("media/ding.wav"), b"RIFF").unwrap();
        let mut p = omsi_plugin::Plugins::load(&[d.clone()], &omsi_plugin::HostConfig::default());
        p.frame(&mut g);
        g.key_events = vec![KeyEvent {
            key: "KeyH".into(),
            down: true,
            shift: true,
            ..Default::default()
        }];
        p.frame(&mut g);
        g.held.clear();
        g.key_events = vec![
            KeyEvent {
                key: "KeyL".into(),
                down: true,
                ctrl: true,
                ..Default::default()
            },
            KeyEvent {
                key: "KeyM".into(),
                down: true,
                ..Default::default()
            },
        ];
        p.frame(&mut g);
        g.key_events.clear();
        p.frame(&mut g);
        std::mem::take(&mut g.messages)
    };
    assert_eq!(
        out,
        [
            "ok",
            "hotkey KeyH",
            "key Shift+KeyH",
            "hotkey KeyL",
            "key Ctrl+KeyL",
            "key KeyM"
        ]
    );
    let sounds = g.sounds.borrow();
    assert_eq!(sounds.len(), 1);
    assert!(
        sounds[0].0.ends_with("media/ding.wav") && sounds[0].1.on_bus && sounds[0].1.volume == 0.5
    );
}

#[test]
fn the_game_lan_and_panels() {
    let mut g = Game::new();
    g.info = vec![("version", InfoValue::Text("0.2.22".into()))];
    g.lan_session = Some(LanSessionInfo::new(
        "RP|Host\n",
        "maps/RP/global.cfg",
        "2026-11-29",
        36_000.0,
        "Weather/rain|day.wth",
        "autumn-late",
    ));
    let out = check(
        "game",
        r##"
        assert(omsi.game.version() == "0.2.22" and omsi.game.api() == 1)
        assert(omsi.game.has("weather.set") and omsi.game.has("omsi.bus.state") and not omsi.game.has("nope"))
        assert(type(omsi.game.platform()) == "string")
        assert(omsi.game.settings().units == "metric" and omsi.game.stats().km == 12.5)
        assert(omsi.game.fps() == 60 and not omsi.game.menu_open())
        assert(omsi.game.screenshot():find("png"))
        assert(omsi.game.notify("Hello", "warning") and not pcall(omsi.game.notify, "x", "loud"))
        assert(omsi.game.action("view_set_map"))
        assert(omsi.lan.active())
        local id, name, host = omsi.lan.me(); assert(id == 1 and name == "Host" and host)
        assert(omsi.lan.players()[1].name == "Anna")
        local s = omsi.lan.session()
        assert(s.host == "RP Host" and s.map == "maps/RP/global.cfg" and s.date == "2026-11-29")
        assert(s.time == 36000 and s.weather == "Weather/rain day.wth" and s.season == "autumn-late")
        assert(omsi.lan.send(2, "hello"))
        assert(omsi.lan.send(0, "all"))
        local ok, why = omsi.lan.send(2, string.rep("x", 121)); assert(not ok and why:find("120"))
        assert(not omsi.lan.send(2, "a|b"))
        assert(omsi.lan.chat("hi"))
        assert(omsi.ui.set("p", { children = {
          { type = "text", id = "t", text = "a" },
          { type = "slider", id = "s", value = 3, min = 0, max = 10 },
          { type = "chart", id = "c", values = { 1, 2 } },
        } }))
        assert(omsi.ui.update("p", "t", { text = "b" }) and omsi.ui.update("p", "c", { values = { 3, 4, 5 } }))
        local ok2, why2 = omsi.ui.update("p", "zz", {}); assert(not ok2 and why2:find("zz"))
        assert(omsi.ui.value("p", "s") == 3)
        assert(omsi.ui.show("p", false) and omsi.ui.toggle("p") and omsi.ui.panels()[1] == "p")
        local dx, dy = omsi.ui.moved("p"); assert(dx == 0 and dy == 0)
        assert(not omsi.ui.typing())
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
    assert_eq!(
        g.lan_sent,
        [
            ("game".to_string(), 2, "hello".to_string()),
            ("game".into(), 2, "all".into())
        ]
    );
    assert!(g.log.borrow().iter().any(|l| l == "notify 1 Hello"));
}

#[test]
fn helpers() {
    let mut g = Game::new();
    let out = check(
        "util",
        r##"
        assert(omsi.vec.length(3, 4) == 5 and omsi.vec.distance(0, 0, 3, 4) == 5 and omsi.vec.distance3(0, 0, 0, 1, 2, 2) == 3)
        assert(omsi.vec.heading(1, 0) == 90 and omsi.vec.bearing(0, 0, 0, -1) == 180)
        assert(omsi.vec.angle_diff(350, 10) == 20 and omsi.vec.angle_diff(10, 350) == -20)
        local x, y = omsi.vec.rotate(0, 1, 90); assert(math.abs(x - 1) < 1e-9 and math.abs(y) < 1e-9)
        local nx, ny = omsi.vec.normalize(0, 5); assert(ny == 1)
        assert(omsi.vec.dot(1, 2, 3, 4) == 11 and omsi.vec.lerp(0, 10, 0.25) == 2.5 and omsi.vec.clamp(5, 0, 1) == 1)
        local right, ahead = omsi.vec.to_local(10, 0, 0, 0, 90); assert(math.abs(ahead - 10) < 1e-9 and math.abs(right) < 1e-9)
        assert(omsi.fmt.clock(3725) == "01:02" and omsi.fmt.clock(3725, true) == "01:02:05")
        assert(omsi.fmt.duration(65) == "1 min 05 s" and omsi.fmt.delay(150) == "+2:30" and omsi.fmt.delay(-45) == "-0:45")
        assert(omsi.fmt.number(1234567.5, 1, ",") == "1,234,567.5" and omsi.fmt.money(2.1, "EUR") == "2.10 EUR")
        assert(omsi.fmt.speed(100, "mph") == "62 mph" and omsi.fmt.distance(2400) == "2.4 km")
        assert(omsi.fmt.pad("ab", 4) == "ab  " and omsi.fmt.pad("ab", 4, true) == "  ab")
        assert(#omsi.fmt.split("a,b,,c") == 4 and omsi.fmt.trim("  x ") == "x")
        assert(omsi.util.now() > 1.7e9 and omsi.util.date(0).year == 1970 and omsi.util.date(0).weekday == 4)
        assert(omsi.util.ms() >= 0)
        local r = omsi.util.random(1, 6); assert(r >= 1 and r <= 6 and math.type(r) == "integer")
        local f = omsi.util.random(); assert(f >= 0 and f < 1)
        assert(omsi.json.encode({ 1, 2 }) == "[1,2]" and omsi.json.encode({ a = true }) == '{"a":true}')
        local v, why = omsi.json.decode("{"); assert(v == nil and why)
        assert(omsi.info_value("nope") == nil)
        omsi.message("ok")
        "##,
        &mut g,
    );
    assert_eq!(out, ["ok"]);
}

#[test]
fn derived_events() {
    let mut g = Game::new();
    let src = r##"
        local log = {}
        local function say(...) local t = {} for i = 1, select("#", ...) do t[i] = tostring(select(i, ...)) end log[#log + 1] = table.concat(t, " ") end
        for _, e in ipairs({ "door", "doors", "engine_start", "gear", "indicator", "horn", "passengers", "stop_arrive", "stop_depart", "trip_start", "duty_end", "minute", "hour", "day", "weather", "light_ahead", "red_light", "message", "resume" }) do
          omsi.on(e, function(...) say(e, ...) end)
        end
        function on_frame() if omsi.time() >= 3 then omsi.message(table.concat(log, "; ")) end end
    "##;
    let mut p = run("derived", src, &mut g, 1);
    g.doors = vec![1.0, 0.0];
    g.engine = true;
    g.gear = 2.0;
    g.indicator = 2;
    g.vars.insert("cockpit_hupe".into(), 1.0);
    g.passengers = 5;
    g.duty.as_mut().unwrap().at_stop = true;
    g.clock.time += 60.0;
    g.weather.precip_kind = 1;
    g.light = Some(Light {
        aspect: "red",
        change_in: 10.0,
        distance: 8.0,
    });
    g.entered = Some(EnteredLight {
        lane: 7,
        red: true,
        clear: false,
    });
    g.vars.insert("Velocity".into(), 30.0);
    g.events_ex = vec![("resume", Vec::new())];
    p.frame(&mut g);
    g.events_ex.clear();
    g.duty.as_mut().unwrap().at_stop = false;
    g.duty.as_mut().unwrap().next = 2;
    g.light = None;
    g.entered = Some(EnteredLight {
        lane: 7,
        red: true,
        clear: true,
    });
    g.clock.time += 3600.0;
    g.duty.as_mut().unwrap().current.name = "Back".into();
    p.frame(&mut g);
    g.duty = None;
    g.cars.push(AiCar {
        id: 1,
        ..Default::default()
    });
    for _ in 0..3 {
        p.frame(&mut g);
    }
    let msg = g.messages.last().cloned().unwrap_or_default();
    for want in [
        "resume",
        "door 1 true",
        "doors true",
        "engine_start",
        "gear 2 1",
        "indicator right off",
        "horn true",
        "passengers 5 3",
        "stop_arrive Markt 12 2 30.0",
        "minute 12 1",
        "weather Sunny",
        "light_ahead red 8.0",
        "stop_depart Markt 12 2 30.0",
        "red_light 30.0",
        "light_ahead nil nil",
        "hour 13",
        "trip_start 1 Back Rathaus",
        "duty_end 136 3",
    ] {
        assert!(msg.contains(want), "{want} is missing from: {msg}");
    }
}

#[test]
fn a_red_light_counts_only_once_the_bus_is_behind_it() {
    let on = |lane, red, clear| Some(EnteredLight { lane, red, clear });
    let heard = |lanes: &[Option<EnteredLight>]| {
        let mut g = Game::new();
        g.vars.insert("Velocity".into(), 30.0);
        g.light = Some(Light {
            aspect: "red",
            change_in: 10.0,
            distance: 8.0,
        });
        let src = r##"
            local n = 0
            omsi.on("red_light", function() n = n + 1 end)
            function on_frame() omsi.message("n" .. n) end
        "##;
        let mut p = run("red", src, &mut g, 1);
        g.light = None;
        for l in lanes {
            g.entered = *l;
            p.frame(&mut g);
        }
        p.frame(&mut g);
        g.messages.last().cloned().unwrap_or_default()
    };
    assert_eq!(heard(&[None, None]), "n0", "the light was only lost");
    assert_eq!(
        heard(&[
            on(1, true, false),
            on(1, true, true),
            on(1, true, true),
            None
        ]),
        "n1"
    );
    assert_eq!(
        heard(&[on(1, true, false), on(2, false, false), on(2, false, true)]),
        "n0",
        "the other branch of the fork had green"
    );
    assert_eq!(
        heard(&[on(2, false, false), on(2, true, true)]),
        "n0",
        "it turned red behind the bus"
    );
    assert_eq!(
        heard(&[on(3, true, true)]),
        "n0",
        "a lane crossed in its middle"
    );
}

#[test]
fn passengers_tickets() {
    let mut g = Game::new();
    g.ticket_asks = vec![TicketAsk {
        person: 1,
        age: 40.0,
        kind: TicketKind::Buy,
        ticket: 1,
        name: "Full fare".into(),
        price: 2.0,
        stop: Some(12),
        stop_name: Some("Markt".into()),
        destination: Some("Rathaus".into()),
        stop_index: Some(1),
        destination_index: Some(2),
    }];
    run(
        "tickets",
        r##"
        omsi.on("passenger_ticket", function(p)
          assert(p.id == 1 and p.kind == "buy" and p.ticket == 1 and p.name == "Full fare" and p.price == 2)
          assert(p.stop == 12 and p.stop_name == "Markt" and p.destination == "Rathaus" and p.stop_number == 2 and p.destination_number == 3)
          local zones = p.destination_number - p.stop_number
          local ok, why = omsi.people.set_ticket(p.id, { name = "Zone " .. zones, price = 30, voice = "Zone_" .. zones, tag = "zones" })
          assert(ok and why == nil)
          local ok2, why2 = omsi.people.set_ticket(2, { kind = "none" })
          assert(not ok2 and why2 == "not boarding the bus yet")
          assert(not pcall(omsi.people.set_ticket, 1, { kind = "train" }))
          assert(not pcall(omsi.people.set_ticket, 1, { price = -1 }))
          assert(omsi.people.get(1).state == "seated" and omsi.people.get(5) == nil)
          omsi.message("heard " .. p.id)
        end)
        "##,
        &mut g,
        1,
    );
    assert_eq!(g.messages, ["heard 1"]);
    assert_eq!(
        *g.log.borrow(),
        [
            "ticket 1 None None Some(\"Zone 1\") Some(30.0) Some(\"Zone_1\") Some(\"zones\") by tickets"
        ]
    );
}

/// A plugin that left the IBIS to the driver gives it back to the game when it goes:
/// stopped, or switched off (review of #2877).
#[test]
fn the_ibis_is_given_back_when_its_plugin_goes() {
    // (a plugin's calls in its first frame, where it has the game)
    let once = |body: &str| {
        format!(
            "local done = false
function on_frame()
if done then return end
done = true
{body}
end"
        )
    };
    // stopped (loaded again after a change, say)
    let mut g = Game::new();
    let mut p = run(
        "ibisstop",
        &once("assert(omsi.duty.set_auto_ibis(false))"),
        &mut g,
        1,
    );
    assert_eq!(g.log.borrow().as_slice(), ["auto ibis false"]);
    p.lua[0].stop(&mut g);
    assert_eq!(
        g.log.borrow().as_slice(),
        ["auto ibis false", "auto ibis true"]
    );
    // switched off
    let mut g = Game::new();
    run(
        "ibisoff",
        &once(
            "assert(omsi.duty.set_auto_ibis(false))
omsi.plugin.disable('done')",
        ),
        &mut g,
        2,
    );
    assert_eq!(
        g.log.borrow().as_slice(),
        ["auto ibis false", "auto ibis true"]
    );
    // (one that turned it on again has nothing to give back)
    let mut g = Game::new();
    let mut p = run(
        "ibisagain",
        &once(
            "omsi.duty.set_auto_ibis(false)
omsi.duty.set_auto_ibis(true)",
        ),
        &mut g,
        1,
    );
    p.lua[0].stop(&mut g);
    assert_eq!(
        g.log.borrow().as_slice(),
        ["auto ibis false", "auto ibis true"]
    );
}

/// Two plugins that both leave the IBIS to the driver: the one that goes lets go of its own
/// hold only, and the game types the IBIS again once the last one is gone (review of #2877).
#[test]
fn a_plugin_that_goes_lets_go_of_its_own_ibis_hold_only() {
    let src = "local done = false
function on_frame()
if done then return end
done = true
assert(omsi.duty.set_auto_ibis(false))
end";
    let d = common::dir("ibistwo");
    for name in ["ibis_a", "ibis_b"] {
        std::fs::write(d.join(format!("{name}.lua")), src).unwrap();
    }
    let mut g = Game::new();
    let mut p = omsi_plugin::Plugins::load(&[d], &omsi_plugin::HostConfig::default());
    assert_eq!(p.lua.len(), 2, "{:?}", g.messages);
    p.frame(&mut g);
    assert_eq!(g.ibis_holds.len(), 2);
    let at =
        |p: &omsi_plugin::Plugins, name: &str| p.lua.iter().position(|l| l.name == name).unwrap();
    let (a, b) = (at(&p, "ibis_a"), at(&p, "ibis_b"));
    let b_owner = p.lua[b].state().owner;
    // A stops: B still leaves the IBIS to the driver
    p.lua[a].stop(&mut g);
    assert_eq!(g.ibis_holds.iter().copied().collect::<Vec<_>>(), [b_owner]);
    // B stops too: the game types the IBIS again
    p.lua[b].stop(&mut g);
    assert!(g.ibis_holds.is_empty());
}
