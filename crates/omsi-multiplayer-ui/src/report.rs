//! A player reported to the project: an e-mail the player reads, completes and sends themselves.

pub const CONTACT: &str = "contact@openomsi.org";
/// Windows opens no longer link than about 2000 characters.
const LONGEST: usize = 1900;

pub struct Report<'a> {
    pub name: &'a str,
    pub id: u32,
    pub reason: &'a str,
    pub session: &'a str,
    pub version: &'a str,
}

impl Report<'_> {
    /// The mail's link, with as many of the player's last lines in `chat` as fit.
    pub fn link(&self, chat: &[String]) -> String {
        let head = format!(
            "Player: {} (#{})\nReason: {}\nSession: {}\nopenOMSI {} ({})\n\nWhat happened:\n\n\n",
            self.name,
            self.id,
            if self.reason.is_empty() {
                "-"
            } else {
                self.reason
            },
            self.session,
            self.version,
            std::env::consts::OS,
        );
        let mut link = format!(
            "mailto:{CONTACT}?subject={}&body={}",
            encode(&format!("Player report: {}", self.name)),
            encode(&format!("{head}Their last chat lines, newest first:\n"))
        );
        let said = format!("{}: ", self.name);
        for line in chat.iter().rev().filter(|l| l.starts_with(&said)) {
            let line = encode(&format!("{line}\n"));
            if link.len() + line.len() > LONGEST {
                break;
            }
            link += &line;
        }
        link
    }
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
        let mut chat = vec![format!("Bob&body=x: {}", "привет ".repeat(8)); 50];
        chat.push("Anna: hello".into());
        let link = Report {
            name: "Bob&body=x",
            id: 2,
            reason: "",
            session: "here",
            version: "1",
        }
        .link(&chat);
        assert!(
            link.starts_with("mailto:contact@openomsi.org?subject=Player%20report%3A%20Bob%26")
        );
        assert!(link.len() <= LONGEST && link.contains("%D0%BF") && !link.contains("Anna"));
        assert_eq!(link.matches("&body=").count(), 1);
    }
}
