//! Synthetic `$StrToFloat` VM tests; no original OMSI assets required.

use omsi_script::{CompileInput, NullHost, State, Vm, compile};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "omsi_str_to_float_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn str_to_float_vm_integration() {
    let f = Fixture::new();
    let script = f.write(
        "probe.osc",
        concat!(
            "{init}\n",
            "\"200E\" $StrToFloat (S.L.v_200e)\n",
            "\"12.5\" $StrToFloat (S.L.v_dot)\n",
            "\"12,5\" $StrToFloat (S.L.v_comma)\n",
            "\"182A\" $StrToFloat (S.L.v_182a)\n",
            "\"NORDSPITZE\" $StrToFloat (S.L.v_nord)\n",
            "\"200E\" 1 $SetLengthR $StrToFloat -1 = (S.L.ends_letter_200e)\n",
            "\"200\" 1 $SetLengthR $StrToFloat -1 = (S.L.ends_letter_200)\n",
            "{end}\n",
        ),
    );
    let p = compile(&CompileInput {
        builtin_vars: [
            "v_200e",
            "v_dot",
            "v_comma",
            "v_182a",
            "v_nord",
            "ends_letter_200e",
            "ends_letter_200",
        ]
        .map(String::from)
        .to_vec(),
        scripts: vec![script],
        ..Default::default()
    });
    assert!(p.errors.is_empty(), "{:?}", p.errors);

    let mut state = State::new(&p);
    Vm::new().run_init(&p, &mut state, &mut NullHost);

    assert_eq!(state.get(p.var("v_200e").unwrap()), 200.0);
    assert_eq!(state.get(p.var("v_dot").unwrap()), 12.5);
    assert_eq!(state.get(p.var("v_comma").unwrap()), -1.0);
    assert_eq!(state.get(p.var("v_182a").unwrap()), -1.0);
    assert_eq!(state.get(p.var("v_nord").unwrap()), -1.0);
    assert_eq!(state.get(p.var("ends_letter_200e").unwrap()), 1.0);
    assert_eq!(state.get(p.var("ends_letter_200").unwrap()), 0.0);
}
