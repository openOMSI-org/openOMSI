//! Full access (`native-plugins.txt`): a trusted plugin leaves the sandbox - the whole Lua
//! standard library, the `fs`, `net`, `http` and `sys` functions, native libraries - and an
//! untrusted one stays in it.
mod common;

use common::{Game, dir};
use omsi_plugin::{HostConfig, Plugins};
use std::path::{Path, PathBuf};

/// A game whose bus has these variables and strings (`set_var` only sets what the bus has).
fn game(vars: &[&str], strs: &[&str]) -> Game {
    let mut g = Game::new();
    g.vehicle = true;
    for v in vars {
        g.vars.insert((*v).into(), -100.0);
    }
    for s in strs {
        g.strings.insert((*s).into(), String::new());
    }
    g
}

/// A plugins folder with one Lua plugin, and the player's consent file beside it (outside the
/// plugins folder, as `~/.openomsi` is).
struct Setup {
    plugins: PathBuf,
    trust: PathBuf,
}

fn setup(tag: &str, name: &str, src: &str) -> Setup {
    let d = dir(tag);
    let plugins = d.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(plugins.join(format!("{name}.lua")), src).unwrap();
    Setup {
        plugins,
        trust: d.join("native-plugins.txt"),
    }
}

impl Setup {
    fn hosts(&self) -> HostConfig {
        HostConfig {
            full_access_file: Some(self.trust.clone()),
            ..Default::default()
        }
    }
    /// The player allows `file` (a Lua plugin of the folder) in the launcher.
    fn allow(&self, file: &str) {
        let fp = omsi_plugin::native::fingerprint(&self.plugins.join(file), Some(&self.plugins))
            .unwrap();
        let mut text = std::fs::read_to_string(&self.trust).unwrap_or_default();
        text.push_str(&format!("{} {fp}\n", file.to_ascii_lowercase()));
        std::fs::write(&self.trust, text).unwrap();
    }
    fn load(&self, game: &mut Game, frames: usize) -> Plugins {
        let mut p = Plugins::load(std::slice::from_ref(&self.plugins), &self.hosts());
        assert_eq!(p.lua.len(), 1, "did not load: {:?}", game.messages);
        for _ in 0..frames {
            p.frame(game);
        }
        p
    }
}

/// The plugin of the full access tests: what it can reach, in the bus's variables.
const PROBE: &str = r#"--@full_access
local dbg = debug and debug.getinfo and 1 or 0
function on_frame()
  omsi.set_var("io", io and 1 or 0)
  omsi.set_var("debug", dbg)
  local ok = pcall(omsi.fs.exists, "/")
  omsi.set_var("fs", ok and 1 or 0)
end
"#;

fn probe_game() -> Game {
    game(&["io", "debug", "fs"], &[])
}

#[test]
fn asking_is_not_having() {
    // declared, but the player said nothing and there is no one to ask: the sandbox
    let s = setup("fa-ask", "Probe", PROBE);
    let mut g = probe_game();
    let p = s.load(&mut g, 1);
    assert_eq!(g.vars["io"], 0.0);
    assert_eq!(g.vars["fs"], 0.0);
    let c = p.lua[0].state().consent.as_ref().unwrap();
    assert_eq!(c.status, "refused");
    assert!(c.fingerprint.as_deref().unwrap().starts_with("sha256:"));
}

#[test]
fn consent_is_for_one_build_of_the_code() {
    let s = setup("fa-build", "Probe", PROBE);
    s.allow("Probe.lua");
    let mut g = probe_game();
    drop(s.load(&mut g, 1));
    assert_eq!(g.vars["io"], 1.0, "allowed: the full library");
    assert_eq!(g.vars["debug"], 1.0);
    assert_eq!(g.vars["fs"], 1.0);
    // the code changes: the consent was for the old one
    std::fs::write(
        s.plugins.join("Probe.lua"),
        format!("{PROBE}\n-- changed\n"),
    )
    .unwrap();
    let mut g = probe_game();
    let p = s.load(&mut g, 1);
    assert_eq!(g.vars["io"], 0.0, "changed code asks again");
    assert_eq!(p.lua[0].state().consent.as_ref().unwrap().status, "refused");
    // a line without a fingerprint, or a plugin's own file in its folder, gives nothing
    std::fs::write(&s.trust, "probe.lua\n").unwrap();
    std::fs::write(s.plugins.join("native-plugins.txt"), "probe.lua *\n").unwrap();
    let mut g = probe_game();
    drop(s.load(&mut g, 1));
    assert_eq!(g.vars["io"], 0.0);
}

