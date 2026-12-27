use super::*;
use crate::compile::{CompileInput, compile};

fn prog(src: &str) -> Program {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("omsi_script_test_{}_{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("t.osc");
    std::fs::write(&script, src).unwrap();
    let vl = dir.join("v.txt");
    std::fs::write(&vl, "a\nb\nresult\n").unwrap();
    let cf = dir.join("c.txt");
    std::fs::write(
        &cf,
        "[const]\nk\n2.5\n[newcurve]\ncv\n[pnt]\n0\n0\n[pnt]\n10\n100\n",
    )
    .unwrap();
    compile(&CompileInput {
        varlists: vec![vl],
        constfiles: vec![cf],
        scripts: vec![script],
        ..Default::default()
    })
}

#[test]
fn init_stores_follows_the_macros_init_calls() {
    let p =
        prog("{init}\n(M.L.m)\n{end}\n{macro:m}\n1 (S.L.a)\n{end}\n{frame}\n1 (S.L.b)\n{end}\n");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert!(p.init_stores(p.var("a").unwrap()));
    assert!(!p.init_stores(p.var("b").unwrap()));
    assert!(!p.init_stores(p.var("result").unwrap()));
}

#[test]
fn session_seed_gives_every_machine_its_own_numbers() {
    let p = prog("{init}\n500000 random 400000 + (S.L.result)\n{end}\n");
    let draw = || {
        let mut vm = Vm::new();
        let mut st = State::new(&p);
        vm.run_init(&p, &mut st, &mut NullHost);
        st.get(p.var("result").unwrap())
    };
    // (the only test that sets the seed, and none of the others draws a number)
    super::set_session_seed(12345);
    let a: Vec<f32> = (0..16).map(|_| draw()).collect();
    assert!(a.iter().all(|v| (400000.0..900000.0).contains(v)), "{a:?}");
    let distinct = a
        .iter()
        .map(|v| *v as i64)
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    assert!(distinct >= 15, "{a:?}");
    assert!(
        a.iter().any(|v| *v > 650000.0) && a.iter().any(|v| *v < 650000.0),
        "{a:?}"
    );
}

/// `top` calls `m0`, and each of 60 macros calls the next twice: 2^60 calls.
fn doubling_chain(top: &str) -> String {
    let mut src = format!("{{{top}}}\n(M.L.m0)\n{{end}}\n");
    for k in 0..60 {
        let next = k + 1;
        src.push_str(&format!(
            "{{macro:m{k}}}\n(L.L.a) 1 + (S.L.a) (M.L.m{next}) (M.L.m{next})\n{{end}}\n"
        ));
    }
    src.push_str("{macro:m60}\n(L.L.a) 1 + (S.L.a)\n{end}\n");
    src
}

/// A chain of macros that would make 2^60 calls: the run is cut short at its budget, the
/// game goes on, and the next run has a budget of its own.
#[test]
fn a_script_that_would_run_for_ever_is_cut_short() {
    let p = prog(&doubling_chain("frame"));
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    let t0 = std::time::Instant::now();
    vm.run_frame(&p, &mut st, &mut NullHost);
    let a = st.get(p.var("a").unwrap());
    assert!(a > 1000.0, "{a}");
    vm.run_frame(&p, &mut st, &mut NullHost);
    assert!(
        st.get(p.var("a").unwrap()) > a,
        "the next run had a budget of its own"
    );
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        t0.elapsed()
    );
}

/// A chain of macros run 10 x 10 x ... times, as GPM's AFR4 printer reads its depot file.
fn nested_count(top: &str) -> String {
    let mut src = format!("{{{top}}}\n(M.L.m7)\n{{end}}\n");
    for k in (1..7).rev() {
        src.push_str(&format!(
            "{{macro:m{}}}\n{}\n{{end}}\n",
            k + 1,
            format!("(M.L.m{k}) ").repeat(10)
        ));
    }
    src.push_str("{macro:m1}\n(L.L.a) 1 + (S.L.a)\n{end}\n");
    src
}

