//! The small navigator: the map filling a rounded panel, tilted behind the bus, with the
//! houses standing in 3D (or flat, the `nav_3d` setting), the route over the roads, the traffic,
//! and cards floating over it after Apple Maps' driving view - the next turn top left, the time
//! and temperatures top right, the speed and its limit bottom left, the next stop at the bottom.
//! Under a plugin's panel that fills the frame (`frame_panel`) the card alone, in the panel's
//! colour where it gives one, and the map where that panel says, with its own corners.

use super::mapmesh::GroundLook;
use super::style::{self, Palette};
use super::*;
use omsi_ui::Vertex;

const PANEL_REACH: f64 = 640.0;
/// The triangles of house models the panel's ground may hold: it is drawn every frame, and rebuilt
/// as the bus drives.
const PANEL_MODELS: usize = 30_000;

/// The card behind the next turn (dark in both looks, as a car's guidance banner is).
const BANNER: Color = Color::rgba(28, 30, 33, 0.95);
const BANNER_TEXT: Color = Color::rgba(255, 255, 255, 1.0);
const BANNER_DIM: Color = Color::rgba(205, 208, 214, 1.0);

/// The vertices with their depth turned on (drawn in the depth-tested layer, so that houses
/// hide them), and a faint copy of them drawn through the houses.
/// (Each part a few millimetres over the one drawn before it - the route's edge, its colour, its
/// chevrons - so that they never fight over the same depth.)
pub(super) fn solid_and_ghost(v: &[Vertex], ghost: f32) -> (Vec<Vertex>, Vec<Vertex>) {
    let n = v.len().max(1) as f32;
    let solid = v
        .iter()
        .enumerate()
        .map(|(i, x)| Vertex {
            mode: [2.0, x.mode[1]],
            pos: [
                x.pos[0],
                x.pos[1],
                x.pos[2] + 0.04 + 0.3 * (i / 3) as f32 / n,
            ],
            ..*x
        })
        .collect();
    let faint = v
        .iter()
        .map(|x| Vertex {
            color: [x.color[0], x.color[1], x.color[2], x.color[3] * ghost],
            ..*x
        })
        .collect();
    (solid, faint)
}

const PANEL_POINTS_WIDE: f32 = 360.0;

/// What differs between the panel on the window and a screen in the cockpit, both drawn by
/// [`Navigator::draw`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PanelLook {
    pub scale: f32,
    pub radius: f32,
    pub fade: f32,
    pub backdrop: f32,
    pub grip: bool,
    pub glass: bool,
    /// A screen in the cockpit shows the map, not the plugins' panels.
    pub plugins: bool,
    pub map_scale: f64,
    pub fixed_north: bool,
    pub no_nav_ui: bool,
    pub nav_center: bool,
    pub show_history: bool,
    pub clear: wgpu::Color,
}

impl PanelLook {
    pub(super) fn camera_target(&self, bus: DVec2, forward: DVec2, zoom: f64) -> DVec2 {
        bus + forward * zoom * if self.nav_center { 0.0 } else { 0.17 }
    }

    pub(super) fn hud(nav: &Navigator, width: f32) -> PanelLook {
        let scale = width / PANEL_POINTS_WIDE;
        PanelLook {
            scale,
            radius: (14.0 * scale).max(10.0),
            fade: nav.shown
                * if nav.cockpit_display {
                    nav.opacity
                } else {
                    1.0
                },
            backdrop: if nav.cockpit_display {
                1.0
            } else {
                omsi_ui::theme::backdrop(nav.opacity).min(1.0)
            },
            grip: nav.widget && (!nav.glass || nav.hovered),
            glass: nav.glass,
            plugins: true,
            map_scale: 1.0,
            fixed_north: false,
            no_nav_ui: false,
            nav_center: false,
            show_history: false,
            clear: wgpu::Color::TRANSPARENT,
        }
    }

    /// Laid out for the screen's shorter way, so that a wide, low screen gets smaller texts
    /// rather than cards that overlap.
    pub(super) fn screen(size: (u32, u32), points_high: f32) -> PanelLook {
        let scale = (size.0 as f32 / PANEL_POINTS_WIDE).min(size.1 as f32 / points_high);
        PanelLook {
            scale,
            radius: 0.0,
            fade: 1.0,
            backdrop: 1.0,
            grip: false,
            glass: false,
            plugins: false,
            map_scale: 1.0,
            fixed_north: false,
            no_nav_ui: false,
            nav_center: false,
            show_history: false,
            clear: wgpu::Color::BLACK,
        }
    }

    pub(super) fn remote(size: (u32, u32)) -> PanelLook {
        let mut look = Self::screen(size, PANEL_POINTS_WIDE / 1.25);
        look.clear = wgpu::Color::TRANSPARENT;
        look
    }
}

/// The panel's map as one picture shows it: its camera, relative to `anchor`.
struct PanelView {
    anchor: DVec2,
    map: Rect,
    zoom: f64,
    heading: f64,
    layer: Layer,
}

