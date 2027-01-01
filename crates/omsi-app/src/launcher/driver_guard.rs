//! A phone's graphics driver that takes the app down while the preview's shaders are compiled.

use omsi_platform::crash_reports::SystemEnd;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    Usual,
    OpenGl,
    LeftOut,
}

pub(super) struct Guard {
    dir: PathBuf,
    version: &'static str,
    /// The graphics interface the player asks for: another one starts from nothing.
    api: String,
}

impl Guard {
    pub(super) fn new() -> Guard {
        let api = omsi_cfg::flags::OMSI_BACKEND
            .var()
            .map(str::to_string)
            .unwrap_or_else(|| crate::settings::Settings::load().graphics_api);
        Guard {
            dir: omsi_launcher_lib::data_dir(),
            version: omsi_platform::VERSION,
            api: match api.trim().to_ascii_lowercase() {
                a if a.is_empty() => "auto".into(),
                a => a,
            },
        }
    }

    pub(super) fn way(&self) -> Way {
        let deaths = std::fs::read_to_string(deaths_path(&self.dir, self.version))
            .map_or(0, |t| t.lines().filter(|l| *l == self.api).count());
        match deaths {
            0 | 1 => Way::Usual,
            2 if self.api == "auto" => Way::OpenGl,
            _ => Way::LeftOut,
        }
    }

    pub(super) fn begin(&self) {
        let text = format!("{} {}", std::process::id(), self.api);
        let _ = std::fs::write(mark_path(&self.dir, self.version), text);
    }

    pub(super) fn end(&self) {
        let _ = std::fs::remove_file(mark_path(&self.dir, self.version));
    }

    /// The shaders are made. On OpenGL that says nothing of the driver that failed before.
    pub(super) fn worked(&self, way: Way) {
        let path = deaths_path(&self.dir, self.version);
        let Ok(deaths) = std::fs::read_to_string(&path) else {
            return;
        };
        if way == Way::Usual {
            let others = deaths.lines().filter(|l| *l != self.api);
            let left: String = others.map(|l| format!("{l}\n")).collect();
            let _ = std::fs::write(path, left);
        }
    }
}

fn mark_path(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("showroom-shaders-{version}.txt"))
}

fn deaths_path(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("showroom-driver-{version}.txt"))
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn clear_mark() {
    let _ = std::fs::remove_file(mark_path(
        &omsi_launcher_lib::data_dir(),
        omsi_platform::VERSION,
    ));
}

/// Before the preview starts: whether the last run ended in its shaders, through the driver.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn settle(ends: &[SystemEnd]) {
    settle_in(&omsi_launcher_lib::data_dir(), omsi_platform::VERSION, ends);
}

fn settle_in(dir: &Path, version: &str, ends: &[SystemEnd]) {
    let mark = mark_path(dir, version);
    let Ok(text) = std::fs::read_to_string(&mark) else {
        return;
    };
    let _ = std::fs::remove_file(mark);
    let Some((pid, api)) = text.split_once(' ') else {
        return;
    };
    let end = (ends.iter())
        .filter(|e| e.pid.to_string() == pid)
        .max_by_key(|e| e.ended);
    if end.is_some_and(|e| !through_the_driver(e)) {
        return;
    }
    log::warn!("showroom: the last run ended while the preview's shaders were compiled ({api})");
    let path = deaths_path(dir, version);
    let mut deaths = std::fs::read_to_string(&path).unwrap_or_default();
    deaths.push_str(api);
    deaths.push('\n');
    let _ = std::fs::write(path, deaths);
}

/// (a signal 9 is the system's own, mostly for memory)
fn through_the_driver(end: &SystemEnd) -> bool {
    !end.harmless
        && (matches!(end.why, "native crash" | "not responding")
            || end.signal.is_some_and(|s| s != 9))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard(name: &str, api: &str) -> Guard {
        let dir = std::env::temp_dir().join(format!("openomsi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Guard {
            dir,
            version: "0.1.1",
            api: api.into(),
        }
    }

    fn ended(why: &'static str, signal: Option<i32>, harmless: bool) -> Vec<SystemEnd> {
        vec![SystemEnd {
            pid: std::process::id(),
            ended: 1,
            harmless,
            signal,
            why,
        }]
    }

    fn dies(g: &Guard, ends: &[SystemEnd]) {
        g.begin();
        settle_in(&g.dir, g.version, ends);
    }

    #[test]
    fn a_driver_that_keeps_failing_gets_opengl_then_no_preview() {
        let mut g = guard("driver-steps", "auto");
        let crash = ended("native crash", Some(11), false);
        dies(&g, &crash);
        g.worked(Way::Usual);
        let mut ways = vec![g.way()];
        for _ in 0..4 {
            dies(&g, &crash);
            ways.push(g.way());
            g.worked(Way::OpenGl);
        }
        use Way::*;
        assert_eq!(ways, [Usual, Usual, OpenGl, LeftOut, LeftOut]);

        g.api = "vulkan".into();
        assert_eq!(g.way(), Usual, "the player's choice is tried");
        dies(&g, &crash);
        dies(&g, &crash);
        assert_eq!(g.way(), LeftOut, "and never changed to OpenGL");
        g.version = "0.1.2";
        assert_eq!(g.way(), Usual, "a new version tries again");
        std::fs::remove_dir_all(&g.dir).unwrap();
    }

    #[test]
    fn only_an_end_through_the_driver_counts() {
        let g = guard("driver-ends", "auto");
        for ends in [
            ended("low memory", None, false),
            ended("ended by a signal", Some(9), false),
            ended("closed", None, true),
        ] {
            for _ in 0..3 {
                dies(&g, &ends);
            }
        }
        for _ in 0..3 {
            g.begin();
            g.end();
            settle_in(&g.dir, g.version, &[]);
        }
        assert_eq!(g.way(), Way::Usual);
        dies(&g, &[]);
        dies(&g, &[]);
        assert_eq!(g.way(), Way::OpenGl, "an Android that gives no reason");
        std::fs::remove_dir_all(&g.dir).unwrap();
    }
}
