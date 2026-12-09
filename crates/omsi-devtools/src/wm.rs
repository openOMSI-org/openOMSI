//! The tools' windows: moved by their title, resized at their corner, collapsed to their
//! title, closed, seen through, and joined into tabs by dropping one title on another. The
//! layout (where each is, open or not, its tabs) is kept in `layout.cfg`.

use glam::Vec2;
use omsi_ui::kit::{Ui, id_of};
use omsi_ui::paint::Align;
use omsi_ui::theme::th;
use omsi_ui::{Color, Rect, Weight};

pub const TITLE: f32 = 26.0;
const GRIP: f32 = 14.0;
pub const MIN: Vec2 = Vec2::new(240.0, 120.0);
/// How far a tab is dragged off its strip before it comes off as a window of its own.
const UNDOCK: f32 = 24.0;
/// The opacities the title's menu offers.
pub const OPACITIES: [f32; 5] = [1.0, 0.9, 0.75, 0.6, 0.4];

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub id: String,
    pub title: String,
    pub rect: Rect,
    pub open: bool,
    pub collapsed: bool,
    pub opacity: f32,
    /// The tab group it is in (its windows share one frame).
    pub group: Option<u32>,
    pub z: u32,
}

#[derive(Clone, Copy, Debug)]
enum DragKind {
    Move(Vec2),
    Resize(Vec2, Rect),
    /// A tab being dragged along or off its strip, from where it was taken.
    Tab(Vec2),
}

#[derive(Clone, Debug)]
struct Drag {
    id: String,
    kind: DragKind,
}

#[derive(Default)]
pub struct Wm {
    pub wins: Vec<Win>,
    /// Each tab group's tab shown.
    pub active: std::collections::BTreeMap<u32, String>,
    drag: Option<Drag>,
    next_z: u32,
    next_group: u32,
    /// The title menu open: window, where.
    menu: Option<(String, Vec2)>,
    /// The layout changed since it was saved.
    pub dirty: bool,
    /// The frame the mouse is over (for the others it is moved away while they are drawn).
    hover_frame: Option<String>,
    /// Where the bar ends (windows keep below it when placed).
    pub top: f32,
    /// Windows opened since the last frame: placed wholly on the screen when drawn.
    fresh: Vec<String>,
}

/// One frame on the screen: a window, or the tabs of a group.
struct FrameOf {
    /// The window whose rect, opacity and state the frame has (the tab shown).
    lead: String,
    members: Vec<String>,
    z: u32,
}

impl Wm {
    /// Add a window kind (closed, at a place of its own) unless the layout already has it.
    pub fn register(&mut self, id: &str, title: &str, size: Vec2) {
        if let Some(w) = self.wins.iter_mut().find(|w| w.id == id) {
            w.title = title.to_string();
            return;
        }
        let k = self.wins.len() as f32;
        self.wins.push(Win {
            id: id.to_string(),
            title: title.to_string(),
            rect: Rect::new(
                40.0 + 28.0 * (k % 10.0),
                60.0 + 28.0 * (k % 10.0),
                size.x,
                size.y,
            ),
            open: false,
            collapsed: false,
            opacity: 1.0,
            group: None,
            z: 0,
        });
    }

