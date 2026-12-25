//! Explicit, restart-only consent for passing maps and buses on. A server.cfg without the
//! switches reads as both ON (`ServerCfg`), so looking only at its booleans would expose map
//! and bus files nobody agreed to share: without a word on it, nothing is passed on.

use anyhow::{Context, Result};
use omsi_lan::server_cfg::ServerCfg;
use std::path::Path;

/// Match ServerCfg's last-definition-wins parsing (including case and
/// whitespace). An absent key is never considered consent to send files.
fn explicit_enabled(text: &str, key: &str) -> bool {
    let mut selected = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once('=') {
            if name.trim().eq_ignore_ascii_case(key) {
                selected = Some(value.trim().to_ascii_lowercase());
            }
        }
    }
    selected
        .as_deref()
        .is_some_and(|v| matches!(v, "1" | "true" | "yes" | "on"))
}

/// What `cfg` would pass on only because the file `text` says nothing of it is left off;
/// the keys left off. (A `server.cfg` older than a key has none, and the server refused to
/// start with it.)
fn leave_off(cfg: &mut ServerCfg, text: &str) -> Vec<&'static str> {
    let mut left = Vec::new();
    if cfg.share_maps && !explicit_enabled(text, "share_maps") {
        cfg.share_maps = false;
        left.push("share_maps");
    }
    if cfg.accept_uploads && !explicit_enabled(text, "accept_uploads") {
        cfg.accept_uploads = false;
        left.push("accept_uploads");
        // (the parked buses are the players' uploads)
        if cfg.parked_buses > 0 {
            cfg.parked_buses = 0;
            left.push("parked_buses");
        }
    }
    left
}

/// `server.cfg` as this server takes it, and the keys left off for want of a word on them.
pub fn load(path: &Path, traffic_max: usize) -> Result<(ServerCfg, Vec<&'static str>)> {
    let mut cfg = ServerCfg::load(path, traffic_max)?;
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let left = leave_off(&mut cfg, &text);
    Ok((cfg, left))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> (ServerCfg, Vec<&'static str>) {
        let path = std::env::temp_dir().join(format!(
            "omsi-native-mod-consent-{}-{:?}.cfg",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, text).unwrap();
        let read = load(&path, 256).unwrap();
        std::fs::remove_file(path).unwrap();
        read
    }

    #[test]
    fn transfer_disabled_is_the_default_for_experimental_example() {
        let (cfg, left) = config(include_str!(
            "../../../scripts/server-headless/server-test.cfg"
        ));
        assert!(!cfg.share_maps && !cfg.accept_uploads && left.is_empty());
    }

    /// The file of a server older than the switches: it starts, and passes nothing on.
    #[test]
    fn a_file_without_the_switches_starts_and_shares_nothing() {
        let (cfg, left) = config("map = Maps/Grundorf/global.cfg\n");
        assert!(!cfg.share_maps && !cfg.accept_uploads);
        assert_eq!(left, ["share_maps", "accept_uploads"]);
        crate::runtime::allow_simulated_roam(&cfg).unwrap();
        let (cfg, left) = config("parked_buses = 4\nshare_maps = 1\n");
        assert!(cfg.share_maps && cfg.parked_buses == 0);
        assert_eq!(left, ["accept_uploads", "parked_buses"]);
        crate::runtime::allow_simulated_roam(&cfg).unwrap();
    }

    #[test]
    fn independent_map_and_bus_upload_opt_ins_are_respected() {
        for (share, upload) in [(false, false), (true, false), (false, true), (true, true)] {
            let (cfg, left) = config(&format!(
                "share_maps = {}\naccept_uploads = {}\nparked_buses = 0\n",
                u8::from(share),
                u8::from(upload)
            ));
            assert_eq!((cfg.share_maps, cfg.accept_uploads), (share, upload));
            assert!(left.is_empty());
        }
    }

    #[test]
    fn last_setting_wins_and_comments_do_not_count_as_consent() {
        assert!(!explicit_enabled("# share_maps = 1\n", "share_maps"));
        assert!(!explicit_enabled(
            "share_maps = 1\nshare_maps = 0\n",
            "share_maps"
        ));
        assert!(explicit_enabled(
            "share_maps = 0\nSHARE_MAPS = On\n",
            "share_maps"
        ));
        assert!(!explicit_enabled(
            "accept_uploads = off\n",
            "accept_uploads"
        ));
    }
}
