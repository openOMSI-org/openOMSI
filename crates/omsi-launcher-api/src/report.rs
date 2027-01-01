//! A name in a shared company reported to the project: an e-mail the player reads and sends.

use super::{Answer, arg};
use serde_json::{Value, json};

const CONTACT: &str = "contact@openomsi.org";

pub(crate) fn dispatch(cmd: &str, args: &Value) -> Option<Answer> {
    (cmd == "report_name").then(|| {
        omsi_platform::updater::open_url(&link(args)?);
        Ok(json!(true))
    })
}

fn link(args: &Value) -> Result<String, String> {
    let text = |key| arg::<String>(args, key);
    let member = text("member").unwrap_or_default();
    let body = format!(
        "Name: {}\nCompany: {}\nMember: {}\n\nWhat is wrong with it:\n",
        text("name")?,
        text("company")?,
        if member.is_empty() { "-" } else { &member },
    );
    let mail = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("subject", "Company report")
        .append_pair("body", &body)
        .finish();
    // (mail programs show the plus signs of a web form)
    Ok(format!("mailto:{CONTACT}?{}", mail.replace('+', "%20")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_add_to_the_mail() {
        let args = json!({ "name": "A&B + co?\ncc=x@y.z", "company": "ab12" });
        assert_eq!(
            link(&args).unwrap(),
            "mailto:contact@openomsi.org?subject=Company%20report&body=Name%3A%20A%26B%20%2B%20co%3F%0Acc%3Dx%40y.z%0ACompany%3A%20ab12%0AMember%3A%20-%0A%0AWhat%20is%20wrong%20with%20it%3A%0A"
        );
        assert!(link(&json!({ "name": "A" })).is_err());
    }
}
