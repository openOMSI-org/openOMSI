//! The bus's doors: which keys open which leaves, and the triggers the scripts' doors answer.

pub(crate) use omsi_sim::door_keys::{door_keys, door_trigger_target, trigger_leaves};

/// Which triggers of a door key's group to fire so that its leaves end up together: when
/// any is open (by its target), only the open ones (to close them), else all. Toggling
/// every leaf of a group made a closed leaf open while an open one closed.
pub(crate) fn door_group_to_fire(
    v: &mut omsi_sim::VehicleInstance,
    group: &[String],
) -> Vec<String> {
    let fire = door_group_plan(v, group);
    if fire.len() < 2 {
        return fire;
    }
    // Triggers that undo each other are an open and a close key, not two leaves: Road-hog123's
    // door script (the UK buses' - the London Citybus 400, the Enviro400s) opens both leaves
    // on `bus_doorfront0` and closes both on `bus_doorfront1`, and firing the pair left the
    // doors shut: the passengers queued at the closed door for good. Tried on the scripts
    // first (the vehicle left as it was): when the doors' targets end where they began, only
    // the trigger that moves them now is fired.
    let mut targets: Vec<omsi_script::VarId> = group
        .iter()
        .filter_map(|n| door_trigger_target(&v.ty.program, n.split('|').next().unwrap_or(n)))
        .collect();
    targets.sort_unstable();
    targets.dedup();
    if targets.is_empty() {
        return fire;
    }
    let at = |vars: &[f32]| -> Vec<bool> {
        targets
            .iter()
            .map(|&t| vars.get(t as usize).is_some_and(|x| *x > 0.5))
            .collect()
    };
    let base = at(&v.state.vars);
    let names: Vec<&str> = fire.iter().map(|s| s.as_str()).collect();
    if at(&v.trial_triggers(&names)) != base {
        return fire;
    }
    match fire
        .iter()
        .find(|n| at(&v.trial_triggers(&[n.as_str()])) != base)
    {
        Some(one) => vec![one.clone()],
        None => fire,
    }
}

/// A combined button can call the same two macros as two individual
/// buttons. Only omit it from "all" if a trial of the preceding commands
/// already moves every door target the combined button would move now.
/// The separate key and the cab button must still work. In particular,
/// dashboard options may disable one or both individual buttons.
pub(crate) fn remove_redundant_buttons(v: &mut omsi_sim::VehicleInstance, fire: &mut Vec<String>) {
    use omsi_script::Op;
    for i in (1..fire.len()).rev() {
        let p = &v.ty.program;
        let calls = |name: &str| {
            p.trigger(name)
                .into_iter()
                .flat_map(|id| &p.blocks[id as usize].ops)
                .filter_map(|op| match op {
                    Op::Macro(id) => Some(*id),
                    _ => None,
                })
        };
        let mut candidate = calls(&fire[i]);
        let overlaps = candidate
            .next()
            .is_some_and(|first| candidate.any(|m| m != first))
            && calls(&fire[i]).any(|m| fire[..i].iter().any(|key| calls(key).any(|n| n == m)));
        if !overlaps {
            continue;
        }
        let alone = v.trial_triggers(&[&fire[i]]);
        let prior = v.trial_triggers(&fire[..i].iter().map(String::as_str).collect::<Vec<_>>());
        let mut changed =
            v.ty.program
                .var_names
                .iter()
                .enumerate()
                .filter_map(|(k, name)| {
                    let (prefix, suffix) = name.split_at_checked("doorTarget_".len())?;
                    (prefix.eq_ignore_ascii_case("doorTarget_")
                        && !suffix.is_empty()
                        && suffix.bytes().all(|b| b.is_ascii_digit())
                        && k < alone.len().min(prior.len()).min(v.state.vars.len())
                        && (alone[k] > 0.5) != (v.state.vars[k] > 0.5))
                        .then_some(k)
                })
                .peekable();
        if changed.peek().is_some() && changed.all(|k| (prior[k] > 0.5) == (alone[k] > 0.5)) {
            fire.remove(i);
        }
    }
}

/// Whether the leaf door trigger `name` works is open now: what the trigger does to the
/// doors' targets when tried (a target it turns down was up), else the target its script
/// names first. The first one named can be a branch not taken: the SD202's
/// `bus_doorfront1` names the rear doors' target (`doorTarget_23`, for a bus whose rear
/// door the front buttons work) before its own leaf's, so with both front leaves open
/// the second Shift+1 shut only one of them.
pub(crate) fn door_trigger_open(v: &mut omsi_sim::VehicleInstance, name: &str) -> Option<bool> {
    let targets: Vec<usize> =
        v.ty.program
            .var_names
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                let n = n.to_ascii_lowercase();
                n.contains("target") || n.contains("soll")
            })
            .map(|(k, _)| k)
            .collect();
    if !targets.is_empty() {
        let tried = v.trial_triggers(&[name]);
        let now = &v.state.vars;
        let changed = targets.iter().find(|&&k| {
            (tried.get(k).copied().unwrap_or(0.0) > 0.5)
                != (now.get(k).copied().unwrap_or(0.0) > 0.5)
        });
        if let Some(&k) = changed {
            return Some(now.get(k).copied().unwrap_or(0.0) > 0.5);
        }
    }
    door_trigger_target(&v.ty.program, name)
        .and_then(|id| v.state.vars.get(id as usize).copied())
        .map(|x| x > 0.5)
}

