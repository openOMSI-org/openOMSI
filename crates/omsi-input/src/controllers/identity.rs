use super::{Connected, DeviceCfg, names_match, normalized_device_name};

/// The connected device this name is set up as - its exact name first: an Xbox-type pad's
/// gilrs lists too, as a plain "Controller" with no axis or button at all (see
/// `mac_game_controller`), and that name is a substring of (so fuzzy-matches) this device's.
pub fn find_connected<'a>(connected: &'a [Connected], name: &str) -> Option<&'a Connected> {
    find_connected_for(connected, None, name)
}

/// The same lookup, but an instance GUID wins over the name: two identical panels must be
/// able to keep their own mappings. The GUID is matched case-insensitively and trimmed, as
/// the launcher's JSON and `gamectrler.cfg` may carry either spelling.
pub fn find_connected_for<'a>(
    connected: &'a [Connected],
    guid: Option<&str>,
    name: &str,
) -> Option<&'a Connected> {
    if let Some(g) = guid.map(str::trim).filter(|g| !g.is_empty())
        && let Some(found) = connected.iter().find(|c| {
            c.guid
                .as_deref()
                .is_some_and(|cg| cg.eq_ignore_ascii_case(g))
        })
    {
        return Some(found);
    }
    connected
        .iter()
        .find(|c| c.name == name)
        .or_else(|| connected.iter().find(|c| names_match(&c.name, name)))
}

/// An exact device name wins over a shorter alias elsewhere in the same OMSI file.
#[cfg(test)]
pub(crate) fn find_device_cfg<'a>(cfg: &'a [DeviceCfg], name: &str) -> Option<&'a DeviceCfg> {
    find_device_cfg_for(cfg, None, name)
}

/// The configuration of this instance: its GUID wins over a same-named entry without one,
/// an unknown GUID falls back to a legacy name-only entry (or a unique same-named entry),
/// and a name-only lookup matches a name-only entry or a unique entry with that name.
pub(crate) fn find_device_cfg_for<'a>(
    cfg: &'a [DeviceCfg],
    guid: Option<&str>,
    name: &str,
) -> Option<&'a DeviceCfg> {
    if let Some(g) = guid.map(str::trim).filter(|g| !g.is_empty())
        && let Some(found) = cfg.iter().find(|d| {
            d.guid
                .as_deref()
                .is_some_and(|dg| dg.eq_ignore_ascii_case(g))
        })
    {
        return Some(found);
    }
    let exact = normalized_device_name(name);
    let exact_match =
        |d: &&DeviceCfg| !exact.is_empty() && normalized_device_name(&d.name) == exact;
    let fuzzy_match = |d: &&DeviceCfg| names_match(&d.name, name);
    let unique_by = |pred: &dyn Fn(&&DeviceCfg) -> bool| -> Option<&'a DeviceCfg> {
        let mut matches = cfg.iter().filter(pred);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    };
    cfg.iter()
        .filter(|d| d.guid.is_none())
        .find(exact_match)
        .or_else(|| cfg.iter().filter(|d| d.guid.is_none()).find(fuzzy_match))
        .or_else(|| unique_by(&exact_match))
        .or_else(|| unique_by(&fuzzy_match))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaa-0000-0000-0000-000000000001";
    const B: &str = "bbbbbbbb-0000-0000-0000-000000000002";

    fn configured(name: &str, guid: Option<&str>, action: &str) -> DeviceCfg {
        let mut d = DeviceCfg {
            name: name.into(),
            guid: guid.map(str::to_string),
            ..Default::default()
        };
        d.buttons.push((action.into(), "0".into()));
        d
    }

    fn connected(name: &str, guid: Option<&str>, x: f32) -> Connected {
        Connected {
            name: name.into(),
            guid: guid.map(str::to_string),
            hardware_id: None,
            axes: vec![(0, x)],
            gamepad: false,
            ff: false,
            ff_capable: false,
            buttons: 0,
        }
    }

    #[test]
    fn connected_lookup_prefers_the_guid_over_a_matching_name() {
        let devices = [
            connected("Panel", None, 0.1),
            connected("Panel", Some(A), 0.2),
            connected("Panel", Some(B), 0.3),
        ];
        let upper = format!("  {}  ", B.to_uppercase());
        let found = find_connected_for(&devices, Some(&upper), "Panel").expect("guid B");
        assert_eq!(found.axes[0].1, 0.3);
        // A GUID resolves its device even when the reported name has changed.
        let found = find_connected_for(&devices, Some(A), "Something else").expect("guid A");
        assert_eq!(found.axes[0].1, 0.2);
        // Without one, the old name-only lookup still applies.
        assert_eq!(find_connected(&devices, "Panel").unwrap().axes[0].1, 0.1);
    }

    #[test]
    fn device_cfg_lookup_prefers_the_guid_over_a_matching_name() {
        let cfg = [
            configured("Panel", None, "name_only"),
            configured("Panel", Some(A), "a"),
            configured("Panel", Some(B), "b"),
        ];
        let upper = B.to_uppercase();
        assert_eq!(
            find_device_cfg_for(&cfg, Some(&upper), "Panel")
                .expect("guid B")
                .buttons[0]
                .0,
            "b"
        );
        assert_eq!(
            find_device_cfg_for(&cfg, Some(&format!("  {A}  ")), "Panel")
                .expect("guid A")
                .buttons[0]
                .0,
            "a"
        );
        assert_eq!(
            find_device_cfg(&cfg, "Panel").unwrap().buttons[0].0,
            "name_only"
        );
        // An unrecognised GUID uses the legacy entry, never another named instance's.
        assert_eq!(
            find_device_cfg_for(&cfg, Some("cccccccc-0000-0000-0000-000000000003"), "Panel")
                .unwrap()
                .buttons[0]
                .0,
            "name_only"
        );
    }
}
