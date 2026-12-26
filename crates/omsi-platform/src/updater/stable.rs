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
    let bad = crate::recovery::is_bad;
    offer_with_health(latest, list, current, broken, can_downgrade, bad)
}

pub(super) fn offer_with_health(
    latest: &serde_json::Value,
    list: impl FnOnce() -> anyhow::Result<serde_json::Value>,
    current: &str,
    broken: &[String],
    can_downgrade: bool,
    locally_bad: impl Fn(&str) -> bool,
) -> anyhow::Result<Option<Release>> {
    let found = stable_release(latest, current, broken, can_downgrade, &locally_bad)?;
    if found.is_some() || release_of(latest)?.is_some() {
        return Ok(found);
    }
    log::info!("update check: the latest release has no file for this platform");
    let list = list()?;
    let mut stable: Vec<&serde_json::Value> = list
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("GitHub listed no releases"))?
        .iter()
        .filter(|r| r["draft"].as_bool() != Some(true) && r["prerelease"].as_bool() != Some(true))
        .filter(|r| !version_parts(tag(r)).is_empty())
        .collect();
    stable.sort_by(|a, b| compare(tag(b), tag(a)));
    for r in stable {
        // (the newest with this platform's file stands in for the latest release and is held
        // to its rules: its health, and the way back from a build listed as broken)
        if release_of(r)?.is_some() {
            return stable_release(r, current, broken, can_downgrade, &locally_bad);
        }
    }
    Ok(None)
}

fn tag(release: &serde_json::Value) -> &str {
    release["tag_name"].as_str().unwrap_or("")
}
