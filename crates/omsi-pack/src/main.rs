use std::{
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    process,
};

use omsi_pack::{
    Revocation, SigningKey, SystemKeyStore, TrustedPublishers, VerifiedPack, issue_entitlement,
    issue_revocable_entitlement, load_manifest_signed_by, unlock,
};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair},
};
use zeroize::Zeroizing;

mod build_command;

const PRIVATE_KEY_LIMIT: usize = 16 * 1024;
const CONTENT_KEY_LENGTH: usize = 32;
const ENTITLEMENT_LIMIT: usize = 64 * 1024;

fn main() {
    if let Err(error) = run() {
        eprintln!("omsi-pack: {error}");
        process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<OsString> = env::args_os().collect();
    match args.get(1).and_then(|s| s.to_str()) {
        Some("keygen") if args.len() == 5 => keygen(Path::new(&args[2]), Path::new(&args[3]), &text_arg(&args[4])?),
        Some("issue") if args.len() >= 7 => {
            let (licence_id, revocation) = issue_options(&args[7..])?;
            issue(
                Path::new(&args[2]),
                Path::new(&args[3]),
                Path::new(&args[4]),
                text_arg(&args[5])?,
                Path::new(&args[6]),
                licence_id,
                revocation.as_ref(),
            )
        }
        Some("build") => build_command::build(&args[2..]),
        Some("revocation-key") if args.len() == 3 => revocation_key(Path::new(&args[2])),
        Some("unlock") if args.len() == 5 => unlock_pack(
            Path::new(&args[2]),
            Path::new(&args[3]),
            Path::new(&args[4]),
        ),
        Some("inspect") if args.len() == 4 => inspect_pack(Path::new(&args[2]), Path::new(&args[3])),
        _ => Err("usage: omsi-pack keygen <signing.pk8> <Publishers.json> <publisher-id> | issue <pack.oopp> <signing.pk8> <pack-key.bin> <expires-unix> <entitlement.json> [--licence-id <id>] [--revocation-url <https-url> --revocation-key <hex> --revocation-id <id>] | revocation-key <list-key.jwk> | build <folder> <out.oopp> <signing.pk8> <publisher-id> <pack-id> <version> [--encrypt <pack-key.bin>] [--licence-id <id>] [--author <name>] | unlock <pack.oopp> <entitlement.json> <Publishers.json> | inspect <pack.oopp> <Publishers.json>".into()),
    }
}

fn keygen(private_path: &Path, trust_path: &Path, publisher: &str) -> Result<(), String> {
    if private_path.exists() || trust_path.exists() {
        return Err("refusing to overwrite an existing key or publisher file".into());
    }
    let signer = SigningKey::generate(&SystemRandom::new()).map_err(show)?;
    let mut trust = TrustedPublishers::default();
    trust.insert(publisher, signer.key_id(), signer.public_key());
    signer.save_private_key(private_path).map_err(show)?;
    if let Err(error) = trust.save_file(trust_path) {
        let _ = fs::remove_file(private_path);
        return Err(show(error));
    }
    println!(
        "Created publisher signing key {} and trusted publisher file.",
        signer.key_id()
    );
    Ok(())
}

fn issue(
    pack: &Path,
    private_path: &Path,
    key_path: &Path,
    expires: &str,
    output: &Path,
    licence_id: Option<&str>,
    revocation: Option<&Revocation>,
) -> Result<(), String> {
    let expires = expires
        .parse::<u64>()
        .map_err(|_| "expiry must be Unix seconds".to_string())?;
    let signing_bytes =
        Zeroizing::new(read_private_file(private_path, PRIVATE_KEY_LIMIT).map_err(show)?);
    let signer = SigningKey::from_pkcs8(&signing_bytes).map_err(show)?;
    let key_bytes = Zeroizing::new(read_private_file(key_path, CONTENT_KEY_LENGTH).map_err(show)?);
    let key: [u8; CONTENT_KEY_LENGTH] = key_bytes
        .as_slice()
        .try_into()
        .map_err(|_| "pack key must contain exactly 32 bytes".to_string())?;
    let key = Zeroizing::new(key);
    let manifest = load_manifest_signed_by(pack, &signer).map_err(show)?;
    // A per-sale pack only takes the licence it was built for; naming it guards against
    // sending one buyer's licence with another buyer's pack.
    match (manifest.licence_id.as_deref(), licence_id) {
        (None, None) => {}
        (Some(built), Some(named)) if built == named => {}
        (Some(_), _) => {
            return Err(
                "this pack was built for a licence ID; pass the same --licence-id to issue it"
                    .into(),
            );
        }
        (None, Some(_)) => {
            return Err("this pack has no licence ID; issue it without --licence-id".into());
        }
    }
    let entitlement = Zeroizing::new(
        match revocation {
            Some(list) => issue_revocable_entitlement(&manifest, *key, expires, &signer, list),
            None => issue_entitlement(&manifest, *key, expires, &signer),
        }
        .map_err(show)?,
    );
    write_private_file(output, &entitlement).map_err(show)?;
    match &manifest.licence_id {
        Some(id) => println!(
            "Created publisher-signed offline entitlement for {} {}, licence {id}.",
            manifest.pack_id, manifest.version
        ),
        None => println!(
            "Created publisher-signed offline entitlement for {} {}.",
            manifest.pack_id, manifest.version
        ),
    }
    Ok(())
}

/// The options of `issue`, each at most once; the three of a revocation all or none.
fn issue_options(rest: &[OsString]) -> Result<(Option<&str>, Option<Revocation>), String> {
    let (mut licence_id, mut url, mut key, mut id) = (None, None, None, None);
    for pair in rest.chunks(2) {
        let [name, value] = pair else {
            return Err("every option of issue takes a value".into());
        };
        let slot = match name.to_str() {
            Some("--licence-id") => &mut licence_id,
            Some("--revocation-url") => &mut url,
            Some("--revocation-key") => &mut key,
            Some("--revocation-id") => &mut id,
            _ => return Err("unknown option of issue".into()),
        };
        if slot.replace(text_arg(value)?).is_some() {
            return Err("an option of issue was given twice".into());
        }
    }
    let revocation = match (url, key, id) {
        (None, None, None) => None,
        (Some(url), Some(key), Some(id)) => Some(Revocation {
            url: url.into(),
            key: key.into(),
            id: id.into(),
        }),
        _ => {
            return Err(
                "--revocation-url, --revocation-key and --revocation-id go together".into(),
            );
        }
    };
    Ok((licence_id, revocation))
}

/// Create the key that signs a list of withdrawn licences, as the JSON Web Key the list's
/// server imports, and print its public half for `issue --revocation-key`.
fn revocation_key(path: &Path) -> Result<(), String> {
    let mut seed = Zeroizing::new([0; 32]);
    SystemRandom::new()
        .fill(&mut *seed)
        .map_err(|_| "operating system random source failed")?;
    let public = Ed25519KeyPair::from_seed_unchecked(&*seed)
        .map_err(|_| "could not create the list key")?
        .public_key()
        .as_ref()
        .to_vec();
    let jwk = Zeroizing::new(format!(
        r#"{{"kty":"OKP","crv":"Ed25519","x":"{}","d":"{}"}}"#,
        base64url(&public),
        *Zeroizing::new(base64url(&*seed)),
    ));
    write_private_file(path, jwk.as_bytes()).map_err(show)?;
    let hex: String = public.iter().map(|b| format!("{b:02x}")).collect();
    println!("{hex}");
    Ok(())
}

/// Base64url without padding, as a JSON Web Key writes its bytes.
fn base64url(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0; 4];
        group[1..1 + chunk.len()].copy_from_slice(chunk);
        let group = u32::from_be_bytes(group);
        for digit in 0..=chunk.len() {
            out.push(DIGITS[(group >> (18 - 6 * digit)) as usize & 63] as char);
        }
    }
    out
}

