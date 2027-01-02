/// Text from a map, a bus or a player made fit to stand inside a prompt: one short line,
/// without the signs that could end the data and begin an instruction.
pub fn quoted(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.chars() {
        let c = match c {
            '"' | '`' | '\\' | '<' | '>' | '{' | '}' | '[' | ']' | '|' => ' ',
            c if c.is_control() || is_hidden(c) => ' ',
            c => c,
        };
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
        if out.chars().count() >= max {
            break;
        }
    }
    out
}

fn is_hidden(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// A spoken line of a model made fit for the screen, or nothing when it is no such line.
pub fn spoken(text: &str, max: usize) -> Option<String> {
    let line = quoted(text, usize::MAX);
    let line = line.trim_matches(|c: char| matches!(c, '*' | '_' | '#' | '~' | ' '));
    let links = ["http:", "https:", "www."];
    let lower = line.to_lowercase();
    if line.chars().filter(|c| c.is_alphabetic()).count() < 2
        || links.iter().any(|l| lower.contains(l))
    {
        return None;
    }
    if line.chars().count() <= max {
        return Some(line.to_string());
    }
    let cut: String = line.chars().take(max).collect();
    let end = cut
        .rfind(['.', '!', '?', '…'])
        .map(|i| i + cut[i..].chars().next().map_or(1, char::len_utf8));
    match end {
        Some(end) if end > max / 3 => Some(cut[..end].to_string()),
        _ => Some(format!("{}…", cut.rsplit_once(' ').map_or(&*cut, |c| c.0))),
    }
}
