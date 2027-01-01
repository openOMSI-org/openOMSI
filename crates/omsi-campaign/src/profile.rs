//! How a company shows itself to its members: a few words, a colour and a picture.

use super::*;
use omsi_company::check_logo;

const ABOUT_MAX: usize = 300;

impl Shared {
    pub(crate) fn set_profile(&mut self, about: &str, color: &str) -> Result<()> {
        let hex = color.strip_prefix('#').unwrap_or_default();
        if !(color.is_empty() || hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())) {
            bail!("This is not a colour");
        }
        (self.about, self.color) = (firm::clean(about, ABOUT_MAX), color.into());
        Ok(())
    }

    /// A PNG in base64, or nothing to take it away.
    pub(crate) fn set_logo(&mut self, logo: &str) -> Result<()> {
        if !logo.is_empty() {
            check_logo(logo)?;
        }
        self.logo = logo.into();
        self.logo_no += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    #[test]
    fn only_a_small_picture_and_a_plain_colour_are_kept() {
        let mut s = Shared::default();
        s.set_logo(PIXEL).unwrap();
        assert!(s.set_logo("PHN2Zz4=").is_err() && s.set_logo(&"A".repeat(50_000)).is_err());
        assert_eq!((s.logo.as_str(), s.logo_no), (PIXEL, 1));
        s.set_logo("").unwrap();
        assert_eq!((s.logo.as_str(), s.logo_no), ("", 2));
        s.set_profile(&"a\nb".repeat(400), "#0a7Bff").unwrap();
        assert_eq!(s.about.chars().count(), ABOUT_MAX);
        for bad in ["red", "#12345", "#12345g", "#123456;x"] {
            assert!(s.set_profile("", bad).is_err(), "{bad}");
        }
    }
}