/// An `{init}` block may take more than a frame: GPM's Citaro C2 reads its depot file there
/// in 4.4 million instructions, and cut at a frame's budget its destination sign stayed dark.
#[test]
fn an_init_block_may_take_more_than_a_frame() {
    let p = prog(&nested_count("init"));
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 1_000_000.0);
    // the same in a frame or a trigger, while driving, is still cut short
    let p = prog(&nested_count("frame"));
    let mut st = State::new(&p);
    vm.run_frame(&p, &mut st, &mut NullHost);
    assert!(st.get(p.var("a").unwrap()) < 1_000_000.0);
    let p = prog(&nested_count("trigger:t"));
    let mut st = State::new(&p);
    assert!(vm.run_trigger(&p, "t", &mut st, &mut NullHost));
    assert!(st.get(p.var("a").unwrap()) < 1_000_000.0);
}

#[test]
fn an_init_block_that_would_run_for_ever_is_cut_short() {
    let p = prog(&doubling_chain("init"));
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    let t0 = std::time::Instant::now();
    vm.run_init(&p, &mut st, &mut NullHost);
    assert!(st.get(p.var("a").unwrap()) > 1000.0);
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        t0.elapsed()
    );
}

/// A script set with a `{frame}` in each of 50 files, each of which would run for ever,
/// runs the first only (as Omsi.exe) and takes no more than one budget.
#[test]
fn many_frame_blocks_share_one_budget() {
    let dir = std::env::temp_dir().join(format!("omsi_script_frames_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let vl = dir.join("v.txt");
    std::fs::write(&vl, "a\n").unwrap();
    let mut scripts = Vec::new();
    for k in 0..50 {
        let f = dir.join(format!("f{k}.osc"));
        std::fs::write(&f, "{frame}\n(M.L.m0)\n{end}\n").unwrap();
        scripts.push(f);
    }
    // Put the shared macro chain in the last file.
    let m = dir.join("m.osc");
    let chain = doubling_chain("macro:unused");
    std::fs::write(&m, chain.split_once("{end}\n").unwrap().1).unwrap();
    scripts.push(m);
    let p = compile(&CompileInput {
        varlists: vec![vl],
        scripts,
        ..Default::default()
    });
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert_eq!(p.frame.len(), 1);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_frame(&p, &mut st, &mut NullHost);
    // every op of `m` that counts `a` is one of the budget's
    let a = st.get(p.var("a").unwrap());
    assert!(a > 1000.0 && (a as u64) < MAX_OPS, "{a}");
}

#[test]
fn stack_semantics() {
    let p = prog("{init}\n(M.L.m) (S.L.result)\n{end}\n{macro:m}\n1 4 +\n{end}\n");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(vm.stacks.floats()[..3], [5.0, 0.0, 0.0]);
    assert_eq!(st.get(p.var("result").unwrap()), 5.0);
}

/// The ring gives what the stack that moved its eight slots gave, past both of its ends too.
#[test]
fn the_float_stack_is_the_one_that_shifted() {
    let (mut ring, mut old) = (Stacks::default(), [0.0f32; 8]);
    let mut r: u64 = 0x9E37_79B9_7F4A_7C15;
    for step in 0..20_000 {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        // (forty steps of mostly pushes, then forty of mostly pops: past both ends each time)
        if r % 64 == 0 {
            ring.clear();
            old = [0.0; 8];
        } else if (r % 4 == 0) != (step / 40 % 2 == 0) {
            let v = step as f32 + 1.0;
            ring.push(v);
            old.copy_within(0..7, 1);
            old[0] = v;
        } else {
            let v = old[0];
            old.copy_within(1..8, 0);
            old[7] = 0.0;
            assert_eq!(ring.pop(), v);
        }
        assert_eq!((ring.floats(), ring.top()), (old, old[0]), "step {step}");
    }
}

#[test]
fn unknown_curve_takes_its_argument() {
    // the O530 Facelift's converter line with two curves its constfile lacks
    let p = prog(
        "{init}\n7 (S.L.b) 3 (L.L.b) (F.L.nocurve) (L.L.b) (F.L.cv) * max (S.L.result) (S.L.a)\n(L.L.b) (F.L.cv) (S.L.b)\n{end}\n",
    );
    assert_eq!(p.errors.len(), 1, "{:?}", p.errors);
    assert!(p.errors[0].message.contains("functioninvalid"));
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("result").unwrap()), 3.0);
    assert_eq!(st.get(p.var("a").unwrap()), 3.0);
    assert_eq!(st.get(p.var("b").unwrap()), 70.0);
}

