use flate2::read::GzDecoder;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 2000;
const BLOCK: usize = 512;

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Unpacks a `.zip` or `.tar.gz` into the new folder `to`, and nothing outside it.
pub fn unpack(archive: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    let file = File::open(archive)?;
    if archive.extension().is_some_and(|e| e == "zip") {
        unzip(file, to)
    } else {
        untar(GzDecoder::new(io::BufReader::new(file)), to)
    }
}

/// `name` below `to`, or an error when it would lead out of it.
fn inside(to: &Path, name: &str) -> io::Result<PathBuf> {
    let name = name.replace('\\', "/");
    let mut out = to.to_path_buf();
    for part in Path::new(&name).components() {
        match part {
            Component::Normal(part) if !part.to_string_lossy().contains(':') => out.push(part),
            Component::CurDir => {}
            _ => return Err(bad("a file name leads out of the archive")),
        }
    }
    Ok(out)
}

fn write(from: &mut impl Read, path: &Path, size: u64, runs: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut out = File::create_new(path)?;
    if io::copy(&mut from.take(size), &mut out)? != size {
        return Err(bad("the archive ends too early"));
    }
    #[cfg(unix)]
    if runs {
        use std::os::unix::fs::PermissionsExt;
        out.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = runs;
    Ok(())
}

fn unzip(file: File, to: &Path) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(file).map_err(io::Error::other)?;
    if zip.len() > MAX_FILES {
        return Err(bad("the archive has too many files"));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(io::Error::other)?;
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() {
            return Err(bad("the archive has a link"));
        }
        let size = entry.size();
        total = total.saturating_add(size);
        if total > MAX_UNPACKED {
            return Err(bad("the archive is too large"));
        }
        let path = inside(to, &entry.name().map_err(io::Error::other)?)?;
        let runs = entry.unix_mode().is_some_and(|m| m & 0o111 != 0);
        write(&mut entry, &path, size, runs)?;
    }
    Ok(())
}

fn field(header: &[u8; BLOCK], from: usize, len: usize) -> io::Result<String> {
    let bytes = header[from..from + len].split(|b| *b == 0).next();
    String::from_utf8(bytes.unwrap_or_default().to_vec())
        .map_err(|_| bad("a file name is not UTF-8"))
}

fn octal(header: &[u8; BLOCK], from: usize, len: usize) -> io::Result<u64> {
    let text = field(header, from, len)?;
    u64::from_str_radix(text.trim(), 8).map_err(|_| bad("a number in the archive is not valid"))
}

fn untar(mut from: impl Read, to: &Path) -> io::Result<()> {
    let mut header = [0u8; BLOCK];
    let mut long_name = None;
    let (mut total, mut files) = (0u64, 0);
    loop {
        from.read_exact(&mut header)?;
        if header.iter().all(|b| *b == 0) {
            return Ok(());
        }
        let size = octal(&header, 124, 12)?;
        total = total.saturating_add(size);
        files += 1;
        if total > MAX_UNPACKED || files > MAX_FILES {
            return Err(bad("the archive is too large"));
        }
        let padding = size.next_multiple_of(BLOCK as u64) - size;
        let name = match long_name.take() {
            Some(name) => name,
            None => tar_name(&header)?,
        };
        match header[156] {
            b'0' | 0 => {
                let runs = octal(&header, 100, 8)? & 0o111 != 0;
                write(&mut from, &inside(to, &name)?, size, runs)?;
            }
            b'2' => link(&inside(to, &name)?, &field(&header, 157, 100)?)?,
            b'L' if size < 4096 => {
                let mut text = String::new();
                from.by_ref().take(size).read_to_string(&mut text)?;
                long_name = Some(text.trim_end_matches('\0').to_string());
            }
            b'5' | b'g' | b'x' => {
                io::copy(&mut from.by_ref().take(size), &mut io::sink())?;
            }
            _ => return Err(bad("the archive has an entry of an unknown kind")),
        }
        io::copy(&mut from.by_ref().take(padding), &mut io::sink())?;
    }
}

fn tar_name(header: &[u8; BLOCK]) -> io::Result<String> {
    let name = field(header, 0, 100)?;
    let prefix = if &header[257..262] == b"ustar" && header[262] == 0 {
        field(header, 345, 155)?
    } else {
        String::new()
    };
    Ok(if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    })
}

/// A link to a file beside it, as shared libraries have; any other one is refused.
fn link(path: &Path, target: &str) -> io::Result<()> {
    let plain = !target.is_empty() && !target.contains(['/', '\\']) && target != "..";
    if !plain {
        return Err(bad("a link leads out of its folder"));
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, path);
    #[cfg(not(unix))]
    Err(bad("the archive has a link"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn entry(name: &str, kind: u8, link: &str, body: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; BLOCK];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0000755");
        h[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        h[156] = kind;
        h[157..157 + link.len()].copy_from_slice(link.as_bytes());
        h[257..262].copy_from_slice(b"ustar");
        h.extend_from_slice(body);
        h.resize(h.len().next_multiple_of(BLOCK), 0);
        h
    }

    fn tar_gz(name: &str, entries: &[Vec<u8>]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("omsi-ai-tar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("a.tar.gz");
        let file = File::create(&archive).unwrap();
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        for e in entries {
            gz.write_all(e).unwrap();
        }
        gz.write_all(&[0; 2 * BLOCK]).unwrap();
        gz.finish().unwrap();
        (archive, dir.join("out"))
    }

    #[test]
    fn files_and_library_links_are_unpacked() {
        let entries = [
            entry("./", b'5', "", b""),
            entry("./bin/lib.so.1", b'0', "", b"library"),
            entry("bin/lib.so", b'2', "lib.so.1", b""),
        ];
        let (archive, out) = tar_gz("good", &entries);
        #[cfg(unix)]
        {
            unpack(&archive, &out).unwrap();
            assert_eq!(std::fs::read(out.join("bin/lib.so")).unwrap(), b"library");
        }
        std::fs::remove_dir_all(archive.parent().unwrap()).unwrap();
        let _ = out;
    }

    #[test]
    fn nothing_is_written_outside_the_folder() {
        let hostile = [
            ("up", entry("../escaped", b'0', "", b"x")),
            ("root", entry("/tmp/escaped", b'0', "", b"x")),
            ("link", entry("l", b'2', "../../etc", b"")),
            ("hard", entry("l", b'1', "passwd", b"")),
        ];
        for (name, e) in hostile {
            let (archive, out) = tar_gz(name, &[e]);
            assert!(unpack(&archive, &out).is_err(), "{name}");
            assert!(!archive.parent().unwrap().join("escaped").exists());
            std::fs::remove_dir_all(archive.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn a_cut_archive_is_an_error() {
        let mut e = entry("a", b'0', "", b"abcdef");
        e.truncate(BLOCK + 3);
        let (archive, out) = tar_gz("cut", &[]);
        let file = File::create(&archive).unwrap();
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        gz.write_all(&e).unwrap();
        gz.finish().unwrap();
        assert!(unpack(&archive, &out).is_err());
        std::fs::remove_dir_all(archive.parent().unwrap()).unwrap();
    }
}
