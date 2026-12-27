use super::*;

/// The launcher's own list of each case (`launcher/tests/bus-list.test.mjs` runs them too).
#[test]
fn makes_models_and_versions_are_the_launchers() {
    let text = include_str!("../../../launcher/tests/fixtures/bus-list.json");
    let cases: serde_json::Value = serde_json::from_str(text).unwrap();
    for case in cases["cases"].as_array().unwrap() {
        let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
        let buses: Vec<Bus> = case["buses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| Bus {
                name: format!("{} {}", text(&b[0]), text(&b[1])).trim().into(),
                maker: text(&b[0]),
                ty: text(&b[1]),
                file: text(&b[2]),
            })
            .collect();
        let stars: Vec<String> = case["starred"]
            .as_array()
            .unwrap()
            .iter()
            .map(text)
            .collect();
        let list: Vec<serde_json::Value> = makes(&buses, &stars)
            .iter()
            .map(|m| {
                let mut row = vec![serde_json::json!(m.name), serde_json::json!(m.count())];
                row.extend(m.families.iter().map(|f| {
                    let mut family = vec![serde_json::json!(f.name)];
                    family.extend(f.versions.iter().map(|v| serde_json::json!([v.0, v.1])));
                    serde_json::json!(family)
                }));
                serde_json::json!(row)
            })
            .collect();
        assert_eq!(serde_json::json!(list), case["list"], "{}", case["name"]);
    }
}
