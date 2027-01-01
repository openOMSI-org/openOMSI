//! The report at the end of a trip, laid out as the pause menu's pages: the grade and its mark,
//! the line driven stop by stop, what the mark is made of, and the timetable. It counts
//! itself up when it opens; a click or a tap takes it to the end. Settings → Gameplay → "Trip
//! summary" turns it off; the quick menu's statistics tile shows the last one again.

pub mod depot;

use glam::Vec2;
use omsi_career::eco::Eco;
use omsi_career::journey::{TripSummary, hms};
use omsi_career::score::{Grade, Part, Score};
use omsi_settings_ui::menu::{rail_button, session_button};
use omsi_ui::kit::{Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::text::Fonts;
use omsi_ui::theme::{RAIL_W, corner, th};
use omsi_ui::{Color, Rect, Weight, tr};

/// Seconds from the opening: the page is up, the bus and the mark run, all is told.
const ENTER: f32 = 0.35;
const RUN: (f32, f32) = (0.4, 1.5);
const REVEAL: f32 = 1.9;
/// When each panel starts to roll down: the grade's, the line's, the marks', the figures'.
const PANELS: [f32; 4] = [0.1, 0.25, 0.5, 0.9];
/// The pause menu's.
const VEIL: f32 = 0.72;
const GRADES: [Grade; 4] = [
    Grade::OffCourse,
    Grade::Bumpy,
    Grade::OnTrack,
    Grade::FirstClass,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Close,
    Copy,
    Save,
}

/// Rows a plugin adds to the report, shown as they are: its title, then what and how much.
pub struct Added {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

pub struct TripReport {
    pub summary: TripSummary,
    score: Score,
    /// Opened by the trip's end: it goes when the bus drives on.
    pub by_itself: bool,
    /// The timetable is shown in the marks' place.
    table: bool,
    /// The plugins' own rows, each with its title.
    pub added: Vec<Added>,
    /// What the last button did (copied, saved where).
    pub said: Option<String>,
    t: f32,
}

impl TripReport {
    pub fn new(summary: TripSummary, by_itself: bool) -> TripReport {
        TripReport {
            score: summary.score(),
            summary,
            by_itself,
            table: false,
            added: Vec::new(),
            said: None,
            t: 0.0,
        }
    }

    pub fn just_opened(&self) -> bool {
        self.t == 0.0
    }

    /// How far along (0 to 1, slowing down) what starts at `from` and takes `len` seconds is.
    fn along(&self, from: f32, len: f32) -> f32 {
        1.0 - (1.0 - ((self.t - from) / len).clamp(0.0, 1.0)).powi(3)
    }
}

fn grade_ink(grade: Grade) -> Color {
    let pal = th();
    match grade {
        Grade::FirstClass => pal.accent,
        Grade::OnTrack => pal.ok,
        Grade::Bumpy => pal.warn.mix(pal.danger, 0.5),
        Grade::OffCourse => pal.danger,
    }
}

fn status_ink(status: &str) -> Color {
    let pal = th();
    match status {
        "On time" => pal.ok,
        "Not served" => pal.danger,
        _ => pal.warn,
    }
}

/// A name or a time as it is, not looked up in the translations, cut to fit `r`.
/// `text` cut to `w`, None when it fits: a box as wide as its text may come out a rounding
/// error narrower.
fn shortened(fonts: &Fonts, text: &str, px: f32, weight: Weight, w: f32) -> Option<String> {
    (fonts.width_as_is(text, px, weight) > w + 0.5).then(|| fonts.fit(text, px, weight, w))
}

fn plain(ui: &mut Ui, text: &str, r: Rect, px: f32, weight: Weight, c: Color, align: Align) {
    let cut = shortened(&ui.fonts, text, px, weight, r.w);
    let base = r.center().y + ui.fonts.cap_height(px, weight) * 0.5;
    let x = match align {
        Align::Left => r.x,
        Align::Center => r.center().x,
        Align::Right => r.right(),
    };
    let mut painter = std::mem::take(ui.p());
    painter.text_as_is(
        &mut ui.atlas,
        &ui.fonts,
        cut.as_deref().unwrap_or(text),
        px,
        weight,
        Vec2::new(x, base),
        align,
        c,
    );
    *ui.p() = painter;
}

/// `text` broken at spaces to `width`.
fn lines(ui: &Ui, text: &str, width: f32, px: f32, weight: Weight) -> Vec<String> {
    let text = tr(text);
    let mut out: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match out.last_mut() {
            Some(line) if ui.width(&format!("{line} {word}"), px, weight) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}

/// `px`, or as much smaller as `text` needs to fit `width`.
fn fitting(ui: &Ui, text: &str, px: f32, weight: Weight, width: f32) -> f32 {
    let w = ui.width(text, px, weight);
    if w > width {
        (px * width / w).max(10.0)
    } else {
        px
    }
}

/// The report over a window of `ui.size`, `insets` (left, top, right, bottom) of which the
/// system covers.
pub fn draw(ui: &mut Ui, rep: &mut TripReport, insets: [f32; 4]) -> Option<Ask> {
    if rep.just_opened() {
        for name in ["trip-report-marks", "trip-report-stops"] {
            let id = id_of(name);
            ui.scroll.remove(&id);
            ui.scroll.remove(&(id ^ 0xabc));
        }
    }
    rep.t += ui.dt.max(1e-4);
    let up = rep.along(0.0, ENTER);
    let screen = Rect::new(0.0, 0.0, ui.size.x, ui.size.y);
    ui.solid(screen);
    ui.p().rect(screen, th().bg.alpha(VEIL * up));
    let [l, t, r, b] = insets;
    let room = Rect::new(
        l,
        t,
        (screen.w - l - r).max(0.0),
        (screen.h - t - b).max(0.0),
    );
    let phone = omsi_settings_ui::phone(ui.size, ui.input.touch);
    let ask;
    let page = if room.w >= 500.0 && room.w > room.h * 1.1 {
        let w = if phone { 198.0 } else { RAIL_W };
        ask = rail(ui, rep, room, w, (up - 1.0) * (l + w), phone);
        let pad = if phone { 14.0 } else { 32.0 };
        let top = if phone { 6.0 } else { 36.0 };
        let wide = (room.w - w - 2.0 * pad).min(1100.0);
        Rect::new(room.x + w + pad, room.y + top, wide, room.h - 2.0 * top)
    } else {
        let page = Rect::new(room.x + 14.0, room.y + 14.0, room.w - 28.0, room.h - 28.0);
        let (foot, page) = page.cut_bottom(100.0);
        ask = below(ui, rep, foot, (1.0 - up) * 140.0);
        page
    };
    let head = title(ui, rep, Rect::new(page.x, page.y, page.w - 8.0, 0.0), phone);
    let body = Rect::new(page.x, page.y + head, page.w, (page.h - head).max(0.0));
    let name = if rep.table {
        "trip-report-stops"
    } else {
        "trip-report-marks"
    };
    ui.scroll_area(name, body, &mut |ui, view| {
        let r = Rect::new(view.x, view.y, view.w - 8.0, 0.0);
        let mut y = route(ui, rep, r, phone) + 10.0;
        let at = Rect::new(r.x, r.y + y, r.w, 0.0);
        if rep.table {
            y += timetable(ui, rep, at);
        } else if at.w >= 720.0 {
            let (left, right) = at.cut_left(at.w * 0.64);
            let marks = marks(ui, rep, left, phone);
            let beside = Rect::new(right.x + 10.0, right.y, right.w - 10.0, 0.0);
            y += marks.max(figures(ui, rep, beside, phone));
        } else {
            y += marks(ui, rep, at, phone) + 10.0;
            y += figures(ui, rep, Rect::new(r.x, r.y + y, r.w, 0.0), phone);
        }
        y + 4.0
    });
    if ui.input.pressed && ui.active.is_none() && rep.t < REVEAL {
        rep.t = REVEAL;
    }
    ask
}

/// The pause menu's rail with the report's own lines, `slide` points from its place.
fn rail(
    ui: &mut Ui,
    rep: &mut TripReport,
    room: Rect,
    w: f32,
    slide: f32,
    phone: bool,
) -> Option<Ask> {
    let back = Rect::new(slide, 0.0, room.x + w, ui.size.y);
    if th().glass.is_some() {
        let pane = Rect::new(
            room.x + slide + 8.0,
            8.0,
            w - 14.0,
            (ui.size.y - 16.0).max(0.0),
        );
        ui.surface(pane, corner(14.0), th().sidebar);
    } else {
        ui.p().rect(back, th().sidebar);
    }
    let (pad, top, step, h) = if phone {
        (8.0, 6.0, 42.0, 38.0)
    } else {
        (16.0, 24.0, 60.0, 52.0)
    };
    let (x, w) = (room.x + slide + pad, w - 2.0 * pad);
    let line = |k: f32| Rect::new(x, room.y + top + k * step, w, h);
    let low = |k: f32| Rect::new(x, room.bottom() - top - k * step + step - h, w, h);
    let mut ask = None;
    let go = tr("Continue");
    if session_button(ui, "trip-report-close", "play_arrow", &go, true, line(0.0)) {
        ask = Some(Ask::Close);
    }
    for (k, name, icon, label, table) in [
        (
            1.0,
            "trip-report-overview",
            "sports_score",
            "Overview",
            false,
        ),
        (2.0, "trip-report-table", "departure_board", "Stops", true),
    ] {
        if rail_button(ui, name, icon, label, rep.table == table, line(k)) {
            rep.table = table;
        }
    }
    for (k, name, icon, label, what) in [
        (2.0, "trip-report-copy", "content_copy", "Copy", Ask::Copy),
        (1.0, "trip-report-save", "save", "Save", Ask::Save),
    ] {
        if rail_button(ui, name, icon, label, false, low(k)) {
            ask = Some(what);
        }
    }
    ask
}

/// The same lines under the page of a phone held upright.
fn below(ui: &mut Ui, rep: &mut TripReport, r: Rect, slide: f32) -> Option<Ask> {
    let r = Rect::new(r.x, r.y + slide, r.w, r.h);
    let (w, h) = (ui.size.x, ui.size.y + slide - r.y);
    ui.p().rect(Rect::new(0.0, r.y, w, h), th().sidebar);
    let mut ask = None;
    let w = (r.w - 12.0) / 3.0;
    let line = |k: f32| Rect::new(r.x + k * (w + 6.0), r.y + 8.0, w, 38.0);
    let (icon, label) = if rep.table {
        ("sports_score", "Overview")
    } else {
        ("departure_board", "Stops")
    };
    if rail_button(ui, "trip-report-table", icon, label, false, line(0.0)) {
        rep.table = !rep.table;
    }
    if rail_button(
        ui,
        "trip-report-copy",
        "content_copy",
        "Copy",
        false,
        line(1.0),
    ) {
        ask = Some(Ask::Copy);
    }
    if rail_button(ui, "trip-report-save", "save", "Save", false, line(2.0)) {
        ask = Some(Ask::Save);
    }
    let at = Rect::new(r.x, r.bottom() - 46.0, r.w, 46.0);
    let go = tr("Continue");
    if session_button(ui, "trip-report-close", "play_arrow", &go, true, at) {
        ask = Some(Ask::Close);
    }
    ask
}

/// The grade reached so far with its mark, climbing the four grades as the mark counts up, and
/// the passengers' word at the end; the height they take.
fn title(ui: &mut Ui, rep: &TripReport, r: Rect, phone: bool) -> f32 {
    let run = rep.along(RUN.0, RUN.1);
    let shown = rep.score.total as f32 * run;
    let grade = if run >= 1.0 {
        rep.score.grade
    } else {
        Grade::of(shown as f64).min(rep.score.grade)
    };
    let (pad, line, label) = if phone {
        (12.0, 18.0, 11.0)
    } else {
        (20.0, 28.0, 13.0)
    };
    let (px, h) = if phone { (24.0, 32.0) } else { (36.0, 46.0) };
    let w = (r.w - 2.0 * pad - 18.0) / 4.0;
    let named = GRADES
        .iter()
        .all(|g| ui.width(g.title(), label, Weight::Bold) <= w);
    let scale = if named { label + 11.0 } else { 4.0 };
    let tall = pad * 1.4 + h + line + 6.0 + scale;
    roll(ui, rep, Rect::new(r.x, r.y, r.w, tall), PANELS[0]);
    let r = Rect::new(r.x + pad, r.y + pad * 0.6, r.w - 2.0 * pad, 0.0);
    let small = px * 0.5;
    let of = ui.fonts.width_as_is("/100", small, Weight::Medium);
    let of = Rect::new(r.right() - of, r.y + px * 0.18, of, h);
    let ink = th().ink_muted;
    plain(ui, "/100", of, small, Weight::Medium, ink, Align::Right);
    let mark = Rect::new(of.x - px * 2.2, r.y, px * 2.2 - 4.0, h);
    let figure = format!("{shown:.0}");
    let ink = th().ink;
    plain(ui, &figure, mark, px, Weight::Bold, ink, Align::Right);
    let name = Rect::new(r.x, r.y, mark.x - r.x, h);
    let name_px = fitting(ui, grade.title(), px, Weight::Bold, name.w);
    ui.text_in(grade.title(), name, name_px, Weight::Bold, ink, Align::Left);
    let mut y = r.y + h;

    let px = if phone { 13.0 } else { 16.0 };
    let word = Rect::new(r.x, y, r.w, line);
    if let Some(said) = &rep.said {
        let ink = th().accent;
        plain(ui, said, word, px, Weight::Medium, ink, Align::Left);
    } else if let Some(mood) = rep.summary.mood() {
        let ink = th().ink_2.alpha(rep.along(REVEAL - 0.2, 0.4));
        ui.text_in(mood, word, px, Weight::Regular, ink, Align::Left);
    }
    y += line + 6.0;
    for (k, step) in GRADES.into_iter().enumerate() {
        let bar = Rect::new(r.x + k as f32 * (w + 6.0), y, w, 4.0);
        let lit = ui.anim(
            id_of(&format!("trip-report-grade-{k}")),
            if step <= grade { 1.0 } else { 0.0 },
            0.08,
        );
        let fill = th().surface_3.mix(grade_ink(grade), lit);
        ui.p().rounded(bar, 2.0, fill);
        if named {
            let (weight, ink) = if step == grade {
                (Weight::Bold, th().ink)
            } else {
                (Weight::Medium, th().ink_2)
            };
            let under = Rect::new(bar.x, y + 7.0, w, 15.0);
            ui.text_in(step.title(), under, label, weight, ink, Align::Left);
        }
    }
    ui.pop_clip();
    tall + 10.0
}

/// A panel rolling down from `from` seconds on; what is drawn is cut to it until `pop_clip`.
fn roll(ui: &mut Ui, rep: &TripReport, r: Rect, from: f32) {
    let r = Rect::new(r.x, r.y, r.w, r.h * rep.along(from, 0.5));
    if r.h > 1.0 {
        ui.panel(r);
    }
    ui.push_clip(r, th().radius);
}

/// The line, where it went, and its stops on a string: the bus runs along it and each stop
/// takes the colour of how it was served as it passes (a ring where it was not).
fn route(ui: &mut Ui, rep: &TripReport, r: Rect, phone: bool) -> f32 {
    let s = &rep.summary;
    let pad = if phone { 12.0 } else { 20.0 };
    let tall = if phone { 66.0 } else { 112.0 };
    roll(ui, rep, Rect::new(r.x, r.y, r.w, tall), PANELS[1]);
    let inner = Rect::new(r.x + pad, r.y + pad * 0.7, r.w - 2.0 * pad, 22.0);
    let mut x = inner.x;
    if !s.line.is_empty() {
        let wide = ui.fonts.width_as_is(&s.line, 13.5, Weight::Bold);
        let sign = Rect::new(x, inner.y, wide.min(inner.w * 0.4) + 14.0, 22.0);
        ui.p().rounded(sign, corner(4.0), th().accent);
        let (at, ink) = (sign.pad(7.0, 0.0), th().accent_ink);
        plain(ui, &s.line, at, 13.5, Weight::Bold, ink, Align::Center);
        x += sign.w + 10.0;
    }
    let way = match s.rows.first() {
        Some(from) if from[0] != s.terminus => format!("{} – {}", from[0], s.terminus),
        _ => s.terminus.clone(),
    };
    let to = Rect::new(x, inner.y, inner.right() - x, 22.0);
    plain(ui, &way, to, 14.5, Weight::Medium, th().ink, Align::Left);
    let mut y = inner.bottom();
    if !phone {
        let about = s.head.lines().next().unwrap_or("");
        let about: Vec<&str> = about
            .split("  |  ")
            .map(|p| p.strip_prefix("Driver ").unwrap_or(p))
            .collect();
        let at = Rect::new(inner.x, y + 4.0, inner.w, 16.0);
        let (about, ink) = (about.join(", "), th().ink_muted);
        plain(ui, &about, at, 12.0, Weight::Regular, ink, Align::Left);
        y += 20.0;
    }
    y = (y + r.y + tall) * 0.5 - 1.0;
    if s.rows.is_empty() {
        ui.pop_clip();
        return tall;
    }
    let last = s.rows.len() - 1;
    let (x0, x1) = (inner.x + 10.0, inner.right() - 10.0);
    let step = (x1 - x0) / last.max(1) as f32;
    let run = rep.along(RUN.0, RUN.1);
    let bus = x0 + (x1 - x0) * run;
    let (from, to) = (Vec2::new(x0, y), Vec2::new(x1, y));
    ui.p().line(from, to, 3.0, th().surface_3);
    ui.p().line(from, Vec2::new(bus, y), 3.0, th().ink_muted);
    let dot = (step * 0.3).clamp(2.0, 5.0);
    for (k, row) in s.rows.iter().enumerate() {
        let c = Vec2::new(x0 + step * k as f32, y);
        let reached = bus >= c.x - 0.5;
        let ink = if reached {
            status_ink(&row[4])
        } else {
            th().surface_3
        };
        ui.p().circle(c, dot + 2.0, th().surface);
        ui.p().circle(c, dot, ink);
        if reached && row[4] == "Not served" {
            ui.p().circle(c, dot * 0.5, th().surface);
        }
    }
    let ink = if run >= 1.0 {
        status_ink(&s.rows[last][4])
    } else {
        th().ink
    };
    let c = Vec2::new(bus, y);
    ui.p().circle(c, 12.0, th().surface);
    ui.icon("directions_bus", c, 20.0, ink);
    ui.pop_clip();
    tall
}

/// The marks one under the other as a settings page has its rows: what it is, what it is made
/// of, the figure. A note too long for its line goes under the name.
fn marks(ui: &mut Ui, rep: &TripReport, r: Rect, phone: bool) -> f32 {
    let (pad, line, px, small) = sizes(phone);
    let inner = Rect::new(r.x + pad, r.y + 6.0, r.w - 2.0 * pad, 0.0);
    let names = Part::ALL
        .iter()
        .map(|p| ui.width(p.title(), px, Weight::Medium))
        .fold(0.0, f32::max)
        + 16.0;
    let rows: Vec<(Part, Option<f64>, Vec<String>, f32)> = rep
        .score
        .parts
        .into_iter()
        .map(|(part, mark)| {
            let note = rep.summary.note_in(part, |s| tr(s).into_owned());
            let note = if note.is_empty() {
                tr("Nothing to judge this time").into_owned()
            } else {
                // (a figure stays on the line of its word)
                let kept = |n: &String| match n.rsplit_once(' ') {
                    Some((word, figure)) => format!("{word}\u{a0}{figure}"),
                    None => n.clone(),
                };
                note.iter().map(kept).collect::<Vec<_>>().join(", ")
            };
            if names + ui.width(&note, small, Weight::Regular) + 48.0 <= inner.w {
                return (part, mark, vec![note], line);
            }
            let note = lines(ui, &note, inner.w - 44.0, small, Weight::Regular);
            let h = 30.0 + 16.0 * note.len() as f32;
            (part, mark, note, h)
        })
        .collect();
    let advice = rep.score.weakest().map_or_else(Vec::new, |part| {
        lines(ui, part.advice(), inner.w, 13.0, Weight::Regular)
    });
    let mut tall = 12.0 + rows.iter().map(|row| row.3).sum::<f32>();
    if !advice.is_empty() {
        tall += 16.0 + 18.0 * advice.len() as f32;
    }
    roll(ui, rep, Rect::new(r.x, r.y, r.w, tall), PANELS[2]);
    let mut y = inner.y;
    for (k, (part, mark, note, h)) in rows.into_iter().enumerate() {
        if k > 0 {
            hairline(ui, inner, y);
        }
        let filled = rep.along(0.6 + 0.15 * k as f32, 0.7);
        let ink = match mark {
            None => th().ink_muted,
            Some(m) if m >= 80.0 => th().ink,
            Some(m) if m >= 50.0 => th().warn,
            _ => th().danger,
        };
        let figure = mark.map_or_else(|| "–".into(), |m| format!("{:.0}", m as f32 * filled));
        let at = Rect::new(inner.right() - 40.0, y, 40.0, h);
        plain(ui, &figure, at, 16.0, Weight::Bold, ink, Align::Right);
        let room = inner.w - 44.0;
        let (name, under) = if h == line {
            (
                Rect::new(inner.x, y, names, h),
                Rect::new(inner.x + names, y, room - names, h),
            )
        } else {
            (
                Rect::new(inner.x, y + 5.0, room, 18.0),
                Rect::new(inner.x, y + 24.0, room, 16.0),
            )
        };
        let (title, ink) = (part.title(), th().ink);
        ui.text_in(title, name, px, Weight::Medium, ink, Align::Left);
        let ink = th().ink_muted;
        for (k, words) in note.iter().enumerate() {
            let at = Rect::new(under.x, under.y + 16.0 * k as f32, under.w, under.h);
            ui.text_in(words, at, small, Weight::Regular, ink, Align::Left);
        }
        y += h;
    }
    if !advice.is_empty() {
        hairline(ui, inner, y);
        y += 8.0;
        let ink = th().ink_2.alpha(rep.along(REVEAL, 0.4));
        for line in advice {
            let at = Rect::new(inner.x, y, inner.w, 18.0);
            ui.text_in(&line, at, 13.0, Weight::Regular, ink, Align::Left);
            y += 18.0;
        }
    }
    ui.pop_clip();
    tall
}

/// A panel's margin, a row's height, and the sizes of its name and its note.
fn sizes(phone: bool) -> (f32, f32, f32, f32) {
    if phone {
        (14.0, 32.0, 14.0, 12.0)
    } else {
        (20.0, 42.0, 15.0, 13.0)
    }
}

fn hairline(ui: &mut Ui, r: Rect, y: f32) {
    ui.p()
        .rect(Rect::new(r.x, y, r.w, 1.0), th().ink.alpha(0.045));
}

/// The trip in figures; the height they take.
fn figures(ui: &mut Ui, rep: &TripReport, r: Rect, phone: bool) -> f32 {
    let s = &rep.summary;
    let mut rows: Vec<(String, String)> = Vec::new();
    let named = |label: &str| {
        let mut label = tr(label).into_owned();
        if let Some(first) = label.chars().next() {
            label.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
        }
        label
    };
    if let Some(d) = s.delay {
        let secs = d.round() as i64;
        let sign = if secs < 0 { "-" } else { "+" };
        let a = secs.abs();
        let delay = format!("{sign}{}:{:02}", a / 60, a % 60);
        rows.push((named("average delay"), delay));
    }
    if let Some(km) = s.km {
        let km = omsi_ui::units::Units::now().long_distance(km, 1);
        rows.push((named("distance"), km));
    }
    if let Some(d) = s.driven {
        rows.push((named("time driven"), hms(d)));
    }
    if let Some(t) = s.tally {
        rows.push((named("passengers"), t.stepped_in.to_string()));
        rows.extend(t.consumption().into_iter().map(|(n, v)| (named(n), v)));
    }
    let mut tall = list(ui, rep, r, phone, "", &rows);
    if let Some(eco) = s.tally.as_ref().and_then(Eco::of) {
        let gap = if tall > 0.0 { 10.0 } else { 0.0 };
        let at = Rect::new(r.x, r.y + tall + gap, r.w, 0.0);
        tall += gap + economy(ui, rep, at, phone, &eco);
    }
    for added in &rep.added {
        let gap = if tall > 0.0 { 10.0 } else { 0.0 };
        let at = Rect::new(r.x, r.y + tall + gap, r.w, 0.0);
        tall += gap + list(ui, rep, at, phone, &added.title, &added.rows);
    }
    tall
}

/// The eco mark, what it is made of, and a tip under it.
fn economy(ui: &mut Ui, rep: &TripReport, r: Rect, phone: bool, eco: &Eco) -> f32 {
    let rows: Vec<(String, String)> = (eco.rows().into_iter())
        .map(|(label, value)| (tr(label).into_owned(), value))
        .collect();
    let tall = list(ui, rep, r, phone, "", &rows);
    let Some(worst) = eco.worst else {
        return tall;
    };
    let pad = sizes(phone).0;
    let tip = lines(ui, worst.tip(), r.w - 2.0 * pad, 13.0, Weight::Regular);
    let under = Rect::new(r.x, r.y + tall + 6.0, r.w, 16.0 + 18.0 * tip.len() as f32);
    roll(ui, rep, under, PANELS[3]);
    let ink = th().ink_2.alpha(rep.along(REVEAL, 0.4));
    for (k, line) in tip.iter().enumerate() {
        let y = under.y + 8.0 + 18.0 * k as f32;
        let at = Rect::new(r.x + pad, y, r.w - 2.0 * pad, 18.0);
        ui.text_in(line, at, 13.0, Weight::Regular, ink, Align::Left);
    }
    ui.pop_clip();
    tall + 6.0 + under.h
}

/// Where a row's label and value go: a value too long for the row leaves the label the room
/// it needs, half the row at most.
fn halves(fonts: &Fonts, label: &str, value: &str, px: f32, row: Rect) -> (Rect, Rect) {
    const GAP: f32 = 10.0;
    let name = fonts.width_as_is(label, px, Weight::Regular) + GAP;
    let much = fonts.width_as_is(value, px, Weight::Medium);
    let much = much.min((row.w - name).max(row.w * 0.5));
    (
        Rect::new(row.x, row.y, row.w - much - GAP, row.h),
        Rect::new(row.right() - much, row.y, much, row.h),
    )
}

/// A panel of rows, what on the left and how much on the right, under its title if it has one.
fn list(
    ui: &mut Ui,
    rep: &TripReport,
    r: Rect,
    phone: bool,
    title: &str,
    rows: &[(String, String)],
) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    let (pad, h, px, small) = sizes(phone);
    let head = if title.is_empty() { 0.0 } else { h * 0.8 };
    let tall = 12.0 + head + h * rows.len() as f32;
    roll(ui, rep, Rect::new(r.x, r.y, r.w, tall), PANELS[3]);
    let inner = Rect::new(r.x + pad, r.y + 6.0 + head, r.w - 2.0 * pad, 0.0);
    let at = Rect::new(inner.x, r.y + 6.0, inner.w, head);
    let ink = th().ink_muted;
    plain(ui, title, at, small, Weight::Medium, ink, Align::Left);
    for (k, (label, value)) in rows.iter().enumerate() {
        let at = Rect::new(inner.x, inner.y + h * k as f32, inner.w, h);
        if k > 0 || head > 0.0 {
            hairline(ui, inner, at.y);
        }
        let (name, much) = halves(&ui.fonts, label, value, px, at);
        let ink = th().ink_2;
        plain(ui, label, name, px, Weight::Regular, ink, Align::Left);
        plain(ui, value, much, px, Weight::Medium, th().ink, Align::Right);
    }
    ui.pop_clip();
    tall
}

/// Every stop with its times planned and driven.
fn timetable(ui: &mut Ui, rep: &TripReport, r: Rect) -> f32 {
    let tall = 24.0 + 26.0 * rep.summary.rows.len() as f32 + 16.0;
    roll(ui, rep, Rect::new(r.x, r.y, r.w, tall), PANELS[2]);
    let r = Rect::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, 0.0);
    let mut fixed = vec![(1, "Plan", 64.0), (2, "Actual", 64.0), (3, "Diff", 72.0)];
    if r.w >= 470.0 {
        fixed.push((4, "Status", 96.0));
    }
    if r.w >= 580.0 {
        fixed.push((5, "Odometer", 88.0));
    }
    let name_w = r.w - 6.0 - fixed.iter().map(|c| c.2).sum::<f32>();
    let ink = th().ink_muted;
    let head = Rect::new(r.x + 18.0, r.y, name_w - 24.0, 22.0);
    ui.text_in("Bus stop", head, 11.5, Weight::Medium, ink, Align::Left);
    let mut x = r.x + name_w;
    for (_, title, w) in &fixed {
        let at = Rect::new(x, r.y, *w, 22.0);
        ui.text_in(title, at, 11.5, Weight::Medium, ink, Align::Right);
        x += w;
    }
    let mut y = r.y + 24.0;
    let h = 26.0;
    for (k, row) in rep.summary.rows.iter().enumerate() {
        let line = Rect::new(r.x, y, r.w, h);
        y += h;
        if !ui.rect_visible(line) {
            continue;
        }
        if k % 2 == 0 {
            ui.p().rounded(line, 5.0, th().ink.alpha(0.04));
        }
        let status = status_ink(&row[4]);
        ui.p()
            .circle(Vec2::new(r.x + 9.0, line.center().y), 3.5, status);
        let name = Rect::new(r.x + 18.0, line.y, name_w - 24.0, h);
        plain(
            ui,
            &row[0],
            name,
            12.5,
            Weight::Medium,
            th().ink,
            Align::Left,
        );
        let mut x = r.x + name_w;
        for (c, _, w) in &fixed {
            let at = Rect::new(x, line.y, *w, h);
            let ink = if matches!(c, 3 | 4) {
                status
            } else {
                th().ink_2
            };
            if *c == 4 {
                ui.text_in(&row[4], at, 12.0, Weight::Medium, ink, Align::Right);
            } else {
                plain(ui, &row[*c], at, 12.0, Weight::Regular, ink, Align::Right);
            }
            x += w;
        }
    }
    ui.pop_clip();
    tall
}

#[cfg(test)]
mod tests;
