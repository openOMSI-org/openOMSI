//! The game itself on the free content of `tools/test-support/free-content`: it loads the map,
//! drives the bus round a bend and draws a picture, on a computer without OMSI 2.

use omsi_net::{LanSession, Pose, WorldInfo};
use std::io::Write;
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), &to).unwrap();
        }
    }
}

/// The free content as an installation the game starts on: empty stand-ins for the original's
/// files it asks for, and pictures of one colour.
fn install(root: &Path) {
    let content = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/test-support/free-content"
    );
    copy_tree(Path::new(content), root);
    for rel in omsi_cfg::ORIGINAL_ESSENTIALS {
        let p = root.join(rel);
        if p.exists() {
            continue;
        }
        if p.extension().is_some() {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        } else {
            std::fs::create_dir_all(p).unwrap();
        }
    }
    for (file, colour) in [
        ("Texture/grass.bmp", [70, 120, 50]),
        ("Texture/sky.bmp", [120, 170, 230]),
        ("Splines/free/texture/asphalt.bmp", [70, 70, 75]),
        ("Sceneryobjects/free/texture/pole.bmp", [230, 200, 20]),
        ("Vehicles/Box/texture/body.bmp", [190, 40, 30]),
    ] {
        let p = root.join(file);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb(colour))
            .save(p)
            .unwrap();
    }
}

const LIMIT: Duration = Duration::from_secs(300);

/// A line for the log of a passing test too (`println!` shows only when a test fails).
fn say(line: &str) {
    writeln!(std::io::stderr(), "free content: {line}").unwrap();
}

