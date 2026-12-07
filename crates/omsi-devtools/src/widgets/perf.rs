//! The performance widgets: the frame (overview), the CPU stages, the GPU passes, the
//! memory and the game's counters, and the small readout in the corner (`perf.hud`).

use glam::Vec2;
use omsi_ui::kit::Ui;
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Color, Rect, Weight};

use super::{Ctx, LINE, PX, buttons, cells, empty, graph, heading, kv, rows};
use crate::perf::{PARTS, Perf, Track};
use crate::vars::Vars;

pub fn part_colour(k: usize) -> Color {
    let [r, g, b] = PARTS[k].1;
    Color::rgba(r, g, b, 1.0)
}

/// The frames as stacked bars, each part in its colour, with lines at 60 and 30 fps.
pub fn frame_bars(ui: &mut Ui, perf: &Perf, r: Rect) {
    ui.p().rounded(r, 4.0, th().surface_2);
    let n = perf.frames.len().min(r.w.max(1.0) as usize);
    if n == 0 {
        return;
    }
    let s = perf.summary();
    let top = (s.p99 * 1.25).max(20.0) / 1000.0;
    let bw = r.w / n as f32;
    for (k, f) in perf.frames.iter().skip(perf.frames.len() - n).enumerate() {
        let x = r.x + k as f32 * bw;
        let mut y = r.bottom();
        for (p, secs) in f.parts.iter().enumerate() {
            let h = (secs / top).min(1.0) * r.h;
            if h <= 0.0 {
                continue;
            }
            let h = h.min(y - r.y);
            y -= h;
            ui.p()
                .rect(Rect::new(x, y, bw.max(1.0), h), part_colour(p).alpha(0.85));
        }
    }
    for (ms, label) in [(16.667f32, "60"), (33.333, "30")] {
        let fy = r.bottom() - (ms / 1000.0 / top) * r.h;
        if fy > r.y {
            ui.p().line(
                Vec2::new(r.x, fy),
                Vec2::new(r.right(), fy),
                1.0,
                th().text_faint.alpha(0.6),
            );
            ui.text_in(
                label,
                Rect::new(r.right() - 24.0, fy - 14.0, 22.0, 12.0),
                10.0,
                Weight::Medium,
                th().text_faint,
                Align::Right,
            );
        }
    }
}

/// The parts' averages with their colours, one per line.
fn legend(ui: &mut Ui, perf: &Perf, r: Rect, y: &mut f32) {
    let avg = perf.parts_avg(120);
    for (k, (name, _)) in PARTS.iter().enumerate() {
        let row = Rect::new(r.x, *y, r.w, LINE - 2.0);
        ui.p()
            .rounded(Rect::new(row.x, row.y + 6.0, 8.0, 8.0), 2.0, part_colour(k));
        ui.text_in(
            name,
            Rect::new(row.x + 14.0, row.y, row.w * 0.6, row.h),
            PX,
            Weight::Regular,
            th().text_soft,
            Align::Left,
        );
        ui.text_in(
            &format!("{:.2} ms", avg[k]),
            row,
            PX,
            Weight::Medium,
            th().text,
            Align::Right,
        );
        *y += LINE - 2.0;
    }
}

