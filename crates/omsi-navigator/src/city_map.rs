//! The city map: the whole map in a large window over the game, after Apple Maps - flat from
//! above when zoomed out, tilting into 3D with the houses standing as it zooms in (the `nav_3d`
//! setting, and its own 2D/3D button) - every road and paved surface, the trip's route with its
//! traffic, its stops with their names, the street names, the bus, the other players and every
//! vehicle of the traffic; and the navigator panel's placement, dragging and sizing.

use super::mapmesh::GroundLook;
use super::style::Palette;
use super::*;

/// The vertical field of view of the city map's camera (degrees).
const CITY_FOV: f32 = 36.0;
/// Closest and farthest zoom (metres a pixel at the middle of the view).
const MIN_MPP: f64 = 0.1;

#[derive(Default)]
pub struct CityMap {
    pub open: bool,
    /// Where the window is on the screen (physical pixels).
    pub rect: [f32; 4],
    /// Centre of the view (world) and metres per pixel.
    pub(super) center: DVec2,
    pub(super) mpp: f64,
    /// The view stays on the bus until the map is dragged.
    pub(super) follow: bool,
    pub(super) found: Option<u32>,
    pub(super) drag: Option<(f32, f32)>,
    /// How far the mouse has moved (pixels) since it was pressed on the map: a press let go
    /// without moving is a click.
    travel: f32,
    pub(super) pin_scale: f32,
    pub(super) entry_hits: Vec<(Rect, usize)>,
    pub(super) waypoint_hits: Vec<(Rect, usize)>,
    pub(super) waypoint_remove: Vec<(Rect, usize)>,
    pub(super) pointer: Option<Vec2>,
    target: Option<(TextureId, u32, u32)>,
    /// The ground (buffer 7) and houses (buffer 10): what they were built for and their sizes.
    ground: Option<CityGround>,
    /// The route meshes (buffers 4 and 11): the route, traffic, arrow spacing and look they
    /// were built for, their anchor, and their size.
    route: ((u64, u64, u32, u64), DVec2, u32),
    /// The map's extent (world), for the zoom limits, and the cache key it was computed for.
    extent: (DVec2, DVec2),
    extent_key: Option<(u64, u64, usize, u64)>,
    /// The buttons (window pixels): 0 centre on the bus, 1 zoom in, 2 zoom out, 3 close,
    /// 4 2D / 3D.
    pub(super) buttons: Vec<(Rect, u8)>,
    /// The lines panel: which lines are ticked and what is on show.
    pub(super) lines: LinesView,
    /// The houses stand up when zoomed in (starts as the `nav_3d` setting; the 2D/3D button).
    pub(super) three_d: Option<bool>,
    /// How far the view is tilted into 3D (0 flat … 1), eased.
    tilt: f32,
    /// The turn of the view (radians): the map direction that points up on the screen lies this far clockwise from the
    /// map's up. Eased.
    pub(super) phi: f64,
    closed_at: Option<std::time::Instant>,
}

/// A city map ground being built: what for.
pub struct CityJob {
    key: u64,
    centre: DVec2,
    radius: f64,
    mpp: f64,
}

#[derive(Clone, Copy)]
struct CityGround {
    key: u64,
    anchor: DVec2,
    centre: DVec2,
    radius: f64,
    mpp: f64,
    verts: u32,
    /// The houses' shadows, standing and flat (buffers 14, 10 and 15).
    houses: [u32; 3],
}

