//! `*.buschoices`: which `.bus` files are one line of the bus picker (docs/FORMATS.md).

use crate::{VehicleInfo, log_line};
use omsi_cfg::CfgFile;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

const FORMAT: i32 = 1;
const MAX_BYTES: u64 = 1 << 20;
/// Keys the launcher names itself; any other key is its own label.
const KNOWN_KEYS: [&str; 8] = [
    "type",
    "length",
    "doors",
    "engine",
    "power",
    "engine_sound",
    "euro",
    "gearbox",
];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct BusChoice {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    pub row: String,
    pub keys: Vec<String>,
    pub values: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<String>,
    // the first of a row, in file order, is its default
    pub order: u32,
}

struct Row {
    group: String,
    title: String,
    keys: Vec<String>,
    buses: Vec<(String, Vec<String>)>,
}

#[derive(Default)]
struct Parsed {
    rows: Vec<Row>,
    /// (language, text) -> translation
    texts: HashMap<(String, String), String>,
}

pub(crate) fn apply(
    buses: &mut [VehicleInfo],
    folder: &str,
    rel_of: &HashMap<PathBuf, String>,
    lang: &str,
) {
    let mut files: Vec<(&String, &PathBuf)> = rel_of
        .iter()
        .filter(|(path, rel)| {
            !rel.contains('/')
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("buschoices"))
        })
        .map(|(path, rel)| (rel, path))
        .collect();
    if files.is_empty() {
        return;
    }
    files.sort_by_key(|(rel, _)| rel.to_ascii_lowercase());
    let prefix = format!("Vehicles/{folder}/");
    let listed: HashSet<String> = buses
        .iter()
        .filter_map(|b| b.file.strip_prefix(&prefix))
        .map(str::to_ascii_lowercase)
        .collect();
    let configs: Vec<(String, CfgFile)> = files
        .iter()
        .filter_map(|(rel, path)| {
            let name = format!("{folder}/{rel}");
            match omsi_cfg::vfs::read_bounded(path, MAX_BYTES) {
                Ok(bytes) => Some((name, CfgFile::from_bytes(path, &bytes))),
                Err(e) => {
                    log_line(&format!("vehicles: {name} cannot be read: {e}"));
                    None
                }
            }
        })
        .collect();
    let mut placed = resolve(&configs, &listed, lang, &mut |line| {
        log_line(&format!("vehicles: {line}"))
    });
    for bus in buses {
        if let Some(rel) = bus.file.strip_prefix(&prefix) {
            bus.choice = placed.remove(&rel.to_ascii_lowercase());
        }
    }
}

fn resolve(
    configs: &[(String, CfgFile)],
    listed: &HashSet<String>,
    lang: &str,
    warn: &mut dyn FnMut(String),
) -> HashMap<String, BusChoice> {
    let mut all = Parsed::default();
    for (name, cfg) in configs {
        match parse(name, cfg, warn) {
            Some(parsed) => {
                all.rows.extend(parsed.rows);
                all.texts.extend(parsed.texts);
            }
            None => warn(format!("{name} is not in format {FORMAT}, ignored")),
        }
    }
    let lang = lang.to_ascii_uppercase();
    let translated = |text: &str| all.texts.get(&(lang.clone(), text.to_string())).cloned();
    let mut out: HashMap<String, BusChoice> = HashMap::new();
    let mut rows: HashMap<(String, String), Vec<String>> = HashMap::new();
    let mut taken: HashSet<(String, String, Vec<String>)> = HashSet::new();
    let mut order = 0;
    for row in &all.rows {
        let id = (row.group.clone(), row.title.clone());
        let keys = rows.entry(id.clone()).or_insert_with(|| row.keys.clone());
        if *keys != row.keys {
            warn(format!(
                "[row] {} is given twice with other choices, the second is ignored",
                row.title
            ));
            continue;
        }
        for (file, values) in &row.buses {
            if !listed.contains(file) {
                warn(format!("[bus] {file} is not a bus of this folder, skipped"));
                continue;
            }
            if out.contains_key(file) || !taken.insert((id.0.clone(), id.1.clone(), values.clone()))
            {
                warn(format!(
                    "[bus] {file} repeats a bus or a combination, skipped"
                ));
                continue;
            }
            let shown: Vec<String> = values
                .iter()
                .map(|v| translated(v).unwrap_or_else(|| v.clone()))
                .collect();
            out.insert(
                file.clone(),
                BusChoice {
                    group: row.group.clone(),
                    row: row.title.clone(),
                    keys: row
                        .keys
                        .iter()
                        .map(|k| match KNOWN_KEYS.contains(&k.as_str()) {
                            true => k.clone(),
                            false => translated(k).unwrap_or_else(|| k.clone()),
                        })
                        .collect(),
                    values: values.clone(),
                    shown: if shown == *values { Vec::new() } else { shown },
                    order,
                },
            );
            order += 1;
        }
    }
    out
}