#[test]
fn control_flow_and_strings() {
    let p = prog(
        "{init}\n(C.L.k) 2 > {if} 1 {else} 0 {endif} (S.L.a)\n5 (F.L.cv) (S.L.b)\n\"ab\" \"cd\" $+ $length (S.L.result)\n7 \"03\" $IntToStrEnh $StrToFloat\n{end}\n",
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 1.0);
    assert_eq!(st.get(p.var("b").unwrap()), 50.0);
    assert_eq!(st.get(p.var("result").unwrap()), 4.0);
    assert_eq!(vm.stacks.top(), 7.0);
}

#[test]
fn a_sound_trigger_with_a_file_leaves_the_file_on_the_stack() {
    struct Files(Vec<String>);
    impl Host for Files {
        fn sys_var(&mut self, _v: SysVar) -> f32 {
            0.0
        }
        fn callback(&mut self, _: &str, _: NameId, _: &mut Stacks, _: &mut State) {}
        fn sound_trigger(&mut self, _name: &str, _id: NameId) {}
        fn sound_trigger_file(&mut self, _name: &str, file: &str) {
            self.0.push(file.to_string());
        }
    }
    let p = prog("{init}\n\"x\" \"a.wav\" (T.F.snd) \"b.wav\" $+ (T.F.snd)\n{end}\n");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut host = Files(Vec::new());
    vm.run_init(&p, &mut State::new(&p), &mut host);
    assert_eq!(host.0, ["a.wav", "a.wavb.wav"]);
    assert_eq!(
        vm.stacks.sst[..2],
        ["a.wavb.wav".to_string(), "x".to_string()]
    );
}

#[test]
fn nested_logic() {
    // A && (B || C) with A false must be false
    let p = prog("{init}\n0 1 1 || && (S.L.a)\n1 0 0 || && (S.L.b)\n{end}\n");
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 0.0);
    assert_eq!(st.get(p.var("b").unwrap()), 0.0);
}

#[test]
fn frac_idiom() {
    // (L.S.GetTime) d trunc -  → fractional part
    let p = prog("{init}\n3.75 d trunc - (S.L.a)\n{end}\n");
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert!((st.get(p.var("a").unwrap()) - 0.75).abs() < 1e-6);
}

#[test]
fn if_keeps_its_condition() {
    // the SD200's parking brake release and the chura matrix's `{if} *`
    let p = prog(
        "{init}\n1 (S.L.a) 7 (L.L.a) {if} ! (S.L.a) {endif}\n5 d -1 = ! {if} * (S.L.b) {endif}\n3 (S.L.result) 0 {if} 9 (S.L.result) {else} (S.L.result) {endif}\n{end}\n",
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 0.0);
    assert_eq!(st.get(p.var("b").unwrap()), 5.0);
    // the else branch sees the (false) condition on top
    assert_eq!(st.get(p.var("result").unwrap()), 0.0);
}

#[test]
fn length_leaves_the_string() {
    // the chura matrix's delimiter idiom: store and measure the two strings on top,
    // then drop them with `0 $* $+`, leaving the text below untouched
    let src = "{init}\n\"NORDSPITZE\" \"{{\" \"*FLIP}}\" (S.L.a) $length (S.L.b) 0 $* $+ $length (S.L.result) 0 $* $+ $length\n{end}\n";
    let p = prog(src);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("b").unwrap()), 7.0);
    assert_eq!(st.get(p.var("result").unwrap()), 2.0);
    assert_eq!(vm.stacks.top_str(), "NORDSPITZE");
    assert_eq!(vm.stacks.top(), 10.0);
}

