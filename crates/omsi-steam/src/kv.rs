//! Valve's KeyValues: the text form (an app's PICS data) and the binary one (a package's).

use anyhow::{Result, anyhow, bail};

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Str(String),
    Int(i64),
    Float(f32),
    Map(Vec<(String, Node)>),
}

impl Node {
    /// A child by name, ignoring case as Valve does.
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Map(m) => m
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    /// A child down a path (`depots/252531/manifests`).
    pub fn path(&self, path: &str) -> Option<&Node> {
        path.split('/').try_fold(self, |n, k| n.get(k))
    }

    pub fn children(&self) -> &[(String, Node)] {
        match self {
            Node::Map(m) => m,
            _ => &[],
        }
    }

    pub fn as_str(&self) -> Option<String> {
        match self {
            Node::Str(s) => Some(s.clone()),
            Node::Int(i) => Some(i.to_string()),
            Node::Float(f) => Some(f.to_string()),
            Node::Map(_) => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Node::Str(s) => s.trim().parse().ok(),
            Node::Int(i) => u64::try_from(*i).ok(),
            _ => None,
        }
    }

    pub fn str_at(&self, path: &str) -> Option<String> {
        self.path(path).and_then(Node::as_str)
    }

    pub fn u64_at(&self, path: &str) -> Option<u64> {
        self.path(path).and_then(Node::as_u64)
    }
}

/// Parses text KeyValues into its root map (`"appinfo" { ... }` gives a map holding
/// `appinfo`). Platform conditions (`[$WIN32]`) and comments are skipped.
pub fn parse_text(src: &str) -> Result<Node> {
    let mut t = Tokens {
        s: src.as_bytes(),
        pos: 0,
    };
    let mut stack: Vec<(String, Vec<(String, Node)>)> = vec![(String::new(), Vec::new())];
    loop {
        let Some(tok) = t.next()? else { break };
        match tok {
            Tok::Close => {
                if stack.len() == 1 {
                    bail!("KeyValues: unmatched '}}'");
                }
                let (name, items) = stack.pop().unwrap();
                stack.last_mut().unwrap().1.push((name, Node::Map(items)));
            }
            Tok::Open => bail!("KeyValues: '{{' without a name"),
            Tok::Str(key) => match t.next()? {
                Some(Tok::Str(v)) => stack.last_mut().unwrap().1.push((key, Node::Str(v))),
                Some(Tok::Open) => stack.push((key, Vec::new())),
                _ => bail!("KeyValues: '{key}' has no value"),
            },
        }
    }
    if stack.len() != 1 {
        bail!("KeyValues: missing '}}'");
    }
    Ok(Node::Map(stack.pop().unwrap().1))
}

enum Tok {
    Str(String),
    Open,
    Close,
}

struct Tokens<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Tokens<'_> {
    fn next(&mut self) -> Result<Option<Tok>> {
        loop {
            while self.pos < self.s.len()
                && (self.s[self.pos].is_ascii_whitespace() || self.s[self.pos] == 0)
            {
                self.pos += 1;
            }
            let Some(&c) = self.s.get(self.pos) else {
                return Ok(None);
            };
            match c {
                b'{' => {
                    self.pos += 1;
                    return Ok(Some(Tok::Open));
                }
                b'}' => {
                    self.pos += 1;
                    return Ok(Some(Tok::Close));
                }
                b'/' if self.s.get(self.pos + 1) == Some(&b'/') => {
                    while self.pos < self.s.len() && self.s[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                b'[' => {
                    while self.pos < self.s.len() && self.s[self.pos] != b']' {
                        self.pos += 1;
                    }
                    self.pos += 1;
                }
                b'"' => {
                    self.pos += 1;
                    let mut out = Vec::new();
                    loop {
                        let Some(&c) = self.s.get(self.pos) else {
                            bail!("KeyValues: unterminated string")
                        };
                        self.pos += 1;
                        match c {
                            b'"' => break,
                            b'\\' => {
                                let e = *self
                                    .s
                                    .get(self.pos)
                                    .ok_or_else(|| anyhow!("KeyValues: unterminated string"))?;
                                self.pos += 1;
                                out.push(match e {
                                    b'n' => b'\n',
                                    b't' => b'\t',
                                    other => other,
                                });
                            }
                            c => out.push(c),
                        }
                    }
                    return Ok(Some(Tok::Str(String::from_utf8_lossy(&out).into_owned())));
                }
                _ => {
                    let start = self.pos;
                    while self.pos < self.s.len()
                        && !self.s[self.pos].is_ascii_whitespace()
                        && !matches!(self.s[self.pos], b'{' | b'}' | b'"')
                    {
                        self.pos += 1;
                    }
                    return Ok(Some(Tok::Str(
                        String::from_utf8_lossy(&self.s[start..self.pos]).into_owned(),
                    )));
                }
            }
        }
    }
}

/// Parses binary KeyValues into its root map.
pub fn parse_binary(data: &[u8]) -> Result<Node> {
    let mut pos = 0;
    Ok(Node::Map(read_map(data, &mut pos, 0)?))
}

fn cstr(data: &[u8], pos: &mut usize) -> Result<String> {
    let rest = data
        .get(*pos..)
        .ok_or_else(|| anyhow!("binary KeyValues cut short"))?;
    let n = rest
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| anyhow!("binary KeyValues: unterminated string"))?;
    *pos += n + 1;
    Ok(String::from_utf8_lossy(&rest[..n]).into_owned())
}

