//! Scripts whose next run can only give what the last one gave: the scenery's sound and
//! signal objects work the same answer out every frame, hundreds of them on a city map.

use crate::vm::{Host, State, Vm};
use crate::{Op, Program, SysVar, VarId};

/// What a script reads besides its variables, when that and they decide its whole run: no
/// random number, callback, sound or text, and `Time` only compared with a bound.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reads {
    sys: Vec<SysVar>,
    /// What `Time` is compared with: numbers, and variables the script never stores.
    bounds: Vec<f32>,
    bound_vars: Vec<VarId>,
}

impl Reads {
    pub(crate) fn of(p: &Program) -> Option<Reads> {
        let mut r = Reads::default();
        let mut stored = Vec::new();
        let mut blocks = p.frame.clone();
        let mut k = 0;
        while let Some(&b) = blocks.get(k) {
            k += 1;
            let ops = &p.blocks.get(b as usize)?.ops;
            for (i, op) in ops.iter().enumerate() {
                match op {
                    Op::LoadSys(SysVar::Time) => {
                        match ops.get(i + 1)? {
                            Op::Push(x) | Op::Const(x) => r.bounds.push(*x),
                            Op::Load(v) => r.bound_vars.push(*v),
                            _ => return None,
                        }
                        if !matches!(ops.get(i + 2)?, Op::Lt | Op::Gt | Op::Le | Op::Ge) {
                            return None;
                        }
                    }
                    Op::LoadSys(SysVar::Timegap | SysVar::GetTime) => return None,
                    Op::LoadSys(v) if !r.sys.contains(v) => r.sys.push(*v),
                    Op::Macro(b) | Op::FallThrough(b) if !blocks.contains(b) => blocks.push(*b),
                    Op::Store(v) => stored.push(*v),
                    Op::LoadSys(_)
                    | Op::Macro(_)
                    | Op::FallThrough(_)
                    | Op::Push(_)
                    | Op::Load(_)
                    | Op::Const(_)
                    | Op::Curve(_)
                    | Op::LoadReg(_)
                    | Op::StoreReg(_)
                    | Op::Add
                    | Op::Sub
                    | Op::Mul
                    | Op::Div
                    | Op::Mod
                    | Op::Eq
                    | Op::Lt
                    | Op::Gt
                    | Op::Le
                    | Op::Ge
                    | Op::And
                    | Op::Or
                    | Op::Min
                    | Op::Max
                    | Op::Not
                    | Op::Neg
                    | Op::Dup
                    | Op::Sgn
                    | Op::Abs
                    | Op::Trunc
                    | Op::JumpIfZero(_)
                    | Op::Jump(_) => {}
                    _ => return None,
                }
            }
        }
        (!r.bound_vars.iter().any(|v| stored.contains(v))).then_some(r)
    }
}

/// The last run of an object's `{frame}`, when it left every variable as it found it.
#[derive(Debug, Clone, Default)]
pub struct Still {
    held: bool,
    vars: Vec<f32>,
    sys: Vec<f32>,
    /// `Time` lies strictly between these.
    time: (f32, f32),
}

impl Still {
    /// [`Vm::run_frame`], left out when it would change nothing.
    pub fn run_frame(&mut self, vm: &mut Vm, p: &Program, state: &mut State, host: &mut dyn Host) {
        let Some(reads) = p.still_reads() else {
            return vm.run_frame(p, state, host);
        };
        let time = host.sys_var(SysVar::Time);
        if self.held
            && self.time.0 < time
            && time < self.time.1
            && same(&self.vars, &state.vars)
            && reads
                .sys
                .iter()
                .zip(&self.sys)
                .all(|(v, x)| host.sys_var(*v).to_bits() == x.to_bits())
        {
            return;
        }
        self.vars.clone_from(&state.vars);
        vm.run_frame(p, state, host);
        self.held = same(&self.vars, &state.vars);
        if self.held {
            self.sys.clear();
            self.sys.extend(reads.sys.iter().map(|v| host.sys_var(*v)));
            self.time = (f32::NEG_INFINITY, f32::INFINITY);
            let vars = reads.bound_vars.iter().map(|v| &state.vars[*v as usize]);
            for &b in reads.bounds.iter().chain(vars) {
                if b <= time {
                    self.time.0 = self.time.0.max(b);
                }
                if b >= time {
                    self.time.1 = self.time.1.min(b);
                }
            }
        }
    }
}

fn same(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
}
