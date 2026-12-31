//! The signed manifest of a release: what makes an update trusted beyond GitHub's word.
//!
//! The release workflow (`.github/workflows/release.yml`, `scripts/release/make-manifest.py`)
//! publishes beside every release's files `openOMSI-<version>-manifest.json`: per file its
//! size and SHA-256, and for each archive the SHA-256 of every file in it. The manifest is
//! signed with the project's Ed25519 key (the secret `OPENOMSI_UPDATE_SIGNING_KEY`); the
//! signature, 64 bytes in hex, is `openOMSI-<version>-manifest.json.sig`. The public key is
//! [`UPDATE_KEY`], built into every program.
//!
//! An update to a release newer than this build is installed only when its manifest is
//! there, its signature checks against the built-in key, it names this version and this
//! platform's file, and the file and everything unpacked from it match the manifest
//! (`trusted`, `check_unpacked`). The same holds when going back to an earlier release
//! (when the project lists this build as broken) from [`FIRST_SIGNED`] on; one made before
//! the manifests needs GitHub's SHA-256.
//!
//! `OMSI_UPDATE_KEY=<hex>` adds a key, only together with `OMSI_UPDATE_URL` (the start
//! guard's end-to-end test signs its fake releases with a key of its own).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// The project's update signing key (Ed25519, public). Its private half is the release
/// workflow's secret `OPENOMSI_UPDATE_SIGNING_KEY`; see docs/VERSIONING.md, Signed updates.
pub const UPDATE_KEY: &str = "78a16bf9041eb6d34c3a99f0ef048aa77df822c09c480c457380a8c1ee177e04";

/// The first release published with a signed manifest.
pub(super) const FIRST_SIGNED: &str = "0.3.60";

/// The manifest's file name in a release.
pub fn manifest_name(version: &str) -> String {
    format!("openOMSI-{version}-manifest.json")
}

/// One file of a release, as its manifest describes it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct SignedFile {
    pub size: u64,
    pub sha256: String,
    /// An archive's files: the path inside it (`/` between folders) and its SHA-256.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub version: String,
    pub assets: BTreeMap<String, SignedFile>,
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let t = text.trim();
    if t.len() % 2 != 0 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok())
        .collect()
}

/// The keys an update may be signed with.
fn keys() -> Vec<Vec<u8>> {
    let mut keys: Vec<Vec<u8>> = hex_bytes(UPDATE_KEY).into_iter().collect();
    if omsi_cfg::flags::OMSI_UPDATE_URL.is_set() {
        if let Some(k) = omsi_cfg::flags::OMSI_UPDATE_KEY.var().and_then(hex_bytes) {
            keys.push(k);
        }
    }
    keys
}

/// `json` checked against `signature` (hex) with one of `keys`, then read: it must be the
/// manifest of `version`.
pub fn verify(
    json: &[u8],
    signature: &str,
    keys: &[Vec<u8>],
    version: &str,
) -> anyhow::Result<Manifest> {
    let sig = hex_bytes(signature)
        .filter(|s| s.len() == 64)
        .ok_or_else(|| anyhow::anyhow!("the manifest's signature is not 64 bytes in hex"))?;
    let good = keys.iter().filter(|k| k.len() == 32).any(|k| {
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, k)
            .verify(json, &sig)
            .is_ok()
    });
    if !good {
        anyhow::bail!("the manifest's signature does not match openOMSI's key");
    }
    let m: Manifest = serde_json::from_slice(json)
        .map_err(|e| anyhow::anyhow!("the signed manifest cannot be read ({e})"))?;
    if m.format != 1 {
        anyhow::bail!(
            "the signed manifest has format {}, this build reads 1",
            m.format
        );
    }
    if m.version.trim_start_matches(['v', 'V']) != version {
        anyhow::bail!(
            "the signed manifest is the one of {}, not of {version}",
            m.version
        );
    }
    for (name, f) in &m.assets {
        let ok = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
        if !ok(&f.sha256) || !f.files.values().all(|h| ok(h)) {
            anyhow::bail!("the signed manifest has a malformed SHA-256 for {name}");
        }
    }
    Ok(m)
}

/// A URL's body, None when it is not there (404).
fn fetch(url: &str) -> anyhow::Result<Option<Vec<u8>>> {
    if let Some(p) = url.strip_prefix("file://") {
        return match std::fs::read(p) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        };
    }
    match super::with_retries("fetching the signed manifest", || {
        super::agent().get(url).call()
    }) {
        Ok(r) => {
            let mut b = Vec::new();
            std::io::Read::read_to_end(&mut r.into_reader().take(4 << 20), &mut b)?;
            Ok(Some(b))
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(e) => anyhow::bail!("{}", super::short_error(&e)),
    }
}

