//! The driver's till (#3464, `cash_till`): how many of each coin and note there are to give
//! change with. What the driver takes off the desk goes in, what goes on the change tray comes
//! out, and a piece that has run out cannot be given. Without it (None) change never runs out.

use super::Money;

/// What a filled till holds of each coin, and of each of the smaller notes.
const COINS: u32 = 20;
const NOTES: u32 = 3;

impl Money {
    /// Turn the till on (filled) or off.
    pub fn till_is(&mut self, on: bool) {
        if on != self.till.is_some() {
            self.till = None;
            if on {
                self.fill_till();
            }
        }
    }

    /// The float a driver starts with: every coin, and the smaller half of the notes.
    pub fn fill_till(&mut self) {
        let Some(c) = &self.currency else { return };
        let mut notes: Vec<f32> = c.bills.iter().map(|b| b.1).collect();
        notes.sort_by(f32::total_cmp);
        let small = notes.get(notes.len().saturating_sub(1) / 2).copied();
        let of_note = |value: f32| {
            if small.is_some_and(|s| value <= s) {
                NOTES
            } else {
                0
            }
        };
        let coins = c.coins.iter().map(|_| COINS);
        self.till = Some(coins.chain(c.bills.iter().map(|b| of_note(b.1))).collect());
    }

    /// A piece taken off the desk or the tray.
    pub(super) fn into_till(&mut self, piece: usize) {
        if let Some(n) = self.till.as_mut().and_then(|t| t.get_mut(piece)) {
            *n += 1;
        }
    }

    /// Take `pieces` out for the change tray: those there were, and the first one there was
    /// none of.
    pub fn out_of_till(&mut self, pieces: Vec<usize>) -> (Vec<usize>, Option<usize>) {
        let Some(till) = self.till.as_mut() else {
            return (pieces, None);
        };
        let mut missing = None;
        let mut out = pieces;
        out.retain(|&k| match till.get_mut(k) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => {
                missing = missing.or(Some(k));
                false
            }
        });
        (out, missing)
    }

    /// `value` in pieces the till holds, largest first; less where they do not suffice.
    pub(super) fn pieces_in_till(&self, value: f32) -> Option<Vec<usize>> {
        let till = self.till.as_ref()?;
        let (mut out, mut left) = (Vec::new(), value);
        for (k, v) in self.denominations() {
            let there = till.get(k).copied().unwrap_or(0);
            let n = ((left + 0.001) / v)
                .floor()
                .clamp(0.0, there.min(40) as f32);
            out.extend(std::iter::repeat_n(k, n as usize));
            left -= n * v;
        }
        Some(out)
    }

    /// How much of each piece there is, for the bus's script: `Till_Total`, the value of all,
    /// and `Till_Piece_<k>`, the number of piece k (the coins, then the notes, as the money
    /// system lists them).
    pub fn till_vars(&self) -> Option<(f32, &[u32])> {
        let till = self.till.as_ref()?;
        let worth = |k: usize| self.value_of(&[k]);
        let total = till.iter().enumerate().map(|(k, n)| worth(k) * *n as f32);
        Some((total.sum(), till.as_slice()))
    }
}
