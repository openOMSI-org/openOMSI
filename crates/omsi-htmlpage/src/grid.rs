//! `display: grid`: explicit tracks (`px`, `%`, `fr`, `auto`, `repeat()`), gaps, and items
//! placed by `grid-column` / `grid-row` or filled in row by row.

use crate::layout::*;
use crate::style::*;
use omsi_htmlengine::text::split_top;

/// Where an item sits on one axis: the track it starts in (0-based, `None`: wherever it fits)
/// and how many it covers.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GridPos {
    pub(crate) start: Option<usize>,
    pub(crate) span: usize,
}

/// `grid-column: 3`, `3 / 5`, `span 2`, `2 / span 2`.
pub(crate) fn parse_pos(v: &str) -> GridPos {
    let mut parts = v.split('/').map(str::trim);
    let a = parts.next().unwrap_or("");
    let b = parts.next();
    let span = |s: &str| {
        s.strip_prefix("span")
            .and_then(|n| n.trim().parse::<usize>().ok())
    };
    let line = |s: &str| s.parse::<usize>().ok().filter(|&n| n > 0);
    let start = line(a).map(|n| n - 1);
    let span = span(a)
        .or_else(|| b.and_then(span))
        .or_else(|| Some(b.and_then(line)?.saturating_sub(line(a)?)))
        .unwrap_or(1);
    GridPos {
        start,
        span: span.max(1),
    }
}

#[derive(Clone, Copy)]
enum Track {
    Fixed(f32),
    Fr(f32),
    Auto,
}

/// A track list: its items split at spaces outside brackets, `repeat(n, ...)` written out.
fn tracks(v: &str, base: f32, u: &Units) -> Vec<Track> {
    let mut out = Vec::new();
    for t in split_top(v) {
        if let Some(body) = t.strip_prefix("repeat(").and_then(|s| s.strip_suffix(')')) {
            if let Some((n, list)) = body.split_once(',') {
                let inner = tracks(list.trim(), base, u);
                for _ in 0..n.trim().parse::<usize>().unwrap_or(1).min(100) {
                    out.extend(inner.iter().copied());
                }
            }
        } else if let Some(n) = t.strip_suffix("fr").and_then(|n| n.parse::<f32>().ok()) {
            out.push(Track::Fr(n));
        } else if t == "auto" || t == "min-content" || t == "max-content" {
            out.push(Track::Auto);
        } else if let Some(l) = parse_len(t, u) {
            out.push(Track::Fixed(l.px(base)));
        }
    }
    out
}

/// The tracks' sizes: fixed ones as written, `auto` ones as large as `natural` says, and the
/// `fr` ones sharing what is left of `avail` (without it they are `auto` too).
fn sizes(t: &[Track], avail: Option<f32>, gap: f32, natural: impl Fn(usize) -> f32) -> Vec<f32> {
    let mut out: Vec<f32> = t
        .iter()
        .enumerate()
        .map(|(i, t)| match t {
            Track::Fixed(px) => *px,
            Track::Auto => natural(i),
            Track::Fr(_) if avail.is_none() => natural(i),
            Track::Fr(_) => 0.0,
        })
        .collect();
    if let Some(avail) = avail {
        let frs: f32 = t
            .iter()
            .map(|t| if let Track::Fr(n) = t { *n } else { 0.0 })
            .sum();
        if frs > 0.0 {
            let used: f32 = out.iter().sum::<f32>() + gap * t.len().saturating_sub(1) as f32;
            for (i, t) in t.iter().enumerate() {
                if let Track::Fr(n) = t {
                    out[i] = (avail - used).max(0.0) * n / frs;
                }
            }
        } else {
            // with no `fr` to take it, the `auto` tracks share what is left over
            let autos = t.iter().filter(|t| matches!(t, Track::Auto)).count();
            let used: f32 = out.iter().sum::<f32>() + gap * t.len().saturating_sub(1) as f32;
            if autos > 0 {
                for (i, t) in t.iter().enumerate() {
                    if matches!(t, Track::Auto) {
                        out[i] += (avail - used).max(0.0) / autos as f32;
                    }
                }
            }
        }
    }
    out
}

