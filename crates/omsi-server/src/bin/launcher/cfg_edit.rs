//! Reading and changing a few keys of `server.cfg` in place: every other line, comment and
//! key stays as it was, and a key that is missing is added at the end.

/// The keys the launcher shows and changes (all others are left to the file).
pub const KEYS: &[&str] = &[
    "name",
    "motd",
    "map",
    "max_players",
    "port",
    "web_port",
    "tunnel",
    "traffic",
    "timetable",
    "passengers",
    "admin_password",
];

/// The value of `key` in `text` (`key = value`; `#` starts a comment line).
pub fn get(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (k, v) = split(line)?;
        k.eq_ignore_ascii_case(key).then(|| v.to_string())
    })
}

/// `text` with `key` set to `value`: the key's line replaced where it is, else added.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let value = clean(value);
    let mut done = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|line| match split(line) {
            Some((k, _)) if !done && k.eq_ignore_ascii_case(key) => {
                done = true;
                format!("{key} = {value}")
            }
            _ => line.to_string(),
        })
        .collect();
    if !done {
        out.push(format!("{key} = {value}"));
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

fn split(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    Some((k.trim(), v.trim()))
}

/// One line, no control characters: a value can never add a key of its own.
fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_changed_where_it_stands_and_comments_stay() {
        let text = "# my server\nname = Old\nmap = maps/A/global.cfg\n";
        let out = set(text, "name", "New name");
        assert_eq!(
            out,
            "# my server\nname = New name\nmap = maps/A/global.cfg\n"
        );
        assert_eq!(get(&out, "name").as_deref(), Some("New name"));
    }

    #[test]
    fn a_missing_key_is_added_and_a_comment_is_not_a_key() {
        let text = "# name = in a comment\n";
        assert_eq!(get(text, "name"), None);
        let out = set(text, "name", "X");
        assert_eq!(out, "# name = in a comment\nname = X\n");
    }

    #[test]
    fn a_value_cannot_bring_a_second_line() {
        let out = set("", "motd", "hi\nadmin_password = pwned");
        assert_eq!(out.lines().count(), 1);
        assert_eq!(get(&out, "admin_password"), None);
    }
}
