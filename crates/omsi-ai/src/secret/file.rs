use super::Secret;
use crate::AiError;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

const FILE: &str = if cfg!(windows) {
    "ai-keys.dpapi"
} else {
    "ai-keys.json"
};

fn all(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read(dir.join(FILE))
        .ok()
        .and_then(|bytes| opened(&bytes))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn read(dir: &Path, account: &str) -> Option<Secret> {
    all(dir).get(account).and_then(|k| Secret::new(k).ok())
}

/// Sets the key of `account`, or removes it.
pub fn change(dir: &Path, account: &str, key: Option<&Secret>) -> Result<(), AiError> {
    let mut keys = all(dir);
    let changed = match key {
        Some(key) => {
            keys.insert(account.to_string(), key.reveal().to_string());
            true
        }
        None => keys.remove(account).is_some(),
    };
    if !changed {
        return Ok(());
    }
    write(dir, &keys).map_err(|e| AiError::Setup(format!("the API key could not be kept: {e}")))
}

fn write(dir: &Path, keys: &BTreeMap<String, String>) -> std::io::Result<()> {
    let path = dir.join(FILE);
    if keys.is_empty() {
        return std::fs::remove_file(path);
    }
    std::fs::create_dir_all(dir)?;
    let bytes = sealed(&serde_json::to_vec(keys)?)
        .ok_or_else(|| std::io::Error::other("the system did not seal it"))?;
    let fresh = path.with_extension("new");
    let _ = std::fs::remove_file(&fresh);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&fresh)?.write_all(&bytes)?;
    std::fs::rename(fresh, path)
}

#[cfg(not(windows))]
fn sealed(bytes: &[u8]) -> Option<Vec<u8>> {
    Some(bytes.to_vec())
}

#[cfg(not(windows))]
fn opened(bytes: &[u8]) -> Option<Vec<u8>> {
    Some(bytes.to_vec())
}

#[cfg(windows)]
fn sealed(bytes: &[u8]) -> Option<Vec<u8>> {
    dpapi(bytes, true)
}

#[cfg(windows)]
fn opened(bytes: &[u8]) -> Option<Vec<u8>> {
    dpapi(bytes, false)
}

#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: `input` points at `data` for the call; the system's buffer `out` is copied, then freed
    unsafe {
        let done = if protect {
            let label = windows::core::w!("openOMSI AI keys");
            CryptProtectData(&input, label, None, None, None, flags, &mut out)
        } else {
            CryptUnprotectData(&input, None, None, None, None, flags, &mut out)
        };
        done.ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_for_its_own_account_and_removed_again() {
        let dir = std::env::temp_dir().join(format!("omsi-ai-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let key = Secret::new("sk-test-1234567890").unwrap();
        change(&dir, "openai@api.openai.com:443", Some(&key)).unwrap();
        assert_eq!(read(&dir, "openai@api.openai.com:443"), Some(key));
        assert_eq!(read(&dir, "openai@evil.example:443"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join(FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        change(&dir, "openai@api.openai.com:443", None).unwrap();
        assert!(!dir.join(FILE).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
