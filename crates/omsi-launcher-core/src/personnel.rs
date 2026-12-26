//! What a personnel file says of the driver besides their figures: sex, date of birth and the day
//! they were hired. OMSI writes both dates as the number YYYYMMDD (`SaveAllDriver`, 0x7464xx).

use super::*;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct DriverDetails {
    /// `M` or `F`.
    pub sex: String,
    /// `YYYY-MM-DD`; empty when the file has no date.
    pub birth: String,
    pub hired: String,
}

fn valid(y: i32, m: i32, d: i32) -> bool {
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1900..=9999).contains(&y) && (1..=12).contains(&m) && (1..=days).contains(&d)
}

fn text(date: i32) -> String {
    let (y, m, d) = (date / 10_000, date / 100 % 100, date % 100);
    if valid(y, m, d) {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        String::new()
    }
}

fn number(text: &str) -> Option<i32> {
    let mut parts = text.trim().splitn(3, '-').map(|p| p.parse::<i32>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    valid(y, m, d).then_some(y * 10_000 + m * 100 + d)
}

/// Today as a personnel file has it.
pub(super) fn today() -> i32 {
    local_now().map_or(0, |(y, m, d, ..)| y * 10_000 + m * 100 + d)
}

fn details(d: &omsi_content::driver::Driver) -> DriverDetails {
    DriverDetails {
        sex: if d.sex.trim().eq_ignore_ascii_case("f") {
            "F".into()
        } else {
            "M".into()
        },
        birth: text(d.birth_date),
        hired: text(d.employ_date),
    }
}

/// The details in the driver's personnel file; None for a driver without one.
pub fn driver_details(name: &str) -> Result<Option<DriverDetails>> {
    let file = driver_read_path(&root()?, plain(name)?);
    Ok(omsi_content::driver::Driver::load(&file)
        .ok()
        .map(|d| details(&d)))
}

/// Write sex and date of birth into the driver's personnel file, its figures as they are. A
/// driver of the original installation gets a file of their own in the content folder.
pub fn save_driver_details(name: &str, sex: &str, birth: &str) -> Result<DriverDetails> {
    let name = plain(name)?;
    let mut d = omsi_content::driver::Driver::load(&driver_read_path(&root()?, name))?;
    d.sex = if sex.trim().eq_ignore_ascii_case("f") {
        "F".into()
    } else {
        "M".into()
    };
    if !birth.trim().is_empty() {
        d.birth_date = number(birth)
            .filter(|b| *b <= today())
            .ok_or_else(|| anyhow!(i18n::tr("That is no date of birth")))?;
    }
    let file = driver_write_path(name);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    d.save(&file)?;
    Ok(details(&d))
}

fn plain(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) {
        return Err(anyhow!(i18n::tr("the name must be a plain file name")));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_omsis_numbers() {
        assert_eq!(number("1964-02-29"), Some(19_640_229));
        assert_eq!(text(19_640_229), "1964-02-29");
        for bad in [
            "1963-02-29",
            "1964-13-01",
            "1964-04-31",
            "64-04-01",
            "1964-04",
            "",
            "x-y-z",
        ] {
            assert_eq!(number(bad), None, "{bad}");
        }
        // (files openOMSI wrote before had 0)
        for bad in [0, 1964, 19_640_231, -5] {
            assert_eq!(text(bad), "", "{bad}");
        }
        assert!(!text(today()).is_empty());
    }

    #[test]
    fn sex_is_m_or_f_as_the_file_has_it() {
        let of = |sex: &str| {
            details(&omsi_content::driver::Driver {
                sex: sex.into(),
                ..Default::default()
            })
            .sex
        };
        assert_eq!([of("F"), of("f "), of("M"), of("")], ["F", "F", "M", "M"]);
    }
}
