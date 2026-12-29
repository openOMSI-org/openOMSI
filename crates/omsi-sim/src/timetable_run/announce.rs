//! Depot files that keep two recordings per stop: the "next stop is …" one that is heard
//! when the bus leaves a stop, and the "… arrived" one. OMSI 2's IBIS scripts step their stop
//! counter on by themselves only on leaving a stop, so the second recording is never played
//! unless the key at the stop is pressed - the game does that (`super::auto_announce`).
//! This module says which entries of a depot file's `[infosystem_busstop_list]` are one
//! stop's two recordings, and where its first "next stop is …" one stands.

use omsi_vehicle::Hof;
use omsi_vehicle::hof::{ident_names, stop_words};

/// A depot file that keeps two recordings per stop: where the list's first "next stop is …"
/// entry stands, and how many of the list's entries are pairs at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TwoRecordings {
    /// The list's first "next stop is …" entry (0-based).
    pub first: usize,
    /// Neighbouring entries that are one stop's two recordings (of `list.len() - 1`).
    pub pairs: usize,
}

impl TwoRecordings {
    /// The entry that holds the arrival recording of the `k`th stop of a trip, counted from
    /// this layout's aligned [`Self::first`].
    pub fn arrival_entry(self, hof: &Hof, route: usize, name: &str, k: usize) -> Option<usize> {
        arrival_entry_from(hof, route, self.first, name, k)
    }

