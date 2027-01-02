//! Content files that another machine names.

/// `name` as a relative path with `/`. A whole path of that machine is read from its `folder`
/// (`maps`, `Vehicles`) on; None when it still leads out of the content folder.
pub fn name_from_elsewhere(name: &str, folder: &str) -> Option<String> {
    let name = name.trim().replace('\\', "/");
    let plain = |parts: &[&str]| {
        parts.iter().all(|p| {
            let up = *p != "." && !p.is_empty() && p.trim_matches(['.', ' ']).is_empty();
            !up && !p.contains(':') && !p.chars().any(char::is_control)
        })
    };
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > 1 && !parts[0].is_empty() && plain(&parts) {
        return Some(name);
    }
    let with_after = |after: usize| {
        let last = parts.len().checked_sub(after)?;
        parts[..last]
            .iter()
            .rposition(|p| p.eq_ignore_ascii_case(folder))
    };
    let rest = &parts[with_after(2).or_else(|| with_after(1))?..];
    plain(rest).then(|| rest.join("/"))
}

#[cfg(test)]
mod tests {
    use super::name_from_elsewhere;

    #[test]
    fn the_names_real_maps_have_stay_as_they_are() {
        for name in [
            "maps/Grundorf/global.cfg",
            "Maps/Berlin-Spandau/Global.cfg",
            "MAPS/Ahlheim & Laurenzbach V4 (2024)/global.cfg",
            "maps/Düsseldorf Süd/global.cfg",
            "maps/Москва/global.cfg",
            "maps/香港/global.cfg",
            "maps/Linie 5... neu/global.cfg",
            "maps/St. Pölten [beta], 100%/global.cfg",
            "maps/maps/global.cfg",
            "./maps//Grundorf/global.cfg",
        ] {
            assert_eq!(name_from_elsewhere(name, "maps").as_deref(), Some(name));
        }
        assert_eq!(
            name_from_elsewhere(" maps\\Bad Hügelsdorf\\global.cfg ", "maps").unwrap(),
            "maps/Bad Hügelsdorf/global.cfg"
        );
    }

    #[test]
    fn a_whole_path_is_read_from_its_content_folder_on() {
        for name in [
            "C:\\Program Files\\OMSI 2\\maps\\Grundorf\\global.cfg",
            "/home/a/maps/omsi/maps/Grundorf/global.cfg",
            "//host/share/../../maps/Grundorf/global.cfg",
            "../maps/Grundorf/global.cfg",
        ] {
            assert_eq!(
                name_from_elsewhere(name, "maps").as_deref(),
                Some("maps/Grundorf/global.cfg"),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_that_leads_elsewhere_is_none() {
        for name in [
            "",
            "global.cfg",
            "maps",
            "//host/share/global.cfg",
            "/etc/global.cfg",
            "C:/x/global.cfg",
            "maps/../../global.cfg",
            "maps/.. /.. /global.cfg",
            "maps/Grundorf/global.cfg:x",
            "maps/Grund\norf/global.cfg",
        ] {
            assert_eq!(name_from_elsewhere(name, "maps"), None, "{name:?}");
        }
    }
}
