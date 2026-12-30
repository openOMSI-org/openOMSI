use super::*;

fn bytes(n: u8, b: &[u8]) -> Vec<u8> {
    assert!(b.len() < 128);
    [&[n << 3 | 2, b.len() as u8], b].concat()
}

fn manifest(files: &[(&str, &[u8])], encrypted: bool) -> Vec<u8> {
    let mut payload = Vec::new();
    for (name, data) in files {
        let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, data);
        let mut f = bytes(1, name.as_bytes());
        f.extend([2 << 3, data.len() as u8, 3 << 3, 0]);
        f.extend(bytes(5, digest.as_ref()));
        payload.extend(bytes(1, &f));
    }
    // (a folder)
    payload.extend(bytes(
        1,
        &[&bytes(1, b"Vehicles\\Paid")[..], &[3 << 3, 64]].concat(),
    ));
    let meta = [1 << 3, 7, 4 << 3, encrypted as u8];
    let mut out = Vec::new();
    for (magic, body) in [(0x71F6_17D0u32, &payload[..]), (0x1F48_12BE, &meta[..])] {
        out.extend(magic.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
    }
    out.extend(0x32C4_15ABu32.to_le_bytes());
    out
}

const ACF: &str = "\"AppState\"\n{\n\t\"appid\"\t\t\"252530\"\n\t\"installdir\"\t\t\"OMSI 2\"\n\t\"InstalledDepots\"\n\t{\n\t\t\"252531\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"11\"\n\t\t\t\"size\"\t\t\"5\"\n\t\t}\n\t\t\"300000\"\n\t\t{\n\t\t\t\"manifest\"\t\t\"22\"\n\t\t\t\"size\"\t\t\"5\"\n\t\t\t\"dlcappid\"\t\t\"300001\"\n\t\t}\n\t}\n\t\"SharedDepots\"\n\t{\n\t\t\"228990\"\t\t\"228980\"\n\t}\n}\n";

/// A Steam folder with OMSI 2 and one DLC, whose manifest is `dlc`.
fn steam(name: &str, dlc: Option<Vec<u8>>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openomsi-dlc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("steamapps/common/OMSI 2")).unwrap();
    std::fs::create_dir_all(dir.join("depotcache")).unwrap();
    std::fs::write(dir.join("steamapps/appmanifest_252530.acf"), ACF).unwrap();
    let base = manifest(&[("Vehicles\\Base\\b.o3d", b"base")], false);
    std::fs::write(dir.join("depotcache/252531_11.manifest"), base).unwrap();
    if let Some(d) = dlc {
        std::fs::write(dir.join("depotcache/300000_22.manifest"), d).unwrap();
    }
    dir
}