    /// The entry that holds the `k`th stop's own "next stop is …" recording, counted from this
    /// layout's aligned [`Self::first`].
    pub fn preview_entry(self, hof: &Hof, route: usize, name: &str, k: usize) -> Option<usize> {
        preview_entry_from(hof, route, self.first, name, k)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutStatus {
    Two(TwoRecordings),
    Single,
    Unsupported,
}

impl LayoutStatus {
    pub fn two(self) -> Option<TwoRecordings> {
        match self {
            Self::Two(l) => Some(l),
            Self::Single | Self::Unsupported => None,
        }
    }
}

/// An ident without what only tells two recordings of one stop apart: OMSI's `#terminus` tag,
/// the line number in front of it (`102-FuNiuLuLongHaiLu`, as GreenCity writes them), the
/// digits at its end that number them (`Anzhenli1`, `Anzhenli2`, `Stop_1`) and a terminus
/// marker (`JinHeNan-T`), in lower case.
fn stem(ident: &str) -> String {
    let head = ident.split('#').next().unwrap_or(ident);
    let lower = head.trim().to_lowercase();
    let body = match lower.split_once('-') {
        Some((line, rest)) if !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => lower.as_str(),
    };
    let body = if ident.contains('#') {
        body.trim_end_matches(['_', '-'])
    } else {
        body
    };
    let no_digits = body.trim_end_matches(|c: char| c.is_ascii_digit());
    let body = if no_digits.len() < body.len() {
        no_digits.trim_end_matches(['_', '-'])
    } else {
        no_digits
    };
    body.strip_suffix("-t")
        .or_else(|| body.strip_suffix("_t"))
        .unwrap_or(body)
        .to_string()
}

/// Whether `b` is the second recording of the stop whose "next stop is …" recording is `a`.
/// A depot file that keeps one recording per stop has none of these, and a stop's name that
/// is all digits (`1041`, a line's start recording) pairs with nothing.
pub fn is_pair(a: &str, b: &str) -> bool {
    if a.trim().eq_ignore_ascii_case(b.trim()) {
        return false;
    }
    let (a, b) = (stem(a), stem(b));
    a == b && a.chars().count() >= 3
}

/// Where a list's first "next stop is …" entry stands: the first pair that does not itself
/// follow the second half of another. The start of such a list holds the terminus's own
/// recording, the line's start recording (`welcome…`, `1041`) or a placeholder a map author
/// left, and one or two entries before the first pair.
pub fn first_preview(list: &[String]) -> Option<usize> {
    (1..list.len().saturating_sub(1))
        .find(|&j| is_pair(&list[j], &list[j + 1]) && !is_pair(&list[j - 1], &list[j]))
}

pub fn layout_status(hof: &Hof, route: usize) -> Option<LayoutStatus> {
    let list = hof.info_busstop_lists.get(route)?;
    let pairs = list.windows(2).filter(|w| is_pair(&w[0], &w[1])).count();
    if pairs == 0 {
        return Some(LayoutStatus::Single);
    }
    let first = first_preview(list);
    let two = first
        .filter(|f| pairs >= 3 && *f <= 4)
        .map(|first| TwoRecordings { first, pairs });
    Some(match two {
        Some(l) => LayoutStatus::Two(l),
        None => LayoutStatus::Unsupported,
    })
}

/// The two-recordings layout of `route`, when it has one: at least three pairs, and its first
/// one near the start. A depot file that keeps one recording per stop has no pair at all
/// (Spandau, Grundorf and the other German maps), and one whose start holds more than two
/// entries before its first pair is not built the way the Chinese maps are.
pub fn layout(hof: &Hof, route: usize) -> Option<TwoRecordings> {
    layout_status(hof, route)?.two()
}

/// Align a route's two-recordings layout to the timetable's stops when an early stop has only
/// one entry before the first pair (for example Jinhe City's G91, where the first stop after
/// the terminus keeps only its arrival recording before the paired stops begin). Leaves
/// `layout` unchanged when no early stop matches.
pub fn align_layout(
    hof: &Hof,
    route: usize,
    stops: &[&str],
    layout: TwoRecordings,
) -> TwoRecordings {
    let Some(list) = hof.info_busstop_lists.get(route) else {
        return layout;
    };
    let first_pair = layout.first;
    if first_pair + 1 >= list.len() {
        return layout;
    }
    let mut best: Option<(u8, usize)> = None;
    for (k, name) in stops.iter().enumerate().skip(1) {
        if 2 * (k - 1) > first_pair {
            break;
        }
        let flat_name = flat(name);
        let words_name = stop_words(name);
        let score = [list[first_pair].as_str(), list[first_pair + 1].as_str()]
            .into_iter()
            .filter_map(|ident| ident_score(hof, ident, &flat_name, &words_name))
            .max();
        if let Some(score) = score {
            // (a better fit first; on a tie, keep the earlier stop so standard layouts stay
            // anchored at `k = 1`)
            if best.is_none_or(|(b_score, _)| score > b_score) {
                best = Some((score, k));
            }
        }
    }
    if let Some((_, k)) = best {
        return TwoRecordings {
            first: first_pair - 2 * (k - 1),
            pairs: layout.pairs,
        };
    }
    // (where the first paired stop is spelt otherwise, check whether the first stop after the
    // terminus matches an unpaired arrival entry standing before the first pair)
    if let Some(stop1) = stops.get(1) {
        let flat_name = flat(stop1);
        let words_name = stop_words(stop1);
        let mut best_unpaired: Option<(u8, usize)> = None;
        for j in 1..first_pair {
            if list[j].trim().eq_ignore_ascii_case(list[j - 1].trim()) {
                continue;
            }
            if let Some(score) = ident_score(hof, &list[j], &flat_name, &words_name) {
                if best_unpaired.is_none_or(|(b_score, _)| score > b_score) {
                    best_unpaired = Some((score, j));
                }
            }
        }
        if let Some((_, j)) = best_unpaired {
            return TwoRecordings {
                first: j - 1,
                pairs: layout.pairs,
            };
        }
    }
    layout
}

/// The entry that holds the arrival recording of the `k`th stop of a trip (0-based; the first
/// stop is the one the bus pulls out of, and has none).
///
/// It is found by where the trip stands, not by the stop's name: a depot file keeps the stops
/// in the order the trip runs them, two entries each, so the `k`th stop's arrival half is the
/// `2k - 1`th entry after the list's first "next stop is …" one. That is what the driver's key
/// does - one press a stop, the counter stepping on by itself in between - and it holds
/// whatever the map calls its stops, which the depot file often spells otherwise: Guangfo's
/// 996 timetable has `shuxiuluzhong` for the depot file's `shuixiuluzhong` and
/// `fcchegaunsuo` for `fccheguansuo`, its 812 has `Dongjiao Huainingfang` for `dongjiaohnf`.
/// None of those stop the press, and no map has to be edited for them.
///
/// The name decides where the two disagree: a stop list that does not keep every stop of the
/// trip (or keeps one the trip has not) stands behind the count from there on, and the name
/// then finds the stop again. Where a trip runs back along its own way, both halves are in the
/// list, and the count says which of them the bus is at.
pub fn arrival_entry(hof: &Hof, route: usize, name: &str, k: usize) -> Option<usize> {
    let list = hof.info_busstop_lists.get(route)?;
    let first = first_preview(list)?;
    arrival_entry_from(hof, route, first, name, k)
}

fn arrival_entry_from(
    hof: &Hof,
    route: usize,
    first: usize,
    name: &str,
    k: usize,
) -> Option<usize> {
    if k == 0 {
        return None;
    }
    let list = hof.info_busstop_lists.get(route)?;
    let by_count = (first + 2 * k)
        .checked_sub(1)
        .filter(|&e| e > 0 && e < list.len());
    // (the count is where the bus's own step puts the stop: the name looks for the stop
    // nearest to it, so that a trip back along its own way finds the second half)
    let near = by_count.unwrap_or(first);
    let by_name = entry_of_name(hof, list, first, name, near);
    let by_count = by_count.filter(|&e| is_arrival_slot(list, first, e));
    by_name.or(by_count)
}

/// Whether entry `e` of `list` can be a stop's arrival recording: either the second half of a
/// pair, or an unpaired stop entry standing after `first` right before a pair (as Jinhe City's
/// first stop after the terminus, whose departure half is the line's start recording).
fn is_arrival_slot(list: &[String], first: usize, e: usize) -> bool {
    if e == 0 || e >= list.len() {
        return false;
    }
    if is_pair(&list[e - 1], &list[e]) {
        return true;
    }
    e > first
        && !list[e].trim().eq_ignore_ascii_case(list[e - 1].trim())
        && !(e + 1 < list.len() && is_pair(&list[e], &list[e + 1]))
        && (e + 2 < list.len() && is_pair(&list[e + 1], &list[e + 2]))
}

/// The entry that goes by the stop's `name`, the one nearest `near` where the list holds the
/// stop twice: its arrival half, or the "next stop is …" half where that is the one that pairs
/// with the entry after it.
fn entry_of_name(
    hof: &Hof,
    list: &[String],
    first: usize,
    name: &str,
    near: usize,
) -> Option<usize> {
    let flat_name = flat(name);
    let words_name = stop_words(name);
    let mut best: Option<(bool, u8, usize, usize)> = None;
    for (i, ident) in list.iter().enumerate() {
        let Some(score) = ident_score(hof, ident, &flat_name, &words_name) else {
            continue;
        };
        let (paired, entry) = if i > 0 && is_pair(&list[i - 1], &list[i]) {
            (true, i)
        } else if i + 1 < list.len() && is_pair(&list[i], &list[i + 1]) {
            (true, i + 1)
        } else if is_arrival_slot(list, first, i) {
            (false, i)
        } else {
            continue;
        };
        // (a paired stop beats an unpaired one, then a better fit, then the nearer entry:
        // `MAX - distance` sorts that way down)
        let key = (paired, score, usize::MAX - i.abs_diff(near), entry);
        if best.is_none_or(|b| key > b) {
            best = Some(key);
        }
    }
    best.map(|(_, _, _, entry)| entry)
}

fn ident_score(hof: &Hof, ident: &str, flat_name: &str, words_name: &[String]) -> Option<u8> {
    let names = ident_names(hof, ident);
    let mut best = names
        .iter()
        .filter_map(|(raw, words)| name_score(raw, words, flat_name, words_name))
        .max();
    let s = stem(ident);
    if s.chars().count() >= 3 {
        let sw = stop_words(&s);
        if let Some(score) = name_score(&s, &sw, flat_name, words_name) {
            best = Some(best.map_or(score, |b| b.max(score)));
        }
    }
    best
}

/// How well a name of the depot file fits the stop: 3 spelt the same, 2 the same words, 1 one
/// the start of the other, 0 one letter apart (the maps type `shuxiuluzhong` for
/// `shuixiuluzhong`). None where it is no name of that stop at all.
fn name_score(raw: &str, words: &[String], flat_name: &str, words_name: &[String]) -> Option<u8> {
    let flat_raw = flat(raw);
    if flat_raw.is_empty() || flat_name.is_empty() {
        return None;
    }
    if flat_raw == flat_name {
        return Some(3);
    }
    if !words_name.is_empty() && words == words_name {
        return Some(2);
    }
    let (a, b) = (flat_raw.chars().count(), flat_name.chars().count());
    if a >= 4 && b >= 4 && (flat_raw.starts_with(flat_name) || flat_name.starts_with(&flat_raw)) {
        return Some(1);
    }
    (a >= 6 && b >= 6 && one_letter_apart(&flat_raw, flat_name)).then_some(0)
}

/// A name as its letters only, lowercased: `Shuixiulu Zhong.` is `shuixiuluzhong`, which is
/// how the depot files spell it.
fn flat(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Whether two names of the same length, or one letter apart, differ by one letter at most -
/// a letter left out, doubled or put in another place.
fn one_letter_apart(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut wrong) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        wrong += 1;
        if wrong > 1 {
            return false;
        }
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Greater => i += 1,
            std::cmp::Ordering::Less => j += 1,
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    wrong + (a.len() - i) + (b.len() - j) <= 1
}

/// The keys a vehicle offers the game to step its IBIS on with (#3281): `IBIS_vor` plays the
/// next recording and steps the counter on, `IBIS_vor_stumm` steps it over silently.
///
/// Most vehicle folders never mount a script that defines either - out of 382 folders in a
/// common install, 18 mount one - so on most buses there is nothing the game can press, and
/// the automatic announcements stay the bus's own. That is worth saying to the player once,
/// which is what [`quiet`] spells out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    /// Both keys: a press plays, and an entry it would pass over is stepped over silently.
    Both,
    /// Only `IBIS_vor`: a press plays whatever entry it lands on, so one is made only where it
    /// lands on the recording wanted.
    Play,
    /// Only `IBIS_vor_stumm`: entries can be passed over, but nothing is played by it.
    Step,
    /// Neither: an ibox or an Atron unit, whose announcements are its own.
    Neither,
}

/// The keys a vehicle has, from whether each of the two exists on it.
pub fn keys(vor: bool, stumm: bool) -> Keys {
    match (vor, stumm) {
        (true, true) => Keys::Both,
        (true, false) => Keys::Play,
        (false, true) => Keys::Step,
        (false, false) => Keys::Neither,
    }
}

/// Whether the game can announce a depot file of `pairs` pairs of recordings on this bus: it
/// needs a way into the counter and a second recording per stop to miss.
pub fn usable(keys: Keys, pairs: usize) -> bool {
    pairs > 0 && keys != Keys::Neither
}

/// Why the game leaves the announcements to the bus, in one line for the player (#3281) -
/// None where it does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuietReason {
    SingleRecordingHof,
    NoIbisKey,
    NoBusstopCounter,
    Off,
}

