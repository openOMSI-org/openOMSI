//! Resolve Studio resources through the launcher's content roots, including mounted packs.
use super::{ext, vfs};
use std::{
    io,
    path::{Path, PathBuf},
};

// Check OMSI spelling before any filesystem operation, even on non-Windows hosts.
// Allow sibling references but never let ".." leave a configured content root.
fn permitted(name: &str, mut depth: usize) -> bool {
    let name = name.trim();
    if name.is_empty() || name.starts_with(['/', '\\']) || name.contains([':', '\0']) {
        return false;
    }
    for component in omsi_cfg::windows_components(name) {
        if component == ".." {
            let Some(parent) = depth.checked_sub(1) else {
                return false;
            };
            depth = parent;
        } else {
            depth += 1;
        }
    }
    depth > 0
}

pub(super) fn relative(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let rel = omsi_cfg::content_relative(path)?;
    let first = rel.split('/').next()?;
    (["Vehicles", "Texture", "Fonts"]
        .iter()
        .any(|d| first.eq_ignore_ascii_case(d))
        && !rel.split('/').any(|c| c == ".."))
    .then_some(rel)
}

pub(super) fn resolve(base: &Path, name: &str) -> Option<PathBuf> {
    let depth = if omsi_cfg::content_roots().iter().any(|r| r == base) {
        0
    } else {
        relative(base)?.split('/').count()
    };
    if !permitted(name, depth) {
        return None;
    }
    let path = vfs::without_links(|| omsi_cfg::resolve_path(base, name.trim()));
    relative(&path)?;
    Some(path)
}

// Match the game mesh search order, including add-ons sharing meshes under
// Vehicles and configs that repeat the model directory in a reference.
pub(super) fn mesh(
    root: &Path,
    bus: &Path,
    cfg_dir: &Path,
    model: &Path,
    name: &str,
) -> Option<PathBuf> {
    let find = |dir: &Path, reference: &str| resolve(dir, reference).filter(|p| is_file(p));
    if let Some(path) = find(cfg_dir, name) {
        return Some(path);
    }
    let parts = omsi_cfg::windows_components(name);
    let short = if permitted(name, 0) && !parts.contains(&"..") && parts.len() > 1 {
        Some(parts[1..].join("/"))
    } else {
        None
    };
    for base in [Some(bus), Some(model), cfg_dir.parent(), Some(root)]
        .into_iter()
        .flatten()
    {
        if let Some(path) =
            find(base, name).or_else(|| short.as_deref().and_then(|s| find(base, s)))
        {
            return Some(path);
        }
    }
    None
}

fn vehicle_name(name: &str) -> bool {
    let parts = omsi_cfg::windows_components(name);
    permitted(name, 0)
        && parts
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case("Vehicles"))
        && !parts.contains(&"..")
        && matches!(ext(Path::new(name)).as_str(), "bus" | "ovh")
}

pub(super) fn is_vehicle(path: &Path) -> bool {
    relative(path).is_some_and(|name| vehicle_name(&name)) && is_file(path)
}

pub(super) fn vehicle(root: &Path, file: &str) -> Option<PathBuf> {
    if !vehicle_name(file) {
        return None;
    }
    // Register the content folder before the installation, even when the
    // launcher has not yet populated its list of vehicles.
    omsi_launcher_lib::content_dir();
    omsi_cfg::add_content_root(root.into());
    let path = vfs::without_links(|| omsi_launcher_lib::content_path(file)).ok()?;
    is_vehicle(&path).then_some(path)
}

// Archive members have no disk path. For loose files, also reject symlinks
// that leave the owning root, before opening the file or listing a directory.
fn checked(path: &Path) -> io::Result<PathBuf> {
    let denied = io::ErrorKind::PermissionDenied;
    relative(path).ok_or(denied)?;
    if !vfs::link_free(path) {
        return Err(denied.into());
    }
    if vfs::is_virtual(path) {
        return Ok(path.into());
    }
    let root = omsi_cfg::content_roots()
        .into_iter()
        .filter(|r| path.starts_with(r))
        .max_by_key(|r| r.components().count())
        .ok_or(denied)?;
    let real = path.canonicalize()?;
    if !real.starts_with(root.canonicalize()?) {
        return Err(denied.into());
    }
    Ok(real)
}

pub(super) fn is_file(path: &Path) -> bool {
    vfs::without_links(|| vfs::is_file(path))
}

pub(super) fn read_asset(path: &Path) -> io::Result<Vec<u8>> {
    vfs::read(&checked(path)?)
}

