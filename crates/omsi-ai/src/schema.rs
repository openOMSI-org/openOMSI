use crate::AiError;
use serde_json::{Map, Value};

const MAX_ANSWER: usize = 16 * 1024;

fn invalid(what: impl Into<String>) -> AiError {
    AiError::Invalid(what.into())
}

/// Reads `text` as the one JSON object that `schema` describes, or says what is wrong.
pub fn parse(text: &str, schema: &Value) -> Result<Value, AiError> {
    if text.len() > MAX_ANSWER {
        return Err(AiError::TooLarge);
    }
    let value: Value =
        serde_json::from_str(unwrapped(text)).map_err(|_| invalid("it is not JSON"))?;
    check(&value, schema, "answer")?;
    Ok(value)
}

fn unwrapped(text: &str) -> &str {
    let text = text.trim();
    let Some(rest) = text
        .strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
    else {
        return text;
    };
    rest.strip_prefix("json").unwrap_or(rest).trim()
}

pub fn check(value: &Value, schema: &Value, at: &str) -> Result<(), AiError> {
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.contains(value)
    {
        return Err(invalid(format!("{at} is not one of the allowed values")));
    }
    match schema["type"].as_str() {
        Some("object") => object(value, schema, at),
        Some("array") => {
            let items = value
                .as_array()
                .ok_or_else(|| invalid(format!("{at} is not a list")))?;
            if schema["maxItems"]
                .as_u64()
                .is_some_and(|max| items.len() as u64 > max)
            {
                return Err(invalid(format!("{at} is too long")));
            }
            items
                .iter()
                .try_for_each(|i| check(i, &schema["items"], at))
        }
        Some("string") => {
            let text = value
                .as_str()
                .ok_or_else(|| invalid(format!("{at} is not a text")))?;
            match schema["maxLength"].as_u64() {
                Some(max) if text.chars().count() as u64 > max => {
                    Err(invalid(format!("{at} is too long")))
                }
                _ => Ok(()),
            }
        }
        Some(kind @ ("integer" | "number")) => number(value, schema, at, kind == "integer"),
        Some("boolean") if !value.is_boolean() => Err(invalid(format!("{at} is not yes or no"))),
        _ => Ok(()),
    }
}

fn object(value: &Value, schema: &Value, at: &str) -> Result<(), AiError> {
    let fields = value
        .as_object()
        .ok_or_else(|| invalid(format!("{at} is not an object")))?;
    let none = Map::new();
    let known = schema["properties"].as_object().unwrap_or(&none);
    for name in schema["required"].as_array().into_iter().flatten() {
        let name = name.as_str().unwrap_or_default();
        if !fields.contains_key(name) {
            return Err(invalid(format!("{name} is missing")));
        }
    }
    for (name, field) in fields {
        match known.get(name) {
            Some(rule) => check(field, rule, name)?,
            None => return Err(invalid("it has a field that was not asked for")),
        }
    }
    Ok(())
}

fn number(value: &Value, schema: &Value, at: &str, whole: bool) -> Result<(), AiError> {
    let n = value
        .as_f64()
        .filter(|n| n.is_finite() && (!whole || n.fract() == 0.0))
        .ok_or_else(|| invalid(format!("{at} is not a number of the right kind")))?;
    let low = schema["minimum"].as_f64().unwrap_or(f64::NEG_INFINITY);
    let high = schema["maximum"].as_f64().unwrap_or(f64::INFINITY);
    if (low..=high).contains(&n) {
        Ok(())
    } else {
        Err(invalid(format!("{at} is out of range")))
    }
}

/// The schema without the limits that some services reject; [`parse`] checks those itself.
pub fn without_limits(schema: &Value) -> Value {
    const LIMITS: [&str; 4] = ["maxLength", "minimum", "maximum", "maxItems"];
    match schema {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(name, rule)| !LIMITS.contains(&name.as_str()) || rule.is_object())
                .map(|(name, rule)| (name.clone(), without_limits(rule)))
                .collect(),
        ),
        Value::Array(list) => Value::Array(list.iter().map(without_limits).collect()),
        other => other.clone(),
    }
}