struct Cell {
    node: usize,
    st: Style,
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

/// The first track's offset and the length of `span` tracks from `start`.
fn extent(sizes: &[f32], gap: f32, start: usize, span: usize) -> (f32, f32) {
    let at: f32 = sizes.iter().take(start).map(|s| s + gap).sum();
    let len: f32 =
        sizes.iter().skip(start).take(span).sum::<f32>() + gap * span.saturating_sub(1) as f32;
    (at, len)
}

impl Layouter<'_> {
    /// The children of a grid container laid out: the boxes, the height they use, and the
    /// absolute boxes among them.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn grid_layout(
        &self,
        idx: usize,
        st: &Style,
        cx: f32,
        top: f32,
        content_w: f32,
        definite_h: Option<f32>,
    ) -> (Vec<Item>, f32, Vec<Pend>) {
        let u = self.units(st);
        let gap_row = st.gap_len[0].px(definite_h.unwrap_or(0.0));
        let gap_col = st.gap_len[1].px(content_w);
        let mut cols = tracks(&st.grid_cols, content_w, &u);
        if cols.is_empty() {
            cols.push(Track::Fr(1.0));
        }
        let mut rows = tracks(&st.grid_rows, definite_h.unwrap_or(0.0), &u);

        let mut pend: Vec<Pend> = Vec::new();
        let mut cells: Vec<Cell> = Vec::new();
        let mut taken: std::collections::HashSet<(usize, usize)> = Default::default();
        let (mut at_row, mut at_col) = (0, 0);
        let mut kids: Vec<(usize, Style)> = Vec::new();
        for &k in &self.dom.nodes[idx].kids {
            if self.dom.nodes[k].text.is_some() {
                continue;
            }
            let cs = self.style_of(k, st);
            if cs.none {
                continue;
            }
            if cs.position >= 2 {
                pend.push(Pend {
                    node: k,
                    parent: st.clone(),
                    sx: cx,
                    sy: top,
                    fixed: cs.position == 3,
                });
                continue;
            }
            kids.push((k, cs));
        }
        kids.sort_by_key(|(_, s)| s.order);
        for (k, cs) in kids {
            let cspan = cs.grid_col.span.max(1).min(cols.len());
            let rspan = cs.grid_row.span.max(1);
            let (mut row, mut col) = (
                cs.grid_row.start.unwrap_or(at_row),
                cs.grid_col.start.unwrap_or(at_col),
            );
            let fits = |r: usize, c: usize, taken: &std::collections::HashSet<(usize, usize)>| {
                c + cspan <= cols.len()
                    && (r..r + rspan).all(|r| (c..c + cspan).all(|c| !taken.contains(&(r, c))))
            };
            // an item with no place (or only one side of it) takes the next free one
            while (cs.grid_col.start.is_none() || cs.grid_row.start.is_none())
                && !fits(row, col, &taken)
            {
                if cs.grid_col.start.is_some() {
                    row += 1;
                } else if col + cspan < cols.len() {
                    col += 1;
                } else if cs.grid_row.start.is_some() {
                    break;
                } else {
                    col = 0;
                    row += 1;
                }
            }
            for r in row..row + rspan {
                for c in col..col + cspan {
                    taken.insert((r, c));
                }
            }
            if cs.grid_col.start.is_none() && cs.grid_row.start.is_none() {
                (at_row, at_col) = (row, col);
            }
            cells.push(Cell {
                node: k,
                st: cs,
                row,
                col,
                rows: rspan,
                cols: cspan,
            });
        }
        let used_rows = cells.iter().map(|c| c.row + c.rows).max().unwrap_or(0);
        while rows.len() < used_rows {
            rows.push(Track::Auto);
        }
        // (`grid-column: 5` past the written columns makes more of them)
        let used_cols = cells.iter().map(|c| c.col + c.cols).max().unwrap_or(0);
        while cols.len() < used_cols {
            cols.push(Track::Auto);
        }

        let widths = sizes(&cols, Some(content_w), gap_col, |i| {
            cells
                .iter()
                .filter(|c| c.col == i && c.cols == 1)
                .map(|c| {
                    let s = &c.st;
                    self.max_content(c.node, st)
                        + s.padding[1]
                        + s.padding[3]
                        + s.bw[1]
                        + s.bw[3]
                        + s.margin[1]
                        + s.margin[3]
                })
                .fold(0.0, f32::max)
                .ceil()
        });
        let build = |c: &Cell, area_w: f32, area_h: Option<f32>| {
            let s = &c.st;
            let [mt, mr, mb, ml] = s.margin;
            let justify = s.justify_self.unwrap_or(st.justify_items);
            let align = s.align_self.unwrap_or(st.align_items);
            let extra_w = s.padding[1] + s.padding[3] + s.bw[1] + s.bw[3];
            let extra_h = s.padding[0] + s.padding[2] + s.bw[0] + s.bw[2];
            let force_w = if s.width.is_some() {
                None
            } else if justify == 0 {
                Some((area_w - ml - mr - extra_w).max(0.0))
            } else {
                Some(
                    self.max_content(c.node, st)
                        .ceil()
                        .min((area_w - ml - mr - extra_w).max(0.0)),
                )
            };
            let force_h = match area_h {
                Some(h) if align == 0 && s.height.is_none() => {
                    Some((h - mt - mb - extra_h).max(0.0))
                }
                _ => None,
            };
            self.build_x(
                c.node,
                st,
                0.0,
                0.0,
                area_w,
                area_h.unwrap_or(0.0),
                force_w,
                force_h,
            )
        };
        let heights = sizes(&rows, definite_h, gap_row, |i| {
            cells
                .iter()
                .filter(|c| c.row == i && c.rows == 1)
                .map(|c| {
                    let b = build(c, extent(&widths, gap_col, c.col, c.cols).1, None);
                    b.rect[3] + c.st.margin[0] + c.st.margin[2]
                })
                .fold(0.0, f32::max)
        });

        let mut items = Vec::new();
        for c in &cells {
            let (x, w) = extent(&widths, gap_col, c.col, c.cols);
            let (y, h) = extent(&heights, gap_row, c.row, c.rows);
            let mut b = build(c, w, Some(h));
            let [mt, mr, mb, ml] = c.st.margin;
            let free_w = (w - b.rect[2] - ml - mr).max(0.0);
            let free_h = (h - b.rect[3] - mt - mb).max(0.0);
            let lead = |code: u8, free: f32| match code {
                2 => free,
                3 => free / 2.0,
                _ => 0.0,
            };
            let bx = cx + x + ml + lead(c.st.justify_self.unwrap_or(st.justify_items), free_w);
            let by = top + y + mt + lead(c.st.align_self.unwrap_or(st.align_items), free_h);
            let (dx, dy) = (bx - b.rect[0], by - b.rect[1]);
            shift(&mut b, dx, dy);
            pend.append(&mut b.pending);
            items.push(Item::Block(b));
        }
        let used = extent(&heights, gap_row, 0, heights.len()).1;
        (items, definite_h.unwrap_or(used), pend)
    }
}
