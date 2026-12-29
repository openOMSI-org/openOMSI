use super::*;

#[test]
fn only_a_complete_omsi_2_is_saved_even_chosen_beside_its_folder() {
    let home = std::env::temp_dir().join(format!("openomsi-setup-{}", std::process::id()));
    let not_omsi = home.join("Downloads");
    std::fs::create_dir_all(&not_omsi).unwrap();
    let was = (std::env::var_os("HOME"), std::env::var_os("USERPROFILE"));
    unsafe { std::env::set_var("HOME", &home) };
    unsafe { std::env::set_var("USERPROFILE", &home) };
    let r = config_save(not_omsi.to_string_lossy().to_string(), String::new()).unwrap();
    let written = home.join(".openomsi").join("launcher.json").exists();
    let game = home.join("Library").join("OMSI 2");
    for part in omsi_cfg::ORIGINAL_ESSENTIALS {
        let at = game.join(part);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        if at.extension().is_some() {
            std::fs::write(&at, b"").unwrap();
        } else {
            std::fs::create_dir_all(&at).unwrap();
        }
    }
    let around = [
        home.join("Library"),
        game.join("maps"),
        game.join("Omsi.exe"),
    ]
    .map(|p| config_save(p.to_string_lossy().to_string(), String::new()).unwrap());
    for (k, v) in [("HOME", was.0), ("USERPROFILE", was.1)] {
        match v {
            Some(v) => unsafe { std::env::set_var(k, v) },
            None => unsafe { std::env::remove_var(k) },
        }
    }
    assert_eq!(r["saved"], json!(false));
    assert!(!r["missing"].as_array().unwrap().is_empty());
    assert!(!written);
    for r in around {
        assert_eq!(r["saved"], json!(true));
        assert_eq!(r["config"]["root"], json!(game.to_string_lossy()));
    }
    std::fs::remove_dir_all(&home).ok();
}