pub fn quiet(keys: Keys, pairs: usize) -> Option<QuietReason> {
    if usable(keys, pairs) {
        return None;
    }
    Some(if pairs == 0 {
        QuietReason::SingleRecordingHof
    } else if keys == Keys::Neither {
        QuietReason::NoIbisKey
    } else {
        QuietReason::Off
    })
}

/// Which announcements a map's city makes, as the options' boxes ask (#4033): the arrival
/// recording when the bus stops, the "next stop is …" one as it pulls out, and the same
/// recording once more on the way in, `approach_m` metres before the stop.
///
/// The departure one is the scripts' own step; the game only makes it up where a script does
/// not take it (see `super::auto_announce`), and turning it off leaves those scripts to
/// their silence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Policy {
    pub departure: bool,
    pub arrival: bool,
    /// Announce before the stop instead of on leaving it.
    pub approach: bool,
    /// How far before the stop the approach announcement plays (m).
    pub approach_m: f32,
    /// On a bus without an IBIS to press on the game plays the recordings itself (#4793).
    pub universal: bool,
}

impl Policy {
    /// What OMSI 2 does, and what the game did before the options existed: the arrival
    /// recording at the stop, the departure one as the scripts play it.
    pub const DEFAULT: Policy = Policy {
        departure: true,
        arrival: true,
        approach: false,
        approach_m: 120.0,
        universal: false,
    };