/// Any of the doors that the key of all doors works (`Player::door_key`) is open now.
pub(crate) fn key_doors_open(v: &mut omsi_sim::VehicleInstance) -> bool {
    // Some switches move a cockpit variable. The next script frame operates
    // the door, so replaying the trigger alone cannot reveal its target.
    if v.pax_reports_open("Entry", 0) && v.pax_open("Entry", 0).is_some_and(|open| open > 0.5) {
        return true;
    }
    let groups = door_keys(&v.ty);
    groups
        .iter()
        .filter(|g| !(g.len() == 1 && g[0] == "bus_dooraft"))
        .flatten()
        .any(|t| match t.split_once('|') {
            Some((open, _)) => trigger_leaves(&v.ty.program, open)
                .iter()
                .any(|l| v.var(l).is_some_and(|x| x > 0.5)),
            None => door_trigger_open(v, t) == Some(true),
        })
}

/// Whether the door release is on, on a bus whose release (`Player::door_release`) is a
/// switch: its scripts say so by what they do to it.
pub(crate) fn door_release_on(v: &mut omsi_sim::VehicleInstance) -> Option<bool> {
    const SWITCHES: [&str; 3] = ["bremse_halte_sw", "bus_stop_brake", "c2_cp_tuerfreigabe"];
    let trigger = v.door_release_trigger()?;
    let before = SWITCHES.map(|n| v.var_index().get(n).map(|&k| k as usize));
    let tried = v.trial_triggers(&[trigger]);
    before.into_iter().flatten().find_map(|k| {
        let on = |vars: &[f32]| vars.get(k).copied().unwrap_or(0.0) > 0.5;
        let now = on(&v.state.vars);
        (on(&tried) != now).then_some(now)
    })
}

/// Which triggers of a door key's group the doors' targets ask for (see
/// `door_group_to_fire`).
fn door_group_plan(v: &mut omsi_sim::VehicleInstance, group: &[String]) -> Vec<String> {
    // an open and close pair (`open|close`): whichever fits the leaf now
    let group: Vec<String> = group
        .iter()
        .map(|n| match n.split_once('|') {
            Some((open, close)) => {
                let leaf = trigger_leaves(&v.ty.program, open);
                let is_open = leaf.iter().any(|l| v.var(l).is_some_and(|x| x > 0.5));
                if is_open {
                    close.to_string()
                } else {
                    open.to_string()
                }
            }
            None => n.clone(),
        })
        .collect();
    let group = &group[..];
    let states: Vec<Option<bool>> = group.iter().map(|n| door_trigger_open(v, n)).collect();
    if group.len() < 2 || states.iter().any(|s| s.is_none()) {
        return group.to_vec();
    }
    let any_open = states.iter().any(|s| *s == Some(true));
    group
        .iter()
        .zip(&states)
        .filter(|(_, s)| !any_open || **s == Some(true))
        .map(|(n, _)| n.clone())
        .collect()
}

// (the game's own door actions by name live with the controllers: `omsi-input`)
pub(crate) use omsi_input::actions::door_action;

#[test]
fn all_doors_avoids_a_second_toggle_but_keeps_a_needed_button() {
    let v = crate::schedule::tests::script_test_vehicle(
        "{trigger:bus_doorfront2}
(M.L.left)
{end}
{trigger:bus_doorfront3}
(L.L.disabled) ! {if} (M.L.right) {endif}
{end}
{trigger:bus_doorfront23}
(L.L.doorTarget_45) (L.L.doorTarget_67) ||
{if}
(L.L.doorTarget_45) {if} (M.L.left) {endif}
(L.L.doorTarget_67) {if} (M.L.right) {endif}
{else}
(M.L.left) (M.L.right)
{endif}
{end}
{macro:left}
(L.L.doorTarget_45) ! (S.L.doorTarget_45)
{end}
{macro:right}
(L.L.doorTarget_67) ! (S.L.doorTarget_67)
{end}
",
        "doorTarget_45\ndoorTarget_67\ndisabled\n",
        "",
    );
    let mut p = crate::spawn::test_player(v, vec![]);
    p.door_groups = ["bus_doorfront2", "bus_doorfront3", "bus_doorfront23"]
        .map(|s| vec![s.to_owned()])
        .into();
    let both = ["bus_doorfront2", "bus_doorfront3"];
    assert_eq!(p.door_key(0), both);
    assert_eq!(p.vehicle.var("doorTarget_45"), Some(1.));
    assert_eq!(p.vehicle.var("doorTarget_67"), Some(1.));
    assert_eq!(p.door_key(0), both);
    assert_eq!(p.vehicle.var("doorTarget_45"), Some(0.));
    assert_eq!(p.vehicle.var("doorTarget_67"), Some(0.));
    p.vehicle.set_var("doorTarget_67", 1.);
    assert_eq!(p.door_key(0), ["bus_doorfront3"]);
    p.vehicle.set_var("disabled", 1.);
    p.vehicle.set_var("doorTarget_67", 1.);
    assert!(p.door_key(0).iter().any(|t| t == "bus_doorfront23"));
    assert_eq!(p.vehicle.var("doorTarget_67"), Some(0.));
}
