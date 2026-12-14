//! Which mod a map of the content folder came with, to delete the map from the map picker.

use super::{ARCHIVES, Mod, list};
use crate::map_uses;
use std::path::Path;

/// The mod the map `file` (`maps/<folder>/global.cfg`) came with (see [`of`]).
pub fn of_file(file: &str) -> anyhow::Result<Option<Mod>> {
    let content = crate::content_dir().ok_or_else(|| {
        anyhow::anyhow!(crate::i18n::tr(
            "no game binary configured, so no content folder"
        ))
    })?;
    let folder = file.split(['/', '\\']).nth(1).unwrap_or_default();
    Ok(of(&content, folder))
}

/// The mod a map of the content folder belongs to (#4375): the one that owns `maps/<folder>`
/// or a folder under it, or the archive the map is read from. None for a map of the
/// original OMSI 2 folder.
pub fn of(content: &Path, folder: &str) -> Option<Mod> {
    let want = format!("maps/{}", folder.to_ascii_lowercase());
    let archives = format!("{}/", ARCHIVES.to_ascii_lowercase());
    let roots = omsi_cfg::content_roots();
    let in_archive = |p: &str| {
        let zip = content.join(p);
        roots.iter().filter(|r| r.starts_with(&zip)).any(|r| {
            map_uses::child(r, "maps", &mut false)
                .and_then(|d| map_uses::child(&d, folder, &mut false))
                .is_some()
        })
    };
    list(content).into_iter().find(|m| {
        m.paths.iter().any(|p| {
            let l = p.to_ascii_lowercase();
            l == want
                || l.starts_with(&format!("{want}/"))
                || (l.starts_with(&archives) && in_archive(p))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_is_owned_by_the_mod_it_came_with_and_a_stock_one_by_none() {
        let c = std::env::temp_dir().join(format!(
            "openomsi_map_owner_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for d in ["maps/Hill Town", "maps/Loose", "Sceneryobjects/Hill"] {
            std::fs::create_dir_all(c.join(d)).unwrap();
        }
        std::fs::write(c.join("maps/Hill Town/global.cfg"), b"x").unwrap();
        std::fs::write(c.join("maps/Loose/global.cfg"), b"x").unwrap();
        super::super::record(
            &c,
            "HillTown.zip",
            &["maps/Hill Town".into(), "Sceneryobjects/Hill".into()],
        );
        let hill = of(&c, "hill town").expect("the mod of Hill Town");
        assert_eq!(hill.name, "HillTown.zip");
        assert_eq!(hill.paths.len(), 2);
        let loose = of(&c, "Loose").expect("a map found without a note");
        assert!(!loose.noted && loose.paths[0].ends_with("Loose"));
        assert!(of(&c, "Spandau").is_none());
        std::fs::remove_dir_all(c).unwrap();
    }
}