fn take<const N: usize>(data: &[u8], pos: &mut usize) -> Result<[u8; N]> {
    let b = data
        .get(*pos..*pos + N)
        .ok_or_else(|| anyhow!("binary KeyValues cut short"))?;
    *pos += N;
    Ok(b.try_into().unwrap())
}

fn read_map(data: &[u8], pos: &mut usize, depth: usize) -> Result<Vec<(String, Node)>> {
    if depth > 64 {
        bail!("binary KeyValues nested too deep");
    }
    let mut items = Vec::new();
    while let Some(&ty) = data.get(*pos) {
        *pos += 1;
        if ty == 8 || ty == 11 {
            return Ok(items);
        }
        let name = cstr(data, pos)?;
        let v = match ty {
            0 => Node::Map(read_map(data, pos, depth + 1)?),
            1 => Node::Str(cstr(data, pos)?),
            2 | 4 | 6 => Node::Int(i32::from_le_bytes(take(data, pos)?) as i64),
            3 => Node::Float(f32::from_le_bytes(take(data, pos)?)),
            5 => {
                let mut units = Vec::new();
                loop {
                    let u = u16::from_le_bytes(take(data, pos)?);
                    if u == 0 {
                        break;
                    }
                    units.push(u);
                }
                Node::Str(String::from_utf16_lossy(&units))
            }
            7 => Node::Str(u64::from_le_bytes(take(data, pos)?).to_string()),
            10 => Node::Int(i64::from_le_bytes(take(data, pos)?)),
            t => bail!("binary KeyValues: unknown type {t}"),
        };
        items.push((name, v));
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text() {
        let src = "\"appinfo\"\n{\n\t\"appid\"\t\t\"252530\"\n\t\"depots\" // the content\n\t{\n\t\t\"252531\" { \"manifests\" { \"public\" { \"gid\" \"123\" } } }\n\t\t\"x\" \"a \\\"b\\\"\" [$WIN32]\n\t}\n}\n\0";
        let root = parse_text(src).unwrap();
        let app = root.get("AppInfo").unwrap();
        assert_eq!(app.u64_at("appid"), Some(252530));
        assert_eq!(app.u64_at("depots/252531/manifests/public/gid"), Some(123));
        assert_eq!(app.str_at("depots/x").unwrap(), "a \"b\"");
    }

    #[test]
    fn binary() {
        let mut d = vec![0u8];
        d.extend_from_slice(b"17906\0");
        d.push(0);
        d.extend_from_slice(b"appids\0");
        d.push(2);
        d.extend_from_slice(b"0\0");
        d.extend_from_slice(&252530i32.to_le_bytes());
        d.push(8);
        d.push(1);
        d.extend_from_slice(b"name\0OMSI\0");
        d.push(8);
        d.push(8);
        let root = parse_binary(&d).unwrap();
        assert_eq!(root.u64_at("17906/appids/0"), Some(252530));
        assert_eq!(root.str_at("17906/name").unwrap(), "OMSI");
    }
}
