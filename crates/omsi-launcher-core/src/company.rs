//! The player's companies (`~/.openomsi/companies.json`): the file's place and the changes the
//! launcher makes to it. What a company is and how it is checked is `omsi-company`.

use anyhow::Result;
pub use omsi_company::{Company, FleetEntry, LineRule, Store};
use std::path::PathBuf;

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