fn parse(name: &str, cfg: &CfgFile, warn: &mut dyn FnMut(String)) -> Option<Parsed> {
    let mut r = cfg.reader();
    let mut out = Parsed::default();
    let mut group = String::new();
    let mut format = None;
    while let Some(keyword) = r.next_keyword() {
        match keyword.as_str() {
            "format" => format = Some(r.i32()),
            "group" => group = r.param_line().trim().to_string(),
            "row" => out.rows.push(Row {
                group: group.clone(),
                title: r.param_line().trim().to_string(),
                keys: Vec::new(),
                buses: Vec::new(),
            }),
            "choice" => {
                let key = r.param_line().trim().to_string();
                match out.rows.last_mut() {
                    Some(row) if row.buses.is_empty() && !key.is_empty() => row.keys.push(key),
                    _ => warn(format!(
                        "{name}, line {}: [choice] belongs between [row] and its first [bus]",
                        r.block_line()
                    )),
                }
            }
            "bus" => {
                let line = r.block_line();
                let file = r
                    .param_line()
                    .trim()
                    .replace('\\', "/")
                    .to_ascii_lowercase();
                let Some(row) = out.rows.last_mut().filter(|row| !row.title.is_empty()) else {
                    warn(format!("{name}, line {line}: [bus] without a [row]"));
                    continue;
                };
                let values: Vec<String> = (0..row.keys.len())
                    .map(|_| r.param_line().trim().to_string())
                    .collect();
                let extra = !r.param_line().trim().is_empty();
                if file.is_empty() || extra || values.iter().any(String::is_empty) {
                    warn(format!(
                        "{name}, line {line}: [bus] needs a file and {} values",
                        row.keys.len()
                    ));
                    continue;
                }
                row.buses.push((file, values));
            }
            "translation" => {
                let lang = r.param_line().trim().to_ascii_uppercase();
                let text = r.param_line().trim().to_string();
                let other = r.param_line().trim().to_string();
                if !lang.is_empty() && !text.is_empty() && !other.is_empty() {
                    out.texts.insert((lang, text), other);
                }
            }
            _ => {}
        }
    }
    (format == Some(FORMAT)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(files: &[&str], lang: &str) -> (HashMap<String, BusChoice>, Vec<String>) {
        let configs: Vec<(String, CfgFile)> = files
            .iter()
            .enumerate()
            .map(|(i, text)| {
                (
                    format!("pack/{i}.buschoices"),
                    CfgFile::from_str(format!("{i}.buschoices"), text),
                )
            })
            .collect();
        let listed = ["a.bus", "b.bus", "c.bus", "sub/d.bus"]
            .map(String::from)
            .into();
        let mut log = Vec::new();
        let out = resolve(&configs, &listed, lang, &mut |line| log.push(line));
        (out, log)
    }

    const TWO: &str = "[format]\n1\n[group]\nCity\n[row]\nModel 1\n[choice]\ngearbox\n[choice]\nRoof\n\
[bus]\nB.bus\nZF\nLow\n[bus]\nA.bus\nVoith\nLow\n[bus]\nSub\\D.bus\nZF\nHigh\n";

    #[test]
    fn a_row_keeps_the_order_of_its_buses() {
        let (out, log) = run(&[TWO], "ENG");
        assert!(log.is_empty(), "{log:?}");
        assert_eq!(out.len(), 3);
        assert_eq!(
            out["b.bus"],
            BusChoice {
                group: "City".into(),
                row: "Model 1".into(),
                keys: vec!["gearbox".into(), "Roof".into()],
                values: vec!["ZF".into(), "Low".into()],
                shown: Vec::new(),
                order: 0,
            }
        );
        assert_eq!(out["a.bus"].order, 1);
        assert_eq!(out["sub/d.bus"].values, ["ZF", "High"]);
    }

    #[test]
    fn own_labels_and_values_are_translated_and_known_keys_are_not() {
        let words = "[format]\n1\n[translation]\nDEU\nRoof\nDach\n[translation]\nDEU\nLow\nTief\n\
[translation]\nDEU\ngearbox\nGetriebe\n";
        let (out, _) = run(&[TWO, words], "DEU");
        assert_eq!(out["a.bus"].keys, ["gearbox", "Dach"]);
        assert_eq!(out["a.bus"].values, ["Voith", "Low"]);
        assert_eq!(out["a.bus"].shown, ["Voith", "Tief"]);
    }

    #[test]
    fn bad_entries_are_skipped_and_the_rest_stays() {
        let text = "[format]\n1\n[bus]\na.bus\n[row]\nModel\n[choice]\ndoors\n[future]\nx\n\
[bus]\nmissing.bus\n2\n[bus]\n../a.bus\n2\n[bus]\nc.bus\n[bus]\na.bus\n2\n[bus]\nb.bus\n2\n[bus]\na.bus\n3\n[bus]\nsub/d.bus\n4\nZF\n\
[row]\nOther\n[bus]\na.bus\n";
        let (out, log) = run(&[text], "ENG");
        assert_eq!(out.keys().collect::<Vec<_>>(), ["a.bus"]);
        assert_eq!(out["a.bus"].row, "Model");
        assert_eq!(log.len(), 8, "{log:?}");
    }

    #[test]
    fn a_file_without_format_1_is_ignored_whole() {
        for head in ["", "[format]\n2\n"] {
            let (out, log) = run(&[&format!("{head}[row]\nModel\n[bus]\na.bus\n")], "ENG");
            assert!(out.is_empty());
            assert_eq!(log.len(), 1, "{log:?}");
        }
    }

    #[test]
    fn two_files_join_a_row_only_with_the_same_choices() {
        let one = "[format]\n1\n[row]\nModel\n[choice]\ndoors\n[bus]\na.bus\n2\n";
        let same = "[format]\n1\n[row]\nModel\n[choice]\ndoors\n[bus]\nb.bus\n3\n";
        let other = "[format]\n1\n[row]\nModel\n[choice]\ngearbox\n[bus]\nc.bus\nZF\n";
        let (out, log) = run(&[one, same, other], "ENG");
        assert_eq!(out.len(), 2);
        assert_eq!(out["b.bus"].order, 1);
        assert_eq!(log.len(), 1, "{log:?}");
    }
}
