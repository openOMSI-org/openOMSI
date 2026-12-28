//! The API registry and its runtime: the entries are well formed, the manifest and the docs
//! follow them, and the runtime's events, timers, watches, messages, budget and sandbox
//! work as documented.
mod common;

use common::{Game, dir, run};
use omsi_plugin::api::{self, Value, json};
use omsi_plugin::{HostConfig, Plugins};
use std::path::Path;

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

const LUA_KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

#[test]
fn every_entry_is_well_formed() {
    let all = api::registry();
    let mut names: Vec<&str> = all.iter().map(|f| f.name).collect();
    names.dedup();
    assert_eq!(names.len(), all.len(), "a name is there twice");
    let groups: Vec<&str> = api::docs::GROUPS.iter().map(|g| g.0).collect();
    for f in all {
        assert!(
            groups.contains(&f.group),
            "{}: group {} is not in the docs' list",
            f.name,
            f.group
        );
        assert!(
            f.doc.ends_with('.') || f.doc.ends_with(')') || f.doc.ends_with('`'),
            "{}: the doc is a sentence",
            f.name
        );
        assert!(!f.returns.is_empty() && !f.since.is_empty(), "{}", f.name);
        for part in f.name.split('.') {
            assert!(
                !LUA_KEYWORDS.contains(&part),
                "{}: `{part}` is a Lua keyword",
                f.name
            );
        }
        for p in f.params {
            assert!(
                [
                    "number", "integer", "string", "bool", "table", "function", "any"
                ]
                .contains(&p.ty),
                "{}: {} {}",
                f.name,
                p.name,
                p.ty
            );
        }
        // (a function is not also a table of functions: `omsi.x` and `omsi.x.y` cannot both be)
        assert!(api::find(f.name).is_some());
        assert!(
            !all.iter()
                .any(|g| g.name.starts_with(&format!("{}.", f.name))),
            "{} is a function and a table",
            f.name
        );
    }
    let mut events: Vec<&str> = api::events::EVENTS.iter().map(|e| e.name).collect();
    events.sort();
    events.dedup();
    assert_eq!(
        events.len(),
        api::events::EVENTS.len(),
        "an event is there twice"
    );
}

/// docs/plugin-api.json is the registry's manifest (`OMSI_API_BLESS=1` writes it), and
/// docs/PLUGIN_API.md documents every function and event in it.
#[test]
fn api_manifest() {
    let manifest = json::encode_pretty(&api::manifest()) + "\n";
    let path = repo().join("docs/plugin-api.json");
    if std::env::var_os("OMSI_API_BLESS").is_some() {
        std::fs::write(&path, &manifest).unwrap();
        return;
    }
    // (a Windows checkout may have turned the files' line ends into CRLF)
    let have = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        have == manifest,
        "docs/plugin-api.json is not the registry's: run OMSI_API_BLESS=1 cargo test -p omsi-plugin api_manifest"
    );
    let doc = std::fs::read_to_string(repo().join("docs/PLUGIN_API.md")).unwrap();
    let back = json::decode(&manifest, true).unwrap();
    let name = |v: &Value| match v.get("name") {
        Some(Value::Str(s)) => s.to_string(),
        other => panic!("an entry without a name: {other:?}"),
    };
    let missing_fns: Vec<String> = back
        .get("functions")
        .unwrap()
        .items()
        .iter()
        .map(name)
        .filter(|n| !doc.contains(&format!("### omsi.{n}\n")))
        .collect();
    let missing_events: Vec<String> = back
        .get("events")
        .unwrap()
        .items()
        .iter()
        .map(name)
        .filter(|n| !doc.contains(&format!("**`{n}`**")))
        .collect();
    assert!(
        missing_fns.is_empty() && missing_events.is_empty(),
        "docs/PLUGIN_API.md does not document functions {missing_fns:?} / events {missing_events:?}"
    );
    // (the manifest reads back)
    assert_eq!(back.get("abi"), Some(&Value::Int(api::ABI)));
    assert!(back.get("functions").unwrap().items().len() >= 200);
    assert!(back.get("events").unwrap().items().len() >= 40);
}

