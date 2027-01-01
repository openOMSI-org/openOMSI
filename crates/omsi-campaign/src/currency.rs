//! What a company counts its money in. The books stay in one unit; only what is shown changes, at
//! a rate of the game's own that never moves.

use super::*;

const RATES: [(f64, &str); 41] = [
    (1.0, "EUR"),
    (1.0, "USD"),
    (1.0, "GBP"),
    (1.0, "CHF"),
    (1.5, "CAD"),
    (1.5, "AUD"),
    (2.0, "NZD"),
    (1.5, "SGD"),
    (4.0, "PLN"),
    (25.0, "CZK"),
    (400.0, "HUF"),
    (5.0, "RON"),
    (100.0, "RSD"),
    (10.0, "SEK"),
    (10.0, "NOK"),
    (7.5, "DKK"),
    (150.0, "ISK"),
    (40.0, "TRY"),
    (40.0, "UAH"),
    (3.0, "BYN"),
    (100.0, "RUB"),
    (500.0, "KZT"),
    (3.0, "GEL"),
    (4.0, "ILS"),
    (4.0, "AED"),
    (10.0, "MAD"),
    (20.0, "ZAR"),
    (100.0, "INR"),
    (150.0, "JPY"),
    (1500.0, "KRW"),
    (8.0, "CNY"),
    (8.0, "HKD"),
    (35.0, "TWD"),
    (40.0, "THB"),
    (25000.0, "VND"),
    (15000.0, "IDR"),
    (5.0, "MYR"),
    (60.0, "PHP"),
    (6.0, "BRL"),
    (20.0, "MXN"),
    (1000.0, "ARS"),
];

pub fn currencies() -> impl Iterator<Item = &'static str> {
    RATES.iter().map(|(_, code)| *code)
}

fn of(code: &str) -> (f64, &'static str) {
    let known = RATES.iter().find(|(_, c)| *c == code);
    *known.unwrap_or(&RATES[0])
}

impl Firm {
    /// How many of its currency one unit of the books is, and which that is.
    pub fn currency(&self) -> (f64, &'static str) {
        of(&self.currency)
    }

    pub fn set_currency(&mut self, code: &str) -> Result<()> {
        if !currencies().any(|c| c == code) {
            bail!("This currency is not known");
        }
        self.currency = code.into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_company_shows_its_money_in_a_currency_the_game_knows() {
        let mut f = Firm::default();
        assert_eq!(f.currency(), (1.0, "EUR"));
        assert!(f.set_currency("gold").is_err());
        f.set_currency("JPY").unwrap();
        assert_eq!(f.currency(), (150.0, "JPY"));
        let p = Prices::of(Some(&f));
        assert_eq!((p.rate, p.currency), (150.0, "JPY"));
        f.currency = "of a later version".into();
        assert_eq!(f.currency().1, "EUR");
        let codes: BTreeSet<_> = currencies().collect();
        assert_eq!(codes.len(), RATES.len());
    }
}
