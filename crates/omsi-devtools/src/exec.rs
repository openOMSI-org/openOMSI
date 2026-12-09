//! Console lines: words, commands separated by `;`, and completion.

use crate::vars::{Complete, Vars};

/// The commands of a line: split at `;` outside quotes.
pub fn commands(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut escaped) = (false, false);
    for c in line.chars() {
        if escaped {
            cur.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted => {
                cur.push(c);
                escaped = true;
            }
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            ';' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty() && !c.starts_with("//") && !c.starts_with('#'))
        .collect()
}

/// The words of one command: split at spaces, `"..."` one word (with `\"` and `\\`).
pub fn words(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    let mut it = cmd.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' if quoted => {
                if let Some(n) = it.next() {
                    cur.push(n);
                }
            }
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The longest start all of `names` share.
fn common_prefix(names: &[String]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut n = first.len();
    for s in &names[1..] {
        n = n.min(
            first
                .chars()
                .zip(s.chars())
                .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
                .map(|(a, _)| a.len_utf8())
                .sum(),
        );
    }
    first[..n].to_string()
}

/// Completion of the last word of `line`: the line with that word completed as far as the
/// candidates agree, and the candidates (more than one: the console lists them).
pub fn complete(vars: &Vars, widgets: &[&str], line: &str) -> (String, Vec<String>) {
    let start = line.rfind(';').map(|i| i + 1).unwrap_or(0);
    let (head, cmd) = line.split_at(start);
    let lead = &cmd[..cmd.len() - cmd.trim_start().len()];
    let cmd = cmd.trim_start();
    let ends_in_space = cmd.ends_with(' ');
    let w = words(cmd);
    let (done, word) = if ends_in_space || w.is_empty() {
        (w.clone(), String::new())
    } else {
        (w[..w.len() - 1].to_vec(), w[w.len() - 1].clone())
    };
    let candidates: Vec<String> = if done.is_empty() {
        vars.names_from(&word)
    } else {
        let first = done[0].as_str();
        let pool: Vec<String> = match vars.cmd(first).map(|c| &c.complete) {
            Some(Complete::Vars) => vars.vars().map(|v| v.name.clone()).collect(),
            Some(Complete::Commands) => vars.names_from(""),
            Some(Complete::Widgets) => widgets.iter().map(|s| s.to_string()).collect(),
            Some(Complete::Options(o)) => o.clone(),
            Some(Complete::Nothing) => Vec::new(),
            // (a variable's own options after its name)
            None => match vars.var(first).map(|v| &v.kind) {
                Some(crate::vars::Kind::Enum(o)) if done.len() == 1 => o.clone(),
                Some(crate::vars::Kind::Bool) if done.len() == 1 => {
                    vec!["0".into(), "1".into()]
                }
                _ => Vec::new(),
            },
        };
        let q = word.to_ascii_lowercase();
        let mut c: Vec<String> = pool
            .into_iter()
            .filter(|n| n.to_ascii_lowercase().starts_with(&q))
            .collect();
        c.sort();
        c.dedup();
        c
    };
    if candidates.is_empty() {
        return (line.to_string(), candidates);
    }
    let mut parts: Vec<String> = done.iter().map(|w| crate::vars::quote(w)).collect();
    let completed = if candidates.len() == 1 {
        format!("{} ", crate::vars::quote(&candidates[0]))
    } else {
        let p = common_prefix(&candidates);
        if p.len() > word.len() {
            p
        } else {
            word.clone()
        }
    };
    parts.push(completed);
    let mut out = format!("{head}{lead}{}", parts.join(" "));
    if candidates.len() == 1 && !out.ends_with(' ') {
        out.push(' ');
    }
    (
        out,
        if candidates.len() > 1 {
            candidates
        } else {
            Vec::new()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vars::Kind;

    #[test]
    fn lines_split_into_commands_and_words() {
        assert_eq!(
            commands(r#"echo "a;b" ; time 12:00;; // note"#),
            vec![r#"echo "a;b""#.to_string(), "time 12:00".into()]
        );
        assert_eq!(
            words(r#"set s.name "two words" "" x"#),
            vec!["set", "s.name", "two words", "", "x"]
        );
        assert_eq!(words(r#""a \"q\" b""#), vec![r#"a "q" b"#]);
    }

    #[test]
    fn completion_takes_names_then_options() {
        let mut v = Vars::default();
        v.bool_var("r.shadows", true, 0, "");
        v.bool_var("r.ssao", true, 0, "");
        v.define(
            "r.view",
            Kind::Enum(vec!["off".into(), "albedo".into()]),
            "off",
            0,
            "",
        );
        v.command("open", "<widget>", false, Complete::Widgets, "");
        let (line, list) = complete(&v, &[], "r.s");
        assert_eq!(line, "r.s");
        assert_eq!(list, vec!["r.shadows", "r.ssao"]);
        assert_eq!(complete(&v, &[], "r.sh").0, "r.shadows ");
        assert_eq!(complete(&v, &[], "r.view al").0, "r.view albedo ");
        assert_eq!(
            complete(&v, &["perf", "log"], "echo x; open pe").0,
            "echo x; open perf "
        );
    }
}
