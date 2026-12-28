//! Desktop-only dictionary access. No URL or output path comes from the webview.
use std::io::Read;
use std::time::Duration;

const LIMIT: usize = 2 * 1024 * 1024;

fn bundled(lang: &str) -> Result<&'static str, String> {
    match lang {
        "en" => Ok(include_str!(
            "../../setvar-dictionaries/setvar-dictionary.en.json"
        )),
        "zh" => Ok(include_str!(
            "../../setvar-dictionaries/setvar-dictionary.zh.json"
        )),
        "de" => Ok(include_str!(
            "../../setvar-dictionaries/setvar-dictionary.de.json"
        )),
        _ => Err("language".into()),
    }
}

fn download(source: &str, lang: &str) -> Result<String, String> {
    let built_in = bundled(lang)?;
    let path = match source {
        "bundled" => return Ok(built_in.to_owned()),
        "openOMSI" => "openOMSI-org/openOMSI/main/launcher/setvar-dictionaries",
        "community" => "aolie454-png/Setvar-Dictionaries/main/dist",
        _ => return Err("source".into()),
    };
    let url = format!("https://raw.githubusercontent.com/{path}/setvar-dictionary.{lang}.json");
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(18))
        .redirects(0)
        .build()
        .get(&url)
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404, _) => "missing",
            _ => "network",
        })?;
    if response.status() != 200 {
        return Err("network".into());
    }
    let mut text = String::new();
    response
        .into_reader()
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "read")?;
    if text.len() > LIMIT {
        return Err("size".into());
    }
    Ok(text)
}

#[tauri::command]
pub async fn setvar_dictionary(source: String, lang: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || download(&source, &lang))
        .await
        .map_err(|_| "read")?
}

#[tauri::command]
pub fn export_dictionary(lang: String, text: String) -> Result<bool, String> {
    bundled(&lang)?;
    if text.len() > LIMIT
        || !matches!(
            serde_json::from_str(&text),
            Ok(serde_json::Value::Object(_))
        )
    {
        return Err("format".into());
    }
    let Some(path) = rfd::FileDialog::new()
        .add_filter("JSON", &["json"])
        .set_file_name(format!("setvar-dictionary.{lang}.json"))
        .save_file()
    else {
        return Ok(false);
    };
    std::fs::write(path, text).map_err(|_| "write")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_sources_are_fixed() {
        for lang in ["en", "zh", "de"] {
            let text = download("bundled", lang).unwrap();
            assert!(text.len() < LIMIT);
            assert!(
                serde_json::from_str::<serde_json::Value>(&text).unwrap()["global"].is_object()
            );
        }
        assert!(download("openOMSI", "../other").is_err());
        assert!(download("https://example.com", "en").is_err());
    }
}
