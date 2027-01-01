//! The virtual machine.

use crate::{BlockId, NameId, Op, SysVar, compile::Program};

#[path = "str_to_float.rs"]
mod str_to_float;
use str_to_float::str_to_float;

/// The 8-slot float stack, the register file (ten cells, `l0`…`l9` / `s0`…`s9`, like the
/// original's `TCache`) and the 8-slot string stack.
#[derive(Debug, Clone)]
pub struct Stacks {
    /// A ring from `top` down: moving all eight on each push and pop was a fifth of the simulation.
    ring: [f32; 8],
    top: usize,
    pub reg: [f32; 10],
    pub sst: [String; 8],
    /// Reusable scratch buffer for in-place string ops (`$*`, `$SetLength*`, `$IntToStrEnh`, etc.).
    scratch: String,
}

impl Default for Stacks {
    fn default() -> Self {
        Self {
            ring: [0.0; 8],
            top: 0,
            reg: [0.0; 10],
            sst: Default::default(),
            scratch: String::new(),
        }
    }
}

impl Stacks {
    #[inline]
    pub fn push(&mut self, v: f32) {
        let top = (self.top + 7) & 7;
        self.top = top;
        self.ring[top] = v;
    }
    /// Remove and return the top; the slot it leaves is the bottom now and reads 0 (an empty
    /// slot reads as 0, so underflow is harmless like in the original).
    #[inline]
    pub fn pop(&mut self) -> f32 {
        let top = self.top & 7;
        self.top = (top + 1) & 7;
        std::mem::take(&mut self.ring[top])
    }
    /// Unary op in place on the ring top (identical to `let a = pop(); push(f(a))`).
    #[inline(always)]
    fn map_top(&mut self, f: impl FnOnce(f32) -> f32) {
        let slot = &mut self.ring[self.top & 7];
        *slot = f(*slot);
    }
    /// Binary op in place on the ring top two slots (identical to `let a = pop(); let b = pop(); push(f(b, a))`).
    #[inline(always)]
    fn fold_top(&mut self, f: impl FnOnce(f32, f32) -> f32) {
        let top = self.top & 7;
        let a = std::mem::take(&mut self.ring[top]);
        let next = (top + 1) & 7;
        self.top = next;
        let slot = &mut self.ring[next];
        *slot = f(*slot, a);
    }
    /// The eight slots, from the top down.
    pub fn floats(&self) -> [f32; 8] {
        std::array::from_fn(|i| self.ring[(self.top + i) & 7])
    }
    #[inline]
    pub fn push_str(&mut self, s: String) {
        for i in (1..8).rev() {
            self.sst[i] = std::mem::take(&mut self.sst[i - 1]);
        }
        self.sst[0] = s;
    }
    /// Push a copy of `s` into the buffer of the string that falls off the bottom (no
    /// allocation once the buffers have grown).
    #[inline]
    pub fn push_str_copy(&mut self, s: &str) {
        self.sst.rotate_right(1);
        self.sst[0].clear();
        self.sst[0].push_str(s);
    }
    /// Remove `sst[0]` as [`Stacks::pop_str`] does, keeping its buffer for later pushes.
    #[inline]
    pub fn drop_str(&mut self) {
        self.sst.rotate_left(1);
        self.sst[7].clear();
    }
    #[inline]
    pub fn pop_str(&mut self) -> String {
        let v = std::mem::take(&mut self.sst[0]);
        for i in 0..7 {
            self.sst[i] = std::mem::take(&mut self.sst[i + 1]);
        }
        v
    }
    /// Empty stacks, as every block of a script starts with (the strings keep their
    /// buffers).
    pub fn clear(&mut self) {
        self.ring = [0.0; 8];
        self.top = 0;
        self.reg = [0.0; 10];
        for s in &mut self.sst {
            s.clear();
        }
        self.scratch.clear();
    }

    #[inline]
    pub fn top(&self) -> f32 {
        self.ring[self.top & 7]
    }
    #[inline]
    pub fn top_str(&self) -> &str {
        &self.sst[0]
    }
}

/// Per-instance variable storage.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub vars: Vec<f32>,
    pub str_vars: Vec<String>,
}

impl State {
    pub fn new(p: &Program) -> Self {
        Self {
            vars: vec![0.0; p.var_names.len()],
            str_vars: vec![String::new(); p.str_var_names.len()],
        }
    }
    #[inline]
    pub fn get(&self, id: crate::VarId) -> f32 {
        self.vars[id as usize]
    }
    #[inline]
    pub fn set(&mut self, id: crate::VarId, v: f32) {
        self.vars[id as usize] = v;
    }
}

/// What the object's environment provides to running scripts.
pub trait Host {
    fn sys_var(&mut self, v: SysVar) -> f32;
    fn set_sys_var(&mut self, _v: SysVar, _value: f32) {}