#[test]
fn events_timers_watches_and_cancel() {
    let mut g = Game::new();
    let src = r#"
        local log = {}
        local function say(s) log[#log + 1] = s end
        omsi.on("tick", function(a, b) say("on " .. a .. b) end)
        function on_tick(a) say("global " .. a) end
        local h = function() say("off-me") end
        omsi.on("tick", h); omsi.off("tick", h)
        omsi.emit("tick", 1, 2)
        local once = omsi.after(1, function() say("after") end)
        local n = 0
        local ev = omsi.every(0.5, function() n = n + 1; if n == 3 then say("every3") end end)
        omsi.after(0.5, function() say("cancelled?") end)
        omsi.cancel(omsi.after(0.5, function() say("never") end))
        omsi.watch("var", "Velocity", function(v, old) say("watch " .. tostring(old) .. ">" .. v) end)
        omsi.watch("info", "line", function(v) say("line " .. tostring(v)) end)
        assert(not pcall(omsi.every, 0, function() end))
        function on_frame()
          if omsi.time() == 2 then omsi.message(table.concat(log, ",")) end
        end
    "#;
    g.vars.insert("Velocity".into(), 10.0);
    let mut p = run("timers", src, &mut g, 2);
    g.vars.insert("Velocity".into(), 20.0);
    g.info = vec![("line", omsi_plugin::InfoValue::Text("136".into()))];
    p.frame(&mut g);
    p.frame(&mut g);
    assert_eq!(
        g.messages,
        ["on 12,global 1,cancelled?,watch nil>10.0,after,every3,watch 10.0>20.0,line 136"]
    );
}

#[test]
fn messages_between_plugins() {
    let d = dir("mail");
    std::fs::write(d.join("a.lua"), r#"
        local sent = false
        function on_frame()
          if sent then return end
          sent = true
          omsi.plugin.send("b", "hello", { n = 42 })
          omsi.plugin.broadcast("all", "x")
        end
        function on_message(from, topic, data) omsi.message("a got " .. topic .. " from " .. from) end
    "#).unwrap();
    std::fs::write(d.join("b.lua"), r#"
        function on_message(from, topic, data)
          omsi.message("b got " .. topic .. " " .. tostring(type(data) == "table" and data.n or data) .. " from " .. from)
          if topic == "hello" then omsi.plugin.send(from, "thanks") end
        end
        assert(#omsi.plugin.list() >= 1)
    "#).unwrap();
    let mut p = Plugins::load(&[d], &HostConfig::default());
    let mut g = Game::new();
    p.frame(&mut g);
    p.frame(&mut g);
    assert_eq!(
        g.messages,
        [
            "b got hello 42 from a",
            "b got all x from a",
            "a got thanks from b"
        ]
    );
}

#[test]
fn a_runaway_call_is_stopped_at_its_budget_and_the_plugin_switched_off() {
    let mut g = Game::new();
    let p = run(
        "runaway",
        "function on_frame() local t = os.clock() while os.clock() - t < 5 do end end",
        &mut g,
        1,
    );
    assert!(p.lua[0].disabled, "{:?}", g.messages);
    assert!(
        g.messages.iter().any(|m| m.contains("longer than 50 ms")),
        "{:?}",
        g.messages
    );
    // a plugin catching the error is stopped all the same
    let mut g = Game::new();
    let t = std::time::Instant::now();
    let p = run(
        "runaway2",
        "function on_frame() pcall(function() while true do end end) while true do end end",
        &mut g,
        3,
    );
    assert!(p.lua[0].disabled);
    assert!(t.elapsed().as_secs_f32() < 2.0);
}

#[test]
fn the_sandbox_holds() {
    let mut g = Game::new();
    let src = r##"
        local done = false
        function on_frame()
        if done then return end
        done = true
        local r = {}
        r[#r + 1] = load("return 1 + 1")() == 2
        r[#r + 1] = load(string.dump(function() return 1 end)) == nil
        local f, err = load("\27Lua\84\0\25\147\13\10\26\10")
        r[#r + 1] = f == nil and err ~= nil
        r[#r + 1] = select("#", load(function() return nil end)) >= 1
        r[#r + 1] = io == nil and dofile == nil and loadfile == nil and require("os").execute == nil
        r[#r + 1] = not pcall(require, "../../etc/passwd")
        r[#r + 1] = not pcall(require, "nonexistent_module")
        r[#r + 1] = package.loadlib == nil and package.cpath == ""
        local ok = omsi.files.write("../escape.txt", "x")
        r[#r + 1] = ok == false
        r[#r + 1] = omsi.files.write("/abs.txt", "x") == false
        r[#r + 1] = select(2, omsi.plugin.read("../../secret")) ~= nil
        local s = {}
        for i, v in ipairs(r) do s[#s + 1] = tostring(v) end
        omsi.message(table.concat(s, " "))
        end
    "##;
    run("sandbox", src, &mut g, 2);
    assert_eq!(
        g.messages,
        ["true true true true true true true true true true true"]
    );
}

#[test]
fn storage_and_files_stay_in_the_data_folder() {
    let d = dir("storage");
    std::fs::write(
        d.join("store.lua"),
        r#"
        omsi.storage.set("runs", (omsi.storage.get("runs") or 0) + 1)
        omsi.storage.set("table", { a = 1, b = { "x", "y" } })
        assert(not pcall(omsi.storage.set, "f", function() end))
        assert(omsi.files.write("log/trips.csv", "a,b\n"))
        assert(omsi.files.append("log/trips.csv", "1,2\n"))
        assert(omsi.files.read("log/trips.csv") == "a,b\n1,2\n")
        assert(omsi.files.exists("log") and #omsi.files.list("log") == 1)
        local v, why = omsi.files.read("nope.txt")
        assert(v == nil and why)
        local t = omsi.json.decode(omsi.json.encode({ x = 1, list = { 1, 2, 3 } }))
        assert(t.x == 1 and #t.list == 3)
    "#,
    )
    .unwrap();
    for runs in 1..=2 {
        let mut p = Plugins::load(std::slice::from_ref(&d), &HostConfig::default());
        let mut g = Game::new();
        p.frame(&mut g);
        assert!(g.messages.is_empty(), "{:?}", g.messages);
        p.finalize();
        let saved = std::fs::read_to_string(d.join("store.data/storage.json")).unwrap();
        let v = json::decode(&saved, false).unwrap();
        assert_eq!(v.get("runs"), Some(&Value::Int(runs)));
    }
    assert!(d.join("store.data/log/trips.csv").is_file());
}

#[test]
fn the_launcher_switches_plugins_off_and_reads_what_became_of_them() {
    let d = dir("manager");
    std::fs::write(d.join("good.lua"), r#"omsi.plugin.settings({ { key = "beep", type = "bool", label = "Beep", default = true } }, "Good")"#).unwrap();
    std::fs::write(d.join("Quiet.lua"), "omsi.message('should not run')").unwrap();
    std::fs::write(d.join("broken.lua"), "function (").unwrap();
    let file = d.join("plugins-status.json");
    let hosts = HostConfig {
        off: vec!["quiet".into()],
        status_file: Some(file.clone()),
        ..Default::default()
    };
    let mut p = Plugins::load(std::slice::from_ref(&d), &hosts);
    let mut g = Game::new();
    p.frame(&mut g);
    assert!(
        g.messages.iter().all(|m| !m.contains("should not run")),
        "{:?}",
        g.messages
    );
    let report: omsi_plugin::status::Report =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let state = |n: &str| {
        report
            .plugins
            .iter()
            .find(|e| e.name == n)
            .map(|e| (e.state.clone(), e.error.is_empty()))
    };
    assert_eq!(state("good.lua"), Some(("loaded".into(), true)));
    // ("quiet": the bare name an older launcher wrote still leaves it out)
    assert_eq!(state("quiet.lua"), Some(("off".into(), true)));
    assert_eq!(state("broken.lua"), Some(("failed".into(), false)));
    // the settings' description, for the launcher's form
    let schema = json::decode(
        &std::fs::read_to_string(d.join("good.data/settings.schema.json")).unwrap(),
        false,
    )
    .unwrap();
    assert_eq!(schema.get("title"), Some(&Value::Str("Good".into())));
    let first = &schema.get("settings").unwrap().items()[0];
    assert_eq!(
        (first.get("key"), first.get("type"), first.get("default")),
        (
            Some(&Value::Str("beep".into())),
            Some(&Value::Str("bool".into())),
            Some(&Value::Bool(true))
        )
    );
}

#[test]
fn a_lua_file_and_a_folder_of_one_name_are_switched_apart() {
    let d = dir("same-name");
    let src = |who: &str| {
        format!(
            r#"local s = omsi.plugin.settings({{ {{ key = "who", type = "text", default = "?" }} }})
            local said = false
            function on_frame()
              if not said then omsi.message("{who} " .. s.who); said = true end
              if s.who == "boom" then error("boom") end
            end"#
        )
    };
    std::fs::write(d.join("foo.lua"), src("file")).unwrap();
    std::fs::create_dir_all(d.join("foo/data")).unwrap();
    std::fs::write(d.join("foo/main.lua"), src("folder")).unwrap();
    std::fs::create_dir_all(d.join("foo.data")).unwrap();
    std::fs::write(d.join("foo.data/settings.json"), r#"{ "who": "one" }"#).unwrap();
    std::fs::write(d.join("foo/data/settings.json"), r#"{ "who": "two" }"#).unwrap();
    let file = d.join("plugins-status.json");
    let load = |off: &[&str]| {
        let hosts = HostConfig {
            off: off.iter().map(|n| n.to_string()).collect(),
            status_file: Some(file.clone()),
            ..Default::default()
        };
        let mut p = Plugins::load(std::slice::from_ref(&d), &hosts);
        let mut g = Game::new();
        p.frame(&mut g);
        let report: omsi_plugin::status::Report =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let states: Vec<(String, String)> = report
            .plugins
            .iter()
            .map(|e| (e.name.clone(), e.state.clone()))
            .collect();
        (g.messages, states)
    };
    let st = |a: &str, b: &str| {
        vec![
            ("foo/".to_string(), a.to_string()),
            ("foo.lua".to_string(), b.to_string()),
        ]
    };
    // both run, each with its own settings
    let (said, states) = load(&[]);
    assert_eq!(said, ["folder two", "file one"]);
    assert_eq!(states, st("loaded", "loaded"));
    // each switched off alone
    let (said, states) = load(&["foo/"]);
    assert_eq!(said, ["file one"]);
    assert_eq!(states, st("off", "loaded"));
    let (said, states) = load(&["foo.lua"]);
    assert_eq!(said, ["folder two"]);
    assert_eq!(states, st("loaded", "off"));
    // an older launcher's "foo" left out both, and still does
    assert_eq!(load(&["foo"]).1, st("off", "off"));
    // the one that fails is the one the status says was switched off
    std::fs::write(d.join("foo.data/settings.json"), r#"{ "who": "boom" }"#).unwrap();
    let hosts = HostConfig {
        status_file: Some(file.clone()),
        ..Default::default()
    };
    let mut p = Plugins::load(std::slice::from_ref(&d), &hosts);
    let mut g = Game::new();
    for _ in 0..20 {
        p.frame(&mut g);
    }
    let report: omsi_plugin::status::Report =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let states: Vec<(String, String)> = report
        .plugins
        .iter()
        .map(|e| (e.name.clone(), e.state.clone()))
        .collect();
    assert_eq!(states, st("loaded", "switched_off"));
}

#[test]
fn settings_make_a_panel_and_tell_their_changes() {
    let mut g = Game::new();
    let src = r#"
        local s = omsi.plugin.settings({
          { key = "volume", type = "number", label = "Volume", default = 50, min = 0, max = 100, step = 10 },
          { key = "rain", type = "bool", default = true },
          { key = "mode", type = "choice", choices = { "a", "b" }, default = "b" },
        }, "My plugin")
        assert(s.volume == 50 and s.rain == true and s.mode == "b")
        assert(omsi.plugin.show_settings())
        function on_setting(k, v) omsi.message(k .. "=" .. tostring(v)) end
    "#;
    let mut p = run("settings", src, &mut g, 1);
    let owner = p.ui.borrow().panels()[0].owner;
    p.ui.borrow_mut().click(owner, "__settings", Some("rain"));
    p.ui.borrow_mut()
        .set_control(owner, "__settings", "volume", 0.71);
    p.frame(&mut g);
    assert_eq!(g.messages, ["rain=false", "volume=70.0"]);
    p.ui.borrow_mut()
        .click(owner, "__settings", Some("__close"));
    p.frame(&mut g);
    assert!(p.ui.borrow().panels().is_empty());
}

#[test]
fn a_value_the_launcher_saved_stays_in_range_in_the_game() {
    let d = dir("step");
    std::fs::write(
        d.join("step.lua"),
        r#"
        local s = omsi.plugin.settings({
          { key = "n", type = "number", default = 0, min = 0, max = 10, step = 4 },
        })
        local n = s.n
        function on_frame()
          if n then omsi.message(tostring(n)); n = nil end
        end
    "#,
    )
    .unwrap();
    // as the launcher writes it: 10 is in range, but the nearest step (12) is not
    std::fs::create_dir_all(d.join("step.data")).unwrap();
    std::fs::write(d.join("step.data/settings.json"), r#"{ "n": 10 }"#).unwrap();
    let mut p = Plugins::load(std::slice::from_ref(&d), &HostConfig::default());
    assert_eq!(p.lua.len(), 1, "the plugin did not load");
    let mut g = Game::new();
    p.frame(&mut g);
    assert_eq!(g.messages, ["10.0"]);
}

#[test]
fn a_line_in_the_pause_menu_is_heard_when_chosen() {
    let mut g = Game::new();
    let src = r#"
        assert(omsi.ui.set_menu_item("board", "Duty board", "departure_board"))
        assert(omsi.ui.set_menu_item("log", "Trip log"))
        assert(omsi.ui.set_menu_item("board", "Duty board (3)", "departure_board"))
        local ok, why = omsi.ui.set_menu_item("x", ""); assert(not ok and why:find("empty"))
        assert(omsi.ui.remove_menu_item("log") and not omsi.ui.remove_menu_item("log"))
        assert(omsi.ui.set_trip_summary("Fines", { { "Red light", "135 €" }, { "In all", 1 } }))
        assert(not pcall(omsi.ui.set_trip_summary, "Fines", { "Red light" }))
        omsi.on("menu_item", function(id) omsi.message("chose " .. id) end)
    "#;
    let mut p = run("menu", src, &mut g, 1);
    let items = p.ui.borrow().menu_items().to_vec();
    assert_eq!(
        items
            .iter()
            .map(|m| (m.id.as_str(), m.label.as_str(), m.icon.as_deref()))
            .collect::<Vec<_>>(),
        [("board", "Duty board (3)", Some("departure_board"))]
    );
    let rows = p.ui.borrow().trip_rows()[0].rows.clone();
    assert_eq!(rows[0], ("Red light".into(), "135 €".into()));
    assert_eq!(rows[1], ("In all".into(), "1".into()));
    p.ui.borrow_mut().pick_menu_item(items[0].owner, "board");
    p.frame(&mut g);
    assert_eq!(g.messages, ["chose board"]);
    // the plugin stopped: its lines go
    p.finalize();
    assert!(p.ui.borrow().menu_items().is_empty());
    assert!(p.ui.borrow().trip_rows().is_empty());
}

#[test]
fn a_plugin_switched_off_leaves_no_rows_at_the_end_of_a_trip() {
    let mut g = Game::new();
    let src = r#"
        omsi.ui.set_trip_summary("Fines", { { "Red light", "135 €" } })
        omsi.on("menu_item", function() while true do end end)
        omsi.ui.set_menu_item("x", "x")
    "#;
    let mut p = run("rows", src, &mut g, 1);
    let owner = p.ui.borrow().trip_rows()[0].owner;
    p.ui.borrow_mut().pick_menu_item(owner, "x");
    p.frame(&mut g);
    assert!(p.lua[0].disabled);
    assert!(p.ui.borrow().trip_rows().is_empty());
}

#[test]
fn the_navigators_board_is_told_to_the_plugin() {
    let mut g = Game::new();
    let src = r##"
        assert(omsi.ui.version >= 3)
        function on_frame()
          local n = select("#", omsi.ui.dock())
          if n == 0 then omsi.message("no board") return end
          omsi.ui.set("board", { anchor = "navigator", children = {} })
          local w, room, h, mine, frame = omsi.ui.dock()
          omsi.message(string.format("%d %d %d %s %s", w, room, h, tostring(mine), tostring(frame)))
        end
    "##;
    let mut p = run("dock", src, &mut g, 1);
    let mut d = omsi_plugin::ui::Dock {
        width: 360.0,
        room: 420.0,
        height: 96.0,
        owner: Some(u64::MAX),
        frame: false,
    };
    p.ui.borrow_mut().set_dock(Some(d));
    p.frame(&mut g);
    // (another plugin's panel in it, then this one's)
    d.owner = Some(p.ui.borrow().panels()[0].owner);
    p.ui.borrow_mut().set_dock(Some(d));
    p.frame(&mut g);
    // (the navigator's whole frame, for a panel with `frame = true`)
    d.frame = true;
    p.ui.borrow_mut().set_dock(Some(d));
    p.frame(&mut g);
    assert_eq!(
        g.messages,
        [
            "no board",
            "360 420 96 false false",
            "360 420 96 true false",
            "360 420 96 true true"
        ]
    );
}

#[test]
fn errors_name_the_function_and_argument() {
    let mut g = Game::new();
    run(
        "errs",
        r#"
        function on_frame()
          local ok, e = pcall(omsi.var, {})
          omsi.message(tostring(e):match("omsi%.var: argument 1 %(name%) must be a string") and "yes" or tostring(e))
        end
    "#,
        &mut g,
        1,
    );
    assert_eq!(g.messages, ["yes"]);
}

#[test]
fn data_queries_validate_types_and_reject_mutations_without_a_vehicle() {
    let mut g = Game::default();
    run(
        "data-queries",
        r#"
        function on_frame()
        omsi.data.sentinel = "preserved"
        assert(#omsi.game.queries() >= 30)
        local value, reason = omsi.game.query("GetTTBusstopArr", {0})
        assert(value == nil and type(reason) == "string")
        assert(not pcall(omsi.game.query, "GiveChangeCoin", {0}))
        assert(not pcall(omsi.game.query, "GetFontIndex", {"Arial"}))
        local allowed, denied = pcall(omsi.process.start, "unapproved-helper.exe")
        assert(not allowed and tostring(denied):find("OMSI_PLUGIN_PROCESS_ALLOW", 1, true))
        assert(not pcall(omsi.game.query, "STDrawPixel", {0,1,2}))
        assert(not pcall(omsi.game.query, "GetTTDelay", {1}))
        assert(not pcall(omsi.game.query, "GetTTBusstopArr", {"0"}))
        assert(not pcall(omsi.game.query, "GetTTBusstopArr", {0/0}))
        assert(not pcall(omsi.game.query, "GetTTBusstopArr", {math.huge}))
        assert(omsi.duty.tour() == nil)
        local tour, err = omsi.timetable.tour("none", "none")
        assert(tour == nil and type(err) == "string")
        assert(omsi.data.sentinel == "preserved")
        omsi.message("validated")
        end
    "#,
        &mut g,
        1,
    );
    assert_eq!(g.messages, ["validated"]);
}

#[test]
fn nested_emit_keeps_the_outer_calls_budget() {
    let mut g = Game::new();
    let began = std::time::Instant::now();
    let p = run(
        "nested-budget",
        r#"
        omsi.on("nested", function() omsi.message("nested ran") end)
        function on_frame()
            omsi.emit("nested")
            while true do end
        end
    "#,
        &mut g,
        1,
    );
    assert!(p.lua[0].disabled);
    assert!(g.messages.iter().any(|m| m == "nested ran"));
    assert!(g.messages.iter().any(|m| m.contains("longer than 50 ms")));
    assert!(began.elapsed().as_secs_f32() < 2.0);
}