fn unlock_pack(pack: &Path, entitlement_path: &Path, trust_path: &Path) -> Result<(), String> {
    let trusted = TrustedPublishers::load_file(trust_path).map_err(show)?;
    let entitlement =
        Zeroizing::new(read_private_file(entitlement_path, ENTITLEMENT_LIMIT).map_err(show)?);
    let manifest = unlock(pack, &entitlement, &trusted, &SystemKeyStore).map_err(show)?;
    println!(
        "Unlocked {} {} for offline play on this account.",
        manifest.pack_id, manifest.version
    );
    Ok(())
}

fn inspect_pack(pack: &Path, trust_path: &Path) -> Result<(), String> {
    let trusted = TrustedPublishers::load_file(trust_path).map_err(show)?;
    let verified = VerifiedPack::open_unlocked(pack, &trusted, &SystemKeyStore).map_err(show)?;
    let json = serde_json::to_string_pretty(verified.manifest()).map_err(|e| e.to_string())?;
    println!("{json}");
    Ok(())
}

fn read_private_file(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > max as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "private input is not a bounded regular file",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "private input must be owner-only",
            ));
        }
    }
    let file = File::open(path)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "private input exceeds its size limit",
        ));
    }
    Ok(bytes)
}

fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "refusing to overwrite an existing private file",
        ));
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn text_arg(value: &OsString) -> Result<&str, String> {
    value
        .to_str()
        .ok_or_else(|| "text arguments must be UTF-8".into())
}

fn show(error: impl std::fmt::Display) -> String {
    error.to_string()
}
