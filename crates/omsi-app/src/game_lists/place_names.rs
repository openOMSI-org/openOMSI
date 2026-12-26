//! What the bus list and the preview say about a bus besides its name.

use omsi_launcher_model::bus_list::{file_key, folder};

/// The folder, not the file's path, when the bus has no description.
pub(crate) fn about(description: &str, bus: &str) -> String {
    let line = description
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    if !line.is_empty() {
        let mut s: String = line.chars().take(140).collect();
        if line.chars().count() > 140 {
            s.push_str("...");
        }
        return s;
    }
    folder(bus)
}

/// For each (label, bus file) whose label another has too, the file's stem, or the folder
/// when the stems match too: only the picture would tell them apart.
pub(crate) fn tell_apart(buses: &[(&str, &str)]) -> Vec<String> {
    let stem = |file: &str| {
        let key = file_key(file);
        let name = key.rsplit('/').next().unwrap_or_default();
        name.rsplit_once('.').map_or(name, |x| x.0).to_string()
    };
    buses
        .iter()
        .map(|(label, file)| {
            let same = |b: &&(&str, &str)| b.0.to_lowercase() == label.to_lowercase();
            let twins: Vec<_> = buses.iter().filter(same).collect();
            if twins.len() < 2 {
                String::new()
            } else if twins.iter().filter(|t| stem(t.1) == stem(file)).count() == 1 {
                let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
                super::bus_label(name.rsplit_once('.').map_or(name, |x| x.0))
            } else {
                folder(file)
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "place_names_tests.rs"]
mod tests;