#[test]
fn the_player_answers_in_the_games_window() {
    use omsi_plugin::api::process::{
        ProcessDecision, ProcessGrants, ProcessPermissions, PromptKind,
    };
    let s = setup("fa-window", "Probe", PROBE);
    let broker = std::sync::Arc::new(ProcessPermissions::new(None));
    let mut p = Plugins::load_with_process_permissions(
        std::slice::from_ref(&s.plugins),
        &s.hosts(),
        ProcessGrants::default(),
        broker.clone(),
    );
    let mut g = probe_game();
    p.frame(&mut g);
    assert_eq!(g.vars["io"], 0.0, "not before the answer");
    let q = broker.prompt().expect("the game asks");
    assert_eq!(q.kind, PromptKind::FullAccess);
    assert_eq!(q.plugin, "Probe");
    assert!(q.args[0].starts_with("sha256:"));
    assert!(broker.respond(q.id, ProcessDecision::AlwaysAllow));
    for _ in 0..3 {
        p.frame(&mut g);
    }
    assert_eq!(
        g.vars["io"], 1.0,
        "started again with full access: {:?}",
        g.messages
    );
    assert!(broker.prompt().is_none());
    let kept = std::fs::read_to_string(&s.trust).unwrap();
    assert!(kept.contains("probe.lua sha256:"), "{kept}");
    // the next game does not ask again
    let mut g = probe_game();
    drop(s.load(&mut g, 1));
    assert_eq!(g.vars["io"], 1.0);
}

#[test]
fn denied_stays_in_the_sandbox() {
    use omsi_plugin::api::process::{ProcessDecision, ProcessGrants, ProcessPermissions};
    let s = setup("fa-deny", "Probe", PROBE);
    let broker = std::sync::Arc::new(ProcessPermissions::new(None));
    let mut p = Plugins::load_with_process_permissions(
        std::slice::from_ref(&s.plugins),
        &s.hosts(),
        ProcessGrants::default(),
        broker.clone(),
    );
    let mut g = probe_game();
    p.frame(&mut g);
    let q = broker.prompt().unwrap();
    broker.respond(q.id, ProcessDecision::Deny);
    for _ in 0..3 {
        p.frame(&mut g);
    }
    assert_eq!(g.vars["io"], 0.0);
    assert_eq!(p.lua[0].state().consent.as_ref().unwrap().status, "denied");
    assert!(!s.trust.exists(), "nothing kept");
}

#[test]
fn vehicle_scripts_never_get_it() {
    let s = setup("fa-vehicle", "Other", "-- nothing");
    s.allow("Other.lua");
    let script = s.plugins.parent().unwrap().join("bus_script.lua");
    std::fs::write(&script, PROBE).unwrap();
    let mut p = Plugins::load(std::slice::from_ref(&s.plugins), &s.hosts());
    assert_eq!(p.attach_vehicle_scripts(&[script]), 1);
    let v = p
        .lua
        .iter()
        .find(|l| l.name.starts_with(omsi_plugin::VEHICLE_PREFIX))
        .unwrap();
    assert!(v.state().consent.is_none() && !v.state().native);
}