    /// `(M.V.name)`. Arguments are on the stacks; results are pushed by the callback.
    fn callback(&mut self, name: &str, id: NameId, stacks: &mut Stacks, state: &mut State);
    fn sound_trigger(&mut self, name: &str, id: NameId);
    /// `(T.L.name)` with the variables as they stand at that point of the script: Omsi.exe
    /// starts the sounds of a trigger right there (0x74f2e8 runs their update at once), so
    /// their volume curves read the values of that moment, not of the frame's end.
    fn sound_trigger_vars(&mut self, name: &str, id: NameId, _vars: &[f32]) {
        self.sound_trigger(name, id)
    }
    /// `(T.F.name)`: trigger `name` with a sound file chosen by the script.
    fn sound_trigger_file(&mut self, _name: &str, _file: &str) {}
    fn message(&mut self, text: &str) {
        log::info!("$msg: {text}");
    }
    fn stack_dump(&mut self, stacks: &Stacks) {
        log::info!("Stack Dump: {:?} regs {:?}", stacks.floats(), stacks.reg);
    }
}

/// A host that provides nothing; useful for tests and offline validation.
#[derive(Default)]
pub struct NullHost;

impl Host for NullHost {
    fn sys_var(&mut self, _v: SysVar) -> f32 {
        0.0
    }
    fn callback(&mut self, _name: &str, _id: NameId, _stacks: &mut Stacks, _state: &mut State) {}
    fn sound_trigger(&mut self, _name: &str, _id: NameId) {}
}

/// Executes blocks of a [`Program`].
#[derive(Clone)]
pub struct Vm {
    pub stacks: Stacks,
    rng: u64,
    /// Macro recursion guard.
    depth: u32,
    /// Inline macro return stack (avoids zeroing a 1 KB stack buffer per `run_block` call).
    frames: [(BlockId, u32); MAX_DEPTH as usize],
    /// Instructions the engine-called block now running may still take (`MAX_OPS`, `MAX_INIT_OPS`).
    budget: u64,
    /// A run was cut short by the budget (said once).
    starved: bool,
}

/// The state every `random` starts from while no session seed is set (tests and tools
/// get the same numbers on every run).
const FIXED_RNG: u64 = 0x9E37_79B9_7F4A_7C15;
/// The session's seed (0 = none, see [`set_session_seed`]) and how many machines drew
/// their own seed from it so far.
static SESSION_SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SEEDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Seed the `random` of every machine created from now on: each one gets its own stream
/// from `seed` and its creation number, as OMSI seeds its random generator once per
/// session. Without it every vehicle drew the same numbers in every session - the stock
/// buses always started with the same (low) air pressure from bremse_init's 4-9 bar.
pub fn set_session_seed(seed: u64) {
    SESSION_SEED.store(seed.max(1), std::sync::atomic::Ordering::Relaxed);
}

/// The session's seed, if one was set ([`set_session_seed`]), for whatever else draws its
/// random numbers per session (the AI traffic's population).
pub fn session_seed() -> Option<u64> {
    Some(SESSION_SEED.load(std::sync::atomic::Ordering::Relaxed)).filter(|&s| s != 0)
}

/// A well-mixed number from `z` (SplitMix64), for deriving one seed from another.
pub fn mix_seed(z: u64) -> u64 {
    splitmix64(z)
}

