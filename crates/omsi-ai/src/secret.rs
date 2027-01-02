use crate::AiError;
use std::fmt;
#[cfg(not(target_os = "macos"))]
use std::path::PathBuf;

#[cfg(not(target_os = "macos"))]
mod file;
#[cfg(target_os = "macos")]
#[path = "secret/keychain.rs"]
mod system;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
#[path = "secret/keyring.rs"]
mod system;

/// An API key. It never appears in a log: its debug text is a placeholder.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(key: &str) -> Result<Secret, AiError> {
        let key = key.trim();
        let fits = (1..=4096).contains(&key.len()) && key.chars().all(|c| c.is_ascii_graphic());
        if fits {
            Ok(Secret(key.to_string()))
        } else {
            Err(AiError::Setup(
                "the API key has signs that no key has".into(),
            ))
        }
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// Where a key is kept, told to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// The password store of the system, or a file that only this account can open.
    Sealed,
    /// A file readable by this user only, not encrypted.
    PrivateFile,
}

#[cfg(not(target_os = "macos"))]
fn folder() -> Result<PathBuf, AiError> {
    omsi_cfg::folders::user_dir().ok_or_else(|| AiError::Setup("no settings folder".into()))
}

#[cfg(all(unix, not(any(target_os = "ios", target_os = "android"))))]
pub fn save(account: &str, key: &Secret) -> Result<Place, AiError> {
    #[cfg(target_os = "macos")]
    return system::save(account, key).map(|()| Place::Sealed);
    #[cfg(not(target_os = "macos"))]
    {
        if system::save(account, key) {
            file::change(&folder()?, account, None)?;
            return Ok(Place::Sealed);
        }
        file::change(&folder()?, account, Some(key))?;
        Ok(Place::PrivateFile)
    }
}

#[cfg(any(windows, target_os = "ios", target_os = "android"))]
pub fn save(account: &str, key: &Secret) -> Result<Place, AiError> {
    file::change(&folder()?, account, Some(key))?;
    Ok(Place::Sealed)
}

pub fn load(account: &str) -> Option<Secret> {
    find(account).map(|(key, _)| key)
}

/// Where the key of `account` is, when there is one.
pub fn place(account: &str) -> Option<Place> {
    find(account).map(|(_, place)| place)
}

fn find(account: &str) -> Option<(Secret, Place)> {
    #[cfg(all(unix, not(any(target_os = "ios", target_os = "android"))))]
    if let Some(key) = system::load(account) {
        return Some((key, Place::Sealed));
    }
    #[cfg(target_os = "macos")]
    return None;
    #[cfg(not(target_os = "macos"))]
    {
        let sealed = cfg!(any(windows, target_os = "ios", target_os = "android"));
        let place = if sealed {
            Place::Sealed
        } else {
            Place::PrivateFile
        };
        file::read(&folder().ok()?, account).map(|key| (key, place))
    }
}

pub fn clear(account: &str) -> Result<(), AiError> {
    #[cfg(all(unix, not(any(target_os = "ios", target_os = "android"))))]
    system::clear(account);
    #[cfg(not(target_os = "macos"))]
    file::change(&folder()?, account, None)?;
    Ok(())
}