#[test]
fn triggers_that_set_a_variable() {
    let p = prog(
        "{trigger:on}\n1 (S.L.a)\n{end}\n{trigger:off}\n0 (S.L.b) (S.L.a)\n{end}\n{trigger:tog}\n(M.L.m)\n{end}\n{macro:m}\n(L.L.a) ! (S.L.a)\n{end}\n{trigger:ai_x}\n1 (S.L.a)\n{end}\n{trigger:other}\n1 (S.L.b)\n{end}\n",
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert_eq!(
        p.triggers_setting("a"),
        vec!["on".to_string(), "tog".to_string()]
    );
    assert_eq!(p.triggers_setting("b"), vec!["other".to_string()]);
    assert!(p.triggers_setting("nonexistent").is_empty());
    let p = prog(
        "{init}\n\"f1\" (M.V.GetFontIndex) (S.L.a) \"x\" \"f2\" (M.V.GetFontIndex) (S.L.b)\n{end}\n",
    );
    assert_eq!(
        p.literal_arguments("getfontindex"),
        vec!["f1".to_string(), "f2".to_string()]
    );
    assert_eq!(p.callbacks_used(), vec!["GetFontIndex".to_string()]);
}

#[test]
fn release_triggers_receive_zero_state() {
    let mut p = Program::default();
    let a = p.declare_var("a");
    p.blocks.push(crate::compile::Block {
        ops: vec![Op::Store(a)],
        ..Default::default()
    });
    p.blocks.push(crate::compile::Block {
        ops: vec![Op::Store(a)],
        ..Default::default()
    });
    p.triggers.insert("start".into(), 0);
    p.triggers.insert("start_off".into(), 1);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_trigger(&p, "start", &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 1.0);
    vm.run_trigger(&p, "start_off", &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 0.0);
}

/// `$` words that are no string operator compile to nothing and leave both stacks alone,
/// silently: the O530's odometer (`" " $ (S.$.x)`), its matrix (`$=>`), the Ahlheim C2's
/// `$++` and `30 $SetLengthM`, and `$CutEnd` (the operator is `$cutEnd`).
#[test]
fn unknown_string_words_are_skipped() {
    let src = "{init}\n\"km \" \"12\" $ (S.$.s)\n\"a\" \"b\" $=> $++ 30 $SetLengthM (S.L.a)\n\"12\" 1 $CutEnd $StrToFloat (S.L.b)\n\"12\" 1 $cutEnd $StrToFloat (S.L.result)\n{end}\n";
    let dir = std::env::temp_dir().join(format!("omsi_script_words_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.osc"), src).unwrap();
    std::fs::write(dir.join("v.txt"), "a\nb\nresult\n").unwrap();
    std::fs::write(dir.join("s.txt"), "s\n").unwrap();
    let p = compile(&CompileInput {
        varlists: vec![dir.join("v.txt")],
        stringvarlists: vec![dir.join("s.txt")],
        scripts: vec![dir.join("t.osc")],
        ..Default::default()
    });
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.str_vars[p.str_var("s").unwrap() as usize], "12");
    assert_eq!(st.get(p.var("a").unwrap()), 30.0);
    // `$CutEnd` did nothing: the whole "12" is read, and the 1 is still on the stack
    assert_eq!(st.get(p.var("b").unwrap()), 12.0);
    assert_eq!(st.get(p.var("result").unwrap()), 1.0);
    std::fs::remove_dir_all(&dir).ok();
}

/// Operator names count as spelled; ten registers.
#[test]
fn exact_words_and_ten_registers() {
    let p = prog("{init}\n8 s8 s9 pop 2 l8 l9 * (S.L.a)\n{end}\n");
    assert_eq!(p.errors.len(), 1, "{:?}", p.errors); // `pop` is no operator
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 64.0);
    assert_eq!(vm.stacks.reg[9], 8.0);
    let p = prog("{init}\n1 2 Min 4 SIN L0 (S.L.a)\n{end}\n");
    assert_eq!(p.errors.len(), 3, "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(p.var("a").unwrap()), 4.0);
}

#[test]
fn blocks_start_on_empty_stacks() {
    // the stock bus stop display's pattern: concatenate onto the empty bottom of the
    // string stack and leave the result there
    let p = prog("{frame}\n\"x\" \"\" $= {if} {endif} \"ab\" $+ \"@\" $+ $+\n{end}\n");
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    for _ in 0..3 {
        vm.run_frame(&p, &mut st, &mut NullHost);
    }
    assert_eq!(vm.stacks.top_str(), "ab@");
}