// The map shader expands a disc in the ground plane, using the larger of
// the metre and pixel radii at its centre. Reject only if the entire outer
// disc is beyond one clip plane. Round outwards to cover half-float packing.
fn car_dot_visible(layer: &Layer, at: Vec3) -> bool {
    let m = layer.view_proj;
    let c = m * at.extend(1.0);
    let radius = 2.0_f32.max(4.3 * c.w.max(0.01) * layer.px_scale);
    let extent = (m.x_axis.abs() + m.y_axis.abs()) * radius;
    c.x.abs() <= c.w + extent.x + extent.w && c.y.abs() <= c.w + extent.y + extent.w
}

impl PanelView {
    fn rel(&self, p: DVec3) -> Vec3 {
        (p.truncate() - self.anchor).as_vec2().extend(0.0)
    }

    fn on_screen(&self, p: DVec3) -> Option<Vec2> {
        project(self.layer.view_proj, self.layer.viewport, self.rel(p))
    }
}

// Measure from the last mesh build, not a bin boundary, to avoid jitter-triggered uploads.
pub(super) fn route_position_changed(cached: f32, current: f32) -> bool {
    (current - cached).abs() >= 3.0
}

#[allow(clippy::too_many_arguments)]
fn history_route(
    p: &mut Painter,
    net: &Network,
    lanes: &[usize],
    anchor: DVec2,
    reach: f64,
    jam: &HashMap<usize, f32>,
    style: &RouteStyle,
    bus_lane: usize,
    pal: &Palette,
) {
    let visible = |id: usize| {
        net.lanes.get(id).is_some_and(|l| {
            l.points.windows(2).any(|p| {
                let a = p[0].truncate();
                let d = p[1].truncate() - a;
                let t = ((anchor - a).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0);
                (a + d * t - anchor).length() <= reach
            })
        })
    };
    let full_style = RouteStyle {
        near: None,
        max_len: f32::MAX,
        extra_m: style.extra_m,
        min_px: style.min_px,
        arrows: style.arrows,
    };
    let mut start = 0;
    while start < lanes.len() {
        if !visible(lanes[start]) {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < lanes.len() && visible(lanes[end]) {
            end += 1;
        }
        mapmesh::roads::build_route_to(
            p,
            net,
            &lanes[start..end],
            anchor,
            0.0,
            jam,
            &full_style,
            bus_lane,
            pal,
            None,
        );
        start = end;
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn distant_route_origin_keeps_local_history_without_connecting_hidden_stretches() {
        let lane = |a, b| {
            omsi_sim::traffic::LaneBuilder::polyline(
                vec![DVec3::new(a, 0.0, 0.0), DVec3::new(b, 0.0, 0.0)],
                LaneKind::Street,
                3.0,
            )
        };
        let net = Network {
            lanes: vec![
                lane(-20000.0, -19900.0),
                lane(-100.0, -20.0),
                lane(5000.0, 5100.0),
                lane(20.0, 100.0),
            ],
            ..Default::default()
        };
        let style = RouteStyle {
            extra_m: -0.6,
            min_px: 5.0,
            arrows: None,
            max_len: 12000.0,
            near: Some((DVec2::ZERO, 200.0)),
        };
        let mut actual = Painter::new();
        history_route(
            &mut actual,
            &net,
            &[0, 1, 2, 3],
            DVec2::ZERO,
            200.0,
            &HashMap::new(),
            &style,
            0,
            &style::LIGHT,
        );
        let mut expected = Painter::new();
        for id in [1, 3] {
            mapmesh::roads::build_route_to(
                &mut expected,
                &net,
                &[id],
                DVec2::ZERO,
                0.0,
                &HashMap::new(),
                &style,
                0,
                &style::LIGHT,
                None,
            );
        }
        assert!(!actual.verts.is_empty());
        assert_eq!(actual.verts.len(), expected.verts.len());
        for (a, b) in actual.verts.iter().zip(&expected.verts) {
            assert_eq!(a.pos, b.pos);
            assert_eq!(a.color, b.color);
        }
    }
}

impl Navigator {
    pub(super) fn ensure_gpu(&mut self, renderer: &Renderer) {
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::with_depth(
                &renderer.device,
                renderer.format(),
                map_samples(renderer.format()),
                self.atlas.size,
            ));
        }
    }

    pub(super) fn pace(&mut self) {
        let now = std::time::Instant::now();
        if let Some(dt) = self
            .last_frame
            .replace(now)
            .map(|t| (now - t).as_secs_f32())
            .filter(|dt| *dt < 0.1)
        {
            self.frame_dt += (dt - self.frame_dt) * ease(dt, 0.5) as f32;
        }
        self.draw_every = draw_every(self.draw_every, self.frame_dt);
    }

    /// Half as often while the bus stands, where that still makes a smooth picture.
    pub(super) fn redraw_every(&self, speed_kmh: f32) -> u32 {
        let half = self.draw_every * 2;
        let stands = speed_kmh.abs() < 0.5;
        if stands && half as f32 * self.frame_dt < 1.0 / 28.0 {
            half
        } else {
            self.draw_every
        }
    }

    pub(super) fn stop_list_height(&self, scale: f32, stops: usize) -> f32 {
        if self.schedule {
            (stops.clamp(1, 5) as f32 * 22.0 + 12.0) * scale
        } else {
            0.0
        }
    }

    pub(super) fn below_map(&self, scale: f32, stops: usize) -> f32 {
        self.place_row_height(scale) + self.stop_list_height(scale, stops)
    }

    /// Offscreen views keep their own attachments and submit before the HUD rewrites buffers.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        renderer: &Renderer,
        target: &wgpu::TextureView,
        size: (u32, u32),
        map_h: f32,
        look: &PanelLook,
        beside: Option<&mut omsi_ui::Attachments>,
        f: &NavFrame,
    ) {
        let (pw, ph) = (size.0 as f32, size.1 as f32);
        let remote = self.remote_pic.drawing;
        let s = look.scale;
        let zoom = self.zoom / look.map_scale;
        let camera_heading = if look.fixed_north {
            0.0
        } else {
            self.cam_heading
        };
        let wd = &WORDS;
        let pal = *style::palette(self.light);
        self.atlas.begin_frame();
        let panel = Rect::new(0.0, 0.0, pw, ph);
        let radius = look.radius;
        // (under a plugin's panel in the whole frame: its map where it says, rounded as a card
        // of its own, or no map at all)
        let plugin_frame = self.framed.filter(|_| look.plugins);
        let (map, cards, map_radius) = match plugin_frame {
            Some(Some((r, cards))) => (r, cards, (10.0 * s).min(radius)),
            Some(None) => return self.draw_card_alone(renderer, target, size, &pal, look),
            None => (Rect::new(0.0, 0.0, pw, map_h), true, radius),
        };
        let framed = plugin_frame.is_some();

        let own = self.own_net.clone();
        let global = self.global.clone();
        let net = global
            .as_deref()
            .or(f.traffic.map(|t| &t.net))
            .or(own.as_deref());
        let built = self.panel_ground(renderer, f.bus.truncate(), net, map, zoom, look, &pal);
        let anchor = self
            .roads
            .as_ref()
            .map(|r| r.anchor)
            .unwrap_or(f.bus.truncate());
        let view = PanelView {
            anchor,
            map,
            zoom,
            heading: camera_heading,
            layer: Layer::world(
                self.panel_camera(f.bus.truncate() - anchor, zoom, camera_heading, look),
                FOV.to_radians(),
                [map.x, map.y, map.w, map.h],
                [map.x, map.y, map.right(), map.bottom()],
                map_radius,
                1.0,
            ),
        };
        let history = look.show_history && self.destination.is_none();
        let route_n = self.panel_route(renderer, f, anchor, history, built.is_some(), &pal);
        // --- the land colour under everything, the traffic, the vehicles
        let mut p = std::mem::take(&mut self.painter);
        p.clear();
        if framed {
            p.rounded(panel, radius, self.frame_card.unwrap_or(pal.card));
            p.rounded(map, map_radius, pal.land);
        } else {
            p.rounded(panel, radius, pal.land);
        }
        let bg_end = p.len();
        let transit = self.draw_traffic(&mut p, f, &view, look);
        let traffic_end = p.len();
        // the far end of the map: a haze into the land's colour
        p.gradient(
            Rect::new(map.x, map.y, map.w, map.h * 0.16),
            pal.land.alpha(0.7),
            pal.land.alpha(0.0),
        );
        self.draw_map_marks(&mut p, f, &view, s, history, transit, &pal);
        if !look.no_nav_ui {
            self.draw_destination_markers(
                &mut p,
                &|q| view.on_screen(q.extend(0.0)),
                map,
                s,
                false,
                &pal,
            );
        }
        let turn = (angle_diff(view.heading, f.heading) as f32).to_radians();
        self.own_badge(&mut p, view.on_screen(f.bus), turn, s);
        // the package's places: its icons on the map, the municipality and the street under it
        let icon_verts = self.minimap_icons(
            view.layer.view_proj,
            view.layer.viewport,
            anchor,
            f.bus.truncate(),
            map,
            s,
        );
        // (the place row, the cards and the stop list: the plugin's panel has the rest of the
        // frame, and says whether the cards go over its map)
        if !framed && !remote && !look.no_nav_ui {
            let loc_h = self.place_row_height(s);
            self.draw_place_row(&mut p, Rect::new(0.0, map.bottom(), pw, loc_h), 10.0 * s, s);
        }
        if cards && !look.no_nav_ui {
            if look.glass {
                self.draw_thin_texts(&mut p, f, wd, net, map, map_radius, s);
            } else {
                self.draw_cards(&mut p, f, wd, net, map, s, &pal);
            }
        }
        if self.schedule && !framed && !remote && !look.no_nav_ui {
            let loc_h = self.place_row_height(s);
            let r = Rect::new(0.0, map.bottom() + loc_h, pw, ph - map.bottom() - loc_h);
            match self.board.filter(|_| look.plugins) {
                // (a plugin's board: its panel is drawn over the card here)
                Some(_) => p.rect(r, pal.card.alpha(1.0)),
                None => self.draw_schedule(&mut p, f, r, s, &pal),
            }
        }
        Self::draw_grip(&mut p, look, pw, ph, &pal);

        // --- to the GPU
        let (Some(gpu), device, queue) = (self.gpu.as_mut(), &renderer.device, &renderer.queue)
        else {
            return;
        };
        if let Some(b) = built {
            b.put(gpu, device, queue, [0, 12, 8, 13]);
        }
        gpu.upload(device, queue, 2, &p.verts);
        let end = p.len();
        self.painter = p;
        let (icon_n, icon_tex) = self.place.upload(gpu, device, queue, 16, &icon_verts);
        gpu.upload_atlas(queue, &mut self.atlas);
        let clip = [0.0, 0.0, pw, ph];
        let depth_layer = view.layer.with_depth();
        let mut layers = [
            Layer::flat(clip, radius, 1.0),
            view.layer,
            view.layer.with_shadow(),
            depth_layer,
            depth_layer,
            Layer::flat(clip, radius, look.backdrop),
        ];
        // The cockpit setting fades the map and its labels too; opaque map geometry
        // would otherwise cover the background whose opacity was changed.
        for l in layers.iter_mut() {
            l.opacity *= look.fade;
        }
        let three = self.show_3d && !self.classic_2d;
        let draws = panel_draws(
            self.roads.as_ref(),
            three,
            &view,
            [bg_end, traffic_end, end],
            route_n,
            (icon_n, icon_tex),
        );
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("navigator"),
        });
        let offscreen = beside.is_some();
        match beside {
            Some(attachments) => gpu.render_with(
                attachments,
                device,
                queue,
                &mut enc,
                target,
                size,
                Some(look.clear),
                &layers,
                &draws,
            ),
            None => gpu.render(
                device,
                queue,
                &mut enc,
                target,
                size,
                Some(look.clear),
                &layers,
                &draws,
            ),
        }
        let drawn = enc.finish();
        if remote {
            self.remote_pic.commands = Some(drawn);
        } else if offscreen {
            queue.submit([drawn]);
        } else {
            renderer.submit_with_frame(drawn);
        }
    }

    /// The ground (buffer 0): built again when the bus went far, tiles brought lanes, the map's
    /// layers came or the look changed. What has just arrived, to upload.
    #[allow(clippy::too_many_arguments)]
    fn panel_ground(
        &mut self,
        renderer: &Renderer,
        bus: DVec2,
        net: Option<&Network>,
        map: Rect,
        zoom: f64,
        look: &PanelLook,
        pal: &Palette,
    ) -> Option<super::build::Built> {
        let lanes_now = net.map(|n| n.lanes.len()).unwrap_or(0);
        let look_key = self.look_key();
        let visible_reach =
            super::build::view::panel_reach(zoom, map.w, map.h).unwrap_or(PANEL_REACH);
        let reach =
            super::build::view::panel_build_reach(map.w, map.h).unwrap_or(PANEL_REACH + 150.0);
        let scaled_reach = super::build::view::panel_reach(MAX_ZOOM / look.map_scale, map.w, map.h)
            .unwrap_or(visible_reach);
        let reach = reach.max(scaled_reach + 150.0);
        if self.remote_pic.drawing {
            self.remote_pic.reach = reach;
        } else if !look.plugins {
            self.screen_state.reach = reach;
        }
        let reach = reach
            .max(self.remote_pic.reach)
            .max(self.screen_state.reach);
        let rebuild = match &self.roads {
            None => lanes_now > 0 || self.map_data.is_some(),
            Some(r) => {
                r.look != look_key
                    || super::build::view::panel_moved(
                        r.reach,
                        visible_reach,
                        (r.anchor - bus).length(),
                    )
                    || (r.lanes_seen != lanes_now && self.time - r.built_at > 1.5)
            }
        };
        // (on a worker when the map's network is there; the picture keeps the old part meanwhile)
        let mut built = None;
        if let Some(job) = self.panel_job.as_ref() {
            match job.poll() {
                Ok(Some(mut b)) => {
                    let (look, lanes, reach) = job.meta;
                    let [_, houses @ ..] = b.counts;
                    self.roads = Some(Roads {
                        look,
                        reach,
                        anchor: b.anchor,
                        lanes_seen: lanes,
                        houses,
                        runs: std::mem::take(&mut b.runs),
                        built_at: self.time,
                    });
                    built = Some(b);
                    self.panel_job = None;
                }
                Ok(None) => {}
                Err(()) => self.panel_job = None,
            }
        }
        if rebuild && self.panel_job.is_none() && built.is_none() {
            let anchor = bus;
            let mut parts = self.ground_parts(net, None);
            let screen_zoomed_out = self.screen.is_some_and(|s| s.on && s.map_scale < 1.0);
            parts.house_reach = Some(if look.map_scale < 1.0 || screen_zoomed_out {
                reach.max(PANEL_REACH)
            } else {
                PANEL_REACH
            });
            // The older-style navigator needs only roads and route data.
            // Skip terrain meshes, map packages, buildings and their shadows entirely.
            if self.classic_2d {
                parts.md = None;
                parts.surface = None;
            }
            let look = if self.classic_2d {
                GroundLook {
                    surfaces: false,
                    trees: false,
                    dashes: false,
                    tol: 1.0,
                }
            } else {
                GroundLook {
                    surfaces: true,
                    trees: true,
                    dashes: true,
                    tol: 0.0,
                }
            };
            let mpp =
                (2.0 * zoom * (FOV.to_radians() as f64 * 0.5).tan() / map.h.max(1.0) as f64) as f32;
            let paved = !self.classic_2d;
            let models = (!self.classic_2d).then_some(PANEL_MODELS);
            if self.global.is_some() {
                let pal2 = *pal;
                let device = renderer.device.clone();
                self.panel_job = Some(super::build::Job::start(
                    (look_key, lanes_now, reach),
                    move || {
                        super::build::build(
                            &parts, anchor, reach, &pal2, look, paved, models, true, mpp,
                        )
                        .made_on(&device)
                    },
                ));
            } else {
                let mut b =
                    super::build::build(&parts, anchor, reach, pal, look, paved, models, true, mpp);
                let [_, houses @ ..] = b.counts;
                self.roads = Some(Roads {
                    look: look_key,
                    reach,
                    anchor,
                    lanes_seen: lanes_now,
                    houses,
                    runs: std::mem::take(&mut b.runs),
                    built_at: self.time,
                });
                built = Some(b);
            }
        }
        built
    }

    /// The camera behind and above the bus (`bus` and the camera relative to the anchor).
    fn panel_camera(&self, bus: DVec2, zoom: f64, heading: f64, look: &PanelLook) -> Mat4 {
        let hd = heading.to_radians();
        let fwd = DVec2::new(hd.sin(), hd.cos());
        let look_at = look.camera_target(bus, fwd, zoom);
        let pitch = (if self.classic_2d {
            90.0
        } else if self.show_3d {
            PITCH
        } else {
            PITCH + 8.0
        })
        .to_radians();
        let back = fwd * zoom * pitch.cos();
        let eye = DVec3::new(look_at.x - back.x, look_at.y - back.y, zoom * pitch.sin());
        let up = if self.classic_2d {
            Vec3::new(fwd.x as f32, fwd.y as f32, 0.0)
        } else {
            Vec3::Z
        };
        Mat4::look_at_rh(
            eye.as_vec3(),
            Vec3::new(look_at.x as f32, look_at.y as f32, 0.0),
            up,
        )
    }

    /// The route ahead (buffers 1 and 9), rebuilt for route changes or three metres of progress:
    /// how many vertices of it to draw.
    fn panel_route(
        &mut self,
        renderer: &Renderer,
        f: &NavFrame,
        anchor: DVec2,
        history: bool,
        ground_built: bool,
        pal: &Palette,
    ) -> u32 {
        let history_slot = usize::from(history);
        let global = self.global.clone();
        let route_net = global.as_deref().or(f.traffic.map(|t| &t.net));
        let (Some(rn), false) = (route_net, self.route.lanes.is_empty()) else {
            self.route_mesh_history = [None, None];
            self.route_mesh_uploaded = None;
            return 0;
        };
        let first = self
            .route
            .lanes
            .get(
                self.route
                    .progress
                    .min(self.route.lanes.len().saturating_sub(1)),
            )
            .copied();
        let bus_lane = first.map(|l| lane_from_right(rn, l, f.bus)).unwrap_or(0);
        let key = (
            self.route.version,
            self.jam_version,
            anchor,
            bus_lane,
            self.look_key(),
            self.route.s,
        );
        let cached_route = self.route_mesh_history[history_slot].as_ref();
        let route_changed = cached_route.is_none_or(|(cached, _, _)| {
            ground_built
                || cached.0 != key.0
                || cached.1 != key.1
                || cached.2 != key.2
                || cached.3 != key.3
                || cached.4 != key.4
                || route_position_changed(cached.5, key.5)
        });
        if route_changed {
            let mut p = Painter::new();
            let route_reach = self
                .roads
                .as_ref()
                .map_or(PANEL_REACH, |r| r.reach.max(PANEL_REACH));
            let style = RouteStyle {
                extra_m: -0.6,
                min_px: 5.0,
                arrows: Some((32.0, 900.0)),
                max_len: 12_000.0,
                near: Some((anchor, route_reach)),
            };
            if history {
                let lanes = if self.route.original_lanes.is_empty() {
                    &self.route.lanes
                } else {
                    &self.route.original_lanes
                };
                history_route(
                    &mut p,
                    rn,
                    lanes,
                    anchor,
                    route_reach,
                    &self.route_jam,
                    &style,
                    bus_lane,
                    pal,
                );
            }
            mapmesh::roads::build_route_to(
                &mut p,
                rn,
                &self.route.lanes[self.route.progress.min(self.route.lanes.len())..],
                anchor,
                self.route.s,
                &self.route_jam,
                &style,
                bus_lane,
                pal,
                self.destination
                    .as_ref()
                    .and_then(|d| d.path.as_ref().map(|p| p.end_s)),
            );
            self.draw_waypoint_routes(&mut p, rn, anchor, &style, pal);
            let count = p.len();
            self.route_mesh_history[history_slot] = Some((key, p.verts, count));
            self.route_mesh_generation[history_slot] =
                self.route_mesh_generation[history_slot].wrapping_add(1);
        }
        let generation = self.route_mesh_generation[history_slot];
        let Some((_, verts, count)) = &self.route_mesh_history[history_slot] else {
            return 0;
        };
        if self.route_mesh_uploaded != Some((history_slot, generation)) {
            let (solid, ghost) = solid_and_ghost(verts, 0.3);
            if let Some(gpu) = self.gpu.as_mut() {
                gpu.upload(&renderer.device, &renderer.queue, 1, &solid);
                gpu.upload(&renderer.device, &renderer.queue, 9, &ghost);
                self.route_mesh_uploaded = Some((history_slot, generation));
            }
        }
        *count
    }

    /// The roads where the traffic is slow and the cars: drawn over the route and the houses in
    /// their order, with no depth (a vehicle's edge, body and windscreen lie one on the other,
    /// and at a depth of their own they fought over it from far). The public transport is
    /// returned: place, heading and line.
    fn draw_traffic(
        &self,
        p: &mut Painter,
        f: &NavFrame,
        view: &PanelView,
        look: &PanelLook,
    ) -> Vec<(DVec3, f64, Option<String>, bool)> {
        // other roads where the traffic is slow or stands: a band in its colour beside the
        // road's middle (as a map service draws it)
        if let Some(net) = f.traffic.map(|t| &t.net) {
            for (&lane, &c) in &self.congestion {
                let lv = level(c);
                if lv < 2 {
                    continue;
                }
                let Some(l) = net.lanes.get(lane) else {
                    continue;
                };
                if (l.start() - f.bus).truncate().length() > 900.0 || l.kind != LaneKind::Street {
                    continue;
                }
                let pts: Vec<Vec3> = l.points.iter().map(|q| view.rel(*q)).collect();
                p.ribbon(
                    &pts,
                    (l.width * 0.45).max(1.4),
                    2.4,
                    style::TRAFFIC[(lv - 1).min(3)],
                    true,
                );
            }
        }
        // the public transport as drops with their lines (over the map's marks, on the screen);
        // the map's own timetabled trains are left out
        let mut transit: Vec<(DVec3, f64, Option<String>, bool)> = Vec::new();
        if let Some(t) = f.traffic.filter(|_| self.show_ai && !look.no_nav_ui) {
            for c in &t.cars {
                if c.gone
                    || (c.is_rail() && !c.is_tram())
                    || in_the_air(c, &t.net)
                    || (c.vehicle.position - f.bus).truncate().length() > view.zoom * 3.5 + 150.0
                {
                    continue;
                }
                let (color, line) = traffic_kind(c);
                let at = self.smoothed_position(c);
                if color == DOT {
                    let centre = view.rel(at);
                    if self.show_cars && car_dot_visible(&view.layer, centre) {
                        car_dot(p, centre, self.light);
                    }
                } else {
                    transit.push((at, c.vehicle.heading, line, c.is_tram()));
                }
            }
        }
        transit
    }

    /// The corner to pull for another size, on a navigator that is a widget.
    fn draw_grip(ui: &mut Painter, look: &PanelLook, pw: f32, ph: f32, pal: &Palette) {
        if !look.grip {
            return;
        }
        let s = look.scale;
        let c = Vec2::new(pw - 7.0 * s, ph - 7.0 * s);
        for k in 0..3 {
            let o = (k as f32 * 4.0 + 3.0) * s;
            ui.line(
                c + Vec2::new(-o, 0.0),
                c + Vec2::new(0.0, -o),
                1.4 * s,
                pal.card_dim.alpha(0.7),
            );
        }
    }

    /// The card alone, under a plugin's panel that fills the frame and has no map: nothing of
    /// the map is built or drawn.
    fn draw_card_alone(
        &mut self,
        renderer: &Renderer,
        target: &wgpu::TextureView,
        size: (u32, u32),
        pal: &Palette,
        look: &PanelLook,
    ) {
        let (pw, ph) = (size.0 as f32, size.1 as f32);
        let radius = look.radius;
        let mut p = Painter::new();
        p.rounded(
            Rect::new(0.0, 0.0, pw, ph),
            radius,
            self.frame_card.unwrap_or(pal.card),
        );
        let n_bg = p.len();
        Self::draw_grip(&mut p, look, pw, ph, pal);
        let (Some(gpu), device, queue) = (self.gpu.as_mut(), &renderer.device, &renderer.queue)
        else {
            return;
        };
        gpu.upload(device, queue, 2, &p.verts);
        let clip = [0.0, 0.0, pw, ph];
        let mut layers = [
            Layer::flat(clip, radius, 1.0),
            Layer::flat(clip, radius, look.backdrop),
        ];
        for l in layers.iter_mut() {
            l.opacity *= look.fade;
        }
        let draws = [
            Draw {
                buffer: 2,
                range: 0..n_bg,
                layer: 1,
                texture: 0,
            },
            Draw {
                buffer: 2,
                range: n_bg..p.len(),
                layer: 0,
                texture: 0,
            },
        ];
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("navigator"),
        });
        gpu.render(
            device,
            queue,
            &mut enc,
            target,
            size,
            Some(look.clear),
            &layers,
            &draws,
        );
        renderer.submit_with_frame(enc.finish());
    }

    /// The marks over the map: the stops ahead, the other players, the public transport's line
    /// tags and the bus itself.
    #[allow(clippy::too_many_arguments)]
    fn draw_map_marks(
        &mut self,
        ui: &mut Painter,
        f: &NavFrame,
        view: &PanelView,
        s: f32,
        history: bool,
        mut transit: Vec<(DVec3, f64, Option<String>, bool)>,
        pal: &Palette,
    ) {
        let map = view.map;
        let n_stops = f.stops.len();
        let markers = spaced_markers(
            f.stops
                .iter()
                .enumerate()
                .filter(|_| !history || !self.trip_completed)
                .filter_map(|(k, st)| {
                    view.on_screen(st.position)
                        .filter(|p| map.contains(*p))
                        .map(|p| (k, p))
                }),
            20.0 * s,
        );
        if history {
            let done = spaced_markers(
                self.completed_stops
                    .iter()
                    .enumerate()
                    .filter_map(|(k, st)| {
                        let position = if st.position == DVec3::ZERO {
                            self.stop_pos.get(&st.object_id).copied()?
                        } else {
                            st.position
                        };
                        view.on_screen(position)
                            .filter(|p| map.contains(*p))
                            .map(|p| (k, p))
                    }),
                20.0 * s,
            );
            for (_, sp) in done.into_iter().rev() {
                stop_pin_color(
                    ui,
                    &mut self.atlas,
                    sp,
                    false,
                    false,
                    s,
                    Color::hex(0x808080),
                );
            }
        }
        for (k, sp) in markers.into_iter().rev() {
            stop_pin(ui, &mut self.atlas, sp, k == 0, k + 1 == n_stops, s);
        }
        transit.sort_by(|a, b| (a.0 - f.bus).length().total_cmp(&(b.0 - f.bus).length()));
        // (the bus's own tag keeps its place: it is drawn last, over whatever is there)
        let own = view.on_screen(f.bus).and_then(|p| self.own_place(p, s));
        let mut taken: Vec<Rect> = own.into_iter().collect();
        for pl in &f.players {
            let Some(p) = view.on_screen(pl.position).filter(|p| map.contains(*p)) else {
                continue;
            };
            let a = (angle_diff(view.heading, pl.heading) as f32).to_radians();
            if self.player_badge(ui, pl, p, a, s, &mut taken) {
                continue;
            }
            puck(ui, p, a, 7.5 * s, player_color(pl));
            let px = 9.5 * s;
            let name = self.fonts.fit(&pl.name, px, Weight::Bold, 90.0 * s);
            let w = self.fonts.width(&name, px, Weight::Bold) + 10.0 * s;
            let r = Rect::new(p.x - w * 0.5, p.y - 25.0 * s, w, 14.0 * s);
            if taken.iter().any(|o| rects_overlap(o, &r)) {
                continue;
            }
            taken.push(r);
            ui.rounded(r, 7.0 * s, player_color(pl));
            ui.text_in(
                &mut self.atlas,
                &self.fonts,
                &name,
                px,
                Weight::Bold,
                r,
                Align::Center,
                Color::WHITE,
            );
        }
        for (pos, heading, line, tram) in &transit {
            let Some(p) = view.on_screen(*pos).filter(|p| map.contains(*p)) else {
                continue;
            };
            let h = heading.to_radians();
            let Some(ahead) = view.on_screen(*pos + DVec3::new(h.sin(), h.cos(), 0.0) * 5.0) else {
                continue;
            };
            transit_drop(
                ui,
                &mut self.atlas,
                &self.fonts,
                p,
                ahead - p,
                line.as_deref(),
                *tram,
                s,
                &mut taken,
                pal,
            );
        }
        if let Some(bp) = view.on_screen(f.bus) {
            let a = (angle_diff(view.heading, f.heading) as f32).to_radians();
            self.own_arrow(ui, bp, a, s, style::LIGHT.route);
        }
    }

    /// A key that changes with everything the ground's look depends on.
    pub(super) fn look_key(&self) -> u64 {
        (self.light as u64)
            | (self.show_3d as u64) << 1
            | (self.show_surface as u64) << 2
            | (self.classic_2d as u64) << 15
            | self.surface_version << 3
            | (self.map_version << 20)
            | (self.roads_version << 36)
    }
}

