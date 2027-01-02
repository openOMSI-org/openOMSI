use super::*;
use std::sync::LazyLock;
#[derive(Default, Serialize)]
pub struct Paint {
    pub name: String,
    pub defaults: Vars,
    #[serde(skip)]
    pub dir: PathBuf,
    #[serde(skip)]
    pub items: Vec<(String, String)>,
}
#[derive(Default, Clone, Serialize)]
pub struct Variable {
    pub name: String,
    pub from_paint: bool,
    pub label: String,
    pub description: String,
    pub section: String,
    pub options: Vars,
    pub category: u8,
    pub side: Option<bool>,
    pub custom: bool,
    pub matrix: bool,
    pub targets: Vec<usize>,
}
#[derive(Default)]
pub struct Catalog {
    pub paints: Vec<Paint>,
    pub vars: BTreeMap<String, Variable>,
    pub dirs: Vec<PathBuf>,
}
pub fn onboard(k: &str) -> bool {
    has(
        k,
        "almex|ibis|kasse|entwerter|ticket|drucker|atron|afr4|krauth",
    )
}
pub fn candidate(key: &str) -> bool {
    !key.starts_with("visvar")
        && (["vis_", "cfg_", "ctv_", "var_", "setvar_"]
            .iter()
            .any(|p| key.starts_with(p))
            || has(
                key,
                "ibis|kasse|ticket|entwerter|drucker|bordcomputer|boardcomputer|atron|afr4|almex|krauth",
            ))
}
pub fn category(v: &Variable) -> u8 {
    if !v.from_paint && onboard(&v.name.to_lowercase()) {
        return 3;
    }
    for s in [&v.name, &v.label, &v.section] {
        let k = s.to_lowercase();
        if has(
            &k,
            "gear|gbx|voith|zf_|_zf|allison|retarder|shift|transmission|trans_|ecolife|diwa|automat|getriebe|变速箱",
        ) || k == "zf"
        {
            return 1;
        }
        if has(
            &k,
            "fuel|cng|lng|hybrid|electric|ev_|battery|tank|diesel|hydrogen|_gas|gas_|bio|燃料",
        ) {
            return 2;
        }
        if has(
            &k,
            "engine|motor|_hp|power|euro[ _-]?[1-6]|euro[1-6]|emission|exhaust|turbo|torque|rpm|sound_eng|引擎",
        ) {
            return 0;
        }
    }
    3
}
fn banner(s: &str) -> bool {
    s.len() >= 3 && s.chars().all(|c| "=-_#* ".contains(c))
}
fn separator(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_alphanumeric())
}
fn clean(s: &str) -> String {
    s.trim_start_matches(['\'', ';', '/', '#', '*', '-', '='])
        .trim_end_matches(['#', '*', '='])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
static OPTION: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^([+-]?\d+(?:\.\d+)?)\s*(?:-|–|:|=)\s*(.+)$").unwrap());
impl Catalog {
    pub fn var(&mut self, name: &str) -> &mut Variable {
        self.vars
            .entry(name.to_lowercase())
            .or_insert_with(|| Variable {
                name: name.into(),
                ..Default::default()
            })
    }
    pub fn scan(&mut self, dir: &Path) {
        if self.dirs.contains(&dir.to_owned()) {
            return;
        }
        self.dirs.push(dir.to_owned());
        for p in files(dir) {
            if ext(&p) == "cti"
                && let Ok(txt) = read(&p)
            {
                self.parse(&p, &txt)
            }
        }
    }
    pub fn parse(&mut self, path: &Path, text: &str) {
        let a: Vec<_> = text.lines().map(str::trim).collect();
        let mut current = None;
        let mut i = 0;
        let mut section = String::new();
        let mut label = String::new();
        let mut opts = Vars::new();
        let mut reset = false;
        while i < a.len() {
            let s = a[i];
            let x = at(&a, i + 1);
            let y = at(&a, i + 2);
            let z = at(&a, i + 3);
            i += 1;
            if s.is_empty() {
                continue;
            }
            if separator(s) {
                if banner(s) && banner(y) && !x.starts_with('[') && !x.is_empty() {
                    let title = clean(x);
                    if current.is_some()
                        && title.len() <= 48
                        && title.chars().any(|c| c.is_alphanumeric())
                        && !has(
                            &title.to_lowercase(),
                            "setvar|repaint|note|respawn|refer|reload|please|veuillez|bitte|/!\\|(!)",
                        )
                    {
                        section = title
                    }
                    i += 2;
                }
                label.clear();
                opts.clear();
                continue;
            }
            match s.to_ascii_lowercase().as_str() {
                "[item]" => {
                    label.clear();
                    opts.clear();
                    section.clear();
                    i += 3;
                    if x.is_empty() {
                        current = None;
                        continue;
                    }
                    let k = self
                        .paints
                        .iter()
                        .position(|p| p.name.eq_ignore_ascii_case(x))
                        .unwrap_or_else(|| {
                            self.paints.push(Paint {
                                name: x.into(),
                                dir: path.parent().unwrap_or(Path::new("")).into(),
                                ..Default::default()
                            });
                            self.paints.len() - 1
                        });
                    current = Some(k);
                    let p = &mut self.paints[k];
                    if !y.is_empty()
                        && !z.is_empty()
                        && !p.items.iter().any(|(key, _)| key.eq_ignore_ascii_case(y))
                    {
                        p.items.push((y.into(), z.into()));
                    }
                }
                "[setvar]" => {
                    i += 2;
                    if let Some(k) = current
                        && !x.is_empty()
                    {
                        let value = num(y).to_string();
                        let v = self.var(x);
                        v.from_paint = true;
                        if v.label.is_empty() {
                            v.label = label.clone()
                        }
                        if v.section.is_empty() {
                            v.section = section.clone()
                        }
                        for (n, l) in &opts {
                            let o = v.options.entry(n.clone()).or_default();
                            if o.is_empty() {
                                *o = l.clone()
                            }
                        }
                        v.options.entry(value.clone()).or_default();
                        let name = v.name.clone();
                        self.paints[k].defaults.insert(name, value);
                        reset = true;
                    }
                }
                _ if s.starts_with('[') => {
                    label.clear();
                    opts.clear();
                }
                _ if current.is_some() => {
                    if reset {
                        label.clear();
                        opts.clear();
                        reset = false
                    }
                    let text = clean(s);
                    if let Some(m) = OPTION.captures(&text) {
                        opts.insert(num(&m[1]).to_string(), m[2].into());
                    } else if label.is_empty()
                        && text.chars().any(|c| c.is_alphanumeric())
                        && !has(
                            &text.to_lowercase(),
                            "note:|leave |do not modify|please refer|respawn|/!\\|(!)",
                        )
                    {
                        label = text
                    }
                }
                _ => {}
            }
        }
    }
}
#[test]
fn metadata() {
    let mut c = Catalog::default();
    c.parse(Path::new("a.cti"),"[item]\nPaint\nBody\nt.tga\n###\nGeneral\n###\n' Engine type\n' 1 - V8\n[setvar]\nVis_Engine\n1\n#\n[setvar]\nsv_front_lights_req\n0\n[setvar]\nsv_wheels\n0");
    let v = &c.vars["vis_engine"];
    assert_eq!(v.options["1"], "V8");
    assert_eq!(v.section, "General");
    assert_eq!(category(v), 0);
    assert_eq!(c.vars["sv_front_lights_req"].label, "");
    assert_eq!(c.vars["sv_wheels"].label, "");
}
