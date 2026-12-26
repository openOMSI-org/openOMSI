//! Reading and changing a few keys of `server.cfg` in place: every other line, comment and
//! key stays as it was, and a key that is missing is added at the end.

/// The value of `key` in `text` (`key = value`; `#` starts a comment line). A key that stands
/// twice has its last value, as the server reads it.
pub fn get(text: &str, key: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let (k, v) = split(line)?;
        k.eq_ignore_ascii_case(key).then(|| v.to_string())
    })
}

/// `text` with `key` set to `value`: the key's line replaced where it is, else added.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let line = format!("{key} = {}", clean(value));
    let mut out: Vec<String> = text.lines().map(str::to_string).collect();
    match out
        .iter()
        .rposition(|l| split(l).is_some_and(|(k, _)| k.eq_ignore_ascii_case(key)))
    {
        Some(at) => out[at] = line,
        None => out.push(line),
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// What `path` says, or `new` where there is no such file. Any other error is told: taken for
/// a missing file, the next `write` would replace all the owner had set.
pub fn read_or(path: &std::path::Path, new: &str) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(new.to_string()),
        read => read.map_err(|e| format!("{} cannot be read: {e}", path.display())),
    }
}

/// `text` written to `path` whole or not at all: a server that reads it never sees half.
pub fn write(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    omsi_cfg::write_whole(path, text.as_bytes())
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
    fn only_a_missing_file_counts_as_a_new_one() {
        let dir = std::env::temp_dir().join(format!("omsi-read-or-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.cfg");
        assert_eq!(read_or(&file, "new\n").as_deref(), Ok("new\n"));
        std::fs::write(&file, b"name = Stra\xdfe\n").unwrap();
        assert!(read_or(&file, "new\n").is_err());
        write(&file, "name = A\n").unwrap();
        assert_eq!(read_or(&file, "new\n").as_deref(), Ok("name = A\n"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_key_that_stands_twice_is_read_and_changed_where_the_server_reads_it() {
        let text = "port = 1\nport = 2\n";
        assert_eq!(get(text, "port").as_deref(), Some("2"));
        assert_eq!(set(text, "port", "3"), "port = 1\nport = 3\n");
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
