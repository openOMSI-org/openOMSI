//! `update install` and `update back` of the server's console, done while no server runs: the
//! package the server has downloaded and checked (`omsi_server::updates`) is checked again and
//! its files take the place of the ones beside the server. The ones they replace are kept, for
//! `update back` and for a new version that does not start. `server.cfg`, the content and the
//! mods are no part of a package and stay as they are.
//!
//! The launcher that does it goes on running as it is (its own new version comes with its next
//! start): a program that runs can be renamed, on Windows too, not overwritten.

use anyhow::{Context, Result, ensure};
use omsi_server::updates::{self, Task};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Names the folder the last update's replaced files are in, then the files it brought that
/// were not there before.
const BEFORE: &str = "before.txt";
/// What a package may unpack to (bytes).
const MOST: u64 = 2 << 30;
/// Never replaced, whatever a package holds.
const KEPT: &[&str] = &["server.cfg", "launcher.cfg"];

/// Do what the server asked for before it ended; what was done, to be said.
pub fn run(task: Task, dir: &Path) -> Result<String> {
    match task {
        Task::Install => install(dir).map(|v| format!("version {v} is installed")),
        Task::Back => back(dir).map(|()| "the version before is back".into()),
    }
}

fn install(dir: &Path) -> Result<String> {
    let staging = dir.join(updates::FOLDER);
    let ready = fs::read_to_string(staging.join(updates::READY)).context("no update is ready")?;
    let mut lines = ready.lines().map(str::trim);
    let (Some(name), Some(sha256), Some(version)) = (lines.next(), lines.next(), lines.next())
    else {
        anyhow::bail!("{} is not complete", updates::READY);
    };
    ensure!(plain(Path::new(name)), "{name} is no package's name");
    let package = staging.join(name);
    let bytes = fs::read(&package).with_context(|| format!("reading {}", package.display()))?;
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    ensure!(got == sha256, "the package is not the one that was checked");
    let new = fresh(&staging, "new", None)?;
    let done = unpack(&bytes, &new).and_then(|files| {
        let server = dir.join(updates::SERVER_FILE);
        ensure!(
            !server.exists() || files.contains(Path::new(updates::SERVER_FILE)),
            "the package holds no {}",
            updates::SERVER_FILE
        );
        swap(dir, &staging, &new, &files)
    });
    let _ = fs::remove_dir_all(&new);
    done?;
    // (it is in place: neither installed twice nor kept)
    let _ = fs::remove_file(staging.join(updates::READY));
    let _ = fs::remove_file(&package);
    let _ = fs::remove_file(staging.join(format!("{name}.sha256")));
    Ok(version.to_string())
}

/// The files the last update replaced take their places again (and those it had brought become
/// "the version before": a second `update back` undoes the first).
fn back(dir: &Path) -> Result<()> {
    let staging = dir.join(updates::FOLDER);
    let text = fs::read_to_string(staging.join(BEFORE)).context("no version before this one")?;
    let old = before(&staging).with_context(|| format!("{BEFORE} is not complete"))?;
    let mut files = BTreeSet::new();
    list(&old, &old, &mut files)?;
    ensure!(!files.is_empty(), "no version before this one");
    // (what only the update brought goes with it)
    let brought = text.lines().skip(1).map(PathBuf::from);
    let brought: Vec<PathBuf> = brought.filter(|f| safe(f)).collect();
    swap_all(dir, &staging, &old, &files, &brought)
}

/// The folder of the version before.
fn before(staging: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(staging.join(BEFORE)).ok()?;
    let folder = text.lines().next()?.trim();
    plain(Path::new(folder)).then(|| staging.join(folder))
}

/// One name, without a way anywhere.
fn plain(path: &Path) -> bool {
    path.components().count() == 1 && safe(path)
}

/// A way that stays below the folder it starts in.
fn safe(path: &Path) -> bool {
    use std::path::Component;
    path.components().next().is_some()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().contains(':')))
}