#[test]
fn the_files_of_a_dlc_are_paid_and_the_others_are_not() {
    let files: &[(&str, &[u8])] = &[
        ("Vehicles\\Paid\\p.bus", b"bus"),
        ("Vehicles\\Paid\\model\\p.o3d", b"paid model"),
    ];
    let dir = steam("known", Some(manifest(files, false)));
    let omsi = dir.join("steamapps/common/OMSI 2");
    let paid = Paid::look(std::slice::from_ref(&dir), &[]);
    assert!(paid.names("vehicles/PAID/p.bus") && !paid.names("Vehicles/Base/b.o3d"));
    assert!(paid.in_folder("Vehicles/Paid", &omsi) && !paid.in_folder("Vehicles/Pai", &omsi));
    // the vehicles of OMSI 2 itself, by their folder: no author speaks for them
    assert!(paid.is_base("Vehicles/Base/b.bus") && paid.is_base("vehicles\\BASE"));
    assert!(!paid.is_base("Vehicles/Bas") && !paid.is_base("Vehicles/Paid/p.bus"));
    // a copy under another name
    let copy = dir.join("mine.o3d");
    std::fs::write(&copy, b"paid model").unwrap();
    assert!(paid.has("Vehicles/Mine/mine.o3d", &copy));
    std::fs::write(&copy, b"free model").unwrap();
    assert!(!paid.has("Vehicles/Mine/mine.o3d", &copy));
    // (a player's mod right in the OMSI 2 folder)
    assert!(!paid.has("Vehicles/Free/f.bus", &omsi.join("Vehicles/Free/f.bus")));
    // found from the content folder alone, wherever Steam is
    assert!(Paid::look(&[], std::slice::from_ref(&omsi)).names("Vehicles/Paid/p.bus"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dlc_whose_files_are_not_known_keeps_the_whole_folder_back() {
    let hidden = manifest(&[("c2VjcmV0", b"x")], true);
    for (name, dlc) in [
        ("none", None),
        ("hidden", Some(hidden)),
        ("broken", Some(vec![7; 40])),
    ] {
        let dir = steam(name, dlc);
        let omsi = dir.join("steamapps/common/OMSI 2");
        let paid = Paid::look(std::slice::from_ref(&dir), &[]);
        assert!(
            paid.has("Vehicles/A/a.bus", &omsi.join("Vehicles/A/a.bus")),
            "{name}"
        );
        assert!(!paid.has("Vehicles/A/a.bus", &dir.join("mods/Vehicles/A/a.bus")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn our_own_download_notes_its_dlc() {
    let dir = std::env::temp_dir().join(format!("openomsi-dlc-note-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let look = || Paid::look(&[], std::slice::from_ref(&dir));
    let free = dir.join("Vehicles/A/a.bus");
    // one from before there was a note: nothing of that folder goes
    std::fs::write(dir.join(DOWNLOADED), "").unwrap();
    assert!(look().has("Vehicles/A/a.bus", &free));
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, b"paid model");
    note(
        &dir,
        [("maps/Paid Map/a b.o3d", 10, digest.as_ref())],
        ["Vehicles/Own/o.bus"],
    )
    .unwrap();
    // (a second download adds to it)
    note(
        &dir,
        [("Vehicles/B/b.bus", 3, &[1u8; 20][..])],
        ["Fonts/f.oft"],
    )
    .unwrap();
    let paid = look();
    // (what every OMSI 2 has is known without a note; a shared folder is nobody's own)
    assert!(paid.is_base("Vehicles/Own/x.bus") && paid.is_base("Vehicles/man_sd200/a.bus"));
    assert!(!paid.is_base("Vehicles/A/a.bus") && !paid.is_base("Fonts/f.oft"));
    assert!(!paid.names("Vehicles/Own/o.bus"));
    assert!(paid.names("Maps\\Paid map\\a b.o3d") && paid.is(b"paid model"));
    assert!(paid.names("vehicles/b/b.bus") && !paid.has("Vehicles/A/a.bus", &free));
    let _ = std::fs::remove_dir_all(&dir);
}

/// An OMSI 2 without Steam (a copy on a server, the box edition): its DLC cannot be told from
/// the rest, so nothing in its folder goes. A mod in a folder of its own does.
#[test]
fn an_omsi_2_without_steam_keeps_all_of_its_folder_back() {
    let dir = std::env::temp_dir().join(format!("openomsi-dlc-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let steam = dir.join("steam");
    let (copy, own) = (dir.join("srv/OMSI 2"), dir.join("mods"));
    let installed = steam.join("steamapps/common/OMSI 2");
    for omsi in [&copy, &installed] {
        for e in crate::ORIGINAL_ESSENTIALS {
            let p = omsi.join(e);
            if e.contains('.') {
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, "").unwrap();
            } else {
                std::fs::create_dir_all(p).unwrap();
            }
        }
    }
    std::fs::create_dir_all(&own).unwrap();
    let roots = [copy.clone(), own.clone()];
    let paid = Paid::look(&[], &roots);
    let bus = "Vehicles/A/a.bus";
    assert!(
        paid.has(bus, &copy.join(bus)) && paid.in_folder("Vehicles/A", &copy.join("Vehicles/A"))
    );
    assert!(!paid.has(bus, &own.join(bus)));
    // one that Steam installed, with no DLC: Steam's notes say so
    let acf = "\"AppState\"\n{\n\t\"installdir\"\t\t\"OMSI 2\"\n}\n";
    std::fs::write(steam.join("steamapps/appmanifest_252530.acf"), acf).unwrap();
    let paid = Paid::look(&[steam], std::slice::from_ref(&installed));
    assert!(!paid.has(bus, &installed.join(bus)));
    let _ = std::fs::remove_dir_all(&dir);
}