#[test]
fn fmt() {
    assert_eq!(int_to_str_enh(7.0, "02"), "07");
    assert_eq!(int_to_str_enh(7.0, " 2"), " 7");
    assert_eq!(int_to_str_enh(123.0, "02"), "1#");
    assert_eq!(set_length("abc", 5, Align::Left), "abc  ");
    assert_eq!(set_length("abc", 5, Align::Right), "  abc");
    assert_eq!(set_length("abcdef", 3, Align::Left), "abc");
}

/// A stray `{endif}` closes an `{if}` early; the `{else}` after it skips to the next
/// `{endif}` as OMSI's does, instead of running what follows it every time.
#[test]
fn orphan_else_skips_to_the_next_endif() {
    let p = prog(
        "{init}\n1 (S.L.a)\n1 {if} 2 (S.L.a) {endif} {endif}\n{else} 3 (S.L.a) {endif}\n{end}\n",
    );
    let mut st = State::new(&p);
    let mut vm = Vm::new();
    vm.run_init(&p, &mut st, &mut NullHost);
    assert_eq!(st.vars[p.var("a").unwrap() as usize], 2.0);
}

/// Runs `body` as an {init} block: variable `result` and the top string after it.
fn after_init(body: &str) -> (f32, String) {
    let p = prog(&format!("{{init}}\n{body}\n{{end}}\n"));
    let mut st = State::new(&p);
    let mut vm = Vm::new();
    vm.run_init(&p, &mut st, &mut NullHost);
    (
        p.var("result").map_or(f32::NAN, |r| st.vars[r as usize]),
        vm.stacks.top_str().to_string(),
    )
}

/// The width of `$SetLength*` stays on the number stack (added to the 3 below it here),
/// the count of `$cutBegin` / `$cutEnd` is taken off (the 3 is on top again).
#[test]
fn length_ops_and_the_number_stack() {
    let padded = [("$SetLengthR", "   xyz"), ("$SetLengthL", "xyz   ")];
    for (op, want) in padded {
        assert_eq!(
            after_init(&format!("3 \"xyz\" 6 {op} + (S.L.result)")),
            (9.0, want.to_string()),
            "{op}"
        );
    }
    let (sum, centred) = after_init("3 \"xyz\" 6 $SetLengthC + (S.L.result)");
    assert_eq!((sum, centred.trim(), centred.len()), (9.0, "xyz", 6));
    for op in ["$cutEnd", "$cutBegin"] {
        let (w, cut) = after_init(&format!("3 \"wxyz\" 2 {op} (S.L.result)"));
        assert_eq!((w, cut.len()), (3.0, 2), "{op}");
    }
}

/// More than one `{else}`: each one reached goes on at the `{endif}`, inside a nested
/// `{if}` too, and the code after the `{endif}` runs on every path.
#[test]
fn extra_elses_end_their_if() {
    let chain = "{if} 10 (S.L.result) {else} 20 (S.L.result) {else} 30 (S.L.result) {else} 40 (S.L.result) {endif}";
    for (cond, want) in [(1, 10.0), (0, 20.0)] {
        let (w, _) = after_init(&format!("{cond} {chain} (L.L.result) 0.5 + (S.L.result)"));
        assert_eq!(w, want + 0.5, "condition {cond}");
    }
    let nested = "1 {if} 0 {if} 1 (S.L.result) {else} 2 (S.L.result) {else} 3 (S.L.result) {endif} {else} 4 (S.L.result) {endif}";
    assert_eq!(after_init(nested).0, 2.0);
}