#[test]
fn untrusted_stays_in_the_sandbox() {
    let mut g = game(&["io", "exec", "fs", "perm"], &[]);
    let s = setup(
        "native-untrusted",
        "Untrusted",
        r#"
        function on_frame()
          omsi.set_var("io", io and 1 or 0)
          omsi.set_var("exec", os.execute and 1 or 0)
          local ok = pcall(omsi.fs.read, "/etc/hosts")
          omsi.set_var("fs", ok and 1 or 0)
          local has = false
          for _, p in ipairs(omsi.plugin.permissions()) do if p == "native" then has = true end end
          omsi.set_var("perm", has and 1 or 0)
        end
        "#,
    );
    s.allow("Untrusted.lua");
    let _p = s.load(&mut g, 1);
    assert_eq!(
        g.vars.get("io"),
        Some(&0.0),
        "allowed but never asked: still sandboxed"
    );
    assert_eq!(g.vars.get("exec"), Some(&0.0));
    assert_eq!(g.vars.get("fs"), Some(&0.0), "fs.read refused");
    assert_eq!(g.vars.get("perm"), Some(&0.0));
}

#[test]
fn trusted_lua_has_everything() {
    let mut g = game(
        &["debug", "loadlib", "size", "code", "perm"],
        &["read", "echo", "os"],
    );
    let out = std::env::temp_dir().join(format!("omsi-native-out-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let out_s = out.to_string_lossy().replace('\\', "/");
    let src = format!(
        r#"--@full_access
        -- the full standard library: io, os, debug, C modules
        local f = assert(io.open("{out_s}", "w")); f:write("from io"); f:close()
        local dbg = debug and debug.getinfo and 1 or 0
        local ll = package.loadlib and 1 or 0
        -- no time budget: a long loop is fine
        local t = os.clock(); while os.clock() - t < 0.12 do end
        function on_frame()
          omsi.set_var("debug", dbg)
          omsi.set_var("loadlib", ll)
          local text = omsi.fs.read("{out_s}")
          omsi.set_str("read", text or "")
          omsi.fs.write("{out_s}", "!", true)
          local st = omsi.fs.stat("{out_s}")
          omsi.set_var("size", st and st.size or -1)
          local r = omsi.system.exec("echo hello")
          omsi.set_str("echo", (r.stdout or ""):gsub("%s+$", ""))
          omsi.set_var("code", r.code or -1)
          omsi.set_str("os", omsi.system.info().os)
          local has = false
          for _, p in ipairs(omsi.plugin.permissions()) do if p == "native" then has = true end end
          omsi.set_var("perm", has and 1 or 0)
        end
        "#
    );
    let st = setup("native-trusted", "Trusted", &src);
    st.allow("Trusted.lua");
    let p = st.load(&mut g, 1);
    assert!(!p.lua[0].state().disabled, "{:?}", g.messages);
    assert_eq!(g.vars.get("debug"), Some(&1.0));
    assert_eq!(g.vars.get("loadlib"), Some(&1.0));
    assert_eq!(g.strings.get("read").map(String::as_str), Some("from io"));
    assert_eq!(g.vars.get("size"), Some(&8.0), "appended");
    assert_eq!(g.strings.get("echo").map(String::as_str), Some("hello"));
    assert_eq!(g.vars.get("code"), Some(&0.0));
    assert!(!g.strings.get("os").unwrap().is_empty());
    assert_eq!(g.vars.get("perm"), Some(&1.0));
    let _ = std::fs::remove_file(&out);
}

#[test]
fn tcp_and_udp_on_this_computer() {
    let mut g = game(&["accepted"], &["tcp", "udp"]);
    let src = r#"--@full_access
        local got, udp_got, accepted = "", "", 0
        local server = assert(omsi.net.listen(0, function(e)
          if e.type == "accept" then
            accepted = accepted + 1
            omsi.net.send(e.handle, "welcome")
          end
        end, "127.0.0.1"))
        local port = omsi.net.info(server).local_port
        local client = omsi.net.tcp("127.0.0.1", port, function(e)
          if e.type == "data" then got = got .. e.data end
        end)
        local u1 = assert(omsi.net.udp(0, function(e) if e.type == "data" then udp_got = e.data end end, "127.0.0.1"))
        local u2 = assert(omsi.net.udp(0, nil, "127.0.0.1"))
        local sent = false
        function on_frame()
          if not sent then
            sent = omsi.net.send(u2, "ping", "127.0.0.1", omsi.net.info(u1).local_port)
          end
          omsi.set_str("tcp", got)
          omsi.set_str("udp", udp_got)
          omsi.set_var("accepted", accepted)
        end
    "#;
    let st = setup("native-net", "NetTrusted", src);
    st.allow("NetTrusted.lua");
    let mut p = Plugins::load(std::slice::from_ref(&st.plugins), &st.hosts());
    assert_eq!(p.lua.len(), 1, "{:?}", g.messages);
    for _ in 0..200 {
        p.frame(&mut g);
        if g.strings.get("tcp").is_some_and(|s| s == "welcome")
            && g.strings.get("udp").is_some_and(|s| s == "ping")
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(g.vars.get("accepted"), Some(&1.0), "{:?}", g.messages);
    assert_eq!(g.strings.get("tcp").map(String::as_str), Some("welcome"));
    assert_eq!(g.strings.get("udp").map(String::as_str), Some("ping"));
}

fn native_library() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = std::process::Command::new(cargo);
    cmd.args([
        "build",
        "--message-format=json-render-diagnostics",
        "-p",
        "omsi-native-demo-plugin",
        "--manifest-path",
    ])
    .arg(root.join("Cargo.toml"))
    .stdout(std::process::Stdio::piped());
    if !cfg!(debug_assertions) {
        cmd.arg("--release");
    }
    let mut child = cmd.spawn().expect("building the native demo");
    let output = child.stdout.take().unwrap();
    let mut library = None;
    for line in std::io::BufRead::lines(std::io::BufReader::new(output)) {
        let Ok(m) = serde_json::from_str::<serde_json::Value>(&line.unwrap()) else {
            continue;
        };
        if m["reason"] == "compiler-artifact" && m["target"]["name"] == "omsi_native_demo_plugin" {
            library = m["filenames"]
                .as_array()
                .and_then(|f| {
                    f.iter()
                        .filter_map(serde_json::Value::as_str)
                        .find(|f| f.ends_with(std::env::consts::DLL_SUFFIX))
                })
                .map(PathBuf::from)
                .or(library);
        }
    }
    assert!(child.wait().unwrap().success(), "building the native demo");
    library.expect("Cargo reported the native demo library")
}

#[test]
fn native_rust_plugin() {
    use omsi_plugin::api::process::{ProcessDecision, ProcessGrants, ProcessPermissions};
    let lib = native_library();
    let st = setup("native-lib", "Unrelated", "-- nothing");
    let ext = std::env::consts::DLL_EXTENSION;
    let file = format!("NativeDemo.native.{ext}");
    std::fs::copy(&lib, st.plugins.join(&file)).unwrap();
    // one the player has not allowed: it waits, and is never loaded without the answer
    std::fs::copy(&lib, st.plugins.join(format!("Stranger.native.{ext}"))).unwrap();
    let fp = omsi_plugin::native::fingerprint(&st.plugins.join(&file), None).unwrap();
    std::fs::write(&st.trust, format!("{} {fp}\n", file.to_ascii_lowercase())).unwrap();
    let broker = std::sync::Arc::new(ProcessPermissions::new(None));
    let mut g = game(&["native_frames", "native_pid"], &["native_os"]);
    let mut p = Plugins::load_with_process_permissions(
        std::slice::from_ref(&st.plugins),
        &st.hosts(),
        ProcessGrants::default(),
        broker.clone(),
    );
    assert_eq!(p.native.len(), 1, "only the allowed one");
    assert_eq!(p.native_waiting.len(), 1, "the other waits");
    let q = broker.prompt().expect("asked about the stranger");
    assert_eq!(q.plugin, "Stranger");
    assert_eq!(p.native[0].name, "NativeDemo");
    for _ in 0..3 {
        p.frame(&mut g);
    }
    assert_eq!(g.vars.get("native_frames"), Some(&3.0), "{:?}", g.messages);
    assert_eq!(g.vars.get("native_pid"), Some(&(std::process::id() as f32)));
    assert!(!g.strings.get("native_os").unwrap().is_empty());
    // the player allows the stranger once: it loads now
    broker.respond(q.id, ProcessDecision::AllowOnce);
    p.frame(&mut g);
    assert_eq!(p.native.len(), 2);
    assert!(p.native_waiting.is_empty());
    p.finalize();
}