/// Drive the bus round the first bend and to a halt; how the game ended, and its log. The run's
/// `trace.csv` and `frame.png` stay in `dir`, to look at.
fn drive(dir: &Path, backend: Option<&str>) -> (ExitStatus, String) {
    let _ = std::fs::remove_dir_all(dir);
    let (root, home) = (dir.join("root"), dir.join("home"));
    install(&root);
    std::fs::create_dir_all(home.join("user")).unwrap();
    // (the map in the corner would hide the bus)
    std::fs::write(home.join("user/settings.cfg"), "navigator=0\n").unwrap();
    let log = std::fs::File::create(dir.join("game.log")).unwrap();

    let mut game = Command::new(env!("CARGO_BIN_EXE_openomsi"));
    game.arg("--root")
        .arg(&root)
        .args(["--map", "maps/Loop/global.cfg"])
        .args(["--bus", "Vehicles/Box/box.bus"])
        .args(["--time", "12:00", "--weather", "Weather/Clear.owt"])
        .args(["--no-plugins", "--view", "outside"])
        .args(["--drive", "24", "--size", "640x360", "--offscreen"])
        .arg(dir.join("frame.png"))
        // seconds, throttle, brake: away, rolling, and to a halt; the wheel follows the lane
        .env("OMSI_DRIVE_PROFILE", "0 0.8 0/8 0.1 0/20 0 1")
        .env("OMSI_AUTOPILOT", "30")
        .env("OMSI_SUSP_TRACE", dir.join("trace.csv"))
        .env("OMSI_SEED", "1")
        .env("RUST_LOG", "info")
        .env("OMSI_NO_UPDATE", "1")
        // (no message box waiting for a click when the game cannot start)
        .env("OMSI_BACKGROUND", "1")
        .env("HOME", &home)
        .env("OMSI_USER_DIR", home.join("user"))
        .env("OMSI_CONTENT", home.join("content"))
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    if let Some(b) = backend {
        game.env("OMSI_BACKEND", b);
    }
    let started = Instant::now();
    let mut game = game.spawn().unwrap();
    let ended = loop {
        if let Some(status) = game.try_wait().unwrap() {
            break Some(status);
        }
        if started.elapsed() > LIMIT {
            game.kill().unwrap();
            game.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let log = String::from_utf8_lossy(&std::fs::read(dir.join("game.log")).unwrap()).into_owned();
    println!("{log}");
    let Some(status) = ended else {
        panic!("the game was still running after {LIMIT:?} and was stopped; its log is above");
    };
    say(&format!(
        "the game ran {:.0} s",
        started.elapsed().as_secs_f32()
    ));
    (status, log)
}

#[test]
fn the_bus_drives_the_free_map_without_graphics() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("free-content-drive");
    let (status, log) = drive(&dir, Some("noop"));
    assert!(status.success(), "the game ended with {status}");
    assert!(
        log.contains("2 objects") && log.contains(", 0 unresolved"),
        "the map's objects"
    );

    // t,x,y,z,vz,kmh,wheel,compression,rate,load,ground_z,on_ground
    let rows: Vec<Vec<f64>> = std::fs::read_to_string(dir.join("trace.csv"))
        .unwrap()
        .lines()
        .skip(1)
        .map(|l| l.split(',').map(|v| v.parse().unwrap()).collect())
        .collect();
    // (the first second: the bus settles on its springs)
    for r in rows.iter().filter(|r| r[0] > 1.0) {
        assert!((r[10] - 0.1).abs() < 0.02, "a wheel off the road: {r:?}");
    }
    let (first, last) = (&rows[0], &rows[rows.len() - 1]);
    let fastest = rows.iter().map(|r| r[5]).fold(0.0, f64::max);
    say(&format!(
        "driven without graphics from ({:.0}, {:.0}) to ({:.0}, {:.0}), fastest {fastest:.0} km/h, {} rows on the road",
        first[1],
        first[2],
        last[1],
        last[2],
        rows.len()
    ));
    assert!(
        last[2] > first[2] + 100.0 && last[1] > first[1] + 20.0,
        "round the first bend"
    );
    assert!(
        fastest > 15.0 && last[5] < 1.0,
        "driven and braked to a halt"
    );
}

#[test]
fn a_picture_shows_the_bus_on_the_free_map() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("free-content-frame");
    let (status, log) = drive(&dir, None);
    let no_adapter = log.contains("no graphics adapter that can draw the game was found");
    if no_adapter && !omsi_cfg::flags::OMSI_TEST_NEEDS_FRAME.is_set() {
        say("the picture was NOT drawn: this computer has no graphics adapter that can draw it");
        return;
    }
    assert!(status.success(), "the game ended with {status}");

    let picture = image::open(dir.join("frame.png")).unwrap().to_rgb8();
    let pixels = || picture.pixels().map(|p| p.0.map(u32::from));
    let red = pixels()
        .filter(|[r, g, b]| *r > 60 && *r > 2 * g && *r > 2 * b)
        .count();
    let green = pixels().filter(|[r, g, b]| g > r && g > b).count();
    let adapter = log.lines().find_map(|l| l.split("adapter: ").nth(1));
    say(&format!(
        "{red} pixels of the red bus, {green} of the grass, drawn by {}",
        adapter.unwrap_or("an unnamed adapter")
    ));
    assert!(
        red > 1000 && green > 1000,
        "the picture shows no bus on a green ground"
    );
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Through the server's own loop: nothing in it may take a game's command away unread.
#[test]
fn a_dedicated_server_receives_what_a_game_sends() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("free-content-server");
    let _ = std::fs::remove_dir_all(&dir);
    let (root, home) = (dir.join("root"), dir.join("home"));
    install(&root);
    std::fs::create_dir_all(home.join("user")).unwrap();
    // (below the ports the system hands out, which another program could get in between)
    let first = 20000 + (std::process::id() % 1000) as u16 * 10;
    let mut free = (first..).filter(|&p| {
        let at = ("0.0.0.0", p);
        UdpSocket::bind(at).is_ok() && TcpListener::bind(at).is_ok()
    });
    let (port, web) = (free.next().unwrap(), free.next().unwrap());
    let cfg = dir.join("server.cfg");
    std::fs::write(
        &cfg,
        format!(
            "map = maps/Loop/global.cfg\nweather = Weather/Clear.owt\nport = {port}\nweb_port = {web}\n\
             tunnel = 0\npublic_address = off\nspeed_limit_kmh = 60\n"
        ),
    )
    .unwrap();
    let log = std::fs::File::create(dir.join("server.log")).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_openomsi"))
            .arg("--root")
            .arg(&root)
            .arg("--server")
            .arg(&cfg)
            .env("RUST_LOG", "info")
            .env("OMSI_NO_BRIDGE", "1")
            .env("OMSI_NO_UPDATE", "1")
            .env("OMSI_BACKGROUND", "1")
            .env("HOME", &home)
            .env("OMSI_USER_DIR", home.join("user"))
            .env("OMSI_CONTENT", home.join("content"))
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap(),
    );
    let said = || std::fs::read_to_string(dir.join("server.log")).unwrap_or_default();
    let started = Instant::now();
    while !said().contains("server: running") {
        assert!(
            server.0.try_wait().unwrap().is_none() && started.elapsed() < LIMIT,
            "the server did not start:\n{}",
            said()
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    let mut game = LanSession::join(
        &format!("127.0.0.1:{port}"),
        "Driver",
        WorldInfo::default(),
        Duration::from_millis(10),
    )
    .unwrap();
    let started = Instant::now();
    let mut asked = 0;
    let mut answer = None;
    while answer.is_none() && started.elapsed() < Duration::from_secs(20) {
        game.tick(0.05, &Pose::default());
        // (once a second: a datagram may be lost)
        if game.connected && started.elapsed().as_secs() >= asked {
            game.command(1, "speed-limit?");
            asked = started.elapsed().as_secs() + 1;
        }
        let heard = game.take_commands().into_iter().map(|(_, text)| text);
        answer = heard.into_iter().find(|t| t.starts_with("speed-limit "));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(game.connected, "the game never got in:\n{}", said());
    assert_eq!(answer.as_deref(), Some("speed-limit 60"), "{}", said());
}