    pub fn get(&self, id: &str) -> Option<&Win> {
        self.wins.iter().find(|w| w.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Win> {
        self.wins.iter_mut().find(|w| w.id == id)
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.get(id).is_some_and(|w| w.open)
    }

    /// Open window `id` on top (its tab shown, when it is in a group).
    pub fn open(&mut self, id: &str) -> bool {
        self.next_z += 1;
        let z = self.next_z;
        let Some(w) = self.get_mut(id) else {
            return false;
        };
        w.open = true;
        w.collapsed = false;
        w.z = z;
        if let Some(g) = w.group {
            self.active.insert(g, id.to_string());
            let members: Vec<String> = self.group_members(g);
            for m in members {
                if let Some(o) = self.get_mut(&m) {
                    o.open = true;
                    o.z = z;
                }
            }
        }
        self.fresh.push(id.to_string());
        self.dirty = true;
        true
    }

    /// Close window `id` (a tab: only it leaves the group's frame).
    pub fn close(&mut self, id: &str) {
        let group = self.get(id).and_then(|w| w.group);
        if let Some(w) = self.get_mut(id) {
            w.open = false;
        }
        if let Some(g) = group {
            if self.active.get(&g).is_some_and(|a| a == id) {
                if let Some(next) = self
                    .group_members(g)
                    .into_iter()
                    .find(|m| m != id && self.is_open(m))
                {
                    self.active.insert(g, next);
                }
            }
        }
        self.dirty = true;
    }

    pub fn toggle(&mut self, id: &str) {
        if self.is_open(id) && !self.covered(id) {
            self.close(id);
        } else {
            self.open(id);
        }
    }

    /// A tab of a group that is not the one shown.
    fn covered(&self, id: &str) -> bool {
        self.get(id)
            .and_then(|w| w.group)
            .and_then(|g| self.active.get(&g))
            .is_some_and(|a| a != id)
    }

    fn group_members(&self, g: u32) -> Vec<String> {
        self.wins
            .iter()
            .filter(|w| w.group == Some(g))
            .map(|w| w.id.clone())
            .collect()
    }

    /// Join `id` to the frame of `onto` as a tab (shown).
    pub fn join(&mut self, id: &str, onto: &str) {
        if id == onto {
            return;
        }
        let g = match self.get(onto).and_then(|w| w.group) {
            Some(g) => g,
            None => {
                self.next_group += 1;
                let g = self.next_group;
                if let Some(o) = self.get_mut(onto) {
                    o.group = Some(g);
                }
                g
            }
        };
        let (rect, z, opacity) = self.get(onto).map(|o| (o.rect, o.z, o.opacity)).unwrap_or((
            Rect::new(0.0, 0.0, 400.0, 300.0),
            0,
            1.0,
        ));
        // (a window that was itself a group brings its tabs along)
        let from: Vec<String> = match self.get(id).and_then(|w| w.group) {
            Some(old) => self.group_members(old),
            None => vec![id.to_string()],
        };
        for m in &from {
            if let Some(w) = self.get_mut(m) {
                w.group = Some(g);
                w.rect = rect;
                w.z = z;
                w.opacity = opacity;
                w.open = w.open || m == id;
            }
        }
        self.active.insert(g, id.to_string());
        self.tidy_groups();
        self.dirty = true;
    }

    /// Take `id` out of its group, as a window of its own at `at`.
    pub fn undock(&mut self, id: &str, at: Vec2) {
        self.next_z += 1;
        let z = self.next_z;
        let Some(w) = self.get_mut(id) else { return };
        w.group = None;
        w.rect.x = at.x;
        w.rect.y = at.y;
        w.z = z;
        self.tidy_groups();
        self.dirty = true;
    }

    /// Groups of one are no groups; each group shows one of its open tabs.
    fn tidy_groups(&mut self) {
        let mut count: std::collections::BTreeMap<u32, usize> = Default::default();
        for w in &self.wins {
            if let Some(g) = w.group {
                *count.entry(g).or_default() += 1;
            }
        }
        for w in &mut self.wins {
            if let Some(g) = w.group {
                if count[&g] < 2 {
                    w.group = None;
                }
            }
        }
        let groups: Vec<u32> = count.keys().copied().filter(|g| count[g] >= 2).collect();
        self.active.retain(|g, _| groups.contains(g));
        for g in groups {
            let members = self.group_members(g);
            let ok = self
                .active
                .get(&g)
                .is_some_and(|a| members.contains(a) && self.is_open(a));
            if !ok {
                if let Some(m) = members.iter().find(|m| self.is_open(m)).or(members.first()) {
                    self.active.insert(g, m.clone());
                }
            }
        }
    }

    fn frames(&self) -> Vec<FrameOf> {
        let mut out: Vec<FrameOf> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for w in self.wins.iter().filter(|w| w.open) {
            match w.group {
                None => out.push(FrameOf {
                    lead: w.id.clone(),
                    members: vec![w.id.clone()],
                    z: w.z,
                }),
                Some(g) if seen.insert(g) => {
                    let members: Vec<String> = self
                        .wins
                        .iter()
                        .filter(|o| o.group == Some(g) && o.open)
                        .map(|o| o.id.clone())
                        .collect();
                    let lead = self
                        .active
                        .get(&g)
                        .filter(|a| members.contains(a))
                        .cloned()
                        .unwrap_or_else(|| members[0].clone());
                    let z = self
                        .wins
                        .iter()
                        .filter(|o| o.group == Some(g))
                        .map(|o| o.z)
                        .max()
                        .unwrap_or(0);
                    out.push(FrameOf { lead, members, z });
                }
                Some(_) => {}
            }
        }
        out.sort_by_key(|f| f.z);
        out
    }

    fn raise(&mut self, id: &str) {
        self.next_z += 1;
        let z = self.next_z;
        let group = self.get(id).and_then(|w| w.group);
        for w in &mut self.wins {
            if w.id == id || (group.is_some() && w.group == group) {
                w.z = z;
            }
        }
    }

    /// Set what a frame's windows share (a group's tabs keep one place and look).
    fn set_frame(&mut self, lead: &str, f: impl Fn(&mut Win)) {
        let group = self.get(lead).and_then(|w| w.group);
        for w in &mut self.wins {
            if w.id == lead || (group.is_some() && w.group == group) {
                f(w);
            }
        }
        self.dirty = true;
    }

    /// The frame under point `p`, topmost first.
    pub fn frame_at(&self, p: Vec2) -> Option<String> {
        self.frames()
            .into_iter()
            .rev()
            .find(|f| {
                self.get(&f.lead).is_some_and(|w| {
                    let r = if w.collapsed {
                        Rect::new(w.rect.x, w.rect.y, w.rect.w, TITLE)
                    } else {
                        w.rect
                    };
                    r.contains(p)
                })
            })
            .map(|f| f.lead)
    }

    /// The mouse is over a window, or one is being dragged.
    pub fn takes_mouse(&self, p: Vec2) -> bool {
        self.drag.is_some() || self.menu.is_some() || self.frame_at(p).is_some()
    }

    /// The open windows on a smaller screen than they were placed on: none bigger than the
    /// screen, and one just opened wholly on it, below the bar.
    fn fit(&mut self, size: Vec2) {
        let fresh = std::mem::take(&mut self.fresh);
        let top = self.top.max(0.0);
        let mut changed = false;
        for w in self.wins.iter_mut().filter(|w| w.open) {
            let was = w.rect;
            let r = &mut w.rect;
            r.w = r.w.min((size.x - 8.0).max(MIN.x));
            r.h = r.h.min((size.y - top - 8.0).max(MIN.y));
            if fresh.contains(&w.id) {
                r.x = r.x.clamp(0.0, (size.x - r.w).max(0.0));
                r.y = r.y.clamp(top, (size.y - r.h).max(top));
            }
            changed |= *r != was;
        }
        self.dirty |= changed;
    }

    /// Draw the open windows, bottom first; `content` draws a window's inside. `mouse_ok`:
    /// the mouse is the windows' (not over the bar or its menus).
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        mouse_ok: bool,
        content: &mut dyn FnMut(&mut Ui, &str, Rect),
    ) {
        let real = ui.input.mouse;
        let size = ui.size;
        self.fit(size);
        self.hover_frame = if mouse_ok { self.frame_at(real) } else { None };
        if ui.input.pressed && mouse_ok {
            if let Some(f) = self.hover_frame.clone() {
                self.raise(&f);
            }
            // (a click anywhere closes the title menu, unless on it)
            if let Some((_, at)) = &self.menu {
                if !menu_rect(*at).contains(real) {
                    self.menu = None;
                }
            }
        }
        self.drag_update(ui);
        for f in self.frames() {
            let Some(w) = self.get(&f.lead).cloned() else {
                continue;
            };
            let mine = self
                .drag
                .as_ref()
                .is_some_and(|d| f.members.contains(&d.id))
                || self.hover_frame.as_deref() == Some(f.lead.as_str());
            ui.input.mouse = if mine && self.menu.is_none() {
                real
            } else {
                Vec2::splat(-1.0e5)
            };
            self.draw_frame(ui, &w, &f.members, size, content);
        }
        ui.input.mouse = real;
        self.draw_menu(ui);
        if self.dirty {
            self.tidy_groups();
        }
    }

    fn drag_update(&mut self, ui: &mut Ui) {
        let Some(d) = self.drag.clone() else { return };
        let m = ui.input.mouse;
        let size = ui.size;
        let top = self.top;
        match d.kind {
            DragKind::Move(off) => {
                let p = m - off;
                self.set_frame(&d.id, |w| {
                    w.rect.x = p.x.clamp(60.0 - w.rect.w, size.x - 60.0);
                    w.rect.y = p.y.clamp(top.min(0.0), size.y - TITLE);
                });
            }
            DragKind::Resize(start, r0) => {
                let dv = m - start;
                self.set_frame(&d.id, |w| {
                    w.rect.w = (r0.w + dv.x).max(MIN.x);
                    w.rect.h = (r0.h + dv.y).max(MIN.y);
                });
            }
            DragKind::Tab(start) => {
                if (m.y - start.y).abs() > UNDOCK {
                    self.undock(&d.id, m - Vec2::new(40.0, TITLE * 0.5));
                    self.drag = Some(Drag {
                        id: d.id.clone(),
                        kind: DragKind::Move(Vec2::new(40.0, TITLE * 0.5)),
                    });
                }
            }
        }
        if !ui.input.down {
            // a title dropped on another title: a tab of it
            if let DragKind::Move(_) = d.kind {
                let target = self
                    .frames()
                    .into_iter()
                    .rev()
                    .filter(|f| !f.members.contains(&d.id))
                    .find(|f| {
                        self.get(&f.lead).is_some_and(|w| {
                            Rect::new(w.rect.x, w.rect.y, w.rect.w, TITLE).contains(m)
                        })
                    });
                if let Some(t) = target {
                    self.join(&d.id, &t.lead);
                }
            }
            self.drag = None;
            self.dirty = true;
        }
    }

    fn draw_frame(
        &mut self,
        ui: &mut Ui,
        w: &Win,
        members: &[String],
        size: Vec2,
        content: &mut dyn FnMut(&mut Ui, &str, Rect),
    ) {
        // (a window left outside a smaller screen comes back into it)
        let r = Rect::new(
            w.rect.x.clamp(60.0 - w.rect.w, (size.x - 60.0).max(0.0)),
            w.rect.y.clamp(0.0, (size.y - TITLE).max(0.0)),
            w.rect.w,
            w.rect.h,
        );
        let shown = if w.collapsed {
            Rect::new(r.x, r.y, r.w, TITLE)
        } else {
            r
        };
        ui.opacity = w.opacity;
        ui.push_clip(Rect::new(0.0, 0.0, size.x, size.y), 0.0);
        ui.solid(shown);
        ui.p().shadow(shown, 6.0, 14.0, Color::rgba(0, 0, 0, 0.35));
        ui.p().rounded(shown, 6.0, th().surface);
        ui.p().rounded_border(shown, 6.0, 1.0, th().edge.alpha(0.6));
        let bar = Rect::new(r.x, r.y, r.w, TITLE);
        ui.p().rounded(bar, 6.0, th().surface_2);
        if !w.collapsed {
            ui.p().rect(
                Rect::new(bar.x, bar.bottom() - 6.0, bar.w, 6.0),
                th().surface_2,
            );
        }
        // the buttons
        let bx = bar.right() - 13.0;
        let close = Rect::new(bx - 9.0, bar.y + 4.0, 18.0, 18.0);
        let fold = Rect::new(bx - 31.0, bar.y + 4.0, 18.0, 18.0);
        let mut clicked_button = false;
        if title_button(ui, &format!("wm-x-{}", w.id), close, "close") {
            clicked_button = true;
            for m in members {
                if members.len() == 1 || *m == w.id {
                    self.close(m);
                }
            }
        }
        if title_button(
            ui,
            &format!("wm-c-{}", w.id),
            fold,
            if w.collapsed {
                "expand_more"
            } else {
                "expand_less"
            },
        ) {
            clicked_button = true;
            let c = !w.collapsed;
            self.set_frame(&w.id, |x| x.collapsed = c);
        }
        // the title, or the tabs
        let title_area = Rect::new(bar.x + 8.0, bar.y, (fold.x - bar.x - 12.0).max(0.0), TITLE);
        if members.len() > 1 {
            self.tabs(ui, w, members, title_area);
        } else {
            ui.text_in(
                &w.title,
                title_area,
                12.5,
                Weight::Bold,
                th().text,
                Align::Left,
            );
        }
        // dragging by the title; the title's menu
        let grab = Rect::new(bar.x, bar.y, (fold.x - bar.x).max(0.0), TITLE);
        let id = id_of(&format!("wm-t-{}", w.id));
        let (h, held, _) = ui.interact(id, grab);
        if h {
            ui.cursor = winit::window::CursorIcon::Move;
        }
        if held && self.drag.is_none() && !clicked_button && ui.input.pressed {
            self.drag = Some(Drag {
                id: w.id.clone(),
                kind: DragKind::Move(ui.input.mouse - Vec2::new(r.x, r.y)),
            });
        }
        if h && ui.input.double_click {
            let c = !w.collapsed;
            self.set_frame(&w.id, |x| x.collapsed = c);
        }
        if h && ui.input.right_pressed {
            self.menu = Some((w.id.clone(), ui.input.mouse));
        }
        if !w.collapsed {
            let body = Rect::new(r.x + 1.0, r.y + TITLE, r.w - 2.0, r.h - TITLE - 1.0);
            ui.push_clip(body, 6.0);
            content(ui, &w.id, body.inset(8.0));
            ui.pop_clip();
            // the corner that resizes
            let g = Rect::new(r.right() - GRIP, r.bottom() - GRIP, GRIP, GRIP);
            let gid = id_of(&format!("wm-r-{}", w.id));
            let (gh, gheld, _) = ui.interact(gid, g);
            if gh || gheld {
                ui.cursor = winit::window::CursorIcon::NwseResize;
            }
            if gheld && self.drag.is_none() && ui.input.pressed {
                self.drag = Some(Drag {
                    id: w.id.clone(),
                    kind: DragKind::Resize(ui.input.mouse, r),
                });
            }
            let c = if gh { th().text_dim } else { th().text_faint };
            for k in 0..3 {
                let o = 4.0 + 4.0 * k as f32;
                ui.p().line(
                    Vec2::new(r.right() - o, r.bottom() - 3.0),
                    Vec2::new(r.right() - 3.0, r.bottom() - o),
                    1.0,
                    c,
                );
            }
        }
        ui.pop_clip();
        ui.opacity = 1.0;
    }

    fn tabs(&mut self, ui: &mut Ui, w: &Win, members: &[String], area: Rect) {
        let n = members.len() as f32;
        let tw = (area.w / n).min(140.0);
        for (k, m) in members.iter().enumerate() {
            let Some(title) = self.get(m).map(|x| x.title.clone()) else {
                continue;
            };
            let r = Rect::new(area.x + k as f32 * tw, area.y + 3.0, tw - 4.0, TITLE - 6.0);
            let active = *m == w.id;
            let id = id_of(&format!("wm-tab-{m}"));
            let (h, held, clicked) = ui.interact(id, r);
            if active {
                ui.p().rounded(r, 4.0, th().surface);
            } else if h {
                ui.p().rounded(r, 4.0, th().hover);
            }
            ui.text_in(
                &title,
                r.pad(8.0, 0.0),
                12.0,
                if active { Weight::Bold } else { Weight::Medium },
                if active { th().text } else { th().text_dim },
                Align::Left,
            );
            if held && ui.input.pressed && self.drag.is_none() {
                if let Some(g) = w.group {
                    self.active.insert(g, m.clone());
                }
                self.drag = Some(Drag {
                    id: m.clone(),
                    kind: DragKind::Tab(ui.input.mouse),
                });
            }
            if clicked {
                if let Some(g) = w.group {
                    self.active.insert(g, m.clone());
                    self.dirty = true;
                }
            }
        }
    }

    fn draw_menu(&mut self, ui: &mut Ui) {
        let Some((id, at)) = self.menu.clone() else {
            return;
        };
        let Some(w) = self.get(&id).cloned() else {
            self.menu = None;
            return;
        };
        let r = menu_rect(at);
        ui.push_clip(Rect::new(0.0, 0.0, ui.size.x, ui.size.y), 0.0);
        ui.solid(r);
        ui.p().shadow(r, 6.0, 12.0, Color::rgba(0, 0, 0, 0.4));
        ui.p().rounded(r, 6.0, th().surface_3);
        let mut y = r.y + 4.0;
        let pick = |ui: &mut Ui, label: &str, checked: bool, y: &mut f32| -> bool {
            let row = Rect::new(r.x + 4.0, *y, r.w - 8.0, 22.0);
            *y += 22.0;
            let (h, _, c) = ui.interact(id_of(&format!("wm-m-{label}")), row);
            if h {
                ui.p().rounded(row, 4.0, th().hover);
            }
            if checked {
                ui.text_in(
                    "*",
                    Rect::new(row.x + 4.0, row.y, 12.0, row.h),
                    12.0,
                    Weight::Bold,
                    th().accent,
                    Align::Left,
                );
            }
            ui.text_in(
                label,
                row.pad(18.0, 0.0),
                12.0,
                Weight::Regular,
                th().text,
                Align::Left,
            );
            c
        };
        for o in OPACITIES {
            let label = format!("Opacity {:.0} %", o * 100.0);
            if pick(ui, &label, (w.opacity - o).abs() < 0.01, &mut y) {
                self.set_frame(&id, |x| x.opacity = o);
                self.menu = None;
            }
        }
        if w.group.is_some() && pick(ui, "Take out of the tabs", false, &mut y) {
            self.undock(&id, Vec2::new(w.rect.x + 30.0, w.rect.y + 30.0));
            self.menu = None;
        }
        if pick(
            ui,
            if w.collapsed { "Expand" } else { "Collapse" },
            false,
            &mut y,
        ) {
            let c = !w.collapsed;
            self.set_frame(&id, |x| x.collapsed = c);
            self.menu = None;
        }
        if pick(ui, "Close", false, &mut y) {
            self.close(&id);
            self.menu = None;
        }
        ui.pop_clip();
    }

    // --- the layout file ------------------------------------------------------------

    pub fn layout_text(&self) -> String {
        let mut out = String::from(
            "# openOMSI developer tools: window layout\n# win id open collapsed x y w h opacity group z\n",
        );
        for w in &self.wins {
            out.push_str(&format!(
                "win {} {} {} {:.0} {:.0} {:.0} {:.0} {:.2} {} {}\n",
                w.id,
                w.open as u8,
                w.collapsed as u8,
                w.rect.x,
                w.rect.y,
                w.rect.w,
                w.rect.h,
                w.opacity,
                w.group.unwrap_or(0),
                w.z
            ));
        }
        for (g, a) in &self.active {
            out.push_str(&format!("tab {g} {a}\n"));
        }
        out
    }

    /// Read a layout over the windows registered (unknown ones are kept for later).
    pub fn read_layout(&mut self, text: &str) {
        for line in text.lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            match p.as_slice() {
                ["win", id, open, col, x, y, w, h, op, g, z] => {
                    let num = |s: &str| s.parse::<f32>().unwrap_or(0.0);
                    let win = Win {
                        id: id.to_string(),
                        title: id.to_string(),
                        rect: Rect::new(num(x), num(y), num(w).max(MIN.x), num(h).max(MIN.y)),
                        open: *open == "1",
                        collapsed: *col == "1",
                        opacity: num(op).clamp(0.2, 1.0),
                        group: g.parse::<u32>().ok().filter(|g| *g > 0),
                        z: z.parse().unwrap_or(0),
                    };
                    self.next_z = self.next_z.max(win.z);
                    self.next_group = self.next_group.max(win.group.unwrap_or(0));
                    match self.get_mut(id) {
                        Some(o) => {
                            let title = std::mem::take(&mut o.title);
                            *o = Win { title, ..win };
                        }
                        None => self.wins.push(win),
                    }
                }
                ["tab", g, id] => {
                    if let Ok(g) = g.parse() {
                        self.active.insert(g, id.to_string());
                    }
                }
                _ => {}
            }
        }
        self.tidy_groups();
        self.dirty = false;
    }

