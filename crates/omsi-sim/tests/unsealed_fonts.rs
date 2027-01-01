//! The fonts of a picture that is kept: this machine's, not those of the session joined.

use omsi_cfg::vfs::{SealKey, SealedFile, mount_sealed, random_key, seal, unmount_sealed};
use omsi_sim::texttex::FontLibrary;
use std::sync::Arc;

fn font(name: &str) -> String {
    format!("[newfont]\n{name}\ncolor.bmp\nalpha.bmp\n8\n0\n")
}

#[test]
fn a_kept_picture_has_the_fonts_of_this_machine() {
    let dir = std::env::temp_dir().join(format!("omsi-unsealed-fonts-{}", std::process::id()));
    let own = dir.join("own");
    std::fs::create_dir_all(own.join("Fonts")).unwrap();
    std::fs::write(own.join("Fonts/din.oft"), font("DIN")).unwrap();
    for picture in ["color.bmp", "alpha.bmp"] {
        std::fs::write(own.join("Fonts").join(picture), "own").unwrap();
    }

    let key = Arc::new(SealKey::new(&random_key().unwrap()));
    let files = [
        ("Fonts/a.oft", font("DIN")),
        ("Fonts/b.oft", font("Of The Host")),
        ("Fonts/alpha.bmp", "host".into()),
        ("Fonts/color.bmp", "host".into()),
    ];
    let sealed = files.iter().enumerate().map(|(i, (rel, text))| {
        let blob = dir.join(format!("{i}"));
        let bytes = seal(&key, b"test", text.as_bytes()).unwrap();
        std::fs::write(&blob, bytes).unwrap();
        SealedFile {
            rel: rel.to_string(),
            blob,
            aad: b"test".to_vec(),
            size: text.len() as u64,
        }
    });
    let mount = mount_sealed(&dir.join("session"), key.clone(), sealed.collect());
    omsi_cfg::add_content_root(own.clone());
    omsi_cfg::add_content_root_first(mount.clone());

    let drawn_from = |fonts: &mut FontLibrary, name: &str| {
        let seen = std::cell::RefCell::new(Vec::new());
        let atlas = fonts.get(name, &|p| {
            seen.borrow_mut().push(p.to_path_buf());
            Some((2, 8, vec![255; 64]))
        });
        let mut all = seen.into_inner();
        all.extend(atlas.map(|a| a.font.path.clone()));
        all
    };
    let mut all = FontLibrary::new(&own);
    let mut kept = all.unsealed();
    let host = drawn_from(&mut all, "DIN");
    let mine = drawn_from(&mut kept, "DIN");
    let none = drawn_from(&mut kept, "Of The Host");
    for root in [&mount, &own] {
        omsi_cfg::remove_content_root(root);
    }
    unmount_sealed(&mount);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(!host.is_empty() && host.iter().all(|p| p.starts_with(&mount)));
    assert!(
        mine.len() >= 2 && mine.iter().all(|p| p.starts_with(&own)),
        "{mine:?}"
    );
    assert!(none.is_empty(), "{none:?}");
}