/// An empty folder of that name (another, when that one is `used`, or a program of it runs).
fn fresh(staging: &Path, name: &str, used: Option<&Path>) -> Result<PathBuf> {
    for n in 0..100 {
        let dir = match n {
            0 => staging.join(name),
            n => staging.join(format!("{name}-{n}")),
        };
        if used == Some(&dir) {
            continue;
        }
        let _ = fs::remove_dir_all(&dir);
        if !dir.exists() {
            fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
            return Ok(dir);
        }
    }
    anyhow::bail!("{} is full of old updates in use", staging.display())
}

fn unpack(bytes: &[u8], to: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("opening the package")?;
    let (mut files, mut left) = (BTreeSet::new(), MOST);
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).context("reading the package")?;
        if entry.is_dir() {
            continue;
        }
        // (a package made by Windows' own tool may name its folders with `\\`)
        let name = PathBuf::from(entry.name()?.replace('\\', "/"));
        ensure!(
            safe(&name) && !entry.is_symlink(),
            "the package holds {}",
            name.display()
        );
        if KEPT
            .iter()
            .any(|k| name.as_os_str().eq_ignore_ascii_case(k))
            || name.starts_with(updates::FOLDER)
        {
            continue;
        }
        let path = to.join(&name);
        fs::create_dir_all(path.parent().unwrap_or(to))?;
        let mut out = fs::File::create(&path)?;
        let size = std::io::copy(&mut (&mut entry).take(left + 1), &mut out)
            .with_context(|| format!("unpacking {}", name.display()))?;
        ensure!(size <= left, "the package unpacks to too much");
        left -= size;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // (a package that says nothing of it: the programs and their scripts run)
            let runs = match name.extension() {
                Some(e) => e == "sh",
                None => name.to_string_lossy().starts_with("openomsi-"),
            };
            let mode = entry.unix_mode().map_or(0o644, |m| m & 0o777);
            let mode = if runs { mode | 0o755 } else { mode };
            out.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        files.insert(name);
    }
    Ok(files)
}

fn list(root: &Path, dir: &Path, files: &mut BTreeSet<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            list(root, &path, files)?;
        } else if let Ok(name) = path.strip_prefix(root) {
            files.insert(name.to_path_buf());
        }
    }
    Ok(())
}

fn swap(dir: &Path, staging: &Path, from: &Path, files: &BTreeSet<PathBuf>) -> Result<()> {
    swap_all(dir, staging, from, files, &[])
}

