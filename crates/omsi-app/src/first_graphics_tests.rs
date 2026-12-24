use super::{first_start, merge, take};
use clap::Parser;
use omsi_launcher_lib::auto_setup::Change;
use serde_json::json;

#[test]
fn a_player_who_played_before_is_no_first_start() {
    let dir = std::env::temp_dir().join(format!("openomsi-first-start-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("cache")).unwrap();
    assert!(first_start(&dir));
    std::fs::create_dir_all(dir.join("sessions")).unwrap();
    assert!(!first_start(&dir));
    std::fs::remove_dir_all(dir.join("sessions")).unwrap();
    std::fs::write(dir.join("cache").join("load-times.json"), "{}").unwrap();
    assert!(!first_start(&dir));
    std::fs::remove_file(dir.join("cache").join("load-times.json")).unwrap();
    std::fs::write(dir.join("settings.cfg"), "").unwrap();
    assert!(!first_start(&dir));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_options_brought_from_omsi_2_stay() {
    let preset = [
        ("graphics", json!("vanilla")),
        ("anisotropy", json!(2)),
        ("mirror_size", json!(128)),
    ]
    .map(|(key, to)| Change {
        key: key.into(),
        from: json!(null),
        to,
    });
    let mut imported = json!({"imported_from_omsi": true, "anisotropy": 16, "mirror_size": 512});
    merge(&mut imported, &preset);
    assert_eq!(
        (
            &imported["graphics"],
            &imported["anisotropy"],
            &imported["mirror_size"]
        ),
        (&json!("vanilla"), &json!(16), &json!(512))
    );
    let mut fresh = json!({"anisotropy": 8});
    merge(&mut fresh, &preset);
    assert_eq!(fresh["anisotropy"], json!(2));
}

#[test]
fn the_first_picture_is_drawn_with_the_preset() {
    let mut app = crate::assemble_app(
        crate::cli::Args::parse_from(["openomsi"]),
        crate::settings::Settings::from_text("graphics=vanilla_plus\nmirror_size=256\n"),
    );
    take(
        &mut app,
        crate::settings::Settings::from_text(
            "graphics=vanilla\nmirror_size=128\nrain_quality=low\n",
        ),
    );
    assert!(app.args.session_settings.classic);
    assert_eq!(app.args.session_settings.mirror_size, 128);
    assert_eq!(
        app.session.spray.graphics,
        crate::scene::host::GraphicsKind::Classic
    );
    let mut app = crate::assemble_app(
        crate::cli::Args::parse_from(["openomsi"]),
        crate::settings::Settings::from_text("graphics=vanilla_plus\n"),
    );
    take(
        &mut app,
        crate::settings::Settings::from_text("graphics=enhanced\n"),
    );
    assert!(app.args.session_settings.enhanced);
    assert!(app.session.sky.look.enhanced);
    assert_eq!(
        app.session.spray.graphics,
        crate::scene::host::GraphicsKind::Enhanced
    );
}
