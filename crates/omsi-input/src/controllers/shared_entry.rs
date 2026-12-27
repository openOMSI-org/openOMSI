use super::{Connected, DeviceCfg};

/// An axis of a device that shares its `gamectrler.cfg` entry with another one, and whether it
/// has left the value it was first seen at.
pub(super) struct AxisStart {
    at: (usize, usize),
    guid: Option<String>,
    first: f32,
    moved: bool,
}

/// Which of the devices take an entry another connected device takes too. A Fanatec base shows
/// up as two devices of one name, the second with axes that never report: their idle value held
/// the pedals down (#4876).
pub(super) fn share_an_entry(pads: &[(Option<&DeviceCfg>, Connected)]) -> Vec<bool> {
    let same = |a: &Option<&DeviceCfg>, b: &Option<&DeviceCfg>| match (a, b) {
        (Some(a), Some(b)) => std::ptr::eq(*a, *b),
        _ => false,
    };
    pads.iter()
        .map(|(cfg, c)| {
            let own = matches!(
                (cfg.and_then(|d| d.guid.as_deref()), c.guid.as_deref()),
                (Some(a), Some(b)) if a.trim().eq_ignore_ascii_case(b)
            );
            !own && pads.iter().filter(|(other, _)| same(cfg, other)).count() > 1
        })
        .collect()
}

/// Whether axis `at` (device, axis) has moved since it was first seen.
pub(super) fn axis_started(
    started: &mut Vec<AxisStart>,
    at: (usize, usize),
    c: &Connected,
    v: f32,
) -> bool {
    match started.iter_mut().find(|s| s.at == at && s.guid == c.guid) {
        Some(s) => {
            s.moved |= (v - s.first).abs() > 0.02;
            s.moved
        }
        None => {
            started.push(AxisStart {
                at,
                guid: c.guid.clone(),
                first: v,
                moved: false,
            });
            false
        }
    }
}
