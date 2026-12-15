//! The stable channel's release when GitHub's latest release is one platform's alone: an
//! Android-only hotfix such as 0.3.60.1 (docs/VERSIONING.md) becomes the latest release with
//! no file for Windows, macOS or Linux, and those keep the newest stable release that has
//! theirs (#4847).

use super::*;

/// The release the stable channel offers: GitHub's `latest` release, or, when it has no file
/// for this platform, the newest stable release in `list` (asked for only then) that has one.
pub(super) fn offer(
    latest: &serde_json::Value,
    list: impl FnOnce() -> anyhow::Result<serde_json::Value>,
    current: &str,
    broken: &[String],
    can_downgrade: bool,
) -> anyhow::Result<Option<Release>> {
    let found = stable_release(
        latest,
        current,
        broken,
        can_downgrade,
        crate::recovery::is_bad,
    )?;
    if found.is_some() || release_of(latest)?.is_some() {
        return Ok(found);
    }
    log::info!("update check: the latest release has no file for this platform");
    // (`newest_of` is the beta channel's look: the betas are left out of the list first)
    let stable: Vec<serde_json::Value> = list()?
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("GitHub listed no releases"))?
        .iter()
        .filter(|r| r["prerelease"].as_bool() != Some(true))
        .cloned()
        .collect();
    newest_of(&serde_json::Value::Array(stable), current, broken)
}