fn splitmix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Default for Vm {
    fn default() -> Self {
        let session = SESSION_SEED.load(std::sync::atomic::Ordering::Relaxed);
        let rng = if session == 0 {
            FIXED_RNG
        } else {
            splitmix64(
                session ^ splitmix64(SEEDED.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
            ) | 1
        };
        Self {
            stacks: Stacks::default(),
            rng,
            depth: 0,
            frames: [(0, 0); MAX_DEPTH as usize],
            budget: MAX_OPS,
            starved: false,
        }
    }
}

const MAX_DEPTH: u32 = 64;

/// Instructions one vehicle's frame (its `{frame}` or `{frame_ai}` block), or
/// one trigger, may take, macros included. The language has no loops, but
/// a macro that calls itself a few times over, 64 deep, would run for ever - a script that
/// came from another machine (a host's mods, another player's bus) would stop this game. The
/// stock scripts take thousands a frame; a run cut short leaves its variables as they are.
const MAX_OPS: u64 = 2_000_000;

/// Instructions one `{init}` block may take: it runs once, as the vehicle is set up, so a long
/// one only delays that. GPM's Citaro C2 looks up its depot file from its `{init}` (its AFR4
/// printer's `ReadHof`) in 4.4 million; cut at `MAX_OPS`, its destination sign, IBIS and
/// climate were never set up. Triggers run while driving and keep `MAX_OPS`.
const MAX_INIT_OPS: u64 = 50_000_000;

impl Vm {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn seed(&mut self, seed: u64) {
        self.rng = seed | 1;
    }

    #[inline]
    fn rand01(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let r = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        (r as f32) / ((1u64 << 24) as f32)
    }

    /// Run the `{init}` block (a set has one: its first, see `Program::init`).
    pub fn run_init<H: Host + ?Sized>(&mut self, p: &Program, state: &mut State, host: &mut H) {
        for &b in &p.init {
            self.run_top(p, b, state, host);
        }
    }

    /// Run the `{frame}` block on one budget (`MAX_OPS`): a vehicle's frame.
    pub fn run_frame<H: Host + ?Sized>(&mut self, p: &Program, state: &mut State, host: &mut H) {
        self.run_frame_blocks(p, &p.frame, state, host);
    }

    /// Run the `{frame_ai}` block (falls back to nothing when absent), on one budget too.
    pub fn run_frame_ai<H: Host + ?Sized>(&mut self, p: &Program, state: &mut State, host: &mut H) {
        self.run_frame_blocks(p, &p.frame_ai, state, host);
    }

    /// `blocks` run one after the other on empty stacks, sharing one budget: with a budget
    /// for each block, a script made of many blocks would stall the game as many times over.
    fn run_frame_blocks<H: Host + ?Sized>(
        &mut self,
        p: &Program,
        blocks: &[BlockId],
        state: &mut State,
        host: &mut H,
    ) {
        self.budget = MAX_OPS;
        for &b in blocks {
            self.stacks.clear();
            self.run_block(p, b, state, host);
        }
    }

    /// Fire a `{trigger:name}` block. Returns false when the trigger does not exist.
    pub fn run_trigger<H: Host + ?Sized>(
        &mut self,
        p: &Program,
        name: &str,
        state: &mut State,
        host: &mut H,
    ) -> bool {
        match p.trigger(name) {
            Some(b) => {
                // OMSI passes the key state to a trigger: 1 on press and 0 on release.
                // Scripts guard the press body with a bare `{if}`; keeping that value on
                // the stack also lets release blocks such as `kw_m_enginestart_off` store
                // the released state in their anti-repeat variable.
                self.stacks.clear();
                let value = if name.len() >= 4
                    && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b"_off")
                {
                    0.0
                } else {
                    1.0
                };
                self.stacks.push(value);
                self.budget = MAX_OPS;
                self.run_block(p, b, state, host);
                true
            }
            None => false,
        }
    }

    /// Run a block the engine calls (not a macro) on empty stacks. The stock bus stop
    /// display builds its text with `$+` onto whatever lies below on the string stack and
    /// leaves the result there: kept from frame to frame, every frame's text was appended to
    /// the last one's.
    fn run_top<H: Host + ?Sized>(
        &mut self,
        p: &Program,
        block: BlockId,
        state: &mut State,
        host: &mut H,
    ) {
        self.stacks.clear();
        self.budget = MAX_INIT_OPS;
        self.run_block(p, block, state, host);
    }

    pub fn run_block<H: Host + ?Sized>(
        &mut self,
        p: &Program,
        block: BlockId,
        state: &mut State,
        host: &mut H,
    ) {
        if self.depth >= MAX_DEPTH {
            log::warn!(
                "script macro recursion too deep in {}",
                p.blocks[block as usize].name
            );
            return;
        }
        let entry_depth = self.depth;
        let mut depth = entry_depth + 1;
        let check_nan = debug_nan();
        let mut budget = self.budget;
        let mut block = block;
        let mut ops: &[Op] = &p.blocks[block as usize].ops;
        let mut pc = 0usize;
        loop {
            while pc < ops.len() {
                if budget == 0 {
                    if !self.starved {
                        self.starved = true;
                        warn_starved(&p.blocks[block as usize].name);
                    }
                    self.budget = 0;
                    self.depth = entry_depth;
                    return;
                }
                budget -= 1;
                let op = &ops[pc];
                pc += 1;
                match op {
                    Op::Macro(b) => {
                        let b = *b;
                        if depth >= MAX_DEPTH {
                            warn_depth(&p.blocks[b as usize].name);
                        } else {
                            self.frames[depth as usize] = (block, pc as u32);
                            depth += 1;
                            block = b;
                            ops = &p.blocks[b as usize].ops;
                            pc = 0;
                        }
                    }
                    // (a block without its `{end}` goes on with the next block's code at this
                    // depth, as Omsi.exe follows its word chain: 40 macros without their `{end}`
                    // called a few levels down are not cut off by `MAX_DEPTH`)
                    Op::FallThrough(b) => {
                        let Some(next) = p.blocks.get(*b as usize) else {
                            break;
                        };
                        block = *b;
                        ops = &next.ops;
                        pc = 0;
                    }
                    Op::Random => {
                        // `Random(Abs(Round(x)))` in the exe: a whole number in [0, n). Scripts
                        // compare it (`3 random 1 =`), which a fraction never matches.
                        let r = self.rand01();
                        self.stacks.map_top(|x| {
                            let n = x.round_ties_even().abs();
                            (r * n).floor().min((n - 1.0).max(0.0))
                        });
                    }
                    Op::JumpIfZero(t) => {
                        // {if} only looks at its condition; the value stays on the stack, and
                        // the stock scripts build on that: `(L.L.bremse_feststell) {if} !
                        // (S.L.bremse_feststell)` releases the SD200's parking brake with the
                        // condition itself, `cond {if} (L.L.IBIS_busstop) 0 > && {if}` (IBIS
                        // back key) and the NL202's ramp request combine it with the next test,
                        // and the chura matrix writes `x d -1 = ! {if} * (S.L.y)`. Popping it
                        // made all of these work on whatever lay below.
                        if self.stacks.top() == 0.0 {
                            pc = *t as usize;
                        }
                    }
                    Op::Jump(t) => pc = *t as usize,
                    other => exec_op(&mut self.stacks, other, p, state, host, check_nan),
                }
            }
            depth -= 1;
            if depth == entry_depth {
                break;
            }
            let (prev_block, prev_pc) = self.frames[depth as usize];
            block = prev_block;
            ops = &p.blocks[block as usize].ops;
            pc = prev_pc as usize;
        }
        self.depth = entry_depth;
        self.budget = budget;
    }
}