/// The panel's draws in their order: the ground and houses in view, the route, the traffic,
/// the icons and the cards. `ends` are where the background, the traffic and the cards end
/// in buffer 2.
fn panel_draws(
    roads: Option<&Roads>,
    three: bool,
    view: &PanelView,
    [bg_end, traffic_end, end]: [u32; 3],
    route_n: u32,
    (icon_n, icon_tex): (u32, usize),
) -> Vec<Draw> {
    let solid_n = roads.map_or(0, |r| r.houses[1] as u32);
    let mpp = view.layer.px_scale * view.zoom as f32 * 4.0;
    let seen = |part: usize, on: bool| match (roads, on) {
        (Some(r), true) => super::cull::visible(&r.runs[part], view.layer.view_proj, mpp),
        _ => Vec::new(),
    };
    let mut draws = vec![Draw {
        buffer: 2,
        range: 0..bg_end,
        layer: 5,
        texture: 0,
    }];
    for (buffer, part, on, layer) in [
        (0, 0, true, 1),
        (13, 3, !three, 1),
        (12, 1, three, 2),
        (8, 2, three, 3),
    ] {
        draws.extend(seen(part, on).into_iter().map(|range| Draw {
            buffer,
            range,
            layer,
            texture: 0,
        }));
    }
    draws.extend([
        Draw {
            buffer: 9,
            range: 0..if three && solid_n > 0 { route_n } else { 0 },
            layer: 1,
            texture: 0,
        },
        Draw {
            buffer: 1,
            range: 0..route_n,
            layer: 4,
            texture: 0,
        },
        Draw {
            buffer: 2,
            range: bg_end..traffic_end,
            layer: 1,
            texture: 0,
        },
        Draw {
            buffer: 16,
            range: 0..icon_n,
            layer: 0,
            texture: icon_tex,
        },
        Draw {
            buffer: 2,
            range: traffic_end..end,
            layer: 0,
            texture: 0,
        },
    ]);
    draws
}