/// The release's manifest, checked: None when the release has none.
pub fn manifest_of(r: &super::Release) -> anyhow::Result<Option<Manifest>> {
    let Some(url) = &r.manifest_url else {
        return Ok(None);
    };
    let Some(json) = fetch(url)? else {
        return Ok(None);
    };
    let sig = fetch(&format!("{url}.sig"))?
        .ok_or_else(|| anyhow::anyhow!("the manifest has no signature beside it"))?;
    let sig = String::from_utf8(sig).map_err(|_| anyhow::anyhow!("the signature is not text"))?;
    verify(&json, &sig, &keys(), &r.version).map(Some)
}

/// `r` as its signed manifest vouches for it: size and SHA-256 from the manifest (GitHub's
/// own SHA-256 must agree), and the archive's files to check once unpacked. A release newer
/// than this build, or from `FIRST_SIGNED` on, is refused without a valid manifest; one from
/// before keeps GitHub's SHA-256, without which it is refused too.
pub fn trusted(r: &super::Release, current: &str) -> anyhow::Result<super::Release> {
    let m = manifest_of(r)
        .map_err(|e| anyhow::anyhow!("openOMSI {} was not installed: {e}", r.version))?;
    trusted_with(r, current, m)
}

pub(crate) fn trusted_with(
    r: &super::Release,
    current: &str,
    m: Option<Manifest>,
) -> anyhow::Result<super::Release> {
    let Some(m) = m else {
        if super::newer(&r.version, current) || !super::newer(FIRST_SIGNED, &r.version) {
            anyhow::bail!(
                "openOMSI {} has no signed manifest, so it cannot be checked and is not installed",
                r.version
            );
        }
        if r.sha256.is_none() {
            anyhow::bail!(
                "openOMSI {} has neither a signed manifest nor a SHA-256 to check it by",
                r.version
            );
        }
        return Ok(r.clone());
    };
    let f = m.assets.get(&r.asset_name).ok_or_else(|| {
        anyhow::anyhow!(
            "the signed manifest of {} does not list {}",
            r.version,
            r.asset_name
        )
    })?;
    if let Some(gh) = &r.sha256 {
        if !gh.eq_ignore_ascii_case(&f.sha256) {
            anyhow::bail!(
                "GitHub lists {} with SHA-256 {gh}, the signed manifest with {}",
                r.asset_name,
                f.sha256
            );
        }
    }
    if r.size > 0 && r.size != f.size {
        anyhow::bail!(
            "GitHub lists {} with {} bytes, the signed manifest with {}",
            r.asset_name,
            r.size,
            f.size
        );
    }
    let mut t = r.clone();
    t.sha256 = Some(f.sha256.to_ascii_lowercase());
    t.size = f.size;
    t.signed_files = (!f.files.is_empty()).then(|| f.files.clone());
    Ok(t)
}