pub(super) fn files(dir: &Path) -> Vec<PathBuf> {
    if relative(dir).is_none() {
        return Vec::new();
    }
    let mut files = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for folder in vfs::without_links(|| omsi_cfg::mirrored_dirs(dir)) {
        if checked(&folder).is_err() {
            continue;
        }
        // Match load_paint_schemes: sort within each root, never across roots.
        let mut entries = vfs::without_links(|| vfs::read_dir_paths(&folder));
        entries.sort();
        for p in entries {
            if p.parent() == Some(folder.as_path())
                && let Some(name) = p.file_name()
                && vfs::link_free(&p)
                && seen.insert(omsi_cfg::name_key(&name.to_string_lossy()))
            {
                files.push(p);
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::{config::Bus, texture};
    use std::{fs, io::Write};

    #[test]
    fn reject_untrusted_paths_before_lookup() {
        for name in [
            r"\\server\share\x.bus",
            "//server/share/x.bus",
            r"\x.cfg",
            " /tmp/x",
            r"C:\x",
            "D:foo",
            r"\\?\C:\test",
            "a:b",
            "a\0b",
            r"..\..\..\x",
        ] {
            assert!(!permitted(name, 2), "{name}");
        }
        for name in [
            "../Vehicles/x.bus",
            "Vehicles/../other/x.bus",
            "Vehicles/a.txt",
            "/Vehicles/a.bus",
        ] {
            assert!(!vehicle_name(name));
        }
        assert!(vehicle_name(r"Vehicles\Bus\front.bus"));
        assert!(permitted(r"..\shared\mesh.o3d", 3));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn linked_directories_are_not_preview_assets() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("Vehicles/TestLinks");
        fs::create_dir_all(&dir).unwrap();
        fs::write(outside.path().join("mesh.o3d"), "outside").unwrap();
        let link = dir.join("Model");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_dir(outside.path(), &link) {
            if e.raw_os_error() == Some(1314) {
                return;
            } // requires developer mode
            panic!("{e}");
        }
        omsi_cfg::add_content_root(root.into());
        let file = link.join("mesh.o3d");
        assert!(!is_file(&file));
        assert!(files(&link).is_empty());
        assert!(read_asset(&file).is_err());
        assert!(!vfs::without_links(|| vfs::exists(&file)));
        assert!(vfs::exists(&file)); // ordinary callers keep their normal policy
        omsi_cfg::remove_content_root(root);
    }

    #[test]
    fn archived_bus_uses_overrides_and_merges_repaints() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let dir = root.join("Vehicles/StudioFixture");
        fs::create_dir_all(dir.join("Texture")).unwrap();
        fs::write(dir.join("Texture/one.cti"), "override").unwrap();
        fs::create_dir_all(dir.join("Model")).unwrap();
        fs::write(dir.join("Model/main.cfg"), "loose model").unwrap();
        let zip = root.join("addon.zip");
        let mut pack = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        for (name, text) in [
            (
                "front.bus",
                "[model]\nmodel\\MAIN.cfg\n[script]\n1\nScript\\Door.osc\n[varnamelist]\n1\nScript\\Vars.txt\n[constfile]\n1\nScript\\Consts.txt\n[couple_back]\nrear.bus",
            ),
            ("rear.bus", "[model]\nmodel\\rear.cfg"),
            ("Script/Door.osc", "script"),
            ("Script/Vars.txt", "vis_test"),
            ("Script/Consts.txt", "constants"),
            ("Model/Sub/dash.o3d", "mesh"),
            ("Fonts/local.oft", "font"),
            ("Model/main.cfg", "old model"),
            ("Model/rear.cfg", "rear model"),
            ("Texture/ONE.cti", "old"),
            ("Texture/aaa.cti", "second"),
            ("Texture/Sub/Sign.dds", "texture"),
        ] {
            pack.start_file(
                format!("Vehicles/StudioFixture/{name}"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            pack.write_all(text.as_bytes()).unwrap();
        }
        drop(pack.finish().unwrap());
        omsi_cfg::add_content_root(root.into());
        let archive = vfs::add_content_zip(&zip).unwrap();
        let path = omsi_cfg::resolve_path(root, r"Vehicles\StudioFixture\FRONT.bus");
        assert!(is_vehicle(&path) && vfs::is_virtual(&path));
        let bus = Bus::parse(&path).unwrap();
        assert_eq!(read_asset(&bus.cfg).unwrap(), b"loose model");
        assert_eq!(read_asset(&bus.refs[0].1).unwrap(), b"script");
        assert_eq!(read_asset(&bus.refs[1].1).unwrap(), b"vis_test");
        assert_eq!(read_asset(&bus.refs[2].1).unwrap(), b"constants");
        let mesh = resolve(bus.cfg.parent().unwrap(), r"sub\Dash.o3d").unwrap();
        assert_eq!(read_asset(&mesh).unwrap(), b"mesh");
        let model = dir.join("Model");
        let locate = |name| super::mesh(root, &dir, &model, &model, name);
        let shared = locate(r"Vehicles\StudioFixture\Model\Sub\Dash.o3d").unwrap();
        assert_eq!(read_asset(&shared).unwrap(), b"mesh");
        assert!(locate(r"\\server\share\Dash.o3d").is_none());
        assert!(locate(r"C:\Model\Sub\Dash.o3d").is_none());
        let font = resolve(&bus.dir, r"Fonts\Local.oft").unwrap();
        assert_eq!(read_asset(&font).unwrap(), b"font");
        let trailer = resolve(&bus.dir, &bus.trailer).unwrap();
        assert!(is_vehicle(&trailer));
        assert_eq!(
            read_asset(&Bus::parse(&trailer).unwrap().cfg).unwrap(),
            b"rear model"
        );
        let textures = resolve(&bus.dir, "texture").unwrap();
        let paints: Vec<_> = files(&textures)
            .into_iter()
            .filter(|p| ext(p) == "cti")
            .map(|p| read_asset(&p).unwrap())
            .collect();
        assert_eq!(paints, [b"override".to_vec(), b"second".to_vec()]);
        let sign = texture::find(&textures, r"sub\sign.bmp").unwrap();
        assert_eq!(read_asset(&sign).unwrap(), b"texture");
        assert!(resolve(&bus.dir, r"..\..\..\other").is_none());
        assert!(read_asset(&dir.join("../../addon.zip")).is_err());
        omsi_cfg::remove_content_root(&archive);
        omsi_cfg::remove_content_root(root);
    }
}
