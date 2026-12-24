//! Some script buttons set momentary flags. Only the frame handling the
//! button changes the targets. Require positive evidence for *both* doors.
use hashbrown::{HashMap, HashSet};
use omsi_script::{BlockId, Op, Program, VarId};

/// A duplicate of the dedicated release, or just a brake switch and sounds.
/// Keep the stock automatic rear door (its release can itself be the brake).
pub(super) fn auxiliary(p: &Program) -> bool {
    let Some(release) = p.trigger("CG_active") else {
        return false;
    };
    if p.trigger("bus_dooraft_off").is_some() || p.trigger("bus_doorall").is_some() {
        return false;
    }
    let Some(id) = p.trigger("bus_dooraft") else {
        return false;
    };
    let ops = &p.blocks[id as usize].ops;
    if ops == &p.blocks[release as usize].ops {
        let mut toggles_release = false;
        for op in ops {
            match op {
                Op::Store(v) => {
                    let name = p.var_names[*v as usize].to_ascii_lowercase();
                    toggles_release |= name == "cg_active";
                    if !name.starts_with("cg_") && name != "door_20h_sw" {
                        return false;
                    }
                }
                Op::Macro(_) | Op::FallThrough(_) => return false,
                _ => {}
            }
        }
        return toggles_release;
    }
    let [Op::Load(a), Op::Not, Op::Store(b), rest @ ..] = ops.as_slice() else {
        return false;
    };
    a == b
        && p.var_names[*a as usize].eq_ignore_ascii_case("bremse_halte_sw")
        && rest.iter().all(|op| match op {
            Op::Load(v) => v == a,
            Op::JumpIfZero(_) | Op::Jump(_) | Op::SoundTrigger(_) => true,
            _ => false,
        })
}

fn stores(p: &Program, name: &str, value: f32) -> HashSet<VarId> {
    let Some(b) = p.trigger(name) else {
        return HashSet::new();
    };
    let ops = &p.blocks[b as usize].ops;
    if ops
        .iter()
        .any(|op| matches!(op, Op::Macro(_) | Op::FallThrough(_)))
    {
        return HashSet::new();
    }
    // A chain of stores shares the value on top of the stack. Merely
    // writing the same variable on press and release is insufficient.
    let mut flags = HashSet::new();
    let mut constant = false;
    for op in ops {
        match op {
            Op::Push(x) => constant = *x == value,
            Op::Store(v) => {
                if constant {
                    flags.insert(*v);
                }
            }
            _ => constant = false,
        }
    }
    flags
}

// Visit reachable blocks once, including a frame split across script files.
fn frame(p: &Program) -> Option<Vec<&[Op]>> {
    let mut pending = p.frame.clone();
    let mut seen = HashSet::new();
    let mut blocks = Vec::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if seen.len() > 512 {
            return None;
        }
        let ops = &p.blocks.get(id as usize)?.ops;
        for op in ops {
            if let Op::Macro(m) | Op::FallThrough(m) = op {
                pending.push(*m);
            }
        }
        blocks.push(ops.as_slice());
    }
    Some(blocks)
}

// A command can toggle a pending state copied into doorTarget_N by a
// separate animation macro. Do not infer motion from reads or sounds.
fn targets(
    p: &Program,
    id: BlockId,
    aliases: &HashMap<VarId, HashSet<VarId>>,
    active: &mut HashSet<BlockId>,
    budget: &mut usize,
    out: &mut HashSet<VarId>,
) -> Option<()> {
    *budget = budget.checked_sub(1)?;
    if !active.insert(id) {
        return None;
    }
    for op in &p.blocks.get(id as usize)?.ops {
        match op {
            Op::Store(v) => {
                if let Some(t) = aliases.get(v) {
                    out.extend(t);
                }
            }
            Op::Macro(m) | Op::FallThrough(m) => targets(p, *m, aliases, active, budget, out)?,
            _ => {}
        }
    }
    active.remove(&id);
    Some(())
}

fn signature(
    p: &Program,
    flags: &HashSet<VarId>,
    blocks: &[&[Op]],
    aliases: &HashMap<VarId, HashSet<VarId>>,
) -> Option<Vec<u8>> {
    let mut leaves = Vec::new();
    for ops in blocks {
        for (i, op) in ops.iter().enumerate() {
            let Op::Load(flag) = op else { continue };
            if !flags.contains(flag) {
                continue;
            }
            let mut start = i + 1;
            if matches!(ops.get(start), Some(Op::And)) {
                start += 1;
            }
            let Some(Op::JumpIfZero(end)) = ops.get(start) else {
                continue;
            };
            // Only the true arm of a positive button guard, and only if
            // the handler consumes that button. Never scan the outer else.
            let body = ops.get(start + 1..*end as usize)?;
            if !body
                .windows(2)
                .any(|w| matches!(w,[Op::Push(0.0),Op::Store(v)] if v==flag))
            {
                continue;
            }
            let mut found = HashSet::new();
            let mut budget = 64;
            for op in body {
                if let Op::Macro(m) = op {
                    targets(p, *m, aliases, &mut HashSet::new(), &mut budget, &mut found)?;
                }
            }
            // Ambiguous helper (including a common macro switching on
            // another variable): never use it to separate the buttons.
            if found.len() != 1
                || body
                    .iter()
                    .any(|op| matches!(op, Op::Store(v) if aliases.contains_key(v)))
            {
                return None;
            }
            let target = *found.iter().next()?;
            let name = p.var_names[target as usize].to_ascii_lowercase();
            let digits = name.strip_prefix("doortarget_")?.as_bytes();
            if !(1..=2).contains(&digits.len()) || !digits.iter().all(u8::is_ascii_digit) {
                return None;
            }
            leaves.extend_from_slice(digits);
        }
    }
    leaves.sort_unstable();
    leaves.dedup();
    // Two single leaves can be the two halves of one door. Require
    // evidence of a complete pair on each side, even without rear meshes.
    matches!(leaves.as_slice(),[a,b] if *a % 2 == 0 && *b == *a+1).then_some(leaves)
}

pub(super) fn separate(p: &Program, a: &str, b: &str) -> bool {
    let buttons = |name: &str| {
        let off = stores(p, &format!("{name}_off"), 0.0);
        let mut flags = stores(p, name, 1.0);
        flags.retain(|v| off.contains(v));
        flags
    };
    let (a, b) = (buttons(a), buttons(b));
    if a.is_empty() || b.is_empty() || !a.is_disjoint(&b) {
        return false;
    }
    let Some(blocks) = frame(p) else { return false };
    let mut aliases: HashMap<VarId, HashSet<VarId>> = HashMap::new();
    for (i, n) in p.var_names.iter().enumerate() {
        if n.to_ascii_lowercase().starts_with("doortarget_") {
            aliases.entry(i as VarId).or_default().insert(i as VarId);
        }
    }
    for ops in &blocks {
        for w in ops.windows(2) {
            if let [Op::Load(v), Op::Store(t)] = w
                && p.var_names[*t as usize]
                    .to_ascii_lowercase()
                    .starts_with("doortarget_")
            {
                aliases.entry(*v).or_default().insert(*t);
            }
        }
    }
    match (
        signature(p, &a, &blocks, &aliases),
        signature(p, &b, &blocks, &aliases),
    ) {
        (Some(x), Some(y)) => x.iter().all(|v| !y.contains(v)),
        _ => false,
    }
}
