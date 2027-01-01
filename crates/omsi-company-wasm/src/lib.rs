//! One call: a question in, an answer out, both as JSON. The caller has checked who asks, says
//! which day it is and keeps the company.

use anyhow::Result;
use omsi_campaign::{NewShared, Order, Shared};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
enum Question {
    Found {
        id: String,
        name: String,
        depot: String,
        player: String,
        by: String,
        today: String,
        seed: u64,
    },
    Order {
        company: Box<Shared>,
        by: String,
        today: String,
        order: Order,
    },
    View {
        company: Box<Shared>,
        by: String,
        today: String,
    },
    Save {
        company: Box<Shared>,
        by: String,
    },
    Restore {
        file: Box<Shared>,
        id: String,
        player: String,
        by: String,
        today: String,
        seed: u64,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    /// To be kept, and shown to nobody as it is.
    Company(Box<Shared>),
    /// To be shown to who asked.
    View(Box<Shared>),
    /// To be signed and given to who asked.
    File(Box<Shared>),
    /// Carried out before: nothing to save.
    Known,
    /// The last member has left.
    Closed,
    Refused(String),
}

fn reply(question: Question) -> Result<Answer> {
    Ok(match question {
        Question::Found {
            id,
            name,
            depot,
            player,
            by,
            today,
            seed,
        } => {
            let new = NewShared {
                id,
                name,
                depot,
                founder: by,
                player,
            };
            Answer::Company(Box::new(Shared::found(new, &today, seed)?))
        }
        Question::Order {
            mut company,
            by,
            today,
            order,
        } => match company.order(&by, &today, &order)? {
            false => Answer::Known,
            true if company.is_empty() => Answer::Closed,
            true => Answer::Company(company),
        },
        Question::View { company, by, today } => {
            Answer::View(Box::new(company.seen_by(&by, &today)?))
        }
        Question::Save { company, by } => Answer::File(Box::new(company.to_file(&by)?)),
        Question::Restore {
            file,
            id,
            player,
            by,
            today,
            seed,
        } => {
            let new = NewShared {
                id,
                founder: by,
                player,
                ..Default::default()
            };
            Answer::Company(Box::new(Shared::from_file(*file, new, &today, seed)?))
        }
    })
}

pub fn answer(question: &[u8]) -> Vec<u8> {
    let answer = serde_json::from_slice(question)
        .map_err(|_| anyhow::anyhow!("This order cannot be read"))
        .and_then(reply)
        .unwrap_or_else(|e| Answer::Refused(e.to_string()));
    serde_json::to_vec(&answer).unwrap_or_default()
}

/// Room for `len` bytes of a question, given back by `ask`.
#[unsafe(no_mangle)]
pub extern "C" fn room(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Answer the question written at `at`; the answer's address in the high half, its length in the
/// low one. It is given back with `done`.
///
/// # Safety
/// `at` and `len` are those of one `room`, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ask(at: *mut u8, len: usize) -> u64 {
    let question = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len)) };
    let told = answer(&question).into_boxed_slice();
    let len = told.len() as u64;
    let at = Box::into_raw(told).cast::<u8>() as usize as u64;
    at << 32 | len
}

/// # Safety
/// `at` and `len` are those of one answer of `ask`, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn done(at: *mut u8, len: usize) {
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len)) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(order: &str) -> String {
        let company = r#"{"members":[{"id":"ann","role":"director"}]}"#;
        let q = format!(
            r#"{{"ask":"order","company":{company},"by":"ann","today":"2026-12-31","order":{order}}}"#
        );
        String::from_utf8(answer(q.as_bytes())).unwrap()
    }

    #[test]
    fn an_order_is_answered_or_refused_in_words() {
        assert!(told(r#"{"id":"1","act":{"do":"open","open":true}}"#).contains(r#""open":true"#));
        assert!(told(r#"{"id":"1","act":{"do":"fly"}}"#).starts_with(r#"{"refused":"#));
        assert_eq!(
            told(r#"{"id":"2","act":{"do":"borrow","amount":999999}}"#),
            r#"{"refused":"The bank does not lend that much"}"#
        );
        assert_eq!(told(r#"{"id":"3","act":{"do":"leave"}}"#), r#""closed""#);
    }
}
