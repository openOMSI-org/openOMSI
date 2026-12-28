//! Fares paid by card (#3466): the passenger puts a card on the cash desk instead of money, the
//! driver clicks it as the coins. What a driver takes is the ticket pack's business
//! (`[payment]`), unless the setting says otherwise.

use super::bodies::BodyOp;

/// The place of the card in `Money::placed`: no coin or note has this index, so it is worth
/// nothing and no change is given for it.
pub const CARD: usize = usize::MAX;

/// How often a passenger who may choose pays by card.
const CARD_SHARE: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Payment {
    #[default]
    Cash,
    Both,
    Card,
}

impl Payment {
    /// `cash`, `both` or `card`, as a ticket pack and the setting write it; None for anything
    /// else (the setting's `pack`).
    pub fn from_word(word: &str) -> Option<Payment> {
        match word.trim().to_ascii_lowercase().as_str() {
            "cash" => Some(Payment::Cash),
            "both" => Some(Payment::Both),
            "card" => Some(Payment::Card),
            _ => None,
        }
    }

    /// Whether the next fare is paid by card; `r` a random number in 0..1.
    pub fn by_card(self, r: f64) -> bool {
        match self {
            Payment::Cash => false,
            Payment::Both => r < CARD_SHARE,
            Payment::Card => true,
        }
    }
}

impl super::PeopleSim {
    /// Whether the passenger buying a ticket now pays by card. Not where a plugin named the
    /// amount handed over: that is money.
    pub(super) fn card_offered(&mut self, plugin_pays: bool) -> bool {
        let pack = self.tickets.as_ref().and_then(|t| t.payment.as_deref());
        let taken = self.payment.or_else(|| pack.and_then(Payment::from_word));
        match taken.unwrap_or_default() {
            Payment::Cash => false,
            _ if plugin_pays => false,
            // (drawn only here: with cash alone the random numbers stay as they were)
            other => other.by_card(self.rand_f()),
        }
    }

    /// The passenger takes the card along on leaving the desk, clicked by the driver or not.
    pub(super) fn take_card_along(&mut self) {
        self.card_sale = false;
        // (nor is one put there afterwards that the view has not laid down yet)
        self.bodies
            .ops
            .retain(|op| !matches!(op, BodyOp::Coins { coins, .. } if coins[..] == [CARD]));
        if let Some(m) = self.money.as_mut() {
            while let Some(k) = m.placed.iter().position(|p| p.2 == CARD) {
                m.take_coin(k);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_and_the_shares() {
        assert_eq!(Payment::from_word(" Card "), Some(Payment::Card));
        assert_eq!(Payment::from_word("both"), Some(Payment::Both));
        assert_eq!(Payment::from_word("pack"), None);
        assert!(!Payment::Cash.by_card(0.0));
        assert!(Payment::Both.by_card(0.2) && !Payment::Both.by_card(0.8));
        assert!(Payment::Card.by_card(0.99));
    }

    #[test]
    fn the_setting_goes_before_the_ticket_pack() {
        let mut people = crate::people::PeopleSim::new(&std::env::temp_dir(), 0);
        assert!(!people.card_offered(false), "cash, as ever");
        people.tickets = Some(std::sync::Arc::new(omsi_content::tickets::TicketPack {
            payment: Some("card".into()),
            ..Default::default()
        }));
        assert!(people.card_offered(false));
        assert!(!people.card_offered(true), "a plugin's payment is money");
        people.payment = Some(Payment::Cash);
        assert!(!people.card_offered(false));
    }
}