#[cold]
#[inline(never)]
fn warn_starved(name: &str) {
    log::warn!("script: {name} ran out of its instructions for one run and was cut short");
}

#[cold]
#[inline(never)]
fn warn_depth(name: &str) {
    log::warn!("script macro recursion too deep in {name}");
}

#[cold]
#[inline(never)]
fn warn_nan(p: &Program, id: crate::VarId, v: f32) {
    log::warn!(
        "script: {} = {} (the first number that is not one)",
        p.var_name(id).unwrap_or("?"),
        v
    );
}

/// Execute one instruction that only touches the stacks, the state and the host.
///
/// Values push; binary operators pop both operands and push the result; unary operators
/// replace `st[0]`. This is what the stock scripts require (`A B C || &&` evaluates
/// `A && (B || C)`).
#[inline(always)]
fn exec_op<H: Host + ?Sized>(
    s: &mut Stacks,
    op: &Op,
    p: &Program,
    state: &mut State,
    host: &mut H,
    check_nan: bool,
) {
    if !exec_hot(s, op, p, state, host, check_nan) {
        exec_cold(s, op, p, state, host)
    }
}

#[inline(always)]
fn exec_hot<H: Host + ?Sized>(
    s: &mut Stacks,
    op: &Op,
    p: &Program,
    state: &mut State,
    host: &mut H,
    check_nan: bool,
) -> bool {
    macro_rules! bin {
        ($f:expr) => {{
            s.fold_top($f);
        }};
    }
    macro_rules! un {
        ($f:expr) => {{
            s.map_top($f);
        }};
    }
    match op {
        Op::Push(v) => s.push(*v),
        Op::Load(id) => s.push(state.vars[*id as usize]),
        Op::Store(id) => {
            let v = s.top();
            if check_nan && !v.is_finite() {
                warn_nan(p, *id, v);
            }
            state.vars[*id as usize] = v
        }
        Op::LoadSys(v) => {
            let x = host.sys_var(*v);
            s.push(x)
        }
        Op::StoreSys(v) => host.set_sys_var(*v, s.top()),
        Op::Const(v) => s.push(*v),
        Op::Curve(id) => {
            let c = &p.curves[*id as usize];
            un!(|x| c.eval(x))
        }
        Op::LoadReg(i) => s.push(s.reg[*i as usize]),
        Op::StoreReg(i) => s.reg[*i as usize] = s.top(),
        Op::Add => bin!(|b: f32, a: f32| b + a),
        Op::Sub => bin!(|b: f32, a: f32| b - a),
        Op::Mul => bin!(|b: f32, a: f32| b * a),
        // Clearing the whole stack instead killed the LiAZ 5292: its battery charges by
        // `Timegap V_generator /` before the generator spins up, so division by zero must
        // push 0.0 and leave the rest of the stack intact.
        Op::Div => bin!(|b: f32, a: f32| if a == 0.0 { 0.0 } else { b / a }),
        Op::Mod => bin!(|b: f32, a: f32| if a == 0.0 { 0.0 } else { b % a }),
        Op::Eq => bin!(|b, a| b2f(b == a)),
        Op::Lt => bin!(|b, a| b2f(b < a)),
        Op::Gt => bin!(|b, a| b2f(b > a)),
        Op::Le => bin!(|b, a| b2f(b <= a)),
        Op::Ge => bin!(|b, a| b2f(b >= a)),
        Op::And => bin!(|b: f32, a: f32| b2f(b != 0.0 && a != 0.0)),
        Op::Or => bin!(|b: f32, a: f32| b2f(b != 0.0 || a != 0.0)),
        Op::Min => bin!(|b: f32, a: f32| b.min(a)),
        Op::Max => bin!(|b: f32, a: f32| b.max(a)),
        Op::Not => un!(|a: f32| b2f(a == 0.0)),
        Op::Neg => un!(|a: f32| -a),
        Op::Dup => s.push(s.top()),
        Op::Sin => un!(|a: f32| a.sin()),
        Op::ArcSin => un!(|a: f32| a.clamp(-1.0, 1.0).asin()),
        Op::ArcTan => un!(|a: f32| a.atan()),
        Op::Exp => un!(|a: f32| a.exp()),
        Op::Sqrt => un!(|a: f32| if a > 0.0 { a.sqrt() } else { 0.0 }),
        Op::Sqr => un!(|a: f32| a * a),
        Op::Sgn => un!(|a: f32| if a > 0.0 {
            1.0
        } else if a < 0.0 {
            -1.0
        } else {
            0.0
        }),
        Op::Abs => un!(|a: f32| a.abs()),
        Op::Trunc => un!(|a: f32| a.trunc()),
        Op::Pi => s.push(std::f32::consts::PI),
        _ => return false,
    }
    true
}

