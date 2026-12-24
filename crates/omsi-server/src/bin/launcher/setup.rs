//! The first start in a terminal: a few questions (the OMSI 2 folder, the map, the name,
//! the ports, the players, the admin password) whose answers go into `launcher.cfg` and
//! `server.cfg`, before the panel opens. It runs when the launcher starts with a terminal
//! and no complete setup (or with `--setup`); `--cli` and Docker never ask: their setup
//! comes from the command line, the environment and the files.

use crate::cfg_edit;
use crate::settings::Settings;
use anyhow::{Context, Result, bail};
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;

/// Whether the questions are due: a terminal to ask in, and a setup that is not complete.
pub fn due(s: &Settings, forced: bool) -> bool {
    std::io::stdin().is_terminal()
        && (forced || !crate::is_omsi_root(&s.root) || !s.config.is_file())
}

/// Ask, write `launcher.cfg` and `server.cfg`, and give the settings back.
pub fn run(mut s: Settings) -> Result<Settings> {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let mut ask = |question: &str, default: &str| -> Result<String> {
        if default.is_empty() {
            print!("{question}: ");
        } else {
            print!("{question} [{default}]: ");
        }
        std::io::stdout().flush()?;
        let line = lines
            .next()
            .context("no answer (the terminal was closed)")??;
        let line = line.trim().trim_matches('"').to_string();
        Ok(if line.is_empty() {
            default.to_string()
        } else {
            line
        })
    };
    println!();
    println!("openOMSI server: first setup (Enter keeps the value in brackets)");
    println!("The panel in the browser changes all of it later.");
    println!();
    loop {
        let current = s.root.display().to_string();
        let root = PathBuf::from(ask("Folder of your original OMSI 2", &current)?);
        let missing = crate::missing_original(&root);
        if missing.is_empty() {
            s.root = root;
            break;
        }
        println!(
            "  not a complete original OMSI 2 (missing: {}). The server needs the game's own files.",
            missing.join(", ")
        );
    }
    let mut text = std::fs::read_to_string(&s.config)
        .unwrap_or_else(|_| omsi_lan::server_cfg::DEFAULT_CFG.to_string());
    let value = |text: &str, key: &str| cfg_edit::get(text, key).unwrap_or_default();
    let maps = crate::installed_maps(&s.root);
    if maps.is_empty() {
        bail!(
            "no map in {}: install one in OMSI 2 first",
            s.root.join("maps").display()
        );
    }
    for (i, m) in maps.iter().enumerate() {
        println!("  {:>2}  {}", i + 1, map_name(m));
    }
    let current = value(&text, "map");
    let default = maps
        .iter()
        .position(|m| m.eq_ignore_ascii_case(&current))
        .unwrap_or(0)
        + 1;
    let map = loop {
        let n = ask("Map (number)", &default.to_string())?;
        match n
            .parse::<usize>()
            .ok()
            .and_then(|n| maps.get(n.wrapping_sub(1)))
        {
            Some(m) => break m.clone(),
            None => println!("  a number from 1 to {}", maps.len()),
        }
    };
    text = cfg_edit::set(&text, "map", &map);
    let name = ask("Server name", &value(&text, "name"))?;
    text = cfg_edit::set(&text, "name", &name);
    for (key, question, max) in [
        ("port", "UDP port for the players", 65535),
        ("web_port", "Port of the server's status page", 65535),
        ("max_players", "Players at most", 4096),
    ] {
        let n = loop {
            let answer = ask(question, &value(&text, key))?;
            match answer.parse::<u32>() {
                Ok(n) if (1..=max).contains(&n) => break n,
                _ => println!("  a number from 1 to {max}"),
            }
        };
        text = cfg_edit::set(&text, key, &n.to_string());
    }
    let set = !value(&text, "admin_password").is_empty();
    loop {
        let keep = if set { "keep the one set" } else { "" };
        let pw = ask("Admin password (12 characters or more)", keep)?;
        if pw == keep && set {
            break;
        }
        if pw.chars().count() >= 12 {
            text = cfg_edit::set(&text, "admin_password", &pw);
            break;
        }
        println!("  at least 12 characters: the panel and the players' admin commands use it");
    }
    write_cfg(&s.config, &text).with_context(|| format!("writing {}", s.config.display()))?;
    s.save()
        .with_context(|| format!("writing {}", s.file.display()))?;
    println!();
    println!("Saved: {} and {}.", s.config.display(), s.file.display());
    Ok(s)
}

/// `maps/Grundorf/global.cfg` as the list shows it: `Grundorf`.
fn map_name(map: &str) -> &str {
    map.trim_start_matches("maps/")
        .trim_end_matches("/global.cfg")
}

fn write_cfg(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_map_shows_by_its_folder() {
        assert_eq!(super::map_name("maps/Grundorf/global.cfg"), "Grundorf");
    }
}
