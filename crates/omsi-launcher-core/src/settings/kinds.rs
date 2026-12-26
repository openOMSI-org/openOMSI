//! The kinds of settings `table.rs` is written with: how each is read from the file and written
//! back from the launcher's page.

use super::words::on;
use serde_json::{Value, json};

pub(super) struct Setting {
    pub(super) key: &'static str,
    kind: Kind,
    page: PageDefault,
}

enum Kind {
    Switch(bool),
    Number {
        default: f64,
        min: f64,
        max: f64,
        loose: bool,
    },
    Level {
        default: f64,
        min: f64,
        max: f64,
    },
    Whole {
        default: i64,
        min: i64,
        max: i64,
        read: fn(&str) -> i64,
    },
    OneOf(&'static str, &'static [&'static str]),
    Word(&'static str, fn(&str) -> &'static str),
    Text(&'static str),
    Own {
        default: fn() -> Value,
        read: fn(&str) -> Value,
        write: fn(&Value) -> String,
    },
}

/// What the page is given for a setting the file does not name.
enum PageDefault {
    Same,
    /// The default as a whole number, though a file's value is read as a fraction.
    Whole,
    /// Nothing: the page has its own.
    Unset,
}

const fn setting(key: &'static str, kind: Kind) -> Setting {
    let page = PageDefault::Same;
    Setting { key, kind, page }
}

/// On (`1`, `true`, `on`, `yes`) or off (anything else).
pub(super) const fn switch(key: &'static str, default: bool) -> Setting {
    setting(key, Kind::Switch(default))
}

/// A number held to `min..=max`; what is no finite number is the default.
pub(super) const fn number(key: &'static str, default: f64, min: f64, max: f64) -> Setting {
    let loose = false;
    setting(
        key,
        Kind::Number {
            default,
            min,
            max,
            loose,
        },
    )
}

/// As `number`, but `inf` is the end of the range.
pub(super) const fn loose_number(key: &'static str, default: f64, min: f64, max: f64) -> Setting {
    let loose = true;
    setting(
        key,
        Kind::Number {
            default,
            min,
            max,
            loose,
        },
    )
}

/// A number read as it is (0 when it is none) and held to `min..=max` only when written.
pub(super) const fn level(key: &'static str, default: f64, min: f64, max: f64) -> Setting {
    setting(key, Kind::Level { default, min, max })
}

/// A whole number, held to `min..=max` when written.
pub(super) const fn whole(
    key: &'static str,
    default: i64,
    min: i64,
    max: i64,
    read: fn(&str) -> i64,
) -> Setting {
    setting(
        key,
        Kind::Whole {
            default,
            min,
            max,
            read,
        },
    )
}

/// One of `others`, else the default.
pub(super) const fn one_of(
    key: &'static str,
    default: &'static str,
    others: &'static [&'static str],
) -> Setting {
    setting(key, Kind::OneOf(default, others))
}

/// A word with several spellings; an unknown one is what `meaning` says, not always the default.
pub(super) const fn word(
    key: &'static str,
    default: &'static str,
    meaning: fn(&str) -> &'static str,
) -> Setting {
    setting(key, Kind::Word(default, meaning))
}

/// A text kept as it is.
pub(super) const fn text(key: &'static str, default: &'static str) -> Setting {
    setting(key, Kind::Text(default))
}

/// A setting with rules of its own; `write` gets all of the page's values.
pub(super) const fn own(
    key: &'static str,
    default: fn() -> Value,
    read: fn(&str) -> Value,
    write: fn(&Value) -> String,
) -> Setting {
    setting(
        key,
        Kind::Own {
            default,
            read,
            write,
        },
    )
}

impl Setting {
    pub(super) const fn unset(mut self) -> Setting {
        self.page = PageDefault::Unset;
        self
    }

    pub(super) const fn whole_default(mut self) -> Setting {
        self.page = PageDefault::Whole;
        self
    }

    pub(super) fn default(&self) -> Option<Value> {
        let value = match self.kind {
            Kind::Switch(default) => json!(default),
            Kind::Number { default, .. } | Kind::Level { default, .. } => json!(default),
            Kind::Whole { default, .. } => json!(default),
            Kind::OneOf(default, _) | Kind::Word(default, _) | Kind::Text(default) => {
                json!(default)
            }
            Kind::Own { default, .. } => default(),
        };
        match self.page {
            PageDefault::Same => Some(value),
            PageDefault::Whole => value.as_f64().map(|x| json!(x as i64)),
            PageDefault::Unset => None,
        }
    }

    /// The value of a line of the file, `x` without the spaces around it.
    pub(super) fn read(&self, x: &str) -> Value {
        match self.kind {
            Kind::Switch(_) => json!(on(x)),
            Kind::Number {
                default,
                min,
                max,
                loose,
            } => {
                let x = if loose { x.parse().ok() } else { finite(x) };
                json!(x.unwrap_or(default).clamp(min, max))
            }
            Kind::Level { .. } => json!(x.parse().unwrap_or(0.0)),
            Kind::Whole { read, .. } => json!(read(x)),
            Kind::OneOf(default, others) => {
                let known = others.iter().find(|o| o.eq_ignore_ascii_case(x));
                json!(known.unwrap_or(&default))
            }
            Kind::Word(_, meaning) => json!(meaning(x)),
            Kind::Text(_) => json!(x),
            Kind::Own { read, .. } => read(x),
        }
    }

    /// The value the file gets for the page's values.
    pub(super) fn write(&self, page: &Value) -> String {
        let key = self.key;
        match self.kind {
            Kind::Switch(default) => onoff(page_on(page, key, default)),
            Kind::Number {
                default, min, max, ..
            }
            | Kind::Level { default, min, max } => {
                let x = page_number(page, key, default);
                x.clamp(min, max).to_string()
            }
            Kind::Whole {
                default, min, max, ..
            } => {
                let x = page_whole(page, key, default);
                x.clamp(min, max).to_string()
            }
            Kind::OneOf(default, others) => {
                let x = page_text(page, key, default);
                others
                    .iter()
                    .find(|o| **o == x)
                    .unwrap_or(&default)
                    .to_string()
            }
            Kind::Word(default, meaning) => meaning(page_text(page, key, default)).into(),
            Kind::Text(default) => page_text(page, key, default).into(),
            Kind::Own { write, .. } => write(page),
        }
    }
}

pub(super) fn onoff(on: bool) -> String {
    u8::from(on).to_string()
}

pub(super) fn finite(x: &str) -> Option<f64> {
    x.parse().ok().filter(|x: &f64| x.is_finite())
}

pub(super) fn page_on(page: &Value, key: &str, default: bool) -> bool {
    page.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub(super) fn page_number(page: &Value, key: &str, default: f64) -> f64 {
    page.get(key).and_then(Value::as_f64).unwrap_or(default)
}

pub(super) fn page_text<'a>(page: &'a Value, key: &str, default: &'a str) -> &'a str {
    page.get(key).and_then(Value::as_str).unwrap_or(default)
}

/// A whole number, also as the string a select gives.
pub(super) fn page_whole(page: &Value, key: &str, default: i64) -> i64 {
    let whole = |x: &Value| {
        x.as_i64().or_else(|| {
            x.as_f64()
                .or_else(|| x.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
                .map(|f| f as i64)
        })
    };
    page.get(key).and_then(whole).unwrap_or(default)
}
