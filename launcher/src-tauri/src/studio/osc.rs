//! Bounded OMSI stack machine. Each run owns its script surfaces. Only the
//! font registry and finished surfaces are shared across texture requests.
use super::*;
use image::{Rgba, RgbaImage};
use oft::Registry;
use std::sync::LazyLock;
type Block = Vec<Op>;
#[derive(Default)]
pub struct Program {
    init: Vec<Block>,
    frames: Vec<Block>,
    macros: HashMap<String, Block>,
    pub constants: Env,
    pub curves: HashMap<String, Vec<[f64; 2]>>,
    pub drivers: HashMap<String, String>,
    pub deps: HashMap<String, HashSet<String>>,
    pub gates: HashMap<String, HashSet<String>>,
    pub reads: HashSet<String>,
    pub matrix: HashSet<String>,
    pub displays: bool,
}
enum Op {
    N(f64),
    Str(String),
    If(usize),
    Jump(usize),
    Var(String, String),
    Word(String),
}
static TOKENS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r#""[^"\r\n]*"|"[^"\r\n]*|'[^\n]*|\{[\w.:+-]+\}|\([a-zA-Z]\.[a-zA-Z$]\.[^)\s]+\)|[^\s']+"#,
    )
    .unwrap()
});
impl Program {
    pub fn has_macro(&self, name: &str) -> bool {
        self.macros.contains_key(name)
    }
    pub fn constants(&mut self, text: &str) {
        let lines: Vec<_> = text.lines().collect();
        let mut fun = String::new();
        for (i, s) in lines.iter().enumerate() {
            let a = at(&lines, i + 1);
            let b = num(at(&lines, i + 2));
            match s.trim().to_ascii_lowercase().as_str() {
                "[const]" => {
                    self.constants.insert(a.to_lowercase(), b);
                }
                "[newcurve]" | "[function]" => {
                    fun = a.to_lowercase();
                    self.curves.insert(fun.clone(), vec![]);
                }
                "[pnt]" => {
                    if let Some(c) = self.curves.get_mut(&fun) {
                        c.push([num(a), b])
                    }
                }
                _ => {}
            }
        }
    }
    pub fn compile(&mut self, text: &str) {
        let display = has(
            &text.to_lowercase(),
            "sttextout|stnewtex|stdrawrect|getfontindex",
        );
        self.displays |= display;
        let mut block = Block::new();
        let mut name = String::new();
        let mut jumps: Vec<(usize, bool)> = vec![];
        let mut inputs = HashSet::new();
        let mut branches = vec![];
        let mut last_curve = None;
        for raw in TOKENS.find_iter(text).map(|m| m.as_str()).chain(["{end}"]) {
            if raw.starts_with('\'') {
                continue;
            }
            if let Some(rest) = raw.strip_prefix('"') {
                if let Some(value) = rest.strip_suffix('"') {
                    block.push(Op::Str(value.into()));
                }
                continue;
            }
            let t = raw.to_lowercase();
            if matches!(t.as_str(), "{init}" | "{frame}" | "{end}")
                || t.starts_with("{macro:")
                || t.starts_with("{trigger:")
            {
                let b = std::mem::take(&mut block);
                match name.as_str() {
                    "{init}" => self.init.push(b),
                    "{frame}" => self.frames.push(b),
                    s if s.starts_with("{macro:") => {
                        self.macros
                            .insert(s[7..].trim_end_matches('}').to_owned(), b);
                    }
                    _ => {}
                }
                name = t;
                jumps.clear();
                inputs.clear();
                branches.clear();
                last_curve = None;
                continue;
            }
            if name == "{end}" || name.is_empty() || name.starts_with("{trigger:") {
                continue;
            }
            match t.as_str() {
                "{if}" => {
                    branches.push(std::mem::take(&mut inputs));
                    jumps.push((block.len(), true));
                    block.push(Op::If(usize::MAX));
                }
                "{else}" => {
                    inputs.clear();
                    if let Some((i, _)) = jumps.pop() {
                        block[i] = Op::If(block.len() + 1);
                        jumps.push((block.len(), false));
                        block.push(Op::Jump(usize::MAX))
                    }
                }
                "{endif}" => {
                    inputs.clear();
                    branches.pop();
                    if let Some((i, test)) = jumps.pop() {
                        block[i] = if test {
                            Op::If(block.len())
                        } else {
                            Op::Jump(block.len())
                        }
                    }
                }
                _ if t.starts_with('(')
                    && t.ends_with(')')
                    && t.len() > 6
                    && t.as_bytes()[4] == b'.' =>
                {
                    let kind = &t[1..4];
                    let key = t[5..t.len() - 1].to_owned();
                    if kind == "l.l" {
                        inputs.insert(key.clone());
                        self.reads.insert(key.clone());
                        for g in branches.iter().flatten() {
                            if g != &key {
                                self.gates.entry(key.clone()).or_default().insert(g.clone());
                            }
                        }
                        if display {
                            self.matrix.insert(key.clone());
                        }
                    }
                    if kind == "f.l" {
                        last_curve = Some(key.clone())
                    }
                    if kind == "s.l" {
                        if let Some(f) = last_curve.take() {
                            self.drivers.insert(key.clone(), f);
                        }
                        for input in inputs.iter().chain(branches.iter().flatten()) {
                            if input != &key {
                                self.deps
                                    .entry(input.clone())
                                    .or_default()
                                    .insert(key.clone());
                            }
                        }
                        inputs.clear();
                    }
                    block.push(Op::Var(kind.into(), key));
                }
                _ => {
                    if let Ok(n) = t.replace(',', ".").parse::<f64>() {
                        block.push(Op::N(n))
                    } else {
                        block.push(Op::Word(t))
                    }
                }
            }
        }
    }
    #[cfg(test)]
    pub fn eval(&self, base: &Env) -> Env {
        self.eval_tracked(base).0
    }
    pub fn eval_tracked(&self, base: &Env) -> (Env, HashSet<String>, HashSet<String>) {
        let mut vm = Vm::new(self, base, None, &[], "", "", 120_000);
        for b in &self.init {
            vm.run(b, 0)
        }
        for pass in 0..2 {
            vm.mem.extend(base.clone());
            vm.track = pass == 1;
            for b in &self.frames {
                vm.run(b, 0)
            }
        }
        vm.mem.extend(base.clone());
        (vm.mem, vm.live_reads, vm.live_writes)
    }
    pub fn render(
        &self,
        base: &Env,
        fonts: &mut Registry,
        sizes: &[[u32; 2]],
        line: &str,
        dest: &str,
    ) -> (Vec<RgbaImage>, Vec<String>) {
        let (canvas, used, _) = self.render_tracked(base, fonts, sizes, line, dest);
        (canvas, used)
    }
    pub fn render_tracked(
        &self,
        base: &Env,
        fonts: &mut Registry,
        sizes: &[[u32; 2]],
        line: &str,
        dest: &str,
    ) -> (Vec<RgbaImage>, Vec<String>, HashSet<String>) {
        if sizes.is_empty() || !self.displays {
            return Default::default();
        }
        let mut values = base.clone();
        let n = line
            .chars()
            .filter(char::is_ascii_digit)
            .take(3)
            .collect::<String>()
            .parse::<f64>()
            .unwrap_or(613.);
        for (k, v) in [
            ("elec_busbar_main", 1.),
            ("elec_busbar_main_sw", 1.),
            ("elec_v_battery", 24.),
            ("cp_schluessel_rot", 1.),
            ("cp_elecidle", 1.),
            ("ibis_linie_complex", 100. * n),
            ("ibis_linie_kurs", n),
            ("ibis_terminusindex", 1.),
            ("ibis_terminuscode", 101.),
            ("rg_failure_general", 0.),
        ] {
            values.insert(k.into(), v);
        }
        let mut vm = Vm::new(self, &values, Some(fonts), sizes, line, dest, 13_000_000);
        vm.track = true;
        for (k, v) in [
            ("setlineto", line),
            ("matrix_nr", line),
            ("matrix_terminusl1", dest),
            ("yard", "Grundorf"),
        ] {
            vm.strings.insert(k.into(), v.into());
        }
        for b in &self.init {
            vm.run(b, 0)
        }
        let find = |names: &[&str]| names.iter().find_map(|k| self.macros.get(*k));
        if let Some(b) = find(&["matrix_init", "vmatrix_init"]) {
            vm.run(b, 0)
        }
        let frame = find(&[
            "matrix_frame",
            "vmatrix_frame",
            "matrix_frame16",
            "matrix_frame24",
        ]);
        vm.mem.insert("matrix_terminusindex_last".into(), -1.);
        vm.mem.insert("matrix_nr_last".into(), -1.);
        vm.mem.insert("matrix_status".into(), 0.);
        // A workshop preview starts after the controller's power-on self-test.
        vm.mem.insert("matrix_selftest_finished".into(), 2.);
        let white_line = self.has_macro("lawo_front_frame") && self.has_macro("lawo_frame");
        if white_line {
            vm.mem.insert("lawo_selbsttest".into(), 0.);
            vm.mem.insert("lawo_initiiert".into(), 1.);
            values.insert("c2_elektronik".into(), 1.);
        }
        for i in 0..320 {
            vm.track = i <= 4;
            vm.mem.extend(values.clone());
            vm.n.clear();
            vm.s.clear();
            if let Some(b) = frame {
                vm.run(b, 0)
            } else if white_line {
                for name in [
                    "lawo_frame",
                    "lawo_front_frame",
                    "lawo_rechts_frame",
                    "lawo_heck_frame",
                    "lawo_links_frame",
                ] {
                    if let Some(b) = self.macros.get(name) {
                        vm.run(b, 0)
                    }
                }
                vm.mem.insert("lawo_lk".into(), 0.);
            } else {
                for b in &self.frames {
                    vm.run(b, 0)
                }
            }
            let get = |s: &str, default| *vm.mem.get(s).unwrap_or(&default);
            if vm.left == 0
                || (i >= 3
                    && vm.wrote
                    && get("matrix_refreshcursor", -1.) < 0.
                    && get("24matrix_refreshcursor", -1.) < 0.
                    && get("matrix_status", 0.).abs() < 0.5)
            {
                break;
            }
        }
        (vm.canvas, vm.used, vm.live_reads)
    }
}
struct Vm<'a> {
    prog: &'a Program,
    mem: Env,
    strings: HashMap<String, String>,
    regs: [f64; 10],
    n: Vec<f64>,
    s: Vec<String>,
    left: usize,
    fonts: Option<&'a mut Registry>,
    used: Vec<String>,
    canvas: Vec<RgbaImage>,
    ink: Vec<[u8; 4]>,
    sample: Vec<[u8; 4]>,
    wrote: bool,
    track: bool,
    live_reads: HashSet<String>,
    live_writes: HashSet<String>,
    line: &'a str,
    dest: &'a str,
}
fn yes(x: bool) -> f64 {
    if x { 1. } else { 0. }
}
impl<'a> Vm<'a> {
    fn new(
        prog: &'a Program,
        base: &Env,
        fonts: Option<&'a mut Registry>,
        sizes: &[[u32; 2]],
        line: &'a str,
        dest: &'a str,
        left: usize,
    ) -> Self {
        Self {
            prog,
            mem: base.clone(),
            strings: HashMap::new(),
            regs: [0.; 10],
            n: vec![],
            s: vec![],
            left,
            fonts,
            used: vec![],
            canvas: sizes.iter().map(|[w, h]| RgbaImage::new(*w, *h)).collect(),
            ink: vec![[255; 4]; sizes.len()],
            sample: vec![[0; 4]; sizes.len()],
            wrote: false,
            track: false,
            live_reads: HashSet::new(),
            live_writes: HashSet::new(),
            line,
            dest,
        }
    }
    fn pop(&mut self) -> f64 {
        self.n.pop().unwrap_or(0.)
    }
    fn text(&mut self) -> String {
        self.s.pop().unwrap_or_default()
    }
    fn run(&mut self, b: &Block, depth: usize) {
        if depth > 32 {
            return;
        }
        let mut pc = 0;
        while pc < b.len() && self.left > 0 {
            self.left -= 1;
            let op = &b[pc];
            pc += 1;
            if self.n.len() > 4096 {
                self.n.drain(..2048);
            }
            if self.s.len() > 256 {
                self.s.drain(..128);
            }
            match op {
                Op::If(j) => {
                    if self.pop().abs() < 1e-6 {
                        pc = *j
                    }
                }
                Op::Jump(j) => pc = *j,
                Op::N(v) => self.n.push(*v),
                Op::Str(s) => self.s.push(s.clone()),
                Op::Var(k, x) => match k.as_str() {
                    "l.l" => {
                        if self.track {
                            self.live_reads.insert(x.clone());
                        }
                        self.n.push(*self.mem.get(x).unwrap_or(&0.))
                    }
                    "s.l" => {
                        if self.track {
                            self.live_writes.insert(x.clone());
                        }
                        self.mem.insert(x.clone(), *self.n.last().unwrap_or(&0.));
                    }
                    "c.l" => self.n.push(*self.prog.constants.get(x).unwrap_or(&0.)),
                    "l.s" => self.n.push(match x.as_str() {
                        "timegap" => 1. / 30.,
                        "time" => 43200.,
                        "day" => 15.,
                        "month" => 6.,
                        "year" => 2024.,
                        "sunalt" => 45.,
                        "weather_temperature" => 18.,
                        _ => 0.,
                    }),
                    "l.$" => self
                        .s
                        .push(self.strings.get(x).cloned().unwrap_or_default()),
                    "s.$" => {
                        self.strings
                            .insert(x.clone(), self.s.last().cloned().unwrap_or_default());
                    }
                    "c.$" => self.s.push(String::new()),
                    "m.l" => {
                        if let Some(m) = self.prog.macros.get(x) {
                            self.run(m, depth + 1)
                        }
                    }
                    "m.v" => {
                        if self.fonts.is_some() {
                            self.builtin(x)
                        }
                    }
                    "f.l" => {
                        if let Some(c) = self.prog.curves.get(x)
                            && !c.is_empty()
                        {
                            let a = self.pop();
                            let mut v = c[0][1];
                            for p in c.windows(2) {
                                if a >= p[0][0] {
                                    let t = ((a - p[0][0]) / (p[1][0] - p[0][0])).clamp(0., 1.);
                                    v = p[0][1] + t * (p[1][1] - p[0][1]);
                                }
                            }
                            self.n.push(v)
                        }
                    }
                    _ => {}
                },
                Op::Word(x) => self.word(x),
            }
        }
    }
    fn word(&mut self, x: &str) {
        if x.len() == 2 && x.as_bytes()[1].is_ascii_digit() {
            let i = (x.as_bytes()[1] - 48) as usize;
            if x.starts_with('s') {
                self.regs[i] = *self.n.last().unwrap_or(&0.);
                return;
            }
            if x.starts_with('l') {
                self.n.push(self.regs[i]);
                return;
            }
        }
        match x {
            "$*" => {
                let count = self.pop() as usize;
                let a = self.text();
                self.s.push(a.repeat(count.min(8192 / a.len().max(1))))
            }
            "$+" => {
                let b = self.text();
                let mut a = self.text();
                if a.len() + b.len() < 8192 {
                    a += &b
                }
                self.s.push(a)
            }
            "$=" => {
                let v = self.text() == self.text();
                self.n.push(yes(v))
            }
            "$length" => {
                let v = self.text().chars().count();
                self.n.push(v as f64)
            }
            "$msg" => {
                self.text();
            }
            "$d" => self.s.push(self.s.last().cloned().unwrap_or_default()),
            "$inttostr" | "$inttostrenh" => {
                let w = if x.ends_with("enh") {
                    (self.pop() as usize).min(512)
                } else {
                    0
                };
                let v = self.pop() as i64;
                self.s.push(format!("{v:0w$}"))
            }
            "$strtofloat" => {
                let n = self.text().trim().replace(',', ".").parse().unwrap_or(-1.);
                self.n.push(n)
            }
            "$removespaces" => {
                let a = self.text();
                self.s.push(a.trim().into())
            }
            "$cutbegin" | "$cutend" | "$setlengthl" | "$setlengthr" => {
                let n = (self.pop() as usize).min(4096);
                let s = self.text();
                let len = s.chars().count();
                let keep = len.saturating_sub(n);
                self.s.push(match x {
                    "$cutbegin" => s.chars().skip(n).collect(),
                    "$cutend" => s.chars().take(keep).collect(),
                    "$setlengthl" => format!("{:<n$}", s.chars().take(n).collect::<String>()),
                    _ => format!("{:>n$}", s.chars().skip(keep).collect::<String>()),
                })
            }
            "!" | "abs" | "trunc" | "sgn" | "sqrt" | "sin" | "cos" => {
                let a = self.pop();
                self.n.push(match x {
                    "!" => yes(a.abs() < 1e-6),
                    "abs" => a.abs(),
                    "trunc" => a.trunc(),
                    "sgn" => {
                        if a == 0. {
                            0.
                        } else {
                            a.signum()
                        }
                    }
                    "sqrt" => a.max(0.).sqrt(),
                    "sin" => a.sin(),
                    _ => a.cos(),
                })
            }
            "+" | "-" | "*" | "/" | "%" | "=" | ">" | "<" | ">=" | "<=" | "&&" | "||" | "min"
            | "max" => {
                let b = self.pop();
                let a = self.pop();
                let val = match x {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" if b.abs() > 1e-9 => a / b,
                    "%" if b.abs() >= 1. => a.trunc().rem_euclid(b.trunc()),
                    "=" => yes((a - b).abs() < 1e-4),
                    ">" => yes(a > b),
                    "<" => yes(a < b),
                    ">=" => yes(a >= b - 1e-6),
                    "<=" => yes(a <= b + 1e-6),
                    "&&" => yes(a.abs() > 1e-6 && b.abs() > 1e-6),
                    "||" => yes(a.abs() > 1e-6 || b.abs() > 1e-6),
                    "min" => a.min(b),
                    "max" => a.max(b),
                    _ => 0.,
                };
                self.n.push(if val.is_finite() { val } else { 0. })
            }
            _ => {}
        }
    }
    fn builtin(&mut self, x: &str) {
        match x {
            "getfontindex" => {
                let s = self.text();
                let id = self.fonts.as_mut().unwrap().id(&s);
                if id > 0 && !self.used.contains(&s) {
                    self.used.push(s)
                }
                self.n.push(id as f64)
            }
            "textlength" => {
                let id = self.pop() as usize;
                let s = self.text();
                self.n.push(
                    self.fonts
                        .as_ref()
                        .unwrap()
                        .get(id)
                        .map_or(s.len() as i32 * 6, |f| f.len(&s)) as f64,
                )
            }
            "stnewtex" => {
                let i = self.pop() as usize;
                if let Some(c) = self.canvas.get_mut(i) {
                    c.fill(0)
                }
            }
            "stlock" | "stunlock" | "stfilter" => {
                self.pop();
            }
            "stsetcolor" => {
                let (b, g, r, a, i) = (
                    self.pop() as u8,
                    self.pop() as u8,
                    self.pop() as u8,
                    self.pop() as u8,
                    self.pop() as usize,
                );
                if i < self.ink.len() {
                    self.ink[i] = [r, g, b, a]
                }
            }
            "sttextout" => {
                let (gap, mode, id, y, x, i) = (
                    self.pop() as i32,
                    self.pop() as i32,
                    self.pop() as usize,
                    self.pop() as i32,
                    self.pop() as i32,
                    self.pop() as usize,
                );
                let s = self.text();
                if let (Some(c), Some(f)) =
                    (self.canvas.get_mut(i), self.fonts.as_ref().unwrap().get(id))
                {
                    f.draw(c, (x, y), &s, self.ink[i], mode, gap);
                    self.wrote = true
                }
            }
            "stdrawrect" => {
                let (b, r, t, l, i) = (
                    self.pop() as u32,
                    self.pop() as u32,
                    self.pop() as u32,
                    self.pop() as u32,
                    self.pop() as usize,
                );
                if let Some(c) = self.canvas.get_mut(i) {
                    for y in t.min(b)..b.max(t).min(c.height()) {
                        for x in l.min(r)..l.max(r).min(c.width()) {
                            c[(x, y)] = Rgba(self.ink[i])
                        }
                    }
                    self.wrote |= self.ink[i] != [0; 4]
                }
            }
            "streadpixel" => {
                let (y, x, i) = (self.pop() as i32, self.pop() as i32, self.pop() as usize);
                if let Some(c) = self.canvas.get(i) {
                    self.sample[i] = c
                        .get_pixel_checked(x as u32, y as u32)
                        .map_or([0; 4], |p| p.0)
                }
            }
            "stgetr" | "stgetg" | "stgetb" | "stgeta" => {
                let i = self.pop() as usize;
                self.n.push(self.sample.get(i).map_or(0, |p| {
                    p[match x {
                        "stgetr" => 0,
                        "stgetg" => 1,
                        "stgetb" => 2,
                        _ => 3,
                    }]
                }) as f64)
            }
            "stloadtex" => {
                self.pop();
                self.text();
            }
            "getterminusstring" => {
                let slot = self.pop() as u32;
                self.pop();
                self.s.push(if matches!(slot, 0 | 1 | 3 | 5) {
                    self.dest.into()
                } else {
                    String::new()
                })
            }
            "getterminuscode" | "getterminusindex" | "nrspecrandom" => {
                self.pop();
                self.n.push(if x == "getterminuscode" { 101. } else { 1. })
            }
            "getttlinestring" => self.s.push(self.line.into()),
            "getdepotstringglobal" => {
                self.pop();
                self.s.push(String::new())
            }
            _ => {}
        }
    }
}
#[test]
fn script_string_boundaries() {
    let mut p = Program::default();
    p.compile(
        r#"{init} "Tür" "" "Menü
        5 (S.L.output) "next" {end}"#,
    );
    assert!(matches!(p.init[0].as_slice(),
        [Op::Str(word), Op::Str(empty), Op::N(_), Op::Var(_, _), Op::Str(next)]
        if word == "Tür" && empty.is_empty() && next == "next"));
    assert_eq!(p.eval(&Env::default())["output"], 5.);
}

#[test]
fn script() {
    let mut p = Program::default();
    p.compile(
        r#"{init} "a {bvg}" $length (S.L.count) {end}
 {frame} (L.L.vis_test) 2 = {if} (M.L.drive) {else} 0 (S.L.output) {endif} {end}
 {macro:drive} 5 (S.L.output) {end}"#,
    );
    let e = p.eval(&Env::from([("vis_test".into(), 2.)]));
    assert_eq!(e["count"], 7.);
    assert_eq!(e["output"], 5.);
}
