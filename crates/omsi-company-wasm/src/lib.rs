//! One call: a company and an order in, the company after it out, both as JSON. The caller has
//! checked who sends the order.

use omsi_campaign::{Order, Shared};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Asked {
    company: Shared,
    by: String,
    today: String,
    order: Order,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Company(Box<Shared>),
    /// Carried out before: nothing to save.
    Known,
    Refused(String),
}

pub fn answer(asked: &[u8]) -> Vec<u8> {
    let answer = match serde_json::from_slice::<Asked>(asked) {
        Err(e) => Answer::Refused(format!("This order cannot be read: {e}")),
        Ok(mut a) => match a.company.order(&a.by, &a.today, &a.order) {
            Ok(true) => Answer::Company(Box::new(a.company)),
            Ok(false) => Answer::Known,
            Err(e) => Answer::Refused(e.to_string()),
        },
    };
    serde_json::to_vec(&answer).unwrap_or_default()
}

/// Room for `len` bytes of a question, given back by `order`.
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
pub unsafe extern "C" fn order(at: *mut u8, len: usize) -> u64 {
    let asked = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len)) };
    let told = answer(&asked).into_boxed_slice();
    let len = told.len() as u64;
    let at = Box::into_raw(told).cast::<u8>() as usize as u64;
    at << 32 | len
}

/// # Safety
/// `at` and `len` are those of one answer of `order`, used once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn done(at: *mut u8, len: usize) {
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(at, len)) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(order: &str) -> String {
        let company = r#"{"members":[{"id":"ann","role":"director"}]}"#;
        let asked =
            format!(r#"{{"company":{company},"by":"ann","today":"2026-12-31","order":{order}}}"#);
        String::from_utf8(answer(asked.as_bytes())).unwrap()
    }

    #[test]
    fn an_order_is_answered_or_refused_in_words() {
        assert!(ask(r#"{"id":"1","act":{"do":"open","open":true}}"#).contains(r#""open":true"#));
        assert!(ask(r#"{"id":"1","act":{"do":"fly"}}"#).starts_with(r#"{"refused":"#));
        assert_eq!(
            ask(r#"{"id":"2","act":{"do":"borrow","amount":999999}}"#),
            r#"{"refused":"The bank does not lend that much"}"#
        );
    }
}