/// The city map's camera: its view-projection (relative to `centre`) and its inverse.
pub(super) struct CityCam {
    pub(super) vp: Mat4,
    inv: Mat4,
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Navigator {
    /// Where OMSI 2's dynamic route arrows stand on the route ahead (the `nav_dynamic_arrows`
    /// setting): every junction lane of the next `reach` metres with the way through it
    /// (`L`, `R`, or `dn` for straight on), and the next two stops of the trip with their
    /// names (`busstop`). Each: a key that stays the same while it is ahead, the place, the
    /// heading, the kind and its text.
    /// `stop_pose` gives a stop object's place and heading: Omsi.exe puts the stop's helper
    /// on the stop object itself, turned as the mapper set it down (0x61fc04).
    pub fn arrow_spots(
        &self,
        traffic: Option<&Network>,
        reach: f64,
        stop_pose: &dyn Fn(i64) -> Option<(DVec3, f64)>,
    ) -> Vec<(u64, DVec3, f64, &'static str, String)> {
        let mut out = Vec::new();
        if !self.arrows {
            return out;
        }
        let global = self.global.clone();
        let Some(net) = global.as_deref().or(traffic) else {
            return out;
        };
        let r = &self.route;
        if !r.on_route {
            return out;
        }
        let mut acc = -(r.s as f64);
        let mut prev_end: Option<f32> = None;
        for (j, &l) in r.lanes.iter().enumerate().skip(r.progress) {
            let Some(lane) = net.lanes.get(l) else { break };
            let len = lane.length();
            if acc > reach {
                break;
            }
            let (h0, h1) = (lane.start_heading(), lane.end_heading());
            let mut d = omsi_sim::traffic::wrap_deg(h1 - h0);
            if let Some(pe) = prev_end {
                d += omsi_sim::traffic::wrap_deg(h0 - pe);
            }
            let junction =
                net.crossings.get(l).map(|c| !c.is_empty()).unwrap_or(false) || lane.turn != 0;
            let choice = j > 0
                && net
                    .lanes
                    .get(r.lanes[j - 1])
                    .is_some_and(|p| p.next.len() > 1);
            let (mut d, mut span, mut end, mut last) = (d, len, h1, l);
            for &k in r.lanes.iter().skip(j + 1).take_while(|_| choice) {
                let same = |a: Option<omsi_sim::traffic::LaneKey>,
                            b: Option<omsi_sim::traffic::LaneKey>| {
                    a.zip(b)
                        .is_some_and(|(a, b)| (a.tile, a.id) == (b.tile, b.id))
                };
                let Some(next) = net.lanes.get(k).filter(|n| {
                    net.lanes[last].next.len() == 1
                        && same(net.lanes[last].key, n.key)
                        && span + n.length() <= 60.0
                }) else {
                    break;
                };
                d += omsi_sim::traffic::wrap_deg(next.end_heading() - next.start_heading())
                    + omsi_sim::traffic::wrap_deg(next.start_heading() - end);
                (span, end, last) = (span + next.length(), next.end_heading(), k);
            }
            let turn = d.abs() > 35.0 && (span < 60.0 || d.abs() > 70.0);
            if (turn || junction) && choice && acc + len as f64 > 5.0 {
                let kind = if !turn {
                    "dn"
                } else if d > 0.0 {
                    "R"
                } else {
                    "L"
                };
                // ten metres on from where the path begins, as OMSI puts it (the original:
                // the path's start moved by (0, 0, 10) in its own frame); the mesh hangs
                // 6-11 m over that point
                let (p, _) = lane.at(10.0f32.min(len * 0.7));
                // facing the driver coming in: the path's heading where it begins
                let h = h0;
                // the street the route goes on into (the junction's own lanes have no name)
                let text = r
                    .lanes
                    .iter()
                    .skip(j)
                    .take(5)
                    .find_map(|&x| self.street_of(x))
                    .map(str::to_string)
                    .unwrap_or_default();
                out.push((l as u64, p, h as f64, kind, text));
            }
            prev_end = Some(h1);
            acc += len as f64;
        }
        for (p, name, h, id) in self.stop_spots.iter().take(2) {
            let (p, h) = stop_pose(*id).unwrap_or((*p, *h));
            if (p - self.bus_at).truncate().length() < reach {
                out.push(((1u64 << 40) + *id as u64, p, h, "busstop", name.clone()));
            }
        }
        out
    }

    pub fn streets_id(&self) -> usize {
        self.streets
            .as_ref()
            .map_or(0, |s| std::sync::Arc::as_ptr(s) as usize)
    }

    pub fn street_names(&self) -> Option<Vec<String>> {
        let st = self.streets.as_deref()?;
        let mut labelled = vec![false; st.names.len()];
        for l in &st.labels {
            if let Some(b) = labelled.get_mut(l.2 as usize) {
                *b = true;
            }
        }
        Some(
            st.names
                .iter()
                .zip(labelled)
                .filter(|(_, l)| *l)
                .map(|(n, _)| n.clone())
                .collect(),
        )
    }

    pub fn show_street(&mut self, name: &str) -> bool {
        let Some(st) = self.streets.clone() else {
            return false;
        };
        let Some(id) = st.names.iter().position(|n| n == name) else {
            return false;
        };
        let points: Vec<DVec2> = st
            .labels
            .iter()
            .filter(|l| l.2 as usize == id)
            .map(|l| l.0)
            .collect();
        if points.is_empty() {
            return false;
        }
        let mid = points.iter().copied().sum::<DVec2>() / points.len() as f64;
        let at = points
            .iter()
            .copied()
            .min_by(|a, b| a.distance(mid).total_cmp(&b.distance(mid)))
            .unwrap_or(mid);
        if !self.city.open {
            self.toggle_map();
        }
        self.city.follow = false;
        self.city.center = at;
        self.city.mpp = self.city.mpp.min(1.2);
        self.city.found = Some(id as u32);
        true
    }

    /// Open or close the city map.
    pub fn toggle_map(&mut self) {
        self.city.found = None;
        self.city.open = !self.city.open;
        if self.city.open {
            self.city.follow = true;
            if self.city.mpp <= 0.0 {
                // For repeatable offscreen GPS comparisons at a chosen zoom.
                self.city.mpp = omsi_cfg::flags::OMSI_NAV_MAP_MPP
                    .parse::<f64>()
                    .filter(|v| v.is_finite() && (MIN_MPP..=20.0).contains(v))
                    .unwrap_or(2.5);
            }
            self.city.tilt = self.tilt_for(self.city.mpp);
        }
        self.city.drag = None;
    }

    pub fn map_open(&self) -> bool {
        self.city.open
    }

    /// Where the small navigator is on the screen, when it is shown.
    pub fn screen_rect(&self) -> Option<[f32; 4]> {
        let r = self.panel_rect;
        (self.enabled && !self.city.open && r[2] > r[0]).then_some(r)
    }

    /// The point (physical pixels) is on the small navigator.
    pub fn over_panel(&self, x: f32, y: f32) -> bool {
        let r = self.panel_rect;
        self.enabled && x >= r[0] && y >= r[1] && x < r[2] && y < r[3]
    }

    /// Where the small navigator (`size`) goes on a screen of `screen`: its corner, the top
    /// middle with the on-screen controls (`touch`), below the information bar (`info`) where
    /// they would lie over each other - unless it was dragged somewhere, which it keeps
    /// (kept inside the window), by the mouse or a finger.
    pub(super) fn panel_origin(
        &mut self,
        screen: (f32, f32),
        size: (f32, f32),
        touch: bool,
        info: Option<[f32; 4]>,
        gap: Option<[f32; 3]>,
    ) -> (f32, f32) {
        let ((sw, sh), (pw, ph)) = (screen, size);
        let margin = (sh * 0.018).max(10.0).round();
        // (with the on-screen controls the corners are theirs: the top middle)
        let right = self.corner.contains("right");
        let top = self.corner.contains("top") || touch;
        // ("top-center": a phone's, between its on-screen buttons)
        // (a phone's in the top right corner, off the road ahead; its buttons leave it room)
        let x0 = if touch && gap.is_some() {
            sw - margin - pw
        } else if self.corner.contains("center") || touch {
            ((sw - pw) * 0.5).round()
        } else if right {
            sw - margin - pw
        } else {
            margin
        };
        let y0 = if top { margin } else { sh - margin - ph };
        // (below the information bar where they would lie over each other: in its rows on a
        // phone it took the navigator's place in the top middle, #1164)
        let y0 = match info {
            Some(i) if top && x0 < i[2] && x0 + pw > i[0] => y0.max((i[3] + margin * 0.5).round()),
            _ => y0,
        };
        // (and below the on-screen buttons where it is wider than the gap between them)
        let y0 = match gap {
            Some([l, r, bottom]) if top && (x0 < l || x0 + pw > r) => {
                y0.max((bottom + margin * 0.5).round())
            }
            _ => y0,
        };
        // (dragged somewhere else: there - on a phone too, where it had to stay in the
        // middle it covered, #1138)
        let room = [(sw - pw).max(0.0), (sh - ph).max(0.0)];
        self.panel_room = room;
        let saved = self
            .at
            .filter(|_| self.dragged || !(touch && gap.is_some()));
        match saved {
            Some(a) => (
                (a[0].clamp(0.0, 1.0) * room[0]).round(),
                (a[1].clamp(0.0, 1.0) * room[1]).round(),
            ),
            None => (x0, y0),
        }
    }

    /// How wide the small navigator was drawn last (0 when it was not).
    pub fn panel_width(&self) -> f32 {
        (self.panel_rect[2] - self.panel_rect[0]).max(0.0)
    }

    /// The mouse button went down on the small navigator: a click opens the city map, a
    /// drag moves the navigator (see [`Navigator::panel_move`]).
    pub fn panel_press(&mut self, x: f32, y: f32) {
        // (the widget's corner: pulled, it sizes the navigator)
        let r = self.panel_rect;
        let grip = 22.0 * ((r[2] - r[0]) / 360.0).max(0.8);
        if self.widget && x > r[2] - grip && y > r[3] - grip {
            self.resizing = Some((self.size, [x, y], (r[2] - r[0]).max(100.0)));
        }
        self.panel_drag = Some((
            [x, y],
            [self.panel_rect[0] - self.origin_x, self.panel_rect[1]],
            false,
        ));
    }

    /// The cursor moved with the button held on the navigator: past a few pixels it follows
    /// the cursor. True while it is being dragged.
    pub fn panel_move(&mut self, x: f32, y: f32) -> bool {
        let Some((from, rect, moved)) = self.panel_drag.as_mut() else {
            return false;
        };
        let (dx, dy) = (x - from[0], y - from[1]);
        if !*moved && dx.hypot(dy) < 6.0 {
            return false;
        }
        // (not a widget: it stays in its corner, a press only opens the city map)
        if !self.widget {
            return false;
        }
        *moved = true;
        if let Some((size0, at, w0)) = self.resizing {
            let grow = ((x - at[0]) + (y - at[1])) * 0.5;
            self.size = (size0 * (w0 + grow) / w0).clamp(0.6, 2.0);
            return true;
        }
        let room = self.panel_room;
        let share = |p: f32, r: f32| {
            if r > 0.0 {
                (p / r).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        self.at = Some([share(rect[0] + dx, room[0]), share(rect[1] + dy, room[1])]);
        self.dragged = true;
        true
    }

    /// The button came up after a press on the navigator: Some(true) when it was dragged
    /// (the place is then the setting's, [`Navigator::placement`]), Some(false) for a click.
    pub fn panel_release(&mut self) -> Option<bool> {
        self.resizing = None;
        self.panel_drag.take().map(|d| d.2)
    }

    pub fn put_back(&mut self, corner: &str, size: f32) {
        (self.corner, self.at, self.size) = (corner.to_string(), None, size);
    }

    /// The setting `navigator_corner` for where the navigator is now.
    pub fn placement(&self) -> String {
        match self.at {
            Some(a) => format!("at {:.3},{:.3}", a[0], a[1]),
            None => self.corner.clone(),
        }
    }

    fn map_hit(&self, x: f32, y: f32) -> bool {
        let r = self.city.rect;
        x >= r[0] && y >= r[1] && x < r[2] && y < r[3]
    }

    /// How far the view should tilt at a zoom (0 flat from above … 1 in 3D).
    fn tilt_for(&self, mpp: f64) -> f32 {
        if self.classic_2d || !self.city.three_d.unwrap_or(self.show_3d) || self.map_data.is_none()
        {
            return 0.0;
        }
        smoothstep(1.3, 0.45, mpp as f32)
    }

    /// The camera at `mpp` with the view `tilt`ed, looking at `centre` (relative to it), for a
    /// window of `w` x `h` pixels: north up.
    pub(super) fn city_cam(mpp: f64, tilt: f32, phi: f64, w: f32, h: f32) -> CityCam {
        let t = (CITY_FOV.to_radians() * 0.5).tan();
        let dist = (mpp * h as f64 / (2.0 * t as f64)) as f32;
        let pitch = (90.0 - 40.0 * tilt).to_radians();
        let eye = Vec3::new(0.0, -dist * pitch.cos(), dist * pitch.sin());
        let up = Vec3::new(0.0, pitch.sin(), pitch.cos());
        // (the view turned: the camera goes round the vertical axis)
        let turn = Mat3::from_rotation_z(-phi as f32);
        let (eye, up) = (turn * eye, turn * up);
        let view = Mat4::look_at_rh(eye, Vec3::ZERO, up);
        let proj = Mat4::perspective_rh(
            CITY_FOV.to_radians(),
            w / h.max(1.0),
            (dist * 0.02).max(0.5),
            dist * 6.0 + 4000.0,
        );
        let vp = proj * view;
        CityCam {
            vp,
            inv: vp.inverse(),
        }
    }

    /// The ground point under a window point (pixels from the map's top left), relative to the
    /// view's centre.
    pub(super) fn unproject(cam: &CityCam, w: f32, h: f32, x: f32, y: f32) -> Option<DVec2> {
        let ndc = Vec2::new(x / w * 2.0 - 1.0, 1.0 - y / h * 2.0);
        let a = cam.inv.project_point3(ndc.extend(0.0));
        let b = cam.inv.project_point3(ndc.extend(1.0));
        let d = b - a;
        if d.z.abs() < 1e-6 {
            return None;
        }
        let k = -a.z / d.z;
        (k > 0.0).then(|| (a + d * k).truncate().as_dvec2())
    }

    fn city_size(&self) -> (f32, f32) {
        let r = self.city.rect;
        ((r[2] - r[0]).max(1.0), (r[3] - r[1]).max(1.0))
    }

    /// The world point under a window point at the view as it is.
    fn city_world_at(&self, x: f32, y: f32) -> Option<DVec2> {
        let (w, h) = self.city_size();
        let cam = Self::city_cam(self.city.mpp, self.city.tilt, self.city.phi, w, h);
        Self::unproject(&cam, w, h, x - self.city.rect[0], y - self.city.rect[1])
            .map(|d| self.city.center + d)
    }

    /// A ground point in the city map's local screen coordinates.
    pub(super) fn city_screen_at(&self, at: DVec2) -> Option<Vec2> {
        let (w, h) = self.city_size();
        let cam = Self::city_cam(self.city.mpp, self.city.tilt, self.city.phi, w, h);
        project(
            cam.vp,
            [0.0, 0.0, w, h],
            (at - self.city.center).as_vec2().extend(0.0),
        )
    }

    /// A mouse press while the map is open: on it, a drag or a button; outside, nothing (the map
    /// closes with its cross or Escape only).
    pub fn map_press(&mut self, x: f32, y: f32) {
        if !self.map_hit(x, y) {
            return;
        }
        let local = Vec2::new(x - self.city.rect[0], y - self.city.rect[1]);
        let hit = self
            .city
            .buttons
            .iter()
            .find(|(r, _)| r.contains(local))
            .map(|b| b.1);
        if hit.is_none() && !self.city.lines.has_point(local) {
            if let Some(index) = self
                .city
                .waypoint_remove
                .iter()
                .rev()
                .find(|(r, _)| r.contains(local))
                .map(|(_, i)| *i)
            {
                self.remove_destination(index);
                self.city.drag = None;
                return;
            }
            if self
                .city
                .waypoint_hits
                .iter()
                .any(|(r, _)| r.contains(local))
            {
                self.city.drag = None;
                return;
            }
        }
        // the lines panel: its rows and tabs, or its background (never a drag of the map)
        if hit.is_none() && self.city.lines.has_point(local) {
            if let Some(h) = self.city.lines.hit(local) {
                self.lines_click(h);
            }
            return;
        }
        match hit {
            Some(5) => self.city.lines.toggle(),
            Some(6) => self.show_contours = !self.show_contours,
            Some(7) => self.orient = (self.orient + 1) % 3,
            Some(8) => self.cancel_destination(),
            Some(9) => {}
            Some(0) => self.city.follow = true,
            Some(1) => self.city.mpp = (self.city.mpp / 1.6).max(MIN_MPP),
            Some(2) => self.city.mpp = (self.city.mpp * 1.6).min(self.max_mpp()),
            Some(3) => self.city.open = false,
            Some(4) if !self.classic_2d => {
                let on = !self.city.three_d.unwrap_or(self.show_3d);
                self.city.three_d = Some(on);
                // (switched on far out: zoomed in to where the houses stand)
                if on && self.city.mpp > 0.9 {
                    self.city.mpp = 0.6;
                }
            }
            _ => {
                self.city.drag = Some((x, y));
                self.city.travel = 0.0;
            }
        }
    }

    /// The world point (x, y) under the window point, when the map is open and the point
    /// is on it.
    pub fn map_point(&self, x: f32, y: f32) -> Option<DVec2> {
        if !self.city.open || !self.map_hit(x, y) {
            return None;
        }
        self.city_world_at(x, y)
    }

    /// The mouse let go over the map: true when the press was a click on the map itself
    /// (not a drag, not one of its buttons).
    pub fn map_release(&mut self) -> bool {
        self.city.drag.take().is_some() && self.city.travel < 6.0
    }

    /// The cursor moved with the button held: the ground under it stays under it.
    pub fn map_move(&mut self, x: f32, y: f32) {
        self.city.pointer = Some(Vec2::new(x - self.city.rect[0], y - self.city.rect[1]));
        if let Some((px, py)) = self.city.drag {
            let (dx, dy) = (x - px, y - py);
            self.city.travel += dx.abs() + dy.abs();
            if dx.abs() + dy.abs() > 0.5 {
                self.city.follow = false;
            }
            if let (Some(a), Some(b)) = (self.city_world_at(px, py), self.city_world_at(x, y)) {
                let d = a - b;
                // (dragged towards the horizon of a tilted view: never more than a screen at once)
                let cap = self.city.mpp * self.city_size().0 as f64;
                self.city.center += if d.length() > cap {
                    d.normalize() * cap
                } else {
                    d
                };
            }
            self.city.drag = Some((x, y));
        }
    }

    /// The wheel over the map: zoom, keeping the point under the cursor where it is.
    pub fn map_wheel(&mut self, amount: f32, x: f32, y: f32) {
        // over the lines list the wheel scrolls it (anywhere else it zooms the map)
        let r = self.city.rect;
        if self
            .city
            .lines
            .list_has_point(Vec2::new(x - r[0], y - r[1]))
        {
            self.city.lines.scroll_by(-amount * 2.0);
            return;
        }
        let before = self.city_world_at(x, y);
        let k = (1.0 - amount as f64 * 0.15).clamp(0.6, 1.6);
        self.city.mpp = (self.city.mpp * k).clamp(MIN_MPP, self.max_mpp());
        self.city.tilt = self.tilt_for(self.city.mpp);
        let after = self.city_world_at(x, y);
        if let (Some(b), Some(a)) = (before, after) {
            self.city.center += b - a;
        }
        let r = self.city.rect;
        let (lx, ly) = (x - (r[0] + r[2]) * 0.5, y - (r[1] + r[3]) * 0.5);
        if amount.abs() > 0.0 && (lx.abs() > 40.0 || ly.abs() > 40.0) {
            self.city.follow = false;
        }
    }

    pub(super) fn max_mpp(&self) -> f64 {
        let (lo, hi) = self.city.extent;
        let span = (hi - lo).max_element().max(2000.0);
        let r = self.city.rect;
        span / ((r[2] - r[0]).max(200.0) as f64) * 1.2
    }

    /// The map's extent (for the zoom limits): its layers' tiles, and its carriageways.
    fn city_extent(&mut self, net: &Network) {
        let roads = self.road_list(net);
        let key = (
            self.roads_version,
            self.global_version,
            net.lanes.len(),
            self.map_version,
        );
        if self.city.extent_key == Some(key) {
            return;
        }
        let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for (l, _) in roads.iter() {
            for p in [l.points.first(), l.points.last()].into_iter().flatten() {
                lo = lo.min(p.truncate());
                hi = hi.max(p.truncate());
            }
        }
        if let Some((a, b)) = self.map_data.as_ref().and_then(|m| m.extent()) {
            lo = lo.min(a);
            hi = hi.max(b);
        }
        if lo.x <= hi.x {
            self.city.extent = (lo, hi);
        }
        self.city.extent_key = Some(key);
    }

    /// The city map's ground and houses around the view, built on a worker when the view left
    /// what was built (the picture keeps the old part meanwhile): what has just arrived.
    fn city_ground(
        &mut self,
        device: &wgpu::Device,
        net: Option<&Network>,
        w: f32,
        h: f32,
        pal: &Palette,
    ) -> Option<super::build::Built> {
        let mpp = self.city.mpp;
        let tilt = self.city.tilt;
        let centre = self.city.center;
        // (tilted, the far part of the view reaches well beyond the middle's scale)
        let cam = Self::city_cam(mpp, tilt, self.city.phi, w, h);
        let visible_reach = super::build::view::ground_reach(cam.vp)
            .unwrap_or_else(|| (w.max(h) as f64 * mpp * (0.8 + 1.4 * tilt as f64)).max(500.0));
        let radius = super::build::view::padded(visible_reach);
        let detail = (mpp < 0.7) as u64
            | ((mpp < 2.2) as u64) << 1
            | ((mpp < 3.5) as u64) << 2
            | ((mpp < 6.0) as u64) << 3;
        let band = self.contour_band();
        let key = self.look_key()
            ^ detail << 40
            ^ self.global_version << 48
            ^ band.map_or(0, |b| 1 + b.1) << 60;
        let mut arrived = None;
        if let Some(job) = self.city_job.as_ref() {
            match job.poll() {
                Ok(Some(b)) => {
                    let m = &job.meta;
                    let [verts, houses @ ..] = b.counts.map(|n| n as u32);
                    self.city.ground = Some(CityGround {
                        key: m.key,
                        anchor: b.anchor,
                        centre: m.centre,
                        radius: m.radius,
                        mpp: m.mpp,
                        verts,
                        houses,
                    });
                    arrived = Some(b);
                    self.city_job = None;
                }
                Ok(None) => return None,
                Err(()) => self.city_job = None,
            }
        }
        let stale = match self.city.ground {
            None => true,
            Some(g) => {
                g.key != key
                    || (g.centre - centre).length() + visible_reach > g.radius
                    || g.mpp / mpp > 1.7
                    || mpp / g.mpp > 1.7
            }
        };
        if stale && arrived.is_none() {
            let look = if self.classic_2d {
                GroundLook {
                    surfaces: false,
                    trees: false,
                    dashes: false,
                    tol: (mpp * 0.5).max(0.3) as f32,
                }
            } else {
                GroundLook {
                    surfaces: mpp < 0.7,
                    trees: mpp < 0.7,
                    dashes: mpp < 3.5,
                    tol: 0.0,
                }
            };
            let mut parts = self.ground_parts(net, band.map(|b| b.0));
            parts.house_reach =
                Some((w.max(h) as f64 * mpp * (0.8 + 1.4 * tilt as f64)).max(500.0));
            if self.classic_2d {
                parts.md = None;
                parts.surface = None;
                parts.contours = None;
            }
            let pal2 = *pal;
            let houses = !self.classic_2d && mpp < 6.0;
            let paved = !self.classic_2d && mpp < 2.2;
            let job = move || {
                super::build::build(
                    &parts,
                    centre,
                    radius,
                    &pal2,
                    look,
                    paved,
                    houses.then_some(omsi_mapdraw::MODEL_TRIANGLES),
                    true,
                    mpp as f32,
                )
            };
            if self.city.ground.is_none() {
                // (the first picture at once: nothing to show meanwhile)
                let b = job();
                let [verts, houses @ ..] = b.counts.map(|n| n as u32);
                self.city.ground = Some(CityGround {
                    key,
                    anchor: b.anchor,
                    centre,
                    radius,
                    mpp,
                    verts,
                    houses,
                });
                return Some(b.made_on(device));
            }
            let device = device.clone();
            self.city_job = Some(super::build::Job::start(
                CityJob {
                    key,
                    centre,
                    radius,
                    mpp,
                },
                move || job().made_on(&device),
            ));
        }
        arrived
    }

    /// The whole route for the city map (buffers 4 and 11), when it changed: the part driven
    /// pale, the rest by its traffic, with chevrons about 90 pixels apart.
    fn city_route(
        &mut self,
        net: Option<&Network>,
        f: &NavFrame,
        anchor: DVec2,
        s: f32,
        pal: &Palette,
    ) -> Option<Painter> {
        let rel = |q: DVec3| Vec3::new((q.x - anchor.x) as f32, (q.y - anchor.y) as f32, 0.0);
        let every = 2f64.powf((90.0 * s as f64 * self.city.mpp).log2().round()) as f32;
        let stamp = (
            self.route.version,
            self.jam_version,
            every.to_bits(),
            self.look_key(),
        );
        if self.city.route.0 == stamp && self.city.route.1 == anchor {
            return None;
        }
        let mut p = Painter::new();
        if let Some(n) = net {
            let r = &self.route;
            let done = r.progress.min(r.lanes.len());
            for &l in &r.lanes[..done] {
                let Some(lane) = n.lanes.get(l) else { continue };
                let pts: Vec<Vec3> = lane.points.iter().map(|q| rel(*q)).collect();
                p.ribbon(&pts, lane.width.max(3.0), 4.0, pal.driven, true);
            }
            let style = RouteStyle {
                extra_m: 0.0,
                min_px: 6.0,
                arrows: Some((every, f32::MAX)),
                max_len: f32::MAX,
                near: None,
            };
            let bus_lane = r
                .lanes
                .get(done)
                .map(|&l| lane_from_right(n, l, f.bus))
                .unwrap_or(0);
            mapmesh::roads::build_route_to(
                &mut p,
                n,
                &r.lanes[done..],
                anchor,
                r.s,
                &self.route_jam,
                &style,
                bus_lane,
                pal,
                self.destination
                    .as_ref()
                    .and_then(|d| d.path.as_ref().map(|p| p.end_s)),
            );
            self.draw_waypoint_routes(&mut p, n, anchor, &style, pal);
        }
        self.city.route = (stamp, anchor, p.len());
        Some(p)
    }

    pub(super) fn release_closed_city(&mut self, renderer: &Renderer, scene: &mut Scene) {
        if self.city.open {
            self.city.closed_at = None;
            return;
        }
        if self
            .city
            .closed_at
            .get_or_insert_with(std::time::Instant::now)
            .elapsed()
            < std::time::Duration::from_secs(10)
        {
            return;
        }
        if self.city.ground.is_none() && self.city.target.is_none() && self.city_job.is_none() {
            return;
        }
        self.city_job = None;
        self.city.ground = None;
        if let Some((t, _, _)) = self.city.target.take() {
            renderer.free_texture(scene, t);
            scene.premultiplied.remove(&t);
        }
        if let Some(gpu) = self.gpu.as_mut() {
            for id in [7, 14, 10, 15] {
                gpu.drop_vertices(id);
            }
            gpu.drop_targets();
        }
    }
}

mod draw;