#[inline(never)]
fn exec_cold<H: Host + ?Sized>(
    s: &mut Stacks,
    op: &Op,
    p: &Program,
    state: &mut State,
    host: &mut H,
) {
    match op {
        Op::Macro(_) | Op::FallThrough(_) | Op::Random | Op::JumpIfZero(_) | Op::Jump(_) => {
            unreachable!("handled by run_block")
        }
        Op::Callback(n) => host.callback(p.name(*n), *n, s, state),
        Op::SoundTrigger(n) => host.sound_trigger_vars(p.name(*n), *n, &state.vars),
        // the file stays on the string stack: Omsi.exe sub_5d4860 (`TXPC_calcblock_soundtrigger`)
        // reads it there and does not pop it
        Op::SoundTriggerFile(n) => host.sound_trigger_file(p.name(*n), s.top_str()),
        // (The string operations work on the stack's own buffers: a pop followed by a push
        // leaves the stack as changing `sst[0]` in place does, and a push takes over the
        // buffer of the string that falls off the bottom. Each of them used to allocate.)
        Op::LoadStr(id) => s.push_str_copy(&state.str_vars[*id as usize]),
        Op::StoreStr(id) => state.str_vars[*id as usize].clone_from(&s.sst[0]),
        Op::PushStr(i) => s.push_str_copy(&p.strings[*i as usize]),
        Op::StackDump => host.stack_dump(s),
        Op::StrConcat => {
            // `b a $+`: a appended to b, then a dropped
            let (a, b) = s.sst.split_at_mut(1);
            let mut room = MAX_STR.saturating_sub(b[0].len()).min(a[0].len());
            while !a[0].is_char_boundary(room) {
                room -= 1;
            }
            b[0].push_str(&a[0][..room]);
            s.drop_str();
        }
        Op::StrEq | Op::StrLt | Op::StrGt | Op::StrLe | Op::StrGe => {
            let (a, b) = (&s.sst[0], &s.sst[1]);
            let r = match op {
                Op::StrEq => b == a,
                Op::StrLt => b < a,
                Op::StrGt => b > a,
                Op::StrLe => b <= a,
                _ => b >= a,
            };
            s.drop_str();
            s.drop_str();
            s.push(b2f(r))
        }
        Op::StrDup => {
            s.sst.rotate_right(1);
            let (a, b) = s.sst.split_at_mut(1);
            a[0].clone_from(&b[0]);
        }
        Op::StrRepeat => {
            // Omsi.exe (op 0x21): the pattern repeated to fill `Round(n)` characters, cut
            // there ("ab" 3 `$*` is "aba"); 1000 or more gives "ERROR"
            let n = s.pop();
            if n >= 1000.0 {
                s.sst[0].clear();
                s.sst[0].push_str("ERROR");
            } else {
                let count = if s.sst[0].is_empty() {
                    0
                } else {
                    omsi_round(n)
                };
                if count == 0 {
                    s.sst[0].clear();
                } else {
                    s.scratch.clear();
                    s.scratch.extend(s.sst[0].chars().cycle().take(count));
                    std::mem::swap(&mut s.sst[0], &mut s.scratch);
                }
            }
        }
        Op::StrLength => {
            // reads the top string and leaves it there: the chura/Krüger matrix measures
            // and stores a string and then removes it itself with `0 $* $+`
            // (`(S.$.t) $length (S.L.n) 0 $* $+`); popping it here as well ate the string
            // below, and every destination text of that display came out empty
            let n = s.top_str().chars().count();
            s.push(n as f32)
        }
        Op::StrMsg => {
            // shows the top string and leaves it on the stack (IBIS-2 builds the
            // announcement path across a `$msg`)
            host.message(s.top_str())
        }
        Op::StrRemoveSpaces => {
            // Omsi.exe 0x7ef304: tabs, line breaks, spaces and quotes off both ends only -
            // a Krueger++ bitmap "206 to jkkyz.bmp" lost its inner spaces and was not found
            let t = &mut s.sst[0];
            let cut = |c| matches!(c, '\t' | '\n' | '\r' | ' ' | '"');
            let end = t.trim_end_matches(cut).len();
            t.truncate(end);
            let start = end - t.trim_start_matches(cut).len();
            t.drain(..start);
        }
        Op::StrCutBegin => {
            let n = omsi_round(s.pop());
            let t = &mut s.sst[0];
            let at = t.char_indices().nth(n).map(|(i, _)| i).unwrap_or(t.len());
            t.drain(..at);
        }
        Op::StrCutEnd => {
            let n = omsi_round(s.pop());
            let t = &mut s.sst[0];
            let keep = t.chars().count().saturating_sub(n);
            let at = t
                .char_indices()
                .nth(keep)
                .map(|(i, _)| i)
                .unwrap_or(t.len());
            t.truncate(at);
        }
        // `$SetLength*` read their width and leave it on the number stack: Omsi.exe's
        // executor (0x5d4a50) pops before an op only for the ops in the bit set at 0x5d5bac,
        // where `$cutBegin` and `$cutEnd` are and these are not. The Kruger++ matrix display
        // reads the width again; popped, its `*L[...]` commands showed as text.
        Op::StrSetLengthL | Op::StrSetLengthR | Op::StrSetLengthC => {
            let align = match op {
                Op::StrSetLengthL => Align::Left,
                Op::StrSetLengthR => Align::Right,
                _ => Align::Center,
            };
            let width = omsi_round(s.top());
            set_length_into(&s.sst[0], width, align, &mut s.scratch);
            std::mem::swap(&mut s.sst[0], &mut s.scratch);
        }
        Op::StrIntToStr => {
            use std::fmt::Write;
            let v = s.pop().trunc() as i64;
            s.push_str_copy("");
            let _ = write!(s.sst[0], "{v}");
        }
        Op::StrIntToStrEnh => {
            let v = s.pop();
            int_to_str_enh_into(v, &s.sst[0], &mut s.scratch);
            std::mem::swap(&mut s.sst[0], &mut s.scratch);
        }
        Op::StrDigitsFirst => {
            if digits_first_into(&s.sst[0], &mut s.scratch) {
                std::mem::swap(&mut s.sst[0], &mut s.scratch);
            }
        }
        Op::StrToFloat => {
            let v = str_to_float(&s.sst[0]);
            s.drop_str();
            s.push(v)
        }

        // (every numeric op is exec_hot's: this cannot be reached unless the program's
        // memory was damaged - it was, once, on an Exynos phone, and the panic ended the
        // game, #1812; a script that does a step less beats a game that stops)
        other => {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::error!(
                    "script: instruction {other:?} reached the string/host dispatch; skipped"
                );
            }
        }
    }
}