pub fn overview(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let rec = if c.perf.recording().is_some() {
        "Stop recording"
    } else {
        "Record CSV"
    };
    let pause = if c.perf.paused { "Resume" } else { "Pause" };
    match buttons(
        ui,
        "perf-b",
        r,
        &mut y,
        &[rec, "Reset", pause, "Copy report", "Print"],
    ) {
        Some(0) => c.run.push(if c.perf.recording().is_some() {
            "perf stop".into()
        } else {
            "perf record".into()
        }),
        Some(1) => c.run.push("perf reset".into()),
        Some(2) => c.run.push("perf pause".into()),
        Some(3) => c.clipboard = Some(c.perf.report()),
        Some(4) => c.run.push("perf print".into()),
        _ => {}
    }
    let s = c.perf.summary();
    let head = format!(
        "{:.0} fps   {:.2} ms   1% low {:.0} fps",
        s.fps, s.avg_ms, s.low1
    );
    ui.text_in(
        &head,
        Rect::new(r.x, y, r.w, 24.0),
        17.0,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    y += 26.0;
    let pct = format!(
        "p50 {:.2}   p95 {:.2}   p99 {:.2}   max {:.2} ms",
        s.p50, s.p95, s.p99, s.max
    );
    ui.text_in(
        &pct,
        Rect::new(r.x, y, r.w, LINE),
        PX,
        Weight::Regular,
        th().text_soft,
        Align::Left,
    );
    y += LINE + 2.0;
    frame_bars(ui, c.perf, Rect::new(r.x, y, r.w, 110.0));
    y += 118.0;
    legend(ui, c.perf, r, &mut y);
    y += 6.0;
    if let Some(f) = c.perf.frames.back() {
        kv(ui, r, &mut y, "Draw batches", &f.batches.to_string());
        kv(ui, r, &mut y, "Instances", &f.instances.to_string());
    }
    kv(
        ui,
        r,
        &mut y,
        "Frames counted",
        &c.perf.total_frames.to_string(),
    );
    if let Some(p) = c.perf.recording() {
        kv(ui, r, &mut y, "Recording to", &p.display().to_string());
    }
    let mut x = Rect::new(r.x, y + 4.0, r.w.min(320.0), LINE + 4.0);
    super::var_control(
        ui,
        c.vars,
        "perf.gpu_timers",
        "Time GPU passes (next start)",
        x,
    );
    x.y += LINE + 8.0;
    super::var_control(ui, c.vars, "perf.hud", "Corner readout", x);
    y = x.y + LINE + 12.0;
    heading(ui, r, &mut y, "Stutters");
    if c.perf.stutters.is_empty() {
        empty(ui, Rect::new(r.x, y, r.w, LINE), "None yet");
        return;
    }
    let list: Vec<_> = c.perf.stutters.iter().rev().cloned().collect();
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE));
    rows(ui, "perf-stutters", area, list.len(), &mut |ui, k, row| {
        let st = &list[k];
        let t = format!("{:.1} s", st.at);
        let ms = format!("{:.1} ms", st.ms);
        cells(
            ui,
            row,
            &[
                (0.25, &t, Align::Left),
                (0.25, &ms, Align::Right),
                (0.5, PARTS[st.part].0, Align::Left),
            ],
            false,
        );
    });
}

/// A table of tracks (name, last, average, peak in the last second).
fn tracks(ui: &mut Ui, name: &str, r: Rect, list: &[(String, Track)], unit: &str) {
    cells(
        ui,
        Rect::new(r.x, r.y, r.w, LINE),
        &[
            (0.46, "Name", Align::Left),
            (0.18, "Last", Align::Right),
            (0.18, "Average", Align::Right),
            (0.18, "Peak", Align::Right),
        ],
        true,
    );
    let area = Rect::new(r.x, r.y + LINE, r.w, (r.h - LINE).max(LINE));
    rows(ui, name, area, list.len(), &mut |ui, k, row| {
        let (n, t) = &list[k];
        let f = |v: f64| format!("{v:.3}{unit}");
        cells(
            ui,
            row,
            &[
                (0.46, n, Align::Left),
                (0.18, &f(t.last), Align::Right),
                (0.18, &f(t.avg), Align::Right),
                (0.18, &f(t.peak), Align::Right),
            ],
            false,
        );
        ui.tooltip(row, n);
    });
}

pub fn cpu(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let cores: Vec<f32> = c.perf.cpu.iter().copied().collect();
    let now = cores.last().copied().unwrap_or(0.0);
    kv(
        ui,
        r,
        &mut y,
        "Process CPU (cores busy)",
        &format!("{now:.2}"),
    );
    let top = cores.iter().copied().fold(1.0f32, f32::max);
    graph(
        ui,
        Rect::new(r.x, y, r.w, 60.0),
        &cores,
        top,
        part_colour(0),
    );
    y += 68.0;
    let mut list: Vec<(String, Track)> = c
        .perf
        .stages
        .iter()
        .map(|(k, t)| (k.to_string(), *t))
        .collect();
    list.sort_by(|a, b| b.1.avg.total_cmp(&a.1.avg));
    if list.is_empty() {
        empty(ui, Rect::new(r.x, y, r.w, LINE), "No stages timed yet");
        return;
    }
    tracks(
        ui,
        "perf-cpu",
        Rect::new(r.x, y, r.w, r.bottom() - y),
        &list,
        "",
    );
}

