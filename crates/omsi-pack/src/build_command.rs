//! `omsi-pack build`: a signed pack from a folder laid out like the game's own.

use crate::{PRIVATE_KEY_LIMIT, read_private_file, show, text_arg, write_private_file};
use omsi_pack::{
    AssetInput, PackMetadata, SigningKey, create_licensed_pack, create_pack, random_content_key,
    sha256_hex,
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use zeroize::Zeroizing;

// the limits of the format, checked before anything is read so the file can be named
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const MAX_TOTAL: u64 = 1024 * 1024 * 1024;

pub fn build(args: &[OsString]) -> Result<(), String> {
    let [
        folder,
        out,
        signing,
        publisher,
        pack_id,
        version,
        options @ ..,
    ] = args
    else {
        return Err(
            "build needs <folder> <out.oopp> <signing.pk8> <publisher-id> <pack-id> <version>"
                .into(),
        );
    };
    // (absolute: a bare file name has no parent folder to build beside)
    let (folder, out) = (Path::new(folder), std::path::absolute(out).map_err(show)?);
    let out = out.as_path();
    let (publisher, pack_id, version) =
        (text_arg(publisher)?, text_arg(pack_id)?, text_arg(version)?);
    let (mut key_path, mut licence_id, mut author) = (None, None, None);
    for pair in options.chunks(2) {
        let [name, value] = pair else {
            return Err("every option of build takes a value".into());
        };
        let repeated = match name.to_str() {
            Some("--encrypt") => key_path.replace(Path::new(value)).is_some(),
            Some("--licence-id") => licence_id.replace(text_arg(value)?).is_some(),
            Some("--author") => author.replace(text_arg(value)?).is_some(),
            _ => return Err("unknown option of build".into()),
        };
        if repeated {
            return Err("an option of build was given twice".into());
        }
    }
    if licence_id.is_some() && key_path.is_none() {
        return Err("--licence-id needs --encrypt".into());
    }
    if out.exists() {
        return Err("refusing to overwrite an existing pack".into());
    }
    if !["Vehicles", "Sceneryobjects"]
        .iter()
        .any(|name| folder.join(name).is_dir())
    {
        return Err(format!(
            "{} has no Vehicles or Sceneryobjects folder in it",
            folder.display()
        ));
    }
    let signing_bytes =
        Zeroizing::new(read_private_file(Path::new(signing), PRIVATE_KEY_LIMIT).map_err(show)?);
    let signer = SigningKey::from_pkcs8(&signing_bytes).map_err(show)?;
    let inputs = inputs(folder)?;
    let key = match key_path {
        Some(_) => Some(Zeroizing::new(random_content_key().map_err(show)?)),
        None => None,
    };
    if let (Some(path), Some(key)) = (key_path, &key) {
        write_private_file(path, &**key).map_err(show)?;
    }
    let metadata = PackMetadata {
        publisher_id: publisher.into(),
        author: author.unwrap_or(publisher).into(),
        pack_id: pack_id.into(),
        version: version.into(),
        license: "proprietary".into(),
        redistribution: false,
        key_id: key.as_ref().map(|k| sha256_hex(&**k)),
        dependencies: Vec::new(),
    };
    let never = AtomicBool::new(false);
    let built = match (licence_id, &key) {
        (Some(id), Some(key)) => {
            create_licensed_pack(out, metadata, id, &inputs, &signer, key, &never)
        }
        _ => create_pack(out, metadata, &inputs, &signer, key.as_deref(), &never),
    };
    if let Err(error) = built {
        // (a key for a pack that was never made)
        if let Some(path) = key_path {
            let _ = fs::remove_file(path);
        }
        return Err(show(error));
    }
    println!(
        "Built {pack_id} {version} with {} file(s){}.",
        inputs.len(),
        if key.is_some() { ", encrypted" } else { "" }
    );
    Ok(())
}

/// Every file of `folder`, by its path in it, but not what a file manager leaves behind.
fn inputs(folder: &Path) -> Result<Vec<AssetInput>, String> {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    let mut total = 0;
    let mut pending = vec![(String::new(), folder.to_path_buf())];
    while let Some((prefix, dir)) = pending.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(show)?;
            let path = entry.path();
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| format!("{} has a name that is not UTF-8", path.display()))?;
            if name.starts_with('.')
                || name.eq_ignore_ascii_case("Thumbs.db")
                || name.eq_ignore_ascii_case("desktop.ini")
            {
                continue;
            }
            let rel = format!("{prefix}{name}");
            let meta = entry.metadata().map_err(show)?;
            if meta.is_dir() {
                pending.push((format!("{rel}/"), path));
                continue;
            }
            if !meta.is_file() {
                return Err(format!("{rel} is a link, not a file"));
            }
            if meta.len() > MAX_FILE {
                return Err(format!("{rel} is larger than 64 MiB"));
            }
            total += meta.len();
            if total > MAX_TOTAL {
                return Err("the folder holds more than 1 GiB".into());
            }
            files.push((rel, path));
            if files.len() > MAX_FILES {
                return Err("the folder holds more than 4096 files".into());
            }
        }
    }
    files.sort();
    files
        .into_iter()
        .map(|(rel, path)| {
            let bytes = fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
            Ok(AssetInput {
                // (the path is the asset's identity, or its hash where it is too long for one)
                id: if rel.len() <= 256 {
                    rel.clone()
                } else {
                    sha256_hex(rel.as_bytes())
                },
                path: rel,
                source_sha256: sha256_hex(&bytes),
                bytes,
            })
        })
        .collect()
}
