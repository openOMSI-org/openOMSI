//! The game itself on the free content of `tools/test-support/free-content`: it loads the map,
//! drives the bus round a bend and draws a picture, on a computer without OMSI 2.

use std::path::{Path, PathBuf};
use std::process::Command;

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

#[test]
fn the_bus_drives_the_free_map_and_a_picture_shows_it() {
    // (kept after the run, to look at)
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("free-content");
    let _ = std::fs::remove_dir_all(&dir);
    let (root, home) = (dir.join("root"), dir.join("home"));
    install(&root);
    std::fs::create_dir_all(home.join("user")).unwrap();
    // (the map in the corner would hide the bus)
    std::fs::write(home.join("user/settings.cfg"), "navigator=0\n").unwrap();
    let (picture, trace) = (dir.join("frame.png"), dir.join("trace.csv"));

    let out = Command::new(env!("CARGO_BIN_EXE_openomsi"))
        .arg("--root")
        .arg(&root)
        .args([
            "--map",
            "maps/Loop/global.cfg",
            "--bus",
            "Vehicles/Box/box.bus",
        ])
        .args([
            "--time",
            "12:00",
            "--weather",
            "Weather/Clear.owt",
            "--no-plugins",
            "--view",
            "outside",
        ])
        .args(["--drive", "24", "--size", "640x360", "--offscreen"])
        .arg(&picture)
        // seconds, throttle, brake: away, rolling, and to a halt; the wheel follows the lane
        .env("OMSI_DRIVE_PROFILE", "0 0.8 0/8 0.1 0/20 0 1")
        .env("OMSI_AUTOPILOT", "30")
        .env("OMSI_SUSP_TRACE", &trace)
        .env("OMSI_SEED", "1")
        .env("RUST_LOG", "info")
        .env("OMSI_NO_UPDATE", "1")
        // (no message box waiting for a click when the game cannot start)
        .env("OMSI_BACKGROUND", "1")
        .env("HOME", &home)
        .env("OMSI_USER_DIR", home.join("user"))
        .env("OMSI_CONTENT", home.join("content"))
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    println!("{log}");
    assert!(out.status.success(), "the game ended with {}", out.status);
    assert!(
        log.contains("2 objects") && log.contains(", 0 unresolved"),
        "the map's objects"
    );

    // t,x,y,z,vz,kmh,wheel,compression,rate,load,ground_z,on_ground
    let rows: Vec<Vec<f64>> = std::fs::read_to_string(&trace)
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
    println!(
        "free content: from ({:.0}, {:.0}) to ({:.0}, {:.0}), fastest {fastest:.0} km/h, {} rows on the road",
        first[1],
        first[2],
        last[1],
        last[2],
        rows.len()
    );
    assert!(
        last[2] > first[2] + 100.0 && last[1] > first[1] + 20.0,
        "round the first bend"
    );
    assert!(
        fastest > 15.0 && last[5] < 1.0,
        "driven and braked to a halt"
    );

    let picture = image::open(&picture).unwrap().to_rgb8();
    let red = picture
        .pixels()
        .filter(|p| p[0] > 80 && p[0] > 2 * p[1] && p[0] > 2 * p[2])
        .count();
    let green = picture
        .pixels()
        .filter(|p| p[1] > p[0] && p[1] > p[2])
        .count();
    println!("free content: {red} pixels of the red bus, {green} of the grass");
    assert!(
        red > 1000 && green > 1000,
        "the picture shows no bus on a green ground"
    );
}