/// Aachen ibox / ticket-printer buttons (#744): the press trigger sets a flag, `_drag`
/// and `_off` clear it, and the frame script is what acts. The frame must run while the
/// flag is still set - openOMSI does that from `Player::click` via `update_scripts_only`.
#[test]
fn momentary_mouse_flag_needs_frame_before_drag_clear() {
    let dir = std::env::temp_dir().join(format!(
        "omsi_script_ibox_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ibox.osc");
    std::fs::write(
        &script,
        "{trigger:ibox_taste_A1}\n\t1 (S.L.ibox_taste_A1)\n{end}\n\
         {trigger:ibox_taste_A1_drag}\n\t0 (S.L.ibox_taste_A1)\n{end}\n\
         {trigger:ibox_taste_A1_off}\n\t0 (S.L.ibox_taste_A1)\n{end}\n\
         {frame}\n\
         \t(L.L.ibox_taste_A1) 1 =\n\
         \t{if}\n\
         \t\t(L.L.hits) 1 + (S.L.hits)\n\
         \t{endif}\n\
         {end}\n",
    )
    .unwrap();
    let vl = dir.join("v.txt");
    std::fs::write(&vl, "ibox_taste_A1\nhits\n").unwrap();
    let p = compile(&CompileInput {
        varlists: vec![vl],
        scripts: vec![script],
        ..Default::default()
    });
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let taste = p.var("ibox_taste_A1").unwrap();
    let hits = p.var("hits").unwrap();

    // Wrong order (drag before frame): the flag is gone before the frame sees it.
    let mut vm = Vm::new();
    let mut st = State::new(&p);
    vm.run_trigger(&p, "ibox_taste_A1", &mut st, &mut NullHost);
    vm.run_trigger(&p, "ibox_taste_A1_drag", &mut st, &mut NullHost);
    vm.run_frame(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(taste), 0.0);
    assert_eq!(st.get(hits), 0.0, "drag before frame must lose the press");

    // Right order (frame on press, then drag): one hit, then the flag is cleared so a
    // held button does not repeat every frame.
    st.set(hits, 0.0);
    vm.run_trigger(&p, "ibox_taste_A1", &mut st, &mut NullHost);
    vm.run_frame(&p, &mut st, &mut NullHost);
    assert_eq!(st.get(hits), 1.0, "frame on press must see the flag");
    vm.run_trigger(&p, "ibox_taste_A1_drag", &mut st, &mut NullHost);
    vm.run_frame(&p, &mut st, &mut NullHost);
    assert_eq!(
        st.get(hits),
        1.0,
        "cleared flag must not hit again while held"
    );
    assert_eq!(st.get(taste), 0.0);
}

/// The time of day and the day of the month.
struct Calendar(f32, f32);

impl Host for Calendar {
    fn sys_var(&mut self, v: SysVar) -> f32 {
        match v {
            SysVar::Time => self.0,
            _ => self.1,
        }
    }
    fn callback(&mut self, _: &str, _: NameId, _: &mut Stacks, _: &mut State) {}
    fn sound_trigger(&mut self, _: &str, _: NameId) {}
}

#[test]
fn a_run_that_would_change_nothing_is_left_out_and_no_other() {
    let p = prog(
        "{frame}\n(M.L.m)\n{end}\n{macro:m}\n(L.S.Day) s0 l0 l0 + 6 =\n\
         (L.S.Time) (L.L.a) >= && (L.S.Time) 500 <= &&\n\
         {if}\n(L.L.b) (S.L.result)\n{else}\n-1 (S.L.result)\n{endif}\n{end}\n",
    );
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let id = |n: &str| p.var(n).unwrap();
    let (mut vm, mut every) = (Vm::new(), Vm::new());
    let (mut st, mut want) = (State::new(&p), State::new(&p));
    let mut still = crate::still::Still::default();
    let mut host = Calendar(0.0, 3.0);
    let mut left_out = 0;
    for k in 0..6000 {
        host.0 = k as f32 * 0.25 % 700.0;
        host.1 = if k < 4000 { 3.0 } else { 4.0 };
        for s in [&mut st, &mut want] {
            s.set(id("a"), if k < 1000 { 100.0 } else { 200.0 });
            s.set(id("b"), (k / 900) as f32);
        }
        every.run_frame(&p, &mut want, &mut host);
        // (a run starts by clearing the registers)
        vm.stacks.reg[9] = 1.0;
        still.run_frame(&mut vm, &p, &mut st, &mut host);
        left_out += vm.stacks.reg[9] as u32;
        assert_eq!(st.vars, want.vars, "run {k}");
    }
    assert!(left_out > 5900, "{left_out}");
    for changing in [
        "2 random (S.L.a)",
        "(L.S.Timegap) (S.L.a)",
        "(L.S.Time) (S.L.a)",
        "(L.S.Time) (L.L.a) < 3 (S.L.a)",
        "(T.L.a)",
    ] {
        let p = prog(&format!("{{frame}}\n{changing}\n{{end}}\n"));
        assert!(p.still_reads().is_none(), "{changing}");
    }
    assert!(p.still_reads().is_some());
}
