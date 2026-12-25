//! The kneeling button of a bus: every script gives it other names.

use crate::VehicleInstance;

/// What a kneeling bus has set, whatever its scripts call it.
const KNEELING: &[&str] = &[
    "bremse_kneeling",
    "vdv_kneel",
    "ecas_kneel",
    "kneel_allowed",
    "kneeling",
    "cp_kneeling_mode",
    "buskneeling",
];

/// Whether the kneeling button `trigger` is the one that lets the bus down.
pub fn lowers(trigger: &str) -> bool {
    let way = trigger.rsplit_once("kneel").map_or("", |(_, way)| way);
    way.contains("down") || way.contains("dn") || way.ends_with("toggleon")
}

/// The trigger that kneels the bus or raises it again, whatever its scripts call it: of a
/// button for each way the one that fits `kneeling`, none when that is not known.
fn kneel<'a>(
    triggers: impl IntoIterator<Item = &'a String>,
    kneeling: Option<bool>,
) -> Option<&'a String> {
    let (mut down, mut up, mut both) = (Vec::new(), Vec::new(), Vec::new());
    for t in triggers {
        let Some((_, way)) = t.rsplit_once("kneel") else {
            continue;
        };
        if t.contains("auto") || t.ends_with("_off") || t.ends_with("_drag") {
            continue;
        }
        if lowers(t) {
            down.push(t);
        } else if way.contains("up") || way.ends_with("toggleoff") {
            up.push(t);
        } else {
            both.push(t);
        }
    }
    let first = |names: Vec<&'a String>| {
        names.into_iter().min_by_key(|t| {
            // the Crealis has a `cp_kneel_` pair as well, which moves nothing
            let dashboard = t.starts_with("cluster_kneeling_");
            (!dashboard, !t.ends_with("toggle"), t.len(), *t)
        })
    };
    let (down, up, both) = (first(down), first(up), first(both));
    // the pair goes first: beside it, `cp_kneeling_toggle` often moves a switch no script reads
    match (down, up, kneeling) {
        (Some(_), Some(up), Some(true)) => Some(up),
        (Some(down), Some(_), Some(false)) => Some(down),
        (Some(down), None, _) => both.or(Some(down)),
        _ => both,
    }
}

/// Whether the bus kneels; none when no script variable of it says so.
pub fn is_kneeling(v: &VehicleInstance) -> Option<bool> {
    // where the dashboard asks for it, `kneel_allowed` can stay set for good
    if let Some(asked) = v.var("podium_dashbutton_kneeling_req") {
        return Some(asked > 0.5);
    }
    let mut known = KNEELING.iter().filter_map(|n| v.var(n)).peekable();
    known.peek().is_some().then(|| known.any(|x| x > 0.5))
}

/// The kneeling button of the bus to press now (its lower-case name).
pub fn kneel_trigger(v: &VehicleInstance) -> Option<String> {
    const SWITCH: &str = "cp_kneeling_switch";
    // the O530's pair is named the wrong way round, its switch goes both ways
    if v.has_trigger(SWITCH) && v.var("kneel_locked").is_none() {
        return Some(SWITCH.into());
    }
    kneel(v.ty.program.triggers.keys(), is_kneeling(v)).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kneeling_trigger_is_the_one_that_fits_the_bus_and_its_state() {
        let found = |names: &[&str], kneeling: Option<bool>| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            kneel(&names, kneeling).cloned()
        };
        let both_ways = [
            ["cp_kneel_down_toggle", "cp_kneel_up_toggle"],
            ["cp_kneel_down", "cp_kneel_up"],
            ["cp_kneeling_toggleon", "cp_kneeling_toggleoff"],
            ["cp_kneeling_down", "cp_kneeling_up"],
            ["cp_kneeldn", "cp_kneelup"],
            ["cluster_kneeling_down", "cluster_kneeling_up"],
        ];
        for [down, up] in both_ways {
            let bus = [up, down, "cp_kneel_auto", "cp_kneel_down_toggle_off"];
            assert_eq!(found(&bus, Some(false)).as_deref(), Some(down));
            assert_eq!(found(&bus, Some(true)).as_deref(), Some(up));
            assert_eq!(found(&bus, None), None, "greyed while the state is unknown");
        }
        let all = [
            "cp_kneel_up_toggle",
            "cp_kneeling_toggle",
            "cp_kneel_down_toggle",
        ];
        assert_eq!(
            found(&all, Some(false)).as_deref(),
            Some("cp_kneel_down_toggle")
        );
        assert_eq!(found(&all, None).as_deref(), Some("cp_kneeling_toggle"));
        let crealis = [
            "cp_kneel_down_toggle",
            "cp_kneel_up_toggle",
            "cp_kneeling_toggle",
            "cluster_ramp_kneeling_down",
            "cluster_ramp_kneeling_up",
            "cluster_kneeling_down",
            "cluster_kneeling_up",
        ];
        for (kneeling, want) in [
            (false, "cluster_kneeling_down"),
            (true, "cluster_kneeling_up"),
        ] {
            assert_eq!(found(&crealis, Some(kneeling)).as_deref(), Some(want));
        }
        let one = [
            "cp_autokneel_toggle",
            "cp_kneeling_toggle_off",
            "cp_kneeling_toggle",
        ];
        assert_eq!(found(&one, None).as_deref(), Some("cp_kneeling_toggle"));
        assert_eq!(
            found(&["vdv_kneel_down", "vdv_kneel_down_off"], None).as_deref(),
            Some("vdv_kneel_down")
        );
        assert_eq!(found(&["cp_kneel_up_toggle"], Some(false)), None);
        assert_eq!(found(&["horn", "bus_dooraft"], None), None);
    }
}
