//! The bus list's makes, models and versions: the rules of `families` (`bus-picker.js`) and
//! `byMaker` (`bus-list.js`) in `launcher/ui/js/pages`. Both sides run the cases of
//! `launcher/tests/fixtures/bus-list.json`.

/// `name`: make and type.
#[derive(Debug, Clone, PartialEq)]
pub struct Bus {
    pub name: String,
    pub maker: String,
    pub ty: String,
    pub file: String,
}

/// `name` leaves the make out; `versions`: (label, bus file).
#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    pub key: String,
    pub name: String,
    pub versions: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Make {
    pub name: String,
    pub families: Vec<Family>,
}

impl Make {
    pub fn count(&self) -> usize {
        self.families.iter().map(|f| f.versions.len()).sum()
    }
}

/// A bus file as the launcher's favourites write it.
pub fn file_key(file: &str) -> String {
    file.trim().replace('\\', "/").to_lowercase()
}

fn words(x: &str) -> Vec<String> {
    x.replace('_', " ")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn has_alnum(w: &str) -> bool {
    w.chars().any(char::is_alphanumeric)
}

/// Whitespace, punctuation and signs in the order `localeCompare` has them, before the digits.
const SIGNS: &str = " _-–,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

type SortKey = (Vec<(u8, usize, String)>, Vec<bool>, Vec<bool>);

/// Sorts as JavaScript's `localeCompare` (its `numeric` option: digits as one number).
fn sort_key(s: &str, numeric: bool) -> SortKey {
    let mut base = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(i) = SIGNS.find(c) {
            base.push((0, i, String::new()));
        } else if c.is_ascii_digit() {
            let mut n = c.to_string();
            while numeric && chars.peek().is_some_and(char::is_ascii_digit) {
                n.extend(chars.next());
            }
            let n = if numeric {
                n.trim_start_matches('0')
            } else {
                &n
            };
            base.push((1, n.len(), n.to_string()));
        } else {
            base.push((2, 0, omsi_cfg::collate::base_letters(c)));
        }
    }
    let letters = || s.chars().filter(|c| c.is_alphabetic());
    let accents = letters().map(|c| {
        !c.to_lowercase()
            .eq(omsi_cfg::collate::base_letters(c).chars())
    });
    (
        base,
        accents.collect(),
        letters().map(char::is_uppercase).collect(),
    )
}

fn without_maker(name: &str, maker: &str) -> String {
    let rest = name
        .get(..maker.len())
        .filter(|start| !maker.is_empty() && start.to_lowercase() == maker.to_lowercase())
        .map(|_| {
            name[maker.len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || "-–|:,/".contains(c))
        })
        .unwrap_or_default();
    if rest.is_empty() { name } else { rest }.to_string()
}

/// The buses under their makes; what holds a bus of `stars` (`file_key`s) comes first.
pub fn makes(buses: &[Bus], stars: &[String]) -> Vec<Make> {
    let mut by: Vec<(String, Vec<&Bus>)> = Vec::new();
    for v in buses {
        let file = file_key(&v.file);
        let dir = file.rsplit_once('/').map_or("", |x| x.0);
        let key = format!("{}|{dir}", v.maker.to_lowercase());
        match by.iter_mut().find(|b| b.0 == key) {
            Some(b) => b.1.push(v),
            None => by.push((key, vec![v])),
        }
    }
    let starred = |vs: &[&Bus]| vs.iter().any(|v| stars.contains(&file_key(&v.file)));
    let mut families: Vec<_> = by
        .into_iter()
        .map(|(key, vs)| (!starred(&vs), &vs[0].maker, family(key, &vs)))
        .collect();
    families.sort_by_cached_key(|(plain, maker, (name, _))| {
        (*plain, sort_key(maker, false), sort_key(name, true))
    });
    let mut out: Vec<Make> = Vec::new();
    for (_, maker, (_, family)) in families {
        match out.iter_mut().find(|m| m.name == *maker) {
            Some(m) => m.families.push(family),
            None => out.push(Make {
                name: maker.clone(),
                families: vec![family],
            }),
        }
    }
    out
}

/// One folder's buses of a make as one model, with the whole name it sorts by.
fn family(key: String, vs: &[&Bus]) -> (String, Family) {
    let ty = |v: &Bus| {
        if v.ty.is_empty() {
            v.name.clone()
        } else {
            v.ty.clone()
        }
    };
    let types: Vec<Vec<String>> = vs.iter().map(|v| words(&ty(v))).collect();
    let mut n = 0;
    while types
        .iter()
        .all(|w| n < w.len() && w[n].to_lowercase() == types[0][n].to_lowercase())
    {
        n += 1;
    }
    if vs.len() > 1 && types.iter().any(|w| w.len() == n) {
        n = n.saturating_sub(1);
    }
    while n > 0 && !has_alnum(&types[0][n - 1]) {
        n -= 1;
    }
    let name = if vs.len() == 1 {
        vs[0].name.clone()
    } else if n > 0 {
        types[0][..n].join(" ")
    } else {
        folder(&vs[0].file)
    };
    let rest = |w: &[String]| {
        let mut i = n;
        while i + 1 < w.len() && !has_alnum(&w[i]) {
            i += 1;
        }
        w[i.min(w.len())..].join(" ")
    };
    let mut versions: Vec<(String, String)> = vs
        .iter()
        .zip(&types)
        .map(|(v, w)| {
            let label = if vs.len() > 1 && n > 0 {
                rest(w)
            } else {
                ty(v)
            };
            (label, v.file.clone())
        })
        .collect();
    versions.sort_by_cached_key(|v| sort_key(&v.0, true));
    let family = Family {
        key,
        name: without_maker(&name, &vs[0].maker),
        versions,
    };
    (name, family)
}

pub fn folder(file: &str) -> String {
    let file = file.replace('\\', "/");
    file.rsplit('/').nth(1).unwrap_or(&file).replace('_', " ")
}

#[cfg(test)]
#[path = "bus_list_tests.rs"]
mod tests;