    /// Whether the game is to press anything at all (all three boxes off: it leaves the bus's
    /// announcements to its scripts, as with the switch off).
    pub fn any(&self) -> bool {
        self.departure || self.arrival || self.approach
    }
}

impl Default for Policy {
    fn default() -> Self {
        Policy::DEFAULT
    }
}

/// The entry that holds the `k`th stop's own "next stop is …" recording - the one an approach
/// announcement plays, while the arrival half ([`arrival_entry`]) is pressed at the stop.
///
/// A depot file keeps the two recordings of a stop next to each other; which of the pair is
/// which is decided by [`is_pair`], so a list that spells a stop otherwise still finds it.
pub fn preview_entry(hof: &Hof, route: usize, name: &str, k: usize) -> Option<usize> {
    let list = hof.info_busstop_lists.get(route)?;
    let first = first_preview(list)?;
    preview_entry_from(hof, route, first, name, k)
}

fn preview_entry_from(
    hof: &Hof,
    route: usize,
    first: usize,
    name: &str,
    k: usize,
) -> Option<usize> {
    let list = hof.info_busstop_lists.get(route)?;
    let entry = arrival_entry_from(hof, route, first, name, k)?;
    if entry > 0 && is_pair(&list[entry - 1], &list[entry]) {
        return Some(entry - 1);
    }
    // (the name found the "next stop is …" half itself, where that is the one that pairs
    // with the entry after it)
    (entry + 1 < list.len() && is_pair(&list[entry], &list[entry + 1])).then_some(entry)
}

