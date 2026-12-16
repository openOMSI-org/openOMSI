//! Which mod a map of the content folder came with, to delete the map from the map picker.

use super::{Mod, list};
use std::path::Path;

/// The mod the map `file` (`maps/<folder>/global.cfg`) came with (see [`of`]).
pub fn of_file(file: &str) -> anyhow::Result<Option<Mod>> {
    let content = crate::content_dir().ok_or_else(|| {
        anyhow::anyhow!(crate::i18n::tr(
            "no game binary configured, so no content folder"
        ))
    })?;
    let folder = file.split(['/', '\\']).nth(1).unwrap_or_default();
    Ok(drawn_dir(folder).and_then(|d| of(&content, &d)))
}

/// The folder the map picker shows for `maps/<folder>`: the first copy with a global.cfg,
/// in the order `list_maps` takes them (an extracted copy before its archive, the content
/// folder before the OMSI 2 one).
fn drawn_dir(folder: &str) -> Option<std::path::PathBuf> {
    crate::merged_folders("maps")
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(folder))?
        .1
        .into_iter()
        .find(|d| omsi_cfg::vfs::is_file(&d.join("global.cfg")))
}

/// The mod a map belongs to (#4375), given the folder `dir` the map is read from (see
/// [`drawn_dir`]): the switched-on mod that owns that folder or a folder under it, or the
/// archive it lies in. None for a map outside the content folder (the original OMSI 2
/// one), so a switched-off mod or an archive hidden by an extracted copy is never picked.
/// Two switched-on mods with that folder (the later one installed over the other): the
/// later one, whose files are the ones on disk.
pub fn of(content: &Path, dir: &Path) -> Option<Mod> {
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    let base = format!("{}/", norm(content).trim_end_matches('/'));
    let dir = norm(dir);
    let rel = dir.strip_prefix(&base)?;
    list(content)
        .into_iter()
        .filter(|m| m.enabled)
        .filter(|m| {
            m.paths.iter().any(|p| {
                let l = p.replace('\\', "/").to_ascii_lowercase();
                rel == l || rel.starts_with(&format!("{l}/")) || l.starts_with(&format!("{rel}/"))
            })
        })
        .max_by_key(|m| m.installed)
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
        let hill = of(&c, &c.join("maps/hill town")).expect("the mod of Hill Town");
        assert_eq!(hill.name, "HillTown.zip");
        assert_eq!(hill.paths.len(), 2);
        let loose = of(&c, &c.join("maps/Loose")).expect("a map found without a note");
        assert!(!loose.noted && loose.paths[0].ends_with("Loose"));
        // a map read from outside the content folder (the OMSI 2 one) is nobody's
        assert!(of(&c, &c.with_extension("omsi2").join("maps/Spandau")).is_none());
        // a map read from an archive belongs to the archive, not to another mod
        let zip = c.join("Archives/Ring.zip");
        std::fs::create_dir_all(&zip).unwrap();
        super::super::record(&c, "Ring.zip", &["Archives/Ring.zip".into()]);
        let ring = of(&c, &zip.join("maps/Ring")).expect("the archive of Ring");
        assert_eq!(ring.name, "Ring.zip");
        // another map of that archive has the same owner, the archive as one path: deleting
        // either deletes the whole archive, and the dialog says so
        let other = of(&c, &zip.join("maps/Other")).expect("the archive of Other");
        assert_eq!(
            (other.id, other.paths),
            (ring.id, vec!["Archives/Ring.zip".to_string()])
        );
        // an extracted copy of that map shown instead of the archive's is the extracted
        // mod's, and deleting it leaves the archive alone
        std::fs::create_dir_all(c.join("maps/Ring")).unwrap();
        super::super::record(&c, "Ring extracted", &["maps/Ring".into()]);
        let shown = of(&c, &c.join("maps/Ring")).expect("the extracted copy's mod");
        assert_eq!(shown.name, "Ring extracted");
        std::fs::remove_dir_all(c).unwrap();
    }

    /// A switched-off mod with the same map folder as the one shown is never the one
    /// deleted: the switched-on mod that supplies the shown copy is.
    #[test]
    fn a_switched_off_mod_with_the_same_map_is_not_the_owner() {
        let c = std::env::temp_dir().join(format!(
            "openomsi_map_owner_off_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(c.join("maps/Hill Town")).unwrap();
        std::fs::write(c.join("maps/Hill Town/global.cfg"), b"x").unwrap();
        super::super::record(&c, "Old.zip", &["maps/Hill Town".into()]);
        let old = list(&c).into_iter().find(|m| m.name == "Old.zip").unwrap();
        super::super::set_enabled(&c, &old.id, false).unwrap();
        std::fs::create_dir_all(c.join("maps/Hill Town")).unwrap();
        std::fs::write(c.join("maps/Hill Town/global.cfg"), b"y").unwrap();
        super::super::record(&c, "New.zip", &["maps/Hill Town".into()]);
        let owner = of(&c, &c.join("maps/Hill Town")).expect("the mod that is switched on");
        assert_eq!(owner.name, "New.zip");
        std::fs::remove_dir_all(c).unwrap();
    }
}