/// A stop on the map: a white pin with the bus sign, blue for the next, red with a flag for the
/// last.
pub(super) fn stop_pin(
    ui: &mut Painter,
    atlas: &mut Atlas,
    p: Vec2,
    next: bool,
    last: bool,
    s: f32,
) {
    let fill = if next {
        style::LIGHT.route
    } else if last {
        Color::hex(0xe5483d)
    } else {
        Color::hex(0x5d6b80)
    };
    stop_pin_color(ui, atlas, p, next, last, s, fill);
}

fn stop_pin_color(
    ui: &mut Painter,
    atlas: &mut Atlas,
    p: Vec2,
    next: bool,
    last: bool,
    s: f32,
    fill: Color,
) {
    let r = if next { 9.0 } else { 7.0 } * s;
    ui.circle(
        p + Vec2::new(0.0, 1.2 * s),
        r + 1.5 * s,
        Color::rgba(0, 0, 0, 0.18),
    );
    ui.circle(p, r + 1.5 * s, Color::WHITE);
    ui.circle(p, r, fill);
    ui.icon(
        atlas,
        if last {
            "sports_score"
        } else {
            "directions_bus"
        },
        p,
        r * 1.45,
        Color::WHITE,
    );
}

/// The bus or a player: a white disc with an arrow in it the way it faces (`angle`: radians,
/// clockwise from up on the screen), a soft shadow under it.
pub(super) fn puck(ui: &mut Painter, at: Vec2, angle: f32, r: f32, fill: Color) {
    ui.circle(
        at + Vec2::new(0.0, r * 0.12),
        r * 1.28,
        Color::rgba(0, 0, 0, 0.2),
    );
    ui.circle(at, r * 1.18, Color::WHITE);
    ui.circle(at, r, fill);
    let rot = |v: Vec2| {
        Vec2::new(
            v.x * angle.cos() - v.y * angle.sin(),
            v.x * angle.sin() + v.y * angle.cos(),
        )
    };
    let k = r * 0.68;
    let tip = at + rot(Vec2::new(0.0, -1.0) * k);
    let l = at + rot(Vec2::new(-0.72, 0.75) * k);
    let m = at + rot(Vec2::new(0.0, 0.38) * k);
    let rr = at + rot(Vec2::new(0.72, 0.75) * k);
    ui.tri(tip, l, m, Color::WHITE, Color::WHITE, Color::WHITE);
    ui.tri(tip, m, rr, Color::WHITE, Color::WHITE, Color::WHITE);
}

/// A car on the map: a small dot with a pale ring (as the other drivers were always shown).
pub(super) fn car_dot(p: &mut Painter, at: Vec3, light: bool) {
    let (edge, fill) = if light {
        (Color::rgba(255, 255, 255, 0.95), Color::hex(0x5b6b84))
    } else {
        (Color::rgba(14, 16, 20, 0.9), Color::hex(0x9fb0c8))
    };
    p.world_disc(at, 1.9, 4.2, edge);
    p.world_disc(at, 1.35, 3.0, fill);
}

mod cards;
#[cfg(test)]
mod tests;
mod thin;