/// How near the bus has to be to a stop for its approach announcement: the metres the option
/// asks for, or half the way from the stop before where the two stand closer than twice that.
/// Two stops 60 m apart with a 120 m approach would otherwise announce the second one as the
/// bus pulls out of the first (#4033: "default distance can be halfway between the stops").
pub fn approach_metres(asked: f32, previous_gap: Option<f32>) -> f32 {
    let asked = if asked.is_finite() {
        asked.max(0.0)
    } else {
        Policy::DEFAULT.approach_m
    };
    match previous_gap {
        Some(gap) if gap.is_finite() && gap > 0.0 => asked.min(gap * 0.5),
        _ => asked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(idents: &[&str]) -> Vec<String> {
        idents.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_two_recordings_of_a_stop_pair_up() {
        assert!(is_pair("Anzhenli1", "Anzhenli2"));
        assert!(is_pair("fangcundadaoxi", "fangcundadaoxi1"));
        assert!(is_pair("102-FuNiuLuLongHaiLu", "102-FuNiuLuLongHaiLu1"));
        // (two stops of a line, and a line's start recording: nothing to pair)
        assert!(!is_pair("Anzhenli1", "AnwaiGanshuiqiao1"));
        assert!(!is_pair("1041", "1042"));
        assert!(!is_pair("505 HY", "505 HY"));
    }

    #[test]
    fn the_first_next_stop_follows_the_start_recording() {
        // (the terminus' own recording, then the line's start recording, then the pairs)
        let beijing = list(&[
            "Wuluju",
            "1041",
            "Anzhenli1",
            "Anzhenli2",
            "Anwai1",
            "Anwai2",
        ]);
        assert_eq!(first_preview(&beijing), Some(2));
        // (a map that also repeats the terminus' arrival before the first pair)
        let zhengzhou = list(&[
            "Zhan", "Zhan1", "Zhan2", "Xilu", "Xilu1", "Donglu", "Donglu1",
        ]);
        assert_eq!(first_preview(&zhengzhou), Some(3));
        // (one recording per stop)
        assert_eq!(
            first_preview(&list(&["Alpha", "Beta", "Gamma", "Delta"])),
            None
        );
    }

    #[test]
    fn a_depot_file_of_one_recording_per_stop_is_distinct_from_an_unsupported_layout() {
        let mut hof = Hof::default();
        hof.info_busstop_lists = vec![list(&[
            "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta",
        ])];
        assert_eq!(layout_status(&hof, 0), Some(LayoutStatus::Single));
        assert_eq!(layout(&hof, 0), None);
        hof.info_busstop_lists = vec![list(&[
            "Start",
            "welcome19",
            "FRoad",
            "FRoad1",
            "QRoad",
            "QRoad1",
            "DRoad",
            "DRoad1",
        ])];
        assert_eq!(
            layout_status(&hof, 0),
            Some(LayoutStatus::Two(TwoRecordings { first: 2, pairs: 3 }))
        );
        assert_eq!(layout(&hof, 0), Some(TwoRecordings { first: 2, pairs: 3 }));
        // (a route the depot file has no list for)
        assert_eq!(layout_status(&hof, 1), None);
        assert_eq!(layout(&hof, 1), None);
        // (a few pairs, and a first pair too far into the list: not a single-recording file)
        hof.info_busstop_lists = vec![list(&[
            "Start",
            "welcome19",
            "FRoad",
            "FRoad1",
            "GRoad",
            "GRoad1",
        ])];
        assert_eq!(layout_status(&hof, 0), Some(LayoutStatus::Unsupported));
        hof.info_busstop_lists = vec![list(&[
            "Start",
            "welcome19",
            "Extra",
            "More",
            "Else",
            "FRoad",
            "FRoad1",
            "GRoad",
            "GRoad1",
            "HRoad",
            "HRoad1",
        ])];
        assert_eq!(layout_status(&hof, 0), Some(LayoutStatus::Unsupported));
        assert_eq!(layout(&hof, 0), None);
    }

    #[test]
    fn the_arrival_half_is_counted_from_the_first_next_stop() {
        // (Guangfo's 996: the line's start recording, then a pair a stop)
        let mut hof = Hof::default();
        hof.info_busstop_lists = vec![list(&[
            "terminus",
            "welcome99600",
            "shuixiuluzhong",
            "shuixiuluzhong1",
            "zengnanlu",
            "zengnanlu1",
            "fccheguansuo",
            "fccheguansuo1",
        ])];
        // (that map's timetable spells the first one `shuxiuluzhong`, and the third
        // `fcchegaunsuo`: the bus still stands at a stop of the trip, and the press is the
        // same one, so a name of its own is not needed)
        assert_eq!(arrival_entry(&hof, 0, "shuxiuluzhong", 1), Some(3));
        assert_eq!(arrival_entry(&hof, 0, "zengnanlu", 2), Some(5));
        assert_eq!(arrival_entry(&hof, 0, "fcchegaunsuo", 3), Some(7));
        // (the first stop is the one the bus pulls out of: no arrival half for it)
        assert_eq!(arrival_entry(&hof, 0, "terminus", 0), None);
    }

    #[test]
    fn the_next_stop_half_stands_before_the_arrival_half() {
        let mut hof = Hof::default();
        hof.info_busstop_lists = vec![list(&[
            "terminus",
            "welcome99600",
            "shuixiuluzhong",
            "shuixiuluzhong1",
            "zengnanlu",
            "zengnanlu1",
        ])];
        // (the first stop's own recording, then the second one's)
        assert_eq!(preview_entry(&hof, 0, "shuixiuluzhong", 1), Some(2));
        assert_eq!(preview_entry(&hof, 0, "zengnanlu", 2), Some(4));
        // (the first stop is the one the bus pulls out of)
        assert_eq!(preview_entry(&hof, 0, "terminus", 0), None);
        // (a depot file of one recording per stop, and a route it has no list for)
        hof.info_busstop_lists
            .push(list(&["Alpha", "Beta", "Gamma", "Delta", "Epsilon"]));
        assert_eq!(preview_entry(&hof, 1, "Beta", 1), None);
        assert_eq!(preview_entry(&hof, 2, "Beta", 1), None);
    }

    #[test]
    fn the_approach_distance_halves_where_the_stops_are_close() {
        // (a stop every 300 m: the option's own metres)
        assert_eq!(approach_metres(120.0, Some(300.0)), 120.0);
        // (two stops 60 m apart: announced halfway, not as the bus pulls out of the last one)
        assert_eq!(approach_metres(120.0, Some(60.0)), 30.0);
        // (the first stop of a trip has no stop before it, and a stop without a place none)
        assert_eq!(approach_metres(120.0, None), 120.0);
        // (nonsense from a hand-edited options file: the default, and never negative)
        assert_eq!(approach_metres(-5.0, None), 0.0);
        assert_eq!(
            approach_metres(f32::NAN, Some(0.0)),
            Policy::DEFAULT.approach_m
        );
    }

    #[test]
    fn the_default_policy_is_what_omsi_2_does() {
        assert_eq!(Policy::default(), Policy::DEFAULT);
        assert!(Policy::DEFAULT.departure && Policy::DEFAULT.arrival);
        assert!(
            !Policy::DEFAULT.approach,
            "an approach announcement is a city's own custom"
        );
        assert_eq!(Policy::DEFAULT.approach_m, 120.0);
        assert!(Policy::DEFAULT.any());
        // (every box off: nothing is pressed)
        assert!(
            !Policy {
                departure: false,
                arrival: false,
                approach: false,
                approach_m: 120.0,
                universal: true,
            }
            .any()
        );
    }

    #[test]
    fn the_name_finds_the_stop_where_the_list_keeps_one_the_trip_has_not() {
        // (a stop list with an entry the timetable does not have: counting stands a stop
        // behind from there on, and the name is what puts it right)
        let mut hof = Hof::default();
        hof.info_busstop_lists = vec![list(&[
            "startroad",
            "welcome19",
            "alpharoad",
            "alpharoad1",
            "skippedroad",
            "skippedroad1",
            "charlieroad",
            "charlieroad1",
            "deltaroad",
            "deltaroad1",
        ])];
        // (the third stop of the trip is `deltaroad`, which the count would put on
        // `charlieroad1` (entry 7); the stop after `deltaroad` stands at entry 9)
        assert_eq!(arrival_entry(&hof, 0, "deltaroad", 2), Some(9));
    }

    /// #3281: most buses mount no script with the IBIS keys, and the game says so once instead
    /// of staying quiet for a whole duty.
    #[test]
    fn a_bus_with_no_ibis_keys_says_so_instead_of_staying_quiet() {
        assert_eq!(keys(true, true), Keys::Both);
        assert_eq!(keys(true, false), Keys::Play);
        assert_eq!(keys(false, true), Keys::Step);
        assert_eq!(keys(false, false), Keys::Neither);
        assert!(usable(Keys::Both, 22) && usable(Keys::Play, 1) && usable(Keys::Step, 1));
        assert!(!usable(Keys::Neither, 22), "an ibox announces on its own");
        assert!(
            !usable(Keys::Both, 0),
            "one recording per stop: nothing to miss"
        );
        assert!(quiet(Keys::Both, 22).is_none(), "works: say nothing");
        assert_eq!(quiet(Keys::Neither, 22), Some(QuietReason::NoIbisKey));
        assert_eq!(quiet(Keys::Both, 0), Some(QuietReason::SingleRecordingHof));
    }

    /// #4514: Chinese terminus entries often carry `-T`, `_T` or `#terminus` on the preview half
    /// while the arrival half carries `1` (e.g. `JinHeNan-T` / `JinHeNan1`).
    #[test]
    fn terminus_markers_and_separators_pair_with_the_arrival_recording() {
        assert!(is_pair("JinHeNan-T", "JinHeNan1"));
        assert!(is_pair("JinHeNan_T", "JinHeNan1"));
        assert!(is_pair("JinHeNan_#terminus", "JinHeNan1"));
        assert!(is_pair("Stop", "Stop_1"));
        assert!(is_pair("Stop-1", "Stop-2"));
        assert!(!is_pair("JinHeNan1", "JinHeNan1"));
        assert!(!is_pair("YongSheng-G91", "YongSheng-G91"));
        assert!(!is_pair("YongSheng-G91", "HuaDuDD N1"));
        assert!(!is_pair("HuaDuDD N1", "DongShaZhen"));
    }

    /// #4514: Jinhe City 3.0 line G91 trip 9107 keeps an unpaired arrival entry (`HuaDuDD N1`)
    /// before its first pair (`DongShaZhen` / `DongShaZhen1`) and a `-T` terminus pair
    /// (`JinHeNan-T` / `JinHeNan1`).
    #[test]
    fn jinhe_city_g91_is_recognized_and_aligned_to_its_stops() {
        let mut hof = Hof::default();
        hof.info_busstop_lists = vec![list(&[
            "YongSheng-G91",
            "YongSheng-G91",
            "HuaDuDD N1",
            "DongShaZhen",
            "DongShaZhen1",
            "Art Center",
            "Art Center1",
            "JinHeNan-T",
            "JinHeNan1",
            "JinHeNan1",
        ])];
        let raw = layout(&hof, 0).expect("3 pairs including JinHeNan-T/JinHeNan1");
        assert_eq!(raw, TwoRecordings { first: 3, pairs: 3 });

        let stops = [
            "YongSheng",
            "HuaDuDD",
            "DongShaZhen",
            "Art Center",
            "JinHeNan",
            "JinHeNan",
        ];
        let aligned = align_layout(&hof, 0, &stops, raw);
        assert_eq!(aligned, TwoRecordings { first: 1, pairs: 3 });

        assert_eq!(aligned.arrival_entry(&hof, 0, "YongSheng", 0), None);
        assert_eq!(aligned.arrival_entry(&hof, 0, "HuaDuDD", 1), Some(2));
        // (even when the first stop after the terminus is spelt differently, the count still
        // lands on its unpaired arrival slot `2`, right before the first pair)
        assert_eq!(aligned.arrival_entry(&hof, 0, "UnknownStop1", 1), Some(2));
        assert_eq!(aligned.arrival_entry(&hof, 0, "DongShaZhen", 2), Some(4));
        assert_eq!(aligned.arrival_entry(&hof, 0, "Art Center", 3), Some(6));
        assert_eq!(aligned.arrival_entry(&hof, 0, "JinHeNan", 4), Some(8));
        assert_eq!(aligned.preview_entry(&hof, 0, "HuaDuDD", 1), None);
        assert_eq!(aligned.preview_entry(&hof, 0, "DongShaZhen", 2), Some(3));
        assert_eq!(aligned.preview_entry(&hof, 0, "Art Center", 3), Some(5));
        assert_eq!(aligned.preview_entry(&hof, 0, "JinHeNan", 4), Some(7));

        // (when the first paired stop has an unrelated timetable name, stop 1 still aligns `first`)
        let stops_renamed = [
            "YongSheng",
            "HuaDuDD",
            "OtherName",
            "Art Center",
            "JinHeNan",
        ];
        assert_eq!(
            align_layout(&hof, 0, &stops_renamed, raw),
            TwoRecordings { first: 1, pairs: 3 }
        );
    }

    #[test]
    fn standard_layouts_keep_their_first_entry_under_alignment() {
        let mut hof = Hof::default();
        // (Zhengzhou: terminus repeated three times, then stop 1 at entry 3)
        hof.info_busstop_lists = vec![list(&[
            "Zhan", "Zhan1", "Zhan2", "Xilu", "Xilu1", "Donglu", "Donglu1", "Nanlu", "Nanlu1",
        ])];
        let raw = layout(&hof, 0).unwrap();
        assert_eq!(raw.first, 3);
        assert_eq!(
            align_layout(&hof, 0, &["Zhan", "Xilu", "Donglu", "Nanlu"], raw),
            raw
        );
        // (505-style: duplicate terminus + welcome recording before stop 1 at entry 3)
        hof.info_busstop_lists = vec![list(&[
            "505 HY",
            "505 HY",
            "welcome19",
            "FRoad",
            "FRoad1",
            "GRoad",
            "GRoad1",
            "HRoad",
            "HRoad1",
        ])];
        let raw = layout(&hof, 0).unwrap();
        assert_eq!(raw.first, 3);
        assert_eq!(
            align_layout(&hof, 0, &["505 HY", "FRoad", "GRoad", "HRoad"], raw),
            raw
        );
    }
}
