//! The player's companies (`~/.openomsi/companies.json`): the file's place and the changes the
//! launcher makes to it. What a company is and how it is checked is `omsi-company`.

use anyhow::Result;
pub use omsi_company::{Company, FleetEntry, LineRule, Store};
use std::path::{Path, PathBuf};

/// A file of `folder` that is not there yet, called after what is saved in it.
pub fn free_file(folder: &Path, name: &str, ending: &str) -> PathBuf {
    let plain = |c: char| {
        if c.is_alphanumeric() || c == '-' {
            c
        } else {
            '_'
        }
    };
    let stem: String = name.chars().map(plain).take(40).collect();
    let stem = match stem.trim_matches('_') {
        "" => "company",
        _ => &stem,
    };
    let numbered = (2..).map(|n| format!("{stem} ({n}).{ending}"));
    std::iter::once(format!("{stem}.{ending}"))
        .chain(numbered)
        .map(|file| folder.join(file))
        .find(|path| !path.exists())
        .unwrap_or_default()
}

pub fn path() -> PathBuf {
    crate::data_dir().join("companies.json")
}

pub fn load() -> Result<Store> {
    omsi_company::load_from(&path())
}

/// Load the companies, change them with `f` and save them, under one lock.
pub fn update<R>(f: impl FnOnce(&mut Store) -> Result<R>) -> Result<R> {
    omsi_company::update_in(&path(), f)
}