/// `files` of `from` take their places in `dir`; those they replace, and the ones of `gone`, go
/// into a folder of their own, which `BEFORE` then names. All of it, or nothing.
fn swap_all(
    dir: &Path,
    staging: &Path,
    from: &Path,
    files: &BTreeSet<PathBuf>,
    gone: &[PathBuf],
) -> Result<()> {
    let last = before(staging);
    let old = fresh(staging, "before", last.as_deref())?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut brought = Vec::new();
    let mut go = |a: PathBuf, b: PathBuf| -> Result<()> {
        if let Some(parent) = b.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&a, &b).with_context(|| format!("putting {} in place", b.display()))?;
        moved.push((a, b));
        Ok(())
    };
    let mut all = || -> Result<()> {
        for name in files {
            if dir.join(name).exists() {
                go(dir.join(name), old.join(name))?;
            } else {
                brought.push(name.to_string_lossy().into_owned());
            }
            go(from.join(name), dir.join(name))?;
        }
        for name in gone.iter().filter(|n| dir.join(n).exists()) {
            go(dir.join(name), old.join(name))?;
        }
        Ok(())
    };
    let done = all();
    let done = done.and_then(|()| {
        let folder = old.file_name().unwrap_or_default().to_string_lossy();
        let text = std::iter::once(folder.into_owned()).chain(brought);
        let text: String = text.map(|l| l + "\n").collect();
        fs::write(staging.join(BEFORE), text).context("noting the version before")
    });
    if done.is_err() {
        for (a, b) in moved.iter().rev() {
            if let Err(e) = fs::rename(b, a) {
                log::error!("update: {} could not be put back: {e}", a.display());
            }
        }
        let _ = fs::remove_dir_all(&old);
    } else if let Some(last) = last {
        // (only the last one is kept)
        let _ = fs::remove_dir_all(last);
    }
    done
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    struct Server(PathBuf);

    impl Drop for Server {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Server {
        fn new(name: &str) -> Server {
            let dir = std::env::temp_dir()
                .join(format!("omsi-server-update-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join(updates::FOLDER)).unwrap();
            let s = Server(dir);
            s.write(updates::SERVER_FILE, "old server");
            s.write("README.md", "old text");
            s.write("server.cfg", "name = Mine\n");
            s
        }

        fn write(&self, name: &str, text: &str) {
            fs::write(self.0.join(name), text).unwrap();
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap_or_default()
        }

        fn package(&self, files: &[(&str, &str)]) {
            package(&self.0, files);
        }
    }

    /// A package of these files, ready to be installed in `dir`.
    pub fn package(dir: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let sha: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let staging = dir.join(updates::FOLDER);
        fs::write(staging.join("p.zip"), bytes).unwrap();
        fs::write(
            staging.join(updates::READY),
            format!("p.zip\n{sha}\n9.9.9\n"),
        )
        .unwrap();
    }

    #[test]
    fn an_update_takes_the_files_places_and_goes_back() {
        let s = Server::new("swap");
        s.package(&[
            (updates::SERVER_FILE, "new server"),
            ("README.md", "new text"),
            ("notices/zlib.txt", "zlib"),
            ("server.cfg", "name = Default\n"),
        ]);
        assert_eq!(install(&s.0).unwrap(), "9.9.9");
        assert_eq!(s.read(updates::SERVER_FILE), "new server");
        assert_eq!(s.read("notices/zlib.txt"), "zlib");
        assert_eq!(s.read("server.cfg"), "name = Mine\n", "never replaced");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let server = fs::metadata(s.0.join(updates::SERVER_FILE)).unwrap();
            assert_eq!(server.permissions().mode() & 0o111, 0o111, "it can run");
        }
        assert!(install(&s.0).is_err(), "it is not installed twice");
        // back, and forth again
        back(&s.0).unwrap();
        assert_eq!(s.read(updates::SERVER_FILE), "old server");
        assert_eq!(s.read("README.md"), "old text");
        assert_eq!(s.read("notices/zlib.txt"), "", "it came with the update");
        back(&s.0).unwrap();
        assert_eq!(s.read(updates::SERVER_FILE), "new server");
        assert_eq!(s.read("notices/zlib.txt"), "zlib");
    }

    #[test]
    fn a_package_that_is_not_right_changes_nothing() {
        let s = Server::new("wrong");
        assert!(back(&s.0).is_err(), "there is no version before");
        assert!(install(&s.0).is_err(), "nothing is ready");
        // (another file than the one that was checked)
        s.package(&[(updates::SERVER_FILE, "new server")]);
        fs::write(s.0.join(updates::FOLDER).join("p.zip"), "something").unwrap();
        assert!(install(&s.0).is_err());
        // (a way out of the folder, a package of something else)
        s.package(&[(updates::SERVER_FILE, "new"), ("../../evil", "x")]);
        assert!(install(&s.0).is_err());
        s.package(&[("openOMSI.exe", "the game")]);
        assert!(install(&s.0).is_err());
        assert_eq!(s.read(updates::SERVER_FILE), "old server");
        assert!(!s.0.join("openOMSI.exe").exists());
    }

    /// A file that cannot take its place: those before it go back to theirs.
    #[test]
    fn it_is_the_whole_update_or_none_of_it() {
        let s = Server::new("half");
        fs::write(s.0.join("zz"), "a file, not a folder").unwrap();
        s.package(&[(updates::SERVER_FILE, "new server"), ("zz/file", "x")]);
        assert!(install(&s.0).is_err());
        assert_eq!(s.read(updates::SERVER_FILE), "old server");
        assert_eq!(s.read("README.md"), "old text");
    }
}
