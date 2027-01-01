use super::*;

#[test]
fn a_mods_lowercase_texture_folder_does_not_hide_the_originals() {
    // A mod ships `Vehicles/Pack/texture/..` (a livery) next to the original pack's
    // `Vehicles/Pack/Texture/..`: a file asked for from the mod's folder is found in the
    // original's, whatever the case of the folder, as on a case-insensitive file system
    let t = std::env::temp_dir().join(format!("omsi-cfg-mirror-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (mods, omsi) = (t.join("mods"), t.join("omsi"));
    std::fs::create_dir_all(mods.join("Vehicles/Pack/texture")).unwrap();
    std::fs::create_dir_all(omsi.join("Vehicles/Pack/Texture")).unwrap();
    std::fs::write(omsi.join("Vehicles/Pack/Texture/black.dds"), b"x").unwrap();
    let roots = vec![mods.clone(), omsi.clone()];
    let mirrored = mirrored_base(&mods.join("Vehicles/Pack/texture"), &omsi, &roots).unwrap();
    assert_eq!(mirrored, omsi.join("Vehicles/Pack/Texture"));
    assert!(resolve_existing(&mirrored, &["black.dds"]).is_some());
    // a folder the other root does not have keeps the plain spelling
    let none = mirrored_base(&mods.join("Vehicles/Other/texture"), &omsi, &roots).unwrap();
    assert_eq!(none, omsi.join("Vehicles/Other/texture"));
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn a_folder_spelled_twice_hides_neither_ones_content() {
    // An add-on unpacked beside the original folders leaves `Maps` with the new map next
    // to the `maps` holding all the others. Both spellings lower-case to one key, and the
    // listing used to keep whichever the file system happened to read last - the stock
    // maps then went missing (`missing: maps/Grundorf/global.cfg`).
    let t = std::env::temp_dir().join(format!("omsi-cfg-case-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    std::fs::create_dir_all(t.join("maps/Grundorf")).unwrap();
    if t.join("Maps").exists() {
        // a case-insensitive file system cannot hold both spellings, so there is nothing
        // to tell apart here
        std::fs::remove_dir_all(&t).unwrap();
        return;
    }
    std::fs::create_dir_all(t.join("Maps/Keedlestone 1.8")).unwrap();
    std::fs::write(t.join("maps/Grundorf/global.cfg"), b"x").unwrap();
    std::fs::write(t.join("Maps/Keedlestone 1.8/global.cfg"), b"x").unwrap();
    content_changed();

    // each map is found under the spelling the file asks for, whichever folder holds it
    assert_eq!(
        resolve_existing(&t, &["maps", "Grundorf", "global.cfg"]),
        Some(t.join("maps/Grundorf/global.cfg")),
    );
    assert_eq!(
        resolve_existing(&t, &["maps", "Keedlestone 1.8", "global.cfg"]),
        Some(t.join("Maps/Keedlestone 1.8/global.cfg")),
    );
    // and the capitalised spelling reaches the lower-case folder just as well
    assert_eq!(
        resolve_existing(&t, &["Maps", "Grundorf", "global.cfg"]),
        Some(t.join("maps/Grundorf/global.cfg")),
    );
    // a name neither folder has is still absent
    assert_eq!(
        resolve_existing(&t, &["maps", "Nowhere", "global.cfg"]),
        None
    );

    std::fs::remove_dir_all(&t).unwrap();
    content_changed();
}

#[test]
fn writable_check() {
    let tmp = std::env::temp_dir();
    assert!(is_writable(&tmp));
    let nonexistent = tmp.join("nonexistent_subfolder_xyz_123");
    assert!(!is_writable(&nonexistent));
}

#[test]
fn applications_folder_is_no_content_folder() {
    assert!(is_programs_folder(Path::new("/Users/x/Applications")));
    assert!(!is_programs_folder(Path::new("/Users/x/Games/openOMSI")));
    // content an older version installed there stays in use
    let dir = std::env::temp_dir()
        .join(format!("omsi-apps-{}", std::process::id()))
        .join("Applications");
    std::fs::create_dir_all(dir.join("Mods")).unwrap();
    std::fs::create_dir_all(dir.join("Vehicles")).unwrap();
    std::fs::create_dir_all(dir.join("maps").join("Grundorf")).unwrap();
    std::fs::write(dir.join("Mods").join("README.txt"), b"x").unwrap();
    std::fs::write(dir.join("maps").join("Grundorf").join("laststn.osn"), b"x").unwrap();
    assert!(is_programs_folder(&dir));
    std::fs::create_dir_all(dir.join("Vehicles").join("MAN_SD200")).unwrap();
    assert!(!is_programs_folder(&dir));
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn own_inputs_outlive_the_program_folder() {
    let t = std::env::temp_dir().join(format!("omsi-own-inputs-{}", std::process::id()));
    let own = t.join("home").join("Inputs").join("keyboard.cfg");
    let (first, second) = (
        t.join("openOMSI-0.2.38").join("keyboard.cfg"),
        t.join("openOMSI-0.2.39").join("keyboard.cfg"),
    );
    std::fs::create_dir_all(first.parent().unwrap()).unwrap();
    std::fs::create_dir_all(second.parent().unwrap()).unwrap();
    let at = |p: &Path, secs: u64| {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap()
    };
    assert_eq!(newest([Some(own.clone()), Some(first.clone())]), None);
    std::fs::write(&first, b"[game]\nsim_pause\n25\n0\n").unwrap();
    std::fs::write(&second, b"[game]\n").unwrap();
    at(&first, 2_000_000_000);
    at(&second, 1_000_000_000);
    let found = newest([None, Some(second.clone()), Some(first.clone())]).unwrap();
    assert_eq!(found, first);
    adopt_input(&own, &found);
    assert_eq!(std::fs::read(&own).unwrap(), b"[game]\nsim_pause\n25\n0\n");
    std::fs::write(&own, b"[game]\nsim_pause\n26\n0\n").unwrap();
    adopt_input(&own, &second);
    assert_eq!(std::fs::read(&own).unwrap(), b"[game]\nsim_pause\n26\n0\n");
    at(&own, 2_000_000_000);
    assert_eq!(
        newest([Some(own.clone()), Some(first.clone())]),
        Some(own.clone())
    );
    at(&first, 2_000_000_001);
    assert_eq!(
        newest([Some(own.clone()), Some(first.clone())]),
        Some(first.clone())
    );
    assert_eq!(std::fs::read_dir(own.parent().unwrap()).unwrap().count(), 1);
    std::fs::remove_dir_all(&t).unwrap();
    std::fs::create_dir_all(t.join("openOMSI-0.2.38")).unwrap();
    std::fs::write(t.join("openOMSI-0.2.38").join("openomsi.exe"), b"x").unwrap();
    std::fs::create_dir_all(t.join("photos")).unwrap();
    assert_eq!(
        sibling_installs(&t.join("openOMSI-0.2.40")),
        vec![t.join("openOMSI-0.2.38")]
    );
    std::fs::remove_dir_all(&t).unwrap();
    assert_eq!(
        content_folder_of_program(Path::new("/x/Games/openOMSI.app/Contents/MacOS/openomsi")),
        Some(PathBuf::from("/x/Games"))
    );
    assert_eq!(
        content_folder_of_program(Path::new("/x/openOMSI-0.2.38/openomsi.exe")),
        Some(PathBuf::from("/x/openOMSI-0.2.38"))
    );
}

#[test]
fn a_chosen_content_folder_starts_with_the_controls_in_use() {
    let t = std::env::temp_dir().join(format!("omsi-chosen-inputs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (user, own) = (t.join("user"), t.join("chosen").join("Inputs"));
    std::fs::create_dir_all(user.join("profiles").join("Wheel")).unwrap();
    std::fs::write(user.join("gamectrler.cfg"), b"wheel").unwrap();
    std::fs::write(user.join("keyboard.cfg"), b"keys").unwrap();
    std::fs::write(user.join("button_slots.cfg"), b"slots").unwrap();
    std::fs::write(user.join("profiles.json"), b"{}").unwrap();
    let profile = Path::new("profiles").join("Wheel").join("gamectrler.cfg");
    std::fs::write(user.join(&profile), b"profile").unwrap();
    let from = [user.clone(), t.join("none")];
    let read = |p: &Path| std::fs::read(own.join(p)).unwrap();

    adopt_inputs_folder(&own, &from);
    assert_eq!(read(Path::new("gamectrler.cfg")), b"wheel");
    assert_eq!(read(Path::new("keyboard.cfg")), b"keys");
    assert_eq!(read(Path::new("button_slots.cfg")), b"slots");
    assert_eq!(read(Path::new("profiles.json")), b"{}");
    assert_eq!(read(&profile), b"profile");

    std::fs::remove_dir_all(&own).unwrap();
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("keyboard.cfg"), b"kept").unwrap();
    adopt_inputs_folder(&own, &from);
    assert_eq!(read(Path::new("keyboard.cfg")), b"kept");
    assert_eq!(read(Path::new("gamectrler.cfg")), b"wheel");
    assert!(!own.join("profiles.json").exists());
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn adopted_controllers_come_with_their_button_numbers() {
    let t = std::env::temp_dir().join(format!("omsi-chosen-slots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (user, program) = (t.join("user"), t.join("program"));
    let from = [user.clone(), program.clone()];
    let put = |dir: &Path, name: &str, text: &str, secs: u64| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(name), text).unwrap();
        std::fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    };
    let read = |dir: &Path, name: &str| std::fs::read_to_string(dir.join(name)).ok();
    put(&user, "gamectrler.cfg", "user", 2_000);
    put(&user, "button_slots.cfg", "user numbers", 1_000);
    put(&program, "button_slots.cfg", "program numbers", 3_000);

    let pressed = t.join("pressed");
    put(&pressed, "button_slots.cfg", "new numbers", 4_000);
    adopt_inputs_folder(&pressed, &from);
    assert_eq!(read(&pressed, "gamectrler.cfg").unwrap(), "user");
    assert_eq!(read(&pressed, "button_slots.cfg").unwrap(), "user numbers");

    let set_up = t.join("set-up");
    put(&set_up, "gamectrler.cfg", "set up here", 1_000);
    adopt_inputs_folder(&set_up, &from);
    assert_eq!(read(&set_up, "gamectrler.cfg").unwrap(), "set up here");
    assert_eq!(read(&set_up, "button_slots.cfg"), None);

    std::fs::remove_file(program.join("button_slots.cfg")).unwrap();
    put(&program, "gamectrler.cfg", "program", 5_000);
    let fresh = t.join("fresh");
    adopt_inputs_folder(&fresh, &from);
    assert_eq!(read(&fresh, "gamectrler.cfg").unwrap(), "program");
    assert_eq!(read(&fresh, "button_slots.cfg").unwrap(), "user numbers");
    std::fs::remove_dir_all(&t).unwrap();
}

#[test]
fn keywords() {
    assert_eq!(keyword_of("[mesh]"), Some("mesh"));
    assert_eq!(keyword_of("\t[mesh]"), None);
    assert_eq!(keyword_of("        [NightMapMode]"), None);
    assert_eq!(keyword_of("[mesh] "), None);
    assert_eq!(keyword_of("[busstop] macht aus dem Objekt"), None);
    assert_eq!(keyword_of("[coupling_front] / [coupling_back]"), None);
    // the original's spelling counts for its own keywords …
    assert_eq!(keyword_of("[matl_noZwrite]"), Some("matl_noZwrite"));
    assert_eq!(keyword_of("[matl_nozWrite]"), None);
    assert_eq!(keyword_of("[NoDistanceCheck]"), None);
    assert_eq!(keyword_of("[Mesh]"), None);
    assert_eq!(keyword_of("[LOD]"), Some("LOD"));
    assert_eq!(keyword_of("[lod]"), None);
    // … not for the rest
    assert_eq!(
        keyword_of("[Infosystem_Busstop]"),
        Some("Infosystem_Busstop")
    );
    // .hof: spreadsheet exports
    assert_eq!(
        keyword_with("[global_strings]\t\t\t", KeywordRule::TrimEnd),
        Some("global_strings")
    );
    assert_eq!(keyword_with("[end]\"\t", KeywordRule::TrimEnd), Some("end"));
    assert_eq!(keyword_with("\t[end]", KeywordRule::TrimEnd), None);
    assert_eq!(keyword_of("[global_strings]\t"), None);
    // ailists.cfg
    assert_eq!(
        keyword_with("[AIGroup_2]", KeywordRule::AnyCase),
        Some("AIGroup_2")
    );
    assert_eq!(keyword_with(" [aigroup_2]", KeywordRule::AnyCase), None);
    for k in keywords::MIXED_CASE.iter().chain(keywords::LOWER_CASE) {
        assert_eq!(omsi_spelling(&k.to_ascii_uppercase()), Some(*k));
    }
}

/// The stock files' indented keywords are the original's help texts and switched-off
/// blocks: the SD202 cabin's `[exit]` help line adds no exit.
#[test]
fn indented_help_text() {
    let text = "\t[entry]\t\tdefiniert Eingang\r\n\t[exit]\r\n\tnum\t\tanalog f\u{fc}r Ausgang\r\n\r\n###\r\n[exit]\r\n20\r\n";
    let f = CfgFile::from_str("passengercabin.cfg", text);
    let mut r = f.reader();
    assert_eq!(r.next_keyword().as_deref(), Some("exit"));
    assert_eq!(r.i32(), 20);
    assert_eq!(r.next_keyword(), None);
}

#[test]
fn disabled_blocks() {
    let text = "[mesh]\na.o3d\n-<DISABLED>-\n[mesh]\nb.o3d\n-<ENABLED>-\n[mesh]\n-<DISABLED>-\n[mesh]\nd.o3d\n";
    let f = CfgFile::from_str("model.cfg", text);
    let mut r = f.reader().disabled_blocks();
    let mut meshes = Vec::new();
    while let Some(k) = r.next_keyword() {
        assert_eq!(k, "mesh");
        meshes.push(r.str().to_string());
    }
    // a marker read as a parameter is a parameter; an unclosed block runs to the end
    assert_eq!(meshes, vec!["a.o3d", "-<DISABLED>-", "d.o3d"]);
    // loaders without the feature see the blocks
    let mut r = f.reader();
    let mut n = 0;
    while r.next_keyword().is_some() {
        n += 1;
    }
    assert_eq!(n, 4);
    let f = CfgFile::from_str(
        "model.cfg",
        "-<DISABLED>-\n[mesh]\nx\n -<ENABLED>-\n[mesh]\ny\n",
    );
    assert_eq!(f.reader().disabled_blocks().next_keyword(), None);
}

#[test]
fn bare_tokens() {
    let text = "[new_attachment]\n\ntext\n[complexity]\n2\n\nattach_trans\n1\n2\n3\n\tattach_rot_x\nAttach_rot_y\n";
    let f = CfgFile::from_str("x.sco", text);
    let mut r = f.reader();
    const T: &[&str] = &["attach_trans", "attach_rot_x", "attach_rot_y"];
    assert_eq!(
        r.next_entry(T),
        Some(Entry::Keyword("new_attachment".into()))
    );
    assert_eq!(r.next_entry(T), Some(Entry::Keyword("complexity".into())));
    assert_eq!(r.i32(), 2);
    assert_eq!(r.next_entry(T), Some(Entry::Token("attach_trans")));
    assert_eq!(r.f32s::<3>(), [1.0, 2.0, 3.0]);
    assert_eq!(r.next_entry(T), None);
}

#[test]
fn until_follows_the_rule() {
    let f = CfgFile::from_str("x.owt", "[description]\na\n[END]\n[end] \nb\n[end]\nc\n");
    let mut r = f.reader();
    r.next_keyword();
    assert_eq!(r.until("[end]"), vec!["a", "[END]", "[end] ", "b"]);
    let f = CfgFile::from_str("x.hof", "[addbusstop_list]\na\t\n[end]\t\t\nc\n");
    let mut r = f.reader().with_rule(KeywordRule::TrimEnd);
    r.next_keyword();
    assert_eq!(r.until("[end]"), vec!["a\t"]);
    assert_eq!(r.str(), "c");
}

#[test]
fn windows_paths() {
    assert_eq!(
        windows_components("texture\\anz-oben.jpg."),
        vec!["texture", "anz-oben.jpg"]
    );
    assert_eq!(
        windows_components(" ..\\..\\Model.\\a.o3d . "),
        vec!["..", "..", "Model", "a.o3d"]
    );
    assert_eq!(
        windows_components("\\Splines//x\\.\\y.sli"),
        vec!["Splines", "x", "y.sli"]
    );
    assert_eq!(windows_components("Folder..\\x"), vec!["Folder.", "x"]);
    assert_eq!(windows_components("Folder.\\"), vec!["Folder"]);
    assert_eq!(
        windows_components("str_gehweg02.bmp "),
        vec!["str_gehweg02.bmp"]
    );
    assert_eq!(windows_components(""), Vec::<&str>::new());
    assert_eq!(
        windows_components("a\\.. \\...\\. .\\b.bmp"),
        vec!["a", "b.bmp"]
    );
    let dir = std::env::temp_dir().join(format!("omsi-cfg-paths-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Texture").join("Bahn\u{fc}bergang")).unwrap();
    std::fs::write(
        dir.join("Texture")
            .join("Bahn\u{fc}bergang")
            .join("anz-oben.jpg"),
        b"x",
    )
    .unwrap();
    let p = resolve_path(
        &dir.join("model"),
        "..\\TEXTURE.\\BAHN\u{dc}BERGANG/Anz-Oben.JPG. ",
    );
    assert!(vfs::is_file(&p), "{}", p.display());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn reader() {
    let f = CfgFile::from_str("x.cfg", "hello\r\n[mesh]\r\na.o3d\r\n\r\n[LOD]\r\n0.5\r\n");
    let mut r = f.reader();
    assert_eq!(r.next_keyword().as_deref(), Some("mesh"));
    assert_eq!(r.str(), "a.o3d");
    assert_eq!(r.next_keyword().as_deref(), Some("lod"));
    assert_eq!(r.f32(), 0.5);
    assert_eq!(r.next_keyword(), None);
}

#[test]
fn utf16() {
    let mut b = vec![0xFF, 0xFE];
    for c in "[name]\r\nGrundorf".encode_utf16() {
        b.extend_from_slice(&c.to_le_bytes());
    }
    let f = CfgFile::from_bytes("g.cfg", &b);
    assert_eq!(f.lines, vec!["[name]", "Grundorf"]);
}

/// A pack dropped into `Mods/` is used where it lies, before the content folder's own tree
/// (#2135): nothing is copied into the tree, the launcher's own folders are not mods, and a
/// pack that kept its own folder inside is used from that folder.
#[test]
fn a_mod_folder_in_mods_is_a_content_root_of_its_own() {
    let dir = std::env::temp_dir().join(format!("omsi-mod-roots-{}", std::process::id()));
    let content = dir.join("content");
    let w = |rel: &str, bytes: &[u8]| {
        let f = content.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, bytes).unwrap();
    };
    w("Vehicles/Stock/stock.bus", b"stock");
    w("Mods/MyBus/Vehicles/ModBus/bus.bus", b"mod");
    w("Mods/MyBus/Vehicles/ModBus/Sound/sound.cfg", b"cfg");
    // unzipped with its own folder inside
    w("Mods/SomeMap/SomeMap/maps/M/global.cfg", b"map");
    // the launcher's own folders are not mods
    w("Mods/installed/Vehicles/Old/old.bus", b"old");
    w("Mods/waiting/Vehicles/Waiting/w.bus", b"w");
    w("Mods/disabled/Off/Vehicles/Off/off.bus", b"off");
    w("Mods/replaced/Over/Fonts/a.oft", b"original");
    w("Mods/README.txt", b"readme");

    let roots = mod_dirs(&content);
    assert_eq!(
        roots,
        vec![
            content.join("Mods/MyBus"),
            content.join("Mods/SomeMap/SomeMap")
        ]
    );

    let added = mount_mod_dirs(&content);
    assert_eq!(added, roots);
    add_content_root(content.clone());
    // the mod's bus is found, the stock one as well, and the mod is searched first
    assert_eq!(
        find_in_roots("Vehicles/ModBus/bus.bus")
            .unwrap()
            .1
            .file_name()
            .unwrap(),
        "bus.bus"
    );
    assert!(
        find_in_roots("Vehicles/ModBus/bus.bus")
            .unwrap()
            .0
            .starts_with(content.join("Mods/MyBus"))
    );
    assert!(
        find_in_roots("Vehicles/Stock/stock.bus")
            .unwrap()
            .0
            .starts_with(&content)
    );
    // the map inside the pack's own folder
    assert!(
        find_in_roots("maps/M/global.cfg")
            .unwrap()
            .1
            .starts_with(content.join("Mods/SomeMap/SomeMap"))
    );
    // nothing of the launcher's own folders
    assert!(find_in_roots("Vehicles/Old/old.bus").is_none());
    assert!(find_in_roots("Vehicles/Waiting/w.bus").is_none());
    assert!(find_in_roots("Vehicles/Off/off.bus").is_none());

    for r in &roots {
        remove_content_root(r);
    }
    remove_content_root(&content);
    std::fs::remove_dir_all(&dir).ok();
    content_changed();
}

/// A folder of a mod whose only child is one the game has at the top of a content root is a
/// mod itself (`Mods/Winter/Texture/...` and `Mods/Audio/Sounds/...` lie at the mod folder,
/// not at the inner content folder).
#[test]
fn a_mod_folder_with_one_top_level_name_is_its_own_root() {
    let dir = std::env::temp_dir().join(format!("omsi-mod-top-{}", std::process::id()));
    let content = dir.join("content");
    std::fs::create_dir_all(content.join("Mods/Winter").join("Texture")).unwrap();
    std::fs::write(
        content.join("Mods/Winter").join("Texture").join("snow.dds"),
        b"dds",
    )
    .unwrap();
    std::fs::create_dir_all(content.join("Mods/Audio").join("Sounds")).unwrap();
    std::fs::write(
        content.join("Mods/Audio").join("Sounds").join("engine.wav"),
        b"wav",
    )
    .unwrap();
    assert_eq!(
        mod_dirs(&content),
        vec![content.join("Mods/Audio"), content.join("Mods/Winter")]
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A name the listings of every root lack is missing without a look on the disk, read as
/// Windows reads it (any case, either separator); a name a higher root's copy of the folder
/// has, a path with `..` or one outside the roots is left to the disk; a file that came
/// after the listing was taken is found once the content is marked changed.
#[test]
fn a_name_no_listing_holds_is_surely_missing() {
    let dir = std::env::temp_dir().join(format!("omsi-surely-missing-{}", std::process::id()));
    let (install, modded) = (dir.join("install"), dir.join("mod"));
    let w = |f: PathBuf| {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"x").unwrap();
    };
    let tex = |root: &Path| {
        root.join("Sceneryobjects")
            .join("SurelyMissing")
            .join("Texture")
    };
    w(tex(&install).join("Ampel.BMP"));
    w(tex(&modded).join("Winter").join("b.dds"));
    let roots = [modded.clone(), install.clone()];
    let base = tex(&install);
    let missing =
        |rel: &str| missing_from_listings(&base, rel, &roots, &mut ListingsSeen::default());
    // (another test's `content_changed` may drop a listing between two steps of one look)
    let surely = |rel: &str| (0..20).any(|_| missing(rel));
    // folders made a moment ago: their listings may lack what is still being written
    assert!(!missing("c.bmp"));
    age_folders(&dir);
    content_changed();
    assert!(!missing("Ampel.BMP"));
    assert!(!missing("ampel.bmp"));
    assert!(!missing("winter/B.DDS"));
    assert!(!missing("Winter\\b.dds"));
    assert!(surely("Winter/ampel.bmp"));
    assert!(surely("WinterSnow\\ampel.bmp"));
    assert!(surely("c.bmp"));
    assert!(!missing("../Texture/c.bmp"));
    assert!(!missing_from_listings(
        &dir.join("elsewhere"),
        "c.bmp",
        &roots,
        &mut ListingsSeen::default()
    ));
    // the disk answers the same for every name the listings call missing
    for rel in ["Winter/ampel.bmp", "c.bmp"] {
        assert!(!resolve_path(&base, rel).exists(), "{rel}");
    }
    // a file that came after the listing, with no `content_changed`: its folder changed, and
    // the disk is asked
    w(base.join("c.bmp"));
    assert!(!missing("C.bmp"));
    std::fs::remove_dir_all(&dir).ok();
}

/// Sets every folder under `dir` an hour back, as content installed long before a start.
fn age_folders(dir: &Path) {
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            age_folders(&e.path());
        }
    }
    #[cfg(windows)]
    let f = {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_BACKUP_SEMANTICS: a folder opened as a file
        std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000)
            .open(dir)
    };
    #[cfg(not(windows))]
    let f = std::fs::File::open(dir);
    f.unwrap().set_modified(then).unwrap();
}

/// A mod that patches an installed pack and adds buses to it (#4931): the bus it replaces is
/// read from the mod, and so are the files the mod gives that bus, while a bus of the pack the
/// mod leaves alone keeps the installation's files (another version of the pack, as a map
/// bundles one, must not lend single files to it).
#[test]
fn a_mod_that_adds_buses_to_a_pack_still_replaces_its_files() {
    let dir = std::env::temp_dir().join(format!("omsi-pack-patch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (content, omsi) = (dir.join("content"), dir.join("omsi"));
    let w = |root: &Path, rel: &str| {
        let f = root.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"x").unwrap();
    };
    for rel in [
        "Vehicles/Pack/A.bus",
        "Vehicles/Pack/B.bus",
        "Vehicles/Pack/model/a.cfg",
        "Vehicles/Pack/model/b.cfg",
        "Vehicles/Pack/sound/a.cfg",
    ] {
        w(&omsi, rel);
    }
    for rel in [
        "Vehicles/Pack/A.bus",
        "Vehicles/Pack/Extra.bus",
        "Vehicles/Pack/model/a.cfg",
        "Vehicles/Pack/model/b.cfg",
    ] {
        w(&content, rel);
    }
    add_content_root(content.clone());
    add_content_root(omsi.clone());

    // the bus the mod replaces comes from the mod, as `--bus` gives it from the installation
    let bus = resolve_path(&omsi, "Vehicles/Pack/A.bus");
    assert_eq!(bus, content.join("Vehicles/Pack/A.bus"));
    let bus_dir = bus.parent().unwrap();
    // its files: the mod's where it has them, the installation's where it does not
    assert_eq!(
        resolve_path(bus_dir, "model/a.cfg"),
        content.join("Vehicles/Pack/model/a.cfg")
    );
    assert_eq!(
        resolve_path(bus_dir, "sound/a.cfg"),
        omsi.join("Vehicles/Pack/sound/a.cfg")
    );
    // the mod's own bus is found
    assert_eq!(
        resolve_path(&omsi, "Vehicles/Pack/Extra.bus"),
        content.join("Vehicles/Pack/Extra.bus")
    );
    // a bus the mod does not give keeps the installation's files
    let other = resolve_path(&omsi, "Vehicles/Pack/B.bus");
    assert_eq!(other, omsi.join("Vehicles/Pack/B.bus"));
    assert_eq!(
        resolve_path(other.parent().unwrap(), "model/b.cfg"),
        omsi.join("Vehicles/Pack/model/b.cfg")
    );

    remove_content_root(&content);
    remove_content_root(&omsi);
    std::fs::remove_dir_all(&dir).ok();
    content_changed();
}

#[test]
fn mod_folders_support_extra_dirs_and_same_mod_priority() {
    let dir = std::env::temp_dir().join(format!("omsi-mod-priority-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let content = dir.join("content");
    let extra = dir.join("extra_mods");
    let omsi = dir.join("omsi");
    let sandbox = dir.join("sandbox");
    let w = |path: PathBuf, bytes: &[u8]| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };

    let mod_a = content.join("mods/Issue2135ModA");
    let mod_b = extra.join("Issue2135ModB");
    w(
        mod_a.join("Sceneryobjects/Issue2135Obj/texture/wall.dds"),
        b"mod_a",
    );
    w(
        mod_a.join("Sceneryobjects/Issue2135Obj/texture/only_a.dds"),
        b"only_a",
    );
    w(
        mod_b.join("Sceneryobjects/Issue2135Obj/obj.sco"),
        b"[mesh]\n",
    );
    w(
        mod_b.join("Sceneryobjects/Issue2135Obj/texture/wall.dds"),
        b"mod_b",
    );
    w(
        content.join("Sceneryobjects/Issue2135Obj/texture/wall.dds"),
        b"content",
    );
    w(
        content.join("Sceneryobjects/Issue2135Obj/texture/only_content.dds"),
        b"only_content",
    );
    w(
        omsi.join("Sceneryobjects/Issue2135Obj/texture/wall.dds"),
        b"omsi",
    );
    w(
        omsi.join("Sceneryobjects/Issue2135Obj/texture/only_omsi.dds"),
        b"only_omsi",
    );

    assert_eq!(
        all_mod_dirs(&content, std::slice::from_ref(&extra)),
        vec![mod_a.clone(), mod_b.clone()]
    );
    add_content_root(content.clone());
    add_content_root(omsi.clone());
    let mounted = mount_mod_dirs_with(&content, std::slice::from_ref(&extra));
    assert_eq!(mounted, vec![mod_a.clone(), mod_b.clone()]);
    assert!(is_mod_root(&mod_a) && is_mod_root(&mod_b) && !is_mod_root(&content));

    let base_b = mod_b.join("Sceneryobjects/Issue2135Obj");
    assert_eq!(
        vfs::read(&resolve_path(&base_b, "texture/wall.dds")).unwrap(),
        b"mod_b"
    );
    assert_eq!(
        vfs::read(&resolve_path(&base_b, "texture/only_a.dds")).unwrap(),
        b"only_a"
    );
    assert_eq!(
        vfs::read(&resolve_path(&base_b, "texture/only_content.dds")).unwrap(),
        b"only_content"
    );
    assert_eq!(
        vfs::read(&resolve_path(&base_b, "texture/only_omsi.dds")).unwrap(),
        b"only_omsi"
    );
    assert_eq!(
        vfs::read(&resolve_path(
            &omsi.join("Sceneryobjects/Issue2135Obj"),
            "texture/wall.dds"
        ))
        .unwrap(),
        b"mod_a"
    );
    assert_eq!(
        roots_for(Some(&base_b)).first().map(PathBuf::as_path),
        Some(mod_b.as_path())
    );

    w(
        sandbox.join("Sceneryobjects/Issue2135Obj/texture/wall.dds"),
        b"sandbox",
    );
    mark_sandbox(sandbox.clone());
    add_content_root_first(sandbox.clone());
    assert_eq!(
        vfs::read(&resolve_path(&base_b, "texture/wall.dds")).unwrap(),
        b"sandbox"
    );
    assert_eq!(
        roots_for(Some(&base_b)).first().map(PathBuf::as_path),
        Some(sandbox.as_path())
    );

    remove_content_root(&sandbox);
    remove_content_root(&mod_a);
    remove_content_root(&mod_b);
    remove_content_root(&content);
    remove_content_root(&omsi);
    assert!(!is_mod_root(&mod_a) && !is_mod_root(&mod_b));
    std::fs::remove_dir_all(&dir).ok();
    content_changed();
}

#[test]
fn structured_mod_dirs_are_told_apart_from_inbox_drops() {
    let dir = std::env::temp_dir().join(format!("omsi-mod-structured-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let w = |rel: &str| {
        let f = dir.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"x").unwrap();
    };
    w("Mods/Structured/Vehicles/Bus/bus.bus");
    w("Mods/Wrapped/Wrapped/maps/M/global.cfg");
    w("Mods/LoneBus/big.bus");
    w("Mods/LoneBus/Texture/body.dds");
    w("Mods/LoneMap/global.cfg");
    w("Mods/TexOnly/Texture/snow.dds");
    w("Mods/disabled/Off/Vehicles/Off/off.bus");

    assert!(is_structured_mod_dir(&dir.join("Mods/Structured")));
    assert!(is_structured_mod_dir(&dir.join("Mods/Wrapped")));
    assert!(!is_structured_mod_dir(&dir.join("Mods/LoneBus")));
    assert!(!is_structured_mod_dir(&dir.join("Mods/LoneMap")));
    assert!(!is_structured_mod_dir(&dir.join("Mods/TexOnly")));
    assert!(!is_structured_mod_dir(&dir.join("Mods/disabled")));
    std::fs::remove_dir_all(&dir).ok();
}
