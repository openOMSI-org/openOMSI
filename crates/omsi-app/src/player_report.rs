//! A player reported to the project: an e-mail the player reads, completes and sends themselves.

use crate::App;
use crate::game_panels::online_rules::CONTACT;
use omsi_admin::Player;

/// Windows opens no longer link than about 2000 characters.
const LONGEST: usize = 1900;

pub(crate) fn open(app: &App, p: &Player, reason: &str) {
    let session = match app.args.lan_join.as_deref() {
        _ if app.settings.streamer_mode => "(streamer mode)",
        Some(target) => target,
        None => "hosted by the sender",
    };
    let head = format!(
        "Player: {} (#{})\nReason: {}\nSession: {session}\nopenOMSI {} ({})\n\nWhat happened:\n\n\n",
        p.name,
        p.id,
        if reason.is_empty() { "-" } else { reason },
        omsi_platform::updater::current_version(),
        std::env::consts::OS,
    );
    let said = format!("{}: ", p.name);
    let lines = &app.net.remotes.chat.lines;
    let theirs = lines.iter().rev().filter(|l| l.starts_with(&said));
    omsi_platform::updater::open_url(&link(&p.name, &head, theirs.map(String::as_str)));
}

/// The mail's link, with as many of the last chat lines (newest first) as fit.
fn link<'a>(name: &str, head: &str, newest: impl Iterator<Item = &'a str>) -> String {
    let mut link = format!(
        "mailto:{CONTACT}?subject={}&body={}",
        encode(&format!("Player report: {name}")),
        encode(&format!("{head}Their last chat lines, newest first:\n"))
    );
    for line in newest.map(|l| encode(&format!("{l}\n"))) {
        if link.len() + line.len() > LONGEST {
            break;
        }
        link += &line;
    }
    link
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'\n' => out += "%0D%0A",
            b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ if b.is_ascii_alphanumeric() => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_is_encoded_and_never_too_long() {
        assert_eq!(encode("é & b\n"), "%C3%A9%20%26%20b%0D%0A");
        let line = "Bob: привет ".repeat(8);
        let l = link(
            "Bob&body=x",
            "Reason: -\n",
            vec![line.as_str(); 50].into_iter(),
        );
        assert!(l.starts_with("mailto:contact@openomsi.org?subject=Player%20report%3A%20Bob%26"));
        assert!(l.len() <= LONGEST && l.contains("%D0%BF"));
        assert_eq!(l.matches("&body=").count(), 1);
    }
}