pub fn gpu(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let x = Rect::new(r.x, y, r.w.min(340.0), LINE + 4.0);
    super::var_control(
        ui,
        c.vars,
        "perf.gpu_timers",
        "Time GPU passes (next start)",
        x,
    );
    y += LINE + 10.0;
    if c.perf.gpu.is_empty() {
        let text = if c.vars.on("perf.gpu_timers") {
            "No GPU times yet: the timers start with the next start of the game, if the GPU has them."
        } else {
            "The GPU passes are not timed. Switch the timers on and start the game again."
        };
        ui.paragraph(
            text,
            Vec2::new(r.x, y),
            r.w,
            PX,
            Weight::Regular,
            th().text_dim,
        );
        return;
    }
    let total: f64 = c.perf.gpu.values().map(|t| t.avg).sum();
    kv(
        ui,
        r,
        &mut y,
        "All passes (average)",
        &format!("{total:.2} ms"),
    );
    let mut list: Vec<(String, Track)> = c.perf.gpu.iter().map(|(k, t)| (k.clone(), *t)).collect();
    list.sort_by(|a, b| b.1.avg.total_cmp(&a.1.avg));
    tracks(
        ui,
        "perf-gpu",
        Rect::new(r.x, y, r.w, r.bottom() - y),
        &list,
        "",
    );
}

pub fn memory(ui: &mut Ui, c: &mut Ctx, r: Rect) {
    let mut y = r.y;
    let rss: Vec<f32> = c.perf.rss.iter().copied().collect();
    match rss.last() {
        Some(m) => kv(
            ui,
            r,
            &mut y,
            "Resident memory",
            &format!("{m:.0} MB (peak {:.0} MB)", c.perf.rss_peak),
        ),
        None => kv(ui, r, &mut y, "Resident memory", "not known on this system"),
    }
    let top = rss.iter().copied().fold(1.0f32, f32::max) * 1.1;
    graph(ui, Rect::new(r.x, y, r.w, 70.0), &rss, top, part_colour(1));
    y += 78.0;
    heading(ui, r, &mut y, "Counters");
    let list: Vec<(String, Track)> = c
        .perf
        .counters
        .iter()
        .map(|(k, t)| (k.clone(), *t))
        .collect();
    if list.is_empty() {
        empty(
            ui,
            Rect::new(r.x, y, r.w, LINE),
            "The game has given no counters yet",
        );
        return;
    }
    let area = Rect::new(r.x, y, r.w, (r.bottom() - y).max(LINE));
    rows(ui, "perf-counters", area, list.len(), &mut |ui, k, row| {
        let (n, t) = &list[k];
        let v = crate::vars::fmt_float(t.last);
        cells(
            ui,
            row,
            &[(0.6, n, Align::Left), (0.4, &v, Align::Right)],
            false,
        );
    });
}

/// The corner readout: fps and frame time, and with `detailed` the parts and a graph.
pub fn hud(ui: &mut Ui, vars: &Vars, perf: &Perf) {
    let mode = vars.get("perf.hud").unwrap_or("off");
    if mode == "off" {
        return;
    }
    let s = perf.summary();
    let detailed = mode == "detailed";
    let w = if detailed { 250.0 } else { 150.0 };
    let h = if detailed {
        52.0 + 8.0 * 16.0 + 50.0
    } else {
        44.0
    };
    let top = 34.0;
    let r = Rect::new(ui.size.x - w - 10.0, top, w, h);
    ui.p().rounded(r, 6.0, th().bg.alpha(0.78));
    let last = perf.frames.back().map_or(0.0, |f| f.dt * 1000.0);
    ui.text_in(
        &format!("{:.0} fps", s.fps),
        Rect::new(r.x + 10.0, r.y + 4.0, w - 20.0, 20.0),
        15.0,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    ui.text_in(
        &format!("{last:.1} ms"),
        Rect::new(r.x + 10.0, r.y + 4.0, w - 20.0, 20.0),
        13.0,
        Weight::Medium,
        th().text_soft,
        Align::Right,
    );
    ui.text_in(
        &format!("p99 {:.1}  low {:.0}", s.p99, s.low1),
        Rect::new(r.x + 10.0, r.y + 22.0, w - 20.0, 18.0),
        11.0,
        Weight::Regular,
        th().text_dim,
        Align::Left,
    );
    if !detailed {
        return;
    }
    let avg = perf.parts_avg(60);
    let mut y = r.y + 46.0;
    for (k, (name, _)) in PARTS.iter().enumerate() {
        ui.p().rounded(
            Rect::new(r.x + 10.0, y + 4.0, 7.0, 7.0),
            2.0,
            part_colour(k),
        );
        ui.text_in(
            name,
            Rect::new(r.x + 22.0, y, w - 90.0, 16.0),
            11.0,
            Weight::Regular,
            th().text_soft,
            Align::Left,
        );
        ui.text_in(
            &format!("{:.2}", avg[k]),
            Rect::new(r.x + 10.0, y, w - 20.0, 16.0),
            11.0,
            Weight::Medium,
            th().text,
            Align::Right,
        );
        y += 16.0;
    }
    frame_bars(ui, perf, Rect::new(r.x + 8.0, y + 4.0, w - 16.0, 42.0));
}