/// `OMSI_DEBUG_NAN=1`: warn at every write of a NaN or an infinity into a script variable
/// (a model going wrong shows up as NaN far from where it started).
fn debug_nan() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| omsi_cfg::flags::OMSI_DEBUG_NAN.live_os().is_some())
}

#[inline]
fn b2f(b: bool) -> f32 {
    if b { 1.0 } else { 0.0 }
}

/// Delphi's `Round` of a string function's count (ties to even, as the FPU rounds), none
/// below 0: Omsi.exe rounds the counts of `$cutBegin`, `$cutEnd`, `$SetLength*` and `$*`.
fn omsi_round(v: f32) -> usize {
    let r = (v as f64).round_ties_even();
    if r.is_finite() && r > 0.0 {
        r.min(1e9) as usize
    } else {
        0
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Right,
    Center,
}

/// A script's string grows to this many bytes at most: a width of 1e9 took a gigabyte.
const MAX_STR: usize = 1 << 20;

fn set_length_into(s: &str, n: usize, align: Align, out: &mut String) {
    out.clear();
    let n = n.min(MAX_STR);
    let len = s.chars().count();
    if len >= n {
        let start = match align {
            Align::Left => 0,
            Align::Right => len - n,
            Align::Center => (len - n) / 2,
        };
        let byte_start = s
            .char_indices()
            .nth(start)
            .map(|(i, _)| i)
            .unwrap_or(s.len());
        let byte_end = s[byte_start..]
            .char_indices()
            .nth(n)
            .map(|(i, _)| byte_start + i)
            .unwrap_or(s.len());
        out.push_str(&s[byte_start..byte_end]);
        return;
    }
    let pad = n - len;
    out.reserve(s.len() + pad);
    match align {
        Align::Left => {
            out.push_str(s);
            out.extend(std::iter::repeat_n(' ', pad));
        }
        Align::Right => {
            out.extend(std::iter::repeat_n(' ', pad));
            out.push_str(s);
        }
        Align::Center => {
            let l = pad / 2;
            out.extend(std::iter::repeat_n(' ', l));
            out.push_str(s);
            out.extend(std::iter::repeat_n(' ', pad - l));
        }
    }
}

#[cfg(test)]
fn set_length(s: &str, n: usize, align: Align) -> String {
    let mut out = String::new();
    set_length_into(s, n, align, &mut out);
    out
}

/// Format an `i64` into a stack buffer with zero heap allocation.
#[inline]
fn fmt_i64_stack(v: i64, buf: &mut [u8; 24]) -> &str {
    let neg = v < 0;
    let mut u = v.unsigned_abs();
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if neg {
        i -= 1;
        buf[i] = b'-';
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("")
}

/// `$IntToStrEnh` as OMSI does it (op 0x1f at 0x5d59d5): the format's first character
/// pads, the rest is the width. A format of fewer than two characters gives "ERROR", width 0
/// an empty text; the truncated number too long for the width is cut to width − 1
/// characters and a `#`; the padding always goes in front, before a minus sign too
/// (-5 in "04" is "00-5").
fn int_to_str_enh_into(v: f32, fmt: &str, out: &mut String) {
    out.clear();
    let mut chars = fmt.chars();
    let (Some(pad), rest) = (chars.next(), chars.as_str()) else {
        out.push_str("ERROR");
        return;
    };
    if rest.is_empty() {
        out.push_str("ERROR");
        return;
    }
    let width = (rest.trim().parse::<i64>().unwrap_or(0).max(0) as usize).min(MAX_STR);
    if width == 0 {
        return;
    }
    let mut buf = [0u8; 24];
    let r = fmt_i64_stack(v.trunc() as i64, &mut buf);
    if width < r.len() {
        out.push_str(&r[..width - 1]);
        out.push('#');
        return;
    }
    out.reserve((width - r.len()) * pad.len_utf8() + r.len());
    out.extend(std::iter::repeat_n(pad, width - r.len()));
    out.push_str(r);
}

#[cfg(test)]
fn int_to_str_enh(v: f32, fmt: &str) -> String {
    let mut out = String::new();
    int_to_str_enh_into(v, fmt, &mut out);
    out
}

#[cfg(test)]
#[path = "vm_tests.rs"]
mod tests;

/// Returns `true` and fills `out` when `text` should be reformatted; returns `false` if
/// `text` is left unchanged.
fn digits_first_into(text: &str, out: &mut String) -> bool {
    let mut digits = [0u8; 3];
    let mut n_digits = 0usize;
    let mut letter: Option<char> = None;
    for c in text.chars() {
        if c.is_ascii_digit() {
            if n_digits == 3 {
                return false;
            }
            digits[n_digits] = c as u8;
            n_digits += 1;
        } else if !c.is_whitespace() {
            if letter.is_some() || !c.is_alphabetic() {
                return false;
            }
            letter = Some(c);
        }
    }
    if n_digits == 0 {
        return false;
    }
    out.clear();
    for _ in n_digits..3 {
        out.push(' ');
    }
    for &d in &digits[..n_digits] {
        out.push(d as char);
    }
    out.push(letter.unwrap_or(' '));
    true
}

/// A line number as a display of three digit cells and a letter cell shows it: the digits
/// right-aligned, the one letter behind them ("E 5 " -> "  5E",
/// " E92" -> " 92E", "52  " -> " 52 "). Anything else (a symbol line, "BVG ", more than one
/// letter) is left as it is. See `compat::four_char_matrix`.
pub fn digits_first(text: &str) -> String {
    let mut out = String::new();
    if digits_first_into(text, &mut out) {
        out
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod int_to_str_tests {
    #[test]
    fn as_omsi_pads_and_cuts() {
        use super::int_to_str_enh as f;
        assert_eq!(f(5.9, "04"), "0005");
        assert_eq!(f(-5.0, "04"), "00-5");
        assert_eq!(f(12345.0, " 3"), "12#");
        assert_eq!(f(7.0, " 0"), "");
        assert_eq!(f(7.0, "0"), "ERROR");
        assert_eq!(f(42.0, " 4"), "  42");
    }
}

#[cfg(test)]
mod str_op_tests {
    use super::*;
    use crate::StrVarId;

    /// The string operations as they were before they worked in the stack's buffers: each
    /// popped its operands as owned strings and pushed a new one.
    fn reference_str_op(s: &mut Stacks, op: &Op, p: &Program, state: &mut State) {
        match op {
            Op::LoadStr(id) => s.push_str(state.str_vars[*id as usize].clone()),
            Op::StoreStr(id) => state.str_vars[*id as usize] = s.sst[0].clone(),
            Op::PushStr(i) => s.push_str(p.strings[*i as usize].clone()),
            Op::StrConcat => {
                let a = s.pop_str();
                let b = s.pop_str();
                s.push_str(format!("{b}{a}"))
            }
            Op::StrEq | Op::StrLt | Op::StrGt | Op::StrLe | Op::StrGe => {
                let a = s.pop_str();
                let b = s.pop_str();
                let r = match op {
                    Op::StrEq => b == a,
                    Op::StrLt => b < a,
                    Op::StrGt => b > a,
                    Op::StrLe => b <= a,
                    _ => b >= a,
                };
                s.push(b2f(r))
            }
            Op::StrDup => {
                let v = s.sst[0].clone();
                s.push_str(v)
            }
            Op::StrRepeat => {
                let n = s.pop();
                let pat = s.pop_str();
                let v = if n >= 1000.0 {
                    "ERROR".to_string()
                } else {
                    pat.chars()
                        .cycle()
                        .take(if pat.is_empty() { 0 } else { omsi_round(n) })
                        .collect()
                };
                s.push_str(v)
            }
            Op::StrLength => {
                let n = s.top_str().chars().count();
                s.push(n as f32)
            }
            Op::StrRemoveSpaces => {
                let v = s
                    .pop_str()
                    .trim_matches(|c| matches!(c, '\t' | '\n' | '\r' | ' ' | '"'))
                    .to_string();
                s.push_str(v)
            }
            Op::StrCutBegin => {
                let n = omsi_round(s.pop());
                let v: String = s.pop_str().chars().skip(n).collect();
                s.push_str(v)
            }
            Op::StrCutEnd => {
                let n = omsi_round(s.pop());
                let src = s.pop_str();
                let len = src.chars().count();
                let v: String = src.chars().take(len.saturating_sub(n)).collect();
                s.push_str(v)
            }
            Op::StrSetLengthL | Op::StrSetLengthR | Op::StrSetLengthC => {
                let align = match op {
                    Op::StrSetLengthL => Align::Left,
                    Op::StrSetLengthR => Align::Right,
                    _ => Align::Center,
                };
                // (the width stays on the stack, see `exec_cold`)
                let v = set_length(&s.pop_str(), omsi_round(s.top()), align);
                s.push_str(v)
            }
            Op::StrIntToStr => {
                let v = (s.pop().trunc() as i64).to_string();
                s.push_str(v)
            }
            Op::StrDigitsFirst => {
                let v = digits_first(&s.pop_str());
                s.push_str(v)
            }
            Op::StrToFloat => {
                let v = str_to_float(&s.pop_str());
                s.push(v)
            }
            Op::Push(v) => s.push(*v),
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_string_is_held_to_its_limit() {
        assert_eq!(set_length("ab", 1_000_000_000, Align::Left).len(), MAX_STR);
        assert_eq!(int_to_str_enh(7.0, " 99999999999").len(), MAX_STR);
        let p = Program::default();
        let (mut s, mut state) = (Stacks::default(), State::new(&p));
        s.push_str("é".repeat(MAX_STR / 2 - 1));
        s.push_str("aéb".into());
        exec_op(&mut s, &Op::StrConcat, &p, &mut state, &mut NullHost, false);
        assert_eq!(s.sst[0].len(), MAX_STR - 1);
    }

    /// Random runs of string operations leave the stacks and the string variables as the
    /// operations did before they worked in place.
    #[test]
    fn string_ops_in_place_do_what_they_did() {
        let mut p = Program::default();
        p.strings = [
            " 206 to jkkyz.bmp ",
            "\"Rathaus Spandau\"",
            "Bf. Zoologischer Garten",
            "",
            "ab",
            "M45",
            "12.5",
            "Ünter den Linden ",
            "\t\n",
            "-3",
        ]
        .map(String::from)
        .to_vec();
        let ids: Vec<StrVarId> = ["t", "u", "v"].map(|n| p.declare_str_var(n)).to_vec();
        let ops = |r: u64, p: &Program| -> Op {
            let pick = |n: usize| (r >> 8) as usize % n;
            match r % 24 {
                0 | 1 | 2 => Op::PushStr(pick(p.strings.len()) as u32),
                3 => Op::LoadStr(ids[pick(ids.len())]),
                4 => Op::StoreStr(ids[pick(ids.len())]),
                5 | 6 => Op::StrConcat,
                7 => [Op::StrEq, Op::StrLt, Op::StrGt, Op::StrLe, Op::StrGe][pick(5)].clone(),
                8 => Op::StrDup,
                9 => Op::StrRepeat,
                10 => Op::StrLength,
                11 => Op::StrRemoveSpaces,
                12 => Op::StrCutBegin,
                13 => Op::StrCutEnd,
                14 => [Op::StrSetLengthL, Op::StrSetLengthR, Op::StrSetLengthC][pick(3)].clone(),
                15 => Op::StrIntToStr,
                16 => Op::StrDigitsFirst,
                17 => Op::StrToFloat,
                _ => Op::Push(
                    [
                        0.0,
                        1.0,
                        2.4,
                        2.5,
                        3.5,
                        7.0,
                        -2.0,
                        25.0,
                        1000.0,
                        f32::NAN,
                        -1e12,
                    ][pick(11)],
                ),
            }
        };
        let mut r: u64 = 0x2545_f491_4f6c_dd1d;
        for _run in 0..400 {
            let (mut a, mut b) = (Stacks::default(), Stacks::default());
            let (mut sa, mut sb) = (State::new(&p), State::new(&p));
            for _ in 0..60 {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                let op = ops(r, &p);
                exec_op(&mut a, &op, &p, &mut sa, &mut NullHost, false);
                reference_str_op(&mut b, &op, &p, &mut sb);
                let same_st = a
                    .floats()
                    .iter()
                    .zip(&b.floats())
                    .all(|(x, y)| x == y || (x.is_nan() && y.is_nan()));
                assert!(
                    same_st && a.sst == b.sst && sa.str_vars == sb.str_vars,
                    "{op:?}: {a:?} / {b:?}"
                );
            }
        }
    }
}
