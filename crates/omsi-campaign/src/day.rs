//! Calendar days as `YYYY-MM-DD`, the form the timetables take, and the career's own dice.

/// Days since 1970-01-01 of a `YYYY-MM-DD` date.
pub fn number(date: &str) -> Option<i64> {
    let mut parts = date.trim().splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let n = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    (text(n) == date.trim()).then_some(n)
}

pub fn text(n: i64) -> String {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let y = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * y + y / 4 - y / 100);
    let k = (5 * of_year + 2) / 153;
    let m = if k < 10 { k + 3 } else { k - 9 };
    let year = y + era * 400 + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{:02}", of_year - (153 * k + 2) / 5 + 1)
}

pub fn after(date: &str, days: i64) -> String {
    number(date).map_or_else(|| date.to_string(), |n| text(n + days))
}

/// 0 for Monday to 6 for Sunday.
pub fn weekday(date: &str) -> usize {
    number(date).map_or(0, |n| (n + 3).rem_euclid(7) as usize)
}

pub fn month(date: &str) -> u32 {
    date.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1)
}

/// The dice of a career: the same seed, day and question always give the same answer, so that
/// reopening the launcher changes nothing.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64, date: &str, question: &str) -> Dice {
        let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seed;
        for b in date.bytes().chain([0]).chain(question.bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        Dice(h)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn between(&mut self, low: i64, high: i64) -> i64 {
        low + self.below((high - low + 1).max(1) as usize) as i64
    }

    pub fn chance(&mut self, percent: i64) -> bool {
        self.between(0, 99) < percent
    }

    pub fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        if of.is_empty() {
            return None;
        }
        let k = self.below(of.len());
        of.get(k)
    }
}