    /// Every window closed and back at its first place.
    pub fn reset(&mut self) {
        let wins: Vec<(String, String, Vec2)> = self
            .wins
            .iter()
            .map(|w| (w.id.clone(), w.title.clone(), Vec2::new(w.rect.w, w.rect.h)))
            .collect();
        *self = Wm {
            top: self.top,
            ..Default::default()
        };
        for (id, t, s) in wins {
            self.register(&id, &t, s);
        }
        self.dirty = true;
    }
}

fn menu_rect(at: Vec2) -> Rect {
    Rect::new(at.x, at.y, 190.0, 8.0 + 22.0 * 9.0)
}

fn title_button(ui: &mut Ui, name: &str, r: Rect, icon: &str) -> bool {
    let (h, _, c) = ui.interact(id_of(name), r);
    if h {
        ui.p().rounded(r, 4.0, th().hover);
    }
    ui.icon(
        icon,
        r.center(),
        14.0,
        if h { th().text } else { th().text_dim },
    );
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wm() -> Wm {
        let mut w = Wm::default();
        for id in ["a", "b", "c"] {
            w.register(id, id, Vec2::new(300.0, 200.0));
        }
        w
    }

    #[test]
    fn a_window_opened_on_a_small_screen_fits_on_it() {
        let mut w = wm();
        w.top = 26.0;
        w.get_mut("c").unwrap().rect = Rect::new(400.0, 300.0, 700.0, 600.0);
        w.open("c");
        w.fit(Vec2::new(844.0, 390.0));
        let r = w.get("c").unwrap().rect;
        assert!(r.w <= 836.0 && r.h <= 390.0 - 26.0 - 8.0, "{r:?}");
        assert!(r.x >= 0.0 && r.right() <= 844.0, "{r:?}");
        assert!(r.y >= 26.0 && r.bottom() <= 390.0, "{r:?}");
        // (one moved later is left where it was put)
        w.get_mut("c").unwrap().rect.y = 380.0;
        w.fit(Vec2::new(844.0, 390.0));
        assert_eq!(w.get("c").unwrap().rect.y, 380.0);
    }

    #[test]
    fn tabs_join_share_a_place_and_come_apart() {
        let mut w = wm();
        w.open("a");
        w.open("b");
        w.join("b", "a");
        let g = w.get("a").unwrap().group;
        assert!(g.is_some() && w.get("b").unwrap().group == g);
        assert_eq!(w.get("a").unwrap().rect, w.get("b").unwrap().rect);
        assert_eq!(w.frames().len(), 1);
        w.close("b");
        assert_eq!(w.active[&g.unwrap()], "a");
        w.undock("b", Vec2::new(500.0, 400.0));
        assert!(
            w.get("a").unwrap().group.is_none(),
            "a group of one is none"
        );
    }

    #[test]
    fn the_layout_reads_back() {
        let mut w = wm();
        w.open("a");
        w.open("c");
        w.join("c", "a");
        w.set_frame("a", |x| x.opacity = 0.6);
        let text = w.layout_text();
        let mut v = wm();
        v.read_layout(&text);
        assert_eq!(v.wins, w.wins);
        assert_eq!(v.active, w.active);
    }
}