fn sha256_of(p: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let mut f = std::fs::File::open(p)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Every file unpacked into `dir` is one the manifest lists, with its SHA-256, and every
/// file it lists is there. Links are left to `unpack`, which only makes ones that point
/// inside the folder.
pub fn check_unpacked(dir: &Path, files: &BTreeMap<String, String>) -> anyhow::Result<()> {
    let mut seen = 0usize;
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let kind = e.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                stack.push((e.path(), rel));
                continue;
            }
            let Some(want) = files.get(&rel) else {
                anyhow::bail!("the update holds {rel}, which its signed manifest does not list");
            };
            let got = sha256_of(&e.path())?;
            if !got.eq_ignore_ascii_case(want) {
                anyhow::bail!("{rel} in the update does not match its signed manifest");
            }
            seen += 1;
        }
    }
    if seen != files.len() {
        anyhow::bail!(
            "the update holds {seen} of the {} files its signed manifest lists",
            files.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A manifest signed by `openssl pkeyutl -sign -rawin` (what release.yml runs) with a
    /// throwaway key: ring reads OpenSSL's Ed25519 signatures as they are.
    const OPENSSL_KEY: &str = "25974b5206caf23ab10679924bc14ea674b132c6f8737c877f281547baea30a9";
    const OPENSSL_JSON: &str = r#"{"format":1,"version":"0.9.2","assets":{"openOMSI-0.9.2-linux-x64.zip":{"size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}}}"#;
    const OPENSSL_SIG: &str = "85000bc34cc226997ba37efdbbda696da1a9ee5c130d4d8ed104ff9bc7156d5e3e14a7bf729f229e916e8303011340d9227001e218326338757e4c746a95d908";

    fn key() -> Vec<Vec<u8>> {
        vec![hex_bytes(OPENSSL_KEY).unwrap()]
    }

    fn release(version: &str, sha256: Option<&str>) -> crate::updater::Release {
        crate::updater::Release {
            version: version.into(),
            page: String::new(),
            notes: String::new(),
            asset_name: format!("openOMSI-{version}-linux-x64.zip"),
            asset_url: String::new(),
            size: 3,
            sha256: sha256.map(str::to_string),
            manifest_url: None,
            signed_files: None,
        }
    }

    #[test]
    fn the_built_in_key_is_a_key() {
        assert_eq!(hex_bytes(UPDATE_KEY).map(|k| k.len()), Some(32));
    }

    #[test]
    fn a_signed_manifest_is_read_only_when_its_signature_holds() {
        let m = verify(OPENSSL_JSON.as_bytes(), OPENSSL_SIG, &key(), "0.9.2").unwrap();
        assert_eq!(m.assets["openOMSI-0.9.2-linux-x64.zip"].size, 3);
        // one byte changed, another version, another key, a cut signature
        let tampered = OPENSSL_JSON.replace("\"size\":3", "\"size\":4");
        assert!(verify(tampered.as_bytes(), OPENSSL_SIG, &key(), "0.9.2").is_err());
        assert!(verify(OPENSSL_JSON.as_bytes(), OPENSSL_SIG, &key(), "0.9.3").is_err());
        let other = vec![hex_bytes(UPDATE_KEY).unwrap()];
        assert!(verify(OPENSSL_JSON.as_bytes(), OPENSSL_SIG, &other, "0.9.2").is_err());
        assert!(
            verify(
                OPENSSL_JSON.as_bytes(),
                &OPENSSL_SIG[..100],
                &key(),
                "0.9.2"
            )
            .is_err()
        );
        // (a line end after the hex, as `xxd -p` writes it, is fine)
        assert!(
            verify(
                OPENSSL_JSON.as_bytes(),
                &format!("{OPENSSL_SIG}\n"),
                &key(),
                "0.9.2"
            )
            .is_ok()
        );
    }

    #[test]
    fn a_newer_release_needs_its_manifest_an_older_one_its_sha256() {
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let m = || Some(verify(OPENSSL_JSON.as_bytes(), OPENSSL_SIG, &key(), "0.9.2").unwrap());
        // newer than the build: refused without a manifest, taken with one
        assert!(trusted_with(&release("0.9.2", Some(sha)), "0.9.1", None).is_err());
        let t = trusted_with(&release("0.9.2", None), "0.9.1", m()).unwrap();
        assert_eq!(t.sha256.as_deref(), Some(sha));
        // GitHub and the manifest disagree: refused
        let other = "00".repeat(32);
        assert!(trusted_with(&release("0.9.2", Some(&other)), "0.9.1", m()).is_err());
        let mut big = release("0.9.2", None);
        big.size = 4;
        assert!(trusted_with(&big, "0.9.1", m()).is_err());
        // another platform's file is not in this manifest
        let mut win = release("0.9.2", None);
        win.asset_name = "openOMSI-0.9.2-windows-x64.zip".into();
        assert!(trusted_with(&win, "0.9.1", m()).is_err());
        // going back to a release made before the manifests: GitHub's SHA-256 is needed
        assert!(trusted_with(&release("0.3.59", Some(sha)), "0.9.1", None).is_ok());
        assert!(trusted_with(&release("0.3.59", None), "0.9.1", None).is_err());
        // going back to one made since: its manifest is needed as well
        for v in ["0.3.60", "0.3.60.1", "0.9.0"] {
            assert!(trusted_with(&release(v, Some(sha)), "0.9.1", None).is_err());
        }
        assert!(trusted_with(&release("0.9.2", Some(sha)), "0.9.3", m()).is_ok());
    }

    #[test]
    fn unpacked_files_must_be_the_ones_the_manifest_lists() {
        let dir = std::env::temp_dir().join(format!("omsi-signed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("openOMSI.app/Contents")).unwrap();
        std::fs::write(dir.join("openomsi"), "abc").unwrap();
        std::fs::write(dir.join("openOMSI.app/Contents/Info.plist"), "abc").unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_string();
        let mut files = BTreeMap::new();
        files.insert("openomsi".to_string(), sha.clone());
        files.insert("openOMSI.app/Contents/Info.plist".to_string(), sha.clone());
        check_unpacked(&dir, &files).unwrap();
        // a file changed
        std::fs::write(dir.join("openomsi"), "abd").unwrap();
        assert!(check_unpacked(&dir, &files).is_err());
        std::fs::write(dir.join("openomsi"), "abc").unwrap();
        // one more file than listed
        std::fs::write(dir.join("extra.dll"), "abc").unwrap();
        assert!(check_unpacked(&dir, &files).is_err());
        std::fs::remove_file(dir.join("extra.dll")).unwrap();
        // one listed file missing
        files.insert("gone.dll".to_string(), sha);
        assert!(check_unpacked(&dir, &files).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
