//! The driver's seat per bus (`~/.openomsi/seats.cfg`, a line `bus|x|y|z|pitch` each, the
//! bus by its `.bus` file relative to the installation, lower case). The seat set in the
//! menu was one for every bus: fitted to a Solaris, every other bus put the driver
//! somewhere else than its `.bus` file does (#1355). A bus that has none takes the
//! settings' own seat, which is where a seat set before this lives on.
use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    crate::lan::data_dir().map(|d| d.join("seats.cfg"))
}

fn key(bus: &str) -> String {
    bus.trim().replace('\\', "/").to_ascii_lowercase()
}

fn read() -> Vec<(String, [f32; 3], f32)> {
    let Some(t) = path().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return Vec::new();
    };
    t.lines().filter_map(parse).collect()
}

fn parse(line: &str) -> Option<(String, [f32; 3], f32)> {
    let mut f = line.rsplitn(5, '|');
    let pitch = f.next()?.trim().parse().ok()?;
    let z = f.next()?.trim().parse().ok()?;
    let y = f.next()?.trim().parse().ok()?;
    let x = f.next()?.trim().parse().ok()?;
    let bus = f.next()?.to_string();
    (!bus.is_empty()).then_some((bus, [x, y, z], pitch))
}

/// The seat kept for `bus` (its `.bus` path), if one is.
pub fn of(bus: &str) -> Option<([f32; 3], f32)> {
    let k = key(bus);
    read().into_iter().find(|e| e.0 == k).map(|e| (e.1, e.2))
}

/// Keep `seat` and `pitch` for `bus`.
pub fn remember(bus: &str, seat: [f32; 3], pitch: f32) {
    let Some(p) = path() else { return };
    let k = key(bus);
    let mut all = read();
    all.retain(|e| e.0 != k);
    all.push((k, seat, pitch));
    let text: String = all
        .iter()
        .map(|(b, s, pt)| format!("{b}|{}|{}|{}|{pt}\n", s[0], s[1], s[2]))
        .collect();
    if let Err(e) = omsi_cfg::write_whole(&p, text.as_bytes()) {
        log::warn!("seat not saved to {}: {e}", p.display());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_line_is_read_back() {
        assert_eq!(
            super::parse("vehicles/man_nl_ng/man_en92_main.bus|0.1|-0.2|0.05|3"),
            Some((
                "vehicles/man_nl_ng/man_en92_main.bus".to_string(),
                [0.1, -0.2, 0.05],
                3.0
            ))
        );
        // (a | in the path stays in it: the numbers are the last four fields)
        assert_eq!(
            super::parse("a|b.bus|0|0|0|0").map(|e| e.0),
            Some("a|b.bus".to_string())
        );
        assert_eq!(super::parse("broken"), None);
    }
}
