//! The build and the manual updater produce the same single-file import format.
use serde_json::{Map, Value};
use std::collections::HashSet;

pub const LIMIT: usize = 2 * 1024 * 1024;

pub fn assemble(mut read: impl FnMut(&str) -> Result<String, String>) -> Result<String, String> {
    let mut remaining = LIMIT;
    let mut load = |path: &str| -> Result<Value, String> {
        let text = read(path)?;
        remaining = remaining.checked_sub(text.len()).ok_or("size")?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "format".into())
    };
    let mut pack = load("global.json")?;
    let root = pack.as_object_mut().ok_or("format")?;
    let folders = root.remove("vehicleFolders").ok_or("format")?;
    let folders = folders.as_array().ok_or("format")?;
    if folders.len() > 128
        || !root.get("global").is_some_and(Value::is_object)
        || root.contains_key("vehicles")
    {
        return Err("format".into());
    }
    let mut vehicles = Map::new();
    let mut seen = HashSet::new();
    for folder in folders {
        let folder = folder.as_str().ok_or("format")?;
        if folder.is_empty()
            || folder == "."
            || folder == ".."
            || folder.trim() != folder
            || folder.contains(['/', '\\', ':', '?', '#', '%'])
            || folder.chars().any(char::is_control)
        {
            return Err("format".into());
        }
        let file = load(&format!("vehicles/{folder}.json"))?;
        let scopes = file
            .get("vehicles")
            .and_then(Value::as_object)
            .ok_or("format")?;
        if scopes.is_empty() || file.get("global").is_some() {
            return Err("format".into());
        }
        let family = folder.to_lowercase();
        for (scope, entries) in scopes {
            let key = scope.replace('\\', "/").to_lowercase();
            let exact = key
                .strip_prefix(&format!("vehicles/{family}/"))
                .is_some_and(|bus| !bus.contains('/') && bus.len() > 4 && bus.ends_with(".bus"));
            if (key != family && !exact) || !entries.is_object() || !seen.insert(key) {
                return Err("format".into());
            }
            vehicles.insert(scope.clone(), entries.clone());
        }
    }
    root.insert("vehicles".into(), Value::Object(vehicles));
    let text = serde_json::to_string_pretty(&pack).map_err(|_| "format")?;
    if text.len() > LIMIT {
        return Err("size".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(scopes: Value) -> Result<String, String> {
        assemble(|path| match path {
            "global.json" => Ok(r#"{"global":{},"vehicleFolders":["MAN"]}"#.into()),
            "vehicles/MAN.json" => Ok(serde_json::json!({"vehicles":scopes}).to_string()),
            _ => unreachable!(),
        })
    }

    #[test]
    fn keeps_family_and_exact_bus_scopes() {
        let text =
            example(serde_json::json!({"MAN":{}, "Vehicles/MAN/A20.bus":{"ac":{"label":"Roof"}}}))
                .unwrap();
        let pack: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            pack["vehicles"]["Vehicles/MAN/A20.bus"]["ac"]["label"],
            "Roof"
        );
        assert!(pack["vehicles"]["MAN"].is_object());
        assert!(pack.get("vehicleFolders").is_none());
    }

    #[test]
    fn rejects_invalid_paths_duplicates_and_incomplete_updates() {
        for scopes in [
            r#"{"Other":{}}"#,
            r#"{"Vehicles/Other/A.bus":{}}"#,
            r#"{"MAN":{},"man":{}}"#,
        ] {
            assert!(example(serde_json::from_str(scopes).unwrap()).is_err());
        }
        let bad = assemble(|path| {
            assert_eq!(path, "global.json");
            Ok(r#"{"global":{},"vehicleFolders":["../Other"]}"#.into())
        });
        assert!(bad.is_err());
        let partial = assemble(|path| {
            if path == "global.json" {
                Ok(r#"{"global":{},"vehicleFolders":["MAN"]}"#.into())
            } else {
                Err("missing".into())
            }
        });
        assert_eq!(partial.unwrap_err(), "missing");
    }
}
