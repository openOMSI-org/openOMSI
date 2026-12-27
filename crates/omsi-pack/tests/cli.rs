use std::{
    process::Command,
    sync::atomic::AtomicBool,
    time::{SystemTime, UNIX_EPOCH},
};

use omsi_pack::{
    AssetInput, PackMetadata, SigningKey, create_licensed_pack, create_pack, random_content_key,
};
#[cfg(any(target_os = "macos", windows))]
use omsi_pack::{Dependency, SystemKeyStore, TrustedPublishers, forget_unlock};
use sha2::Digest;

fn hash(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn private_file(path: &std::path::Path, bytes: &[u8]) {
    use std::fs::OpenOptions;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write as _;
    options.open(path).unwrap().write_all(bytes).unwrap();
}

fn bounded_cli_error(stderr: &[u8], secret: &[u8]) -> String {
    if stderr.windows(secret.len()).any(|window| window == secret) {
        return "[redacted diagnostic]".into();
    }
    String::from_utf8_lossy(stderr).chars().take(512).collect()
}

#[cfg(any(target_os = "macos", windows))]
struct UnlockCleanup {
    pack: std::path::PathBuf,
    trusted: TrustedPublishers,
}

#[cfg(any(target_os = "macos", windows))]
impl Drop for UnlockCleanup {
    fn drop(&mut self) {
        let _ = forget_unlock(&self.pack, &self.trusted, &SystemKeyStore);
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn command_line_issues_unlocks_and_reopens_a_signed_pack_in_a_new_process() {
    let root = std::env::temp_dir().join(format!("omsi-pack-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let private = root.join("publisher.pk8");
    let trust = root.join("Publishers.json");
    let binary = env!("CARGO_BIN_EXE_omsi-pack");
    let result = Command::new(binary)
        .args([
            "keygen",
            private.to_str().unwrap(),
            trust.to_str().unwrap(),
            "owned-cli-publisher",
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "keygen failed");
    assert_eq!(std::fs::metadata(&private).unwrap().len() > 0, true);

    let signer = SigningKey::from_pkcs8(&std::fs::read(&private).unwrap()).unwrap();
    let key = random_content_key().unwrap();
    let pack_key = root.join("publisher-pack-key.bin");
    private_file(&pack_key, &key);
    let pack = root.join("fixture.oopp");
    create_pack(
        &pack,
        PackMetadata {
            publisher_id: "owned-cli-publisher".into(),
            author: "Fixture Author".into(),
            pack_id: "owned-cli-pack".into(),
            version: "1.0.0".into(),
            license: "CC0-1.0".into(),
            redistribution: false,
            key_id: Some(hash(&key)),
            dependencies: vec![Dependency {
                publisher_id: "base".into(),
                pack_id: "base-pack".into(),
                version: "1.0.0".into(),
            }],
        },
        &[AssetInput {
            id: "owned-fixture-asset".into(),
            path: "maps/Fixture/global.cfg".into(),
            source_sha256: hash(b"source"),
            bytes: b"[name]\r\nFixture\r\n".to_vec(),
        }],
        &signer,
        Some(&key),
        &AtomicBool::new(false),
    )
    .unwrap();
    let entitlement = root.join("entitlement.json");
    let expires = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600)
        .to_string();
    let issued = Command::new(binary)
        .args([
            "issue",
            pack.to_str().unwrap(),
            private.to_str().unwrap(),
            pack_key.to_str().unwrap(),
            &expires,
            entitlement.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        issued.status.success(),
        "issuer failed: {}",
        bounded_cli_error(&issued.stderr, &key)
    );
    assert!(!String::from_utf8_lossy(&issued.stdout).contains("\"content_key\""));

    let trusted = TrustedPublishers::load_file(&trust).unwrap();
    let _cleanup = UnlockCleanup {
        pack: pack.clone(),
        trusted,
    };
    let unlocked = Command::new(binary)
        .args([
            "unlock",
            pack.to_str().unwrap(),
            entitlement.to_str().unwrap(),
            trust.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(unlocked.status.success(), "unlock failed");
    let after_restart = Command::new(binary)
        .args(["inspect", pack.to_str().unwrap(), trust.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        after_restart.status.success(),
        "inspection after restart failed"
    );
    assert!(String::from_utf8_lossy(&after_restart.stdout).contains("owned-cli-pack"));
    assert!(!String::from_utf8_lossy(&after_restart.stdout).contains("content_key"));
    drop(_cleanup);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn command_line_issue_names_the_licence_id_the_pack_was_built_for() {
    let root = std::env::temp_dir().join(format!("omsi-pack-cli-licence-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let private = root.join("publisher.pk8");
    let trust = root.join("Publishers.json");
    let binary = env!("CARGO_BIN_EXE_omsi-pack");
    let keygen = Command::new(binary)
        .args([
            "keygen",
            private.to_str().unwrap(),
            trust.to_str().unwrap(),
            "owned-cli-publisher",
        ])
        .output()
        .unwrap();
    assert!(keygen.status.success(), "keygen failed");
    let signer = SigningKey::from_pkcs8(&std::fs::read(&private).unwrap()).unwrap();
    let key = random_content_key().unwrap();
    let pack_key = root.join("pack-key.bin");
    private_file(&pack_key, &key);
    let metadata = PackMetadata {
        publisher_id: "owned-cli-publisher".into(),
        author: "Fixture Author".into(),
        pack_id: "owned-cli-pack".into(),
        version: "1.0.0".into(),
        license: "CC0-1.0".into(),
        redistribution: false,
        key_id: Some(hash(&key)),
        dependencies: Vec::new(),
    };
    let input = [AssetInput {
        id: "owned-fixture-asset".into(),
        path: "maps/Fixture/global.cfg".into(),
        source_sha256: hash(b"source"),
        bytes: b"[name]\r\nFixture\r\n".to_vec(),
    }];
    let licensed = root.join("licensed.oopp");
    create_licensed_pack(
        &licensed,
        metadata.clone(),
        "lic-0001",
        &input,
        &signer,
        &key,
        &AtomicBool::new(false),
    )
    .unwrap();
    let shared = root.join("shared.oopp");
    create_pack(
        &shared,
        metadata,
        &input,
        &signer,
        Some(&key),
        &AtomicBool::new(false),
    )
    .unwrap();
    let expires = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600)
        .to_string();
    let issue = |pack: &std::path::Path, output: &str, extra: &[&str]| {
        let output = root.join(output);
        let result = Command::new(binary)
            .args([
                "issue",
                pack.to_str().unwrap(),
                private.to_str().unwrap(),
                pack_key.to_str().unwrap(),
                &expires,
                output.to_str().unwrap(),
            ])
            .args(extra)
            .output()
            .unwrap();
        (result, output)
    };
    for (pack, extra) in [
        (&licensed, &[][..]),
        (&licensed, &["--licence-id", "lic-0002"][..]),
        (&shared, &["--licence-id", "lic-0001"][..]),
    ] {
        let (result, output) = issue(pack, "refused.json", extra);
        assert!(!result.status.success(), "issuer accepted {extra:?}");
        assert!(!output.exists());
        assert!(String::from_utf8_lossy(&result.stderr).contains("licence ID"));
    }
    let (result, output) = issue(&licensed, "licence.json", &["--licence-id", "lic-0001"]);
    assert!(
        result.status.success(),
        "issuer failed: {}",
        bounded_cli_error(&result.stderr, &key)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("lic-0001"));
    assert!(
        String::from_utf8_lossy(&std::fs::read(output).unwrap())
            .contains("\"licence_id\":\"lic-0001\"")
    );
    let (result, _) = issue(&shared, "shared.json", &[]);
    assert!(result.status.success(), "issuer failed for a shared pack");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn command_line_creates_a_list_key_once_and_takes_all_three_revocation_options_or_none() {
    let root = std::env::temp_dir().join(format!("omsi-pack-cli-list-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let binary = env!("CARGO_BIN_EXE_omsi-pack");
    let key = root.join("list-key.jwk");
    let create = || {
        Command::new(binary)
            .arg("revocation-key")
            .arg(&key)
            .output()
            .unwrap()
    };
    let first = create();
    assert!(first.status.success());
    let public = String::from_utf8(first.stdout).unwrap();
    assert_eq!(public.trim().len(), 64);
    let jwk: serde_json::Value = serde_json::from_slice(&std::fs::read(&key).unwrap()).unwrap();
    assert_eq!(
        (&jwk["kty"], &jwk["crv"]),
        (&"OKP".into(), &"Ed25519".into())
    );
    // 32 bytes of base64url without padding
    assert_eq!(jwk["d"].as_str().unwrap().len(), 43);
    assert_eq!(jwk["x"].as_str().unwrap().len(), 43);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&key).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let before = std::fs::read(&key).unwrap();
    assert!(!create().status.success(), "the key was overwritten");
    assert_eq!(std::fs::read(&key).unwrap(), before);
    let partial = Command::new(binary)
        .args(["issue", "p", "k", "c", "1", "o", "--revocation-id", "a"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&partial.stderr).contains("go together"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn command_line_builds_a_pack_from_a_folder() {
    let root = std::env::temp_dir().join(format!("omsi-pack-cli-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let folder = root.join("content/Vehicles/Test Bus");
    std::fs::create_dir_all(folder.join("Model")).unwrap();
    std::fs::write(folder.join("test.bus"), "[friendlyname]\n").unwrap();
    std::fs::write(folder.join("Model/body.o3d"), [1, 2, 3]).unwrap();
    for skipped in [".DS_Store", "Thumbs.db", "desktop.ini"] {
        std::fs::write(folder.join(skipped), "x").unwrap();
    }
    let binary = env!("CARGO_BIN_EXE_omsi-pack");
    let signing = root.join("signing.pk8");
    let trust = root.join("Publishers.json");
    let run = |args: &[&str]| {
        Command::new(binary)
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        run(&["keygen", "signing.pk8", "Publishers.json", "maker"])
            .status
            .success()
    );
    assert!(signing.exists() && trust.exists());
    let build = [
        "build",
        "content",
        "bus.oopp",
        "signing.pk8",
        "maker",
        "test-bus",
        "1.0.0",
        "--encrypt",
        "pack-key.bin",
    ];
    let first = run(&build);
    assert!(first.status.success(), "{:?}", first.stderr);
    let key = std::fs::read(root.join("pack-key.bin")).unwrap();
    assert_eq!(key.len(), 32);
    let trusted = omsi_pack::TrustedPublishers::load_file(&trust).unwrap();
    let pack = omsi_pack::VerifiedPack::open_for_authoring(
        &root.join("bus.oopp"),
        &trusted,
        Some(key.clone().try_into().unwrap()),
    )
    .unwrap();
    let paths: Vec<&str> = pack.assets().iter().map(|a| a.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "Vehicles/Test Bus/Model/body.o3d",
            "Vehicles/Test Bus/test.bus"
        ]
    );
    // neither the pack nor the key is overwritten
    assert!(!run(&build).status.success());
    let mut again = build;
    again[2] = "other.oopp";
    assert!(!run(&again).status.success());
    assert_eq!(std::fs::read(root.join("pack-key.bin")).unwrap(), key);
    // too big a file is named, and no key is left behind
    let big = std::fs::File::create(folder.join("big.dds")).unwrap();
    big.set_len(64 * 1024 * 1024 + 1).unwrap();
    again[8] = "other-key.bin";
    let refused = run(&again);
    assert!(String::from_utf8_lossy(&refused.stderr).contains("big.dds is larger than 64 MiB"));
    assert!(!root.join("other-key.bin").exists() && !root.join("other.oopp").exists());
    std::fs::remove_dir_all(root).unwrap();
}
