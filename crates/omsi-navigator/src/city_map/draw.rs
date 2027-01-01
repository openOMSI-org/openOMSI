//! The city map's picture: what goes over its ground - the traffic, the route's marks, the names,
//! the cards and the buttons - and the draws.

use super::super::panel::{car_dot, puck, solid_and_ghost, stop_pin};
use super::super::style::{self, Palette};
use super::super::*;
use super::{CITY_FOV, CityMap};

/// The city map's window as one picture shows it: its camera relative to `anchor`.
struct CityView {
    anchor: DVec2,
    vpm: Mat4,
    win: Rect,
    s: f32,
    /// How far the view is turned (`CityMap::phi`).
    phi: f64,
}

impl CityView {
    fn rel(&self, q: DVec3) -> Vec3 {
        (q.truncate() - self.anchor).as_vec2().extend(0.0)
    }

    fn on_screen(&self, q: DVec3) -> Option<Vec2> {
        project(self.vpm, [0.0, 0.0, self.win.w, self.win.h], self.rel(q))
    }
}

impl Navigator {
    /// Draw the city map and lay it over the picture.
    pub(crate) fn city(&mut self, renderer: &Renderer, scene: &mut Scene, f: &NavFrame) {
        self.atlas.begin_frame();
        let pal = *style::palette(self.light);
        let (sw, sh) = f.screen;
        let (w, h) = ((sw * 0.86).round(), (sh * 0.86).round());
        let (x0, y0) = (((sw - w) * 0.5).round(), ((sh - h) * 0.5).round());
        self.city.rect = [x0, y0, x0 + w, y0 + h];
        let (tw, th) = (w as u32, h as u32);
        self.ensure_gpu(renderer);
        let tex = self.city_target(renderer, scene, (tw, th));
        if self.city.follow {
            self.city.center = f.bus.truncate();
        }
        let want_tilt = self.tilt_for(self.city.mpp);
        self.city.tilt += (want_tilt - self.city.tilt) * (1.0 - (-f.dt * 7.0).exp());
        if (self.city.tilt - want_tilt).abs() < 0.01 {
            self.city.tilt = want_tilt;
        }
        let phi = self.ease_turn(f.heading, f.dt as f64);
        let s = (h / 760.0).clamp(0.95, 2.0) * f.ui_scale;
        self.city.pin_scale = s;
        let global = self.global.clone();
        let net = global.as_deref().or(f.traffic.map(|t| &t.net));
        if let Some(n) = net {
            self.city_extent(n);
        }
        let built = self.city_ground(&renderer.device, net, w, h, &pal);
        let anchor = self
            .city
            .ground
            .map(|g| g.anchor)
            .unwrap_or_else(|| crate::build::anchor_without_ground(self.city.center));
        let route_verts = self.city_route(net, f, anchor, s, &pal).map(|p| p.verts);
        // the ways of the ticked lines (buffer 18)
        let ln_verts = self.lines_mesh(anchor, w, h, s);
        let ln_n = self.lines_mesh_len();
        // the camera, relative to the anchor
        let cam = Self::city_cam(self.city.mpp, self.city.tilt, self.city.phi, w, h);
        let shift = (self.city.center - anchor).as_vec2();
        let vpm = cam.vp * Mat4::from_translation(-shift.extend(0.0));
        let world = Layer {
            view_proj: vpm,
            viewport: [0.0, 0.0, w, h],
            clip: [0.0, 0.0, w, h],
            radius: 14.0 * s,
            opacity: 1.0,
            px_scale: 2.0 * (CITY_FOV.to_radians() * 0.5).tan() / h,
            depth: false,
            shadow: false,
            height: 1.0,
        };
        let depth = world.with_depth();
        let houses = depth.with_height(self.city.tilt);
        let shadows = world.with_shadow().with_height(self.city.tilt);
        let win = Rect::new(0.0, 0.0, w, h);
        let view = CityView {
            anchor,
            vpm,
            win,
            s,
            phi,
        };
        // (for the package's places: a point behind the camera lies far off the window)
        let on_screen = |q: DVec3| -> Vec2 { view.on_screen(q).unwrap_or(Vec2::splat(-1e6)) };
        let mut p = std::mem::take(&mut self.painter);
        p.clear();
        p.rounded(win, 14.0 * s, pal.land);
        let bg_end = p.len();
        let mut transit = self.city_traffic(&mut p, f, &view);
        // the vehicles on a ticked line ringed in that line's colour (and counted for its card)
        let on_line = self.ring_ticked_lines(&transit, anchor, &mut p);
        let traffic_end = p.len();
        // marks, names, cards
        let markers = spaced_markers(
            f.stops
                .iter()
                .enumerate()
                .filter_map(|(k, st)| view.on_screen(st.position).map(|p| (k, p)))
                .filter(|(_, p)| win.contains(*p)),
            20.0 * s,
        );
        let mut taken: Vec<Rect> = markers
            .iter()
            .map(|(_, p)| Rect::new(p.x - 10.0 * s, p.y - 10.0 * s, 20.0 * s, 20.0 * s))
            .collect();
        taken.push(Rect::new(0.0, 0.0, w * 0.55, 70.0 * s));
        taken.push(Rect::new(w - 70.0 * s, 0.0, 70.0 * s, 230.0 * s));
        let stop_labels = self.city_stop_labels(f, &view, &markers, &mut taken);
        transit.sort_by(|a, b| (a.0 - f.bus).length().total_cmp(&(b.0 - f.bus).length()));
        for (pos, heading, line, tram) in &transit {
            let Some(at) = view.on_screen(*pos).filter(|p| win.contains(*p)) else {
                continue;
            };
            let h = heading.to_radians();
            let Some(ahead) = view.on_screen(*pos + DVec3::new(h.sin(), h.cos(), 0.0) * 5.0) else {
                continue;
            };
            transit_drop(
                &mut p,
                &mut self.atlas,
                &self.fonts,
                at,
                ahead - at,
                line.as_deref(),
                *tram,
                s,
                &mut taken,
                &pal,
            );
        }
        if let Some(sf) = self.surface.as_deref().filter(|_| self.show_surface) {
            self.place.draw_names(
                &mut p,
                &mut self.atlas,
                &self.fonts,
                sf,
                self.light,
                self.city.mpp,
                &mut taken,
                win,
                s,
                &on_screen,
            );
        }
        self.city_street_names(&mut p, &view, &mut taken, &pal);
        self.terrain_labels(&mut p, &on_screen, win, s, &mut taken);
        self.city_marks(&mut p, f, &view, (markers, stop_labels), &mut taken, &pal);
        self.draw_destination_markers(
            &mut p,
            &|q| view.on_screen(q.extend(0.0)),
            win,
            s,
            true,
            &pal,
        );
        let turn = ((f.heading as f64).to_radians() - view.phi) as f32;
        self.own_badge(&mut p, view.on_screen(f.bus), turn, s);
        let icon_verts = self.city_icons(&on_screen, win, s);
        // --- the cards: the trip top left, the buttons top right, the scale bottom left
        let pad = 14.0 * s;
        let head = self.city_trip_card(&mut p, f, net, w, pad, s, &pal);
        let bs = 38.0 * s;
        let bx = w - pad - bs;
        let close = Rect::new(bx, pad, bs, bs);
        self.city_buttons(&mut p, close, s, &pal);
        // the Terrain and Lines buttons left of the close button, the lines panel left of the column, the compass
        self.draw_top_controls(
            &mut p,
            (w, h, s),
            (pad, bs, bx, close),
            &on_line,
            &on_screen,
        );
        self.draw_destination_controls(&mut p, head, s, &pal);
        if self.show_surface && self.place.has_location() {
            self.place
                .draw_chips(&mut p, &mut self.atlas, &self.fonts, head, w, pad, s);
        }
        self.draw_credit(&mut p, w, h, s);
        self.draw_scale_bar(&mut p, h, pad, s, &pal);

        // --- to the GPU
        let Some(view) = renderer.texture_view(scene, tex) else {
            return;
        };
        let (Some(gpu), device, queue) = (self.gpu.as_mut(), &renderer.device, &renderer.queue)
        else {
            return;
        };
        if let Some(b) = built {
            b.put(gpu, device, queue, [7, 14, 10, 15]);
        }
        if let Some(v) = route_verts {
            let (solid, ghost) = solid_and_ghost(&v, 0.3);
            gpu.upload(device, queue, 4, &solid);
            gpu.upload(device, queue, 11, &ghost);
        }
        if let Some(v) = ln_verts {
            gpu.upload(device, queue, 18, &v);
        }
        gpu.upload(device, queue, 5, &p.verts);
        let end = p.len();
        self.painter = p;
        let (icon_n, icon_tex) = self.place.upload(gpu, device, queue, 17, &icon_verts);
        gpu.upload_atlas(queue, &mut self.atlas);
        let flat = Layer::flat([0.0, 0.0, w, h], 14.0 * s, 1.0);
        let layers = [flat, world, shadows, houses, depth];
        let draws = self
            .city
            .draws([bg_end, traffic_end, end], ln_n, (icon_n, icon_tex));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("city map"),
        });
        gpu.render(
            device,
            queue,
            &mut enc,
            &view,
            (tw, th),
            Some(wgpu::Color::TRANSPARENT),
            &layers,
            &draws,
        );
        renderer.submit_with_frame(enc.finish());
        scene.overlays.push((tex, [x0, y0, x0 + w, y0 + h]));
    }

    /// The picture the city map is drawn into, made again when its size changed.
    fn city_target(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        (tw, th): (u32, u32),
    ) -> TextureId {
        if let Some((t, w, h)) = self.city.target {
            if (w, h) == (tw, th) {
                return t;
            }
            renderer.free_texture(scene, t);
            scene.premultiplied.remove(&t);
        }
        let t = renderer.add_render_texture(scene, tw, th);
        scene.premultiplied.insert(t);
        self.city.target = Some((t, tw, th));
        t
    }

    /// The cars, over the route in their order with no depth (see the small map); the public
    /// transport is returned: place, heading and line.
    fn city_traffic(
        &mut self,
        p: &mut Painter,
        f: &NavFrame,
        view: &CityView,
    ) -> Vec<(DVec3, f64, Option<String>, bool)> {
        let mut transit: Vec<(DVec3, f64, Option<String>, bool)> = Vec::new();
        // (from far the cars are left out; the map's own timetabled trains always)
        let far = self.city.mpp > 1.6;
        if let Some(t) = f.traffic.filter(|_| self.show_ai) {
            for car in t.cars.iter().filter(|c| !c.gone && !in_the_air(c, &t.net)) {
                let (at, signs) = self.drawn_car(car);
                let (color, line) = traffic_kind(car, signs);
                if color == DOT {
                    if !far && self.show_cars {
                        car_dot(p, view.rel(at), self.light);
                    }
                } else {
                    transit.push((at, car.vehicle.heading, line, car.is_tram()));
                }
            }
        }
        if self.show_ai && self.show_ai_all {
            for v in self.live_vehicles() {
                transit.push((v.pos, v.heading, Some(v.line.clone()), false));
            }
        }
        transit
    }

    /// The stops' names and times beside their pins, where there is room: which stop, the text
    /// and its place.
    fn city_stop_labels(
        &self,
        f: &NavFrame,
        view: &CityView,
        markers: &[(usize, Vec2)],
        taken: &mut Vec<Rect>,
    ) -> Vec<(usize, String, Rect)> {
        let (win, s, n_stops) = (view.win, view.s, f.stops.len());
        let mut stop_labels = Vec::new();
        for &(k, p) in markers {
            if self.city.mpp >= 4.0 && k != 0 && k + 1 != n_stops {
                continue;
            }
            let st = &f.stops[k];
            let weight = if k == 0 { Weight::Bold } else { Weight::Medium };
            let name = format!(
                "{}  {:02}:{:02}",
                st.name.trim(),
                (st.arrival / 3600.0) as i32 % 24,
                ((st.arrival % 3600.0) / 60.0) as i32
            );
            let name = self
                .fonts
                .fit(&name, 12.5 * s, weight, (300.0 * s).min(win.w * 0.3));
            let lw = self.fonts.width(&name, 12.5 * s, weight) + 16.0 * s;
            if let Some(r) = stop_label_rect(p, lw, s, win, taken) {
                taken.push(r);
                stop_labels.push((k, name, r));
            }
        }
        stop_labels
    }

    /// Street names along their roads, with a halo, where there is room.
    fn city_street_names(
        &mut self,
        ui: &mut Painter,
        view: &CityView,
        taken: &mut Vec<Rect>,
        pal: &Palette,
    ) {
        let (Some(st), true) = (self.streets.clone(), self.city.mpp < 3.2) else {
            return;
        };
        let (win, s) = (view.win, view.s);
        let px = 12.0 * s;
        for (q, a, id) in &st.labels {
            let Some(p) = view.on_screen(q.extend(0.0)) else {
                continue;
            };
            if !win.pad(60.0 * s, 30.0 * s).contains(p) {
                continue;
            }
            // the road's direction on the screen (tilted views turn it)
            let d = DVec2::new(a.cos() as f64, a.sin() as f64);
            let Some(ahead) = view.on_screen((*q + d * 10.0).extend(0.0)) else {
                continue;
            };
            let dir = ahead - p;
            let mut ang = dir.y.atan2(dir.x);
            if ang > std::f32::consts::FRAC_PI_2 {
                ang -= std::f32::consts::PI;
            } else if ang <= -std::f32::consts::FRAC_PI_2 {
                ang += std::f32::consts::PI;
            }
            let name = &st.names[*id as usize];
            let found = self.city.found == Some(*id);
            let px = if found { px * 1.3 } else { px };
            let tw = self.fonts.width(name, px, Weight::Medium);
            let (hx, hy) = (
                (ang.cos() * tw * 0.5).abs() + (ang.sin() * px * 0.6).abs(),
                (ang.sin() * tw * 0.5).abs() + (ang.cos() * px * 0.6).abs(),
            );
            let bb = Rect::new(p.x - hx, p.y - hy, hx * 2.0, hy * 2.0);
            if !found && taken.iter().any(|t| rects_overlap(t, &bb)) {
                continue;
            }
            taken.push(bb);
            for o in [
                Vec2::new(1.2, 0.0),
                Vec2::new(-1.2, 0.0),
                Vec2::new(0.0, 1.2),
                Vec2::new(0.0, -1.2),
            ] {
                ui.text_rotated(
                    &mut self.atlas,
                    &self.fonts,
                    name,
                    px,
                    Weight::Medium,
                    p + o * s,
                    ang,
                    pal.label_halo,
                );
            }
            ui.text_rotated(
                &mut self.atlas,
                &self.fonts,
                name,
                px,
                Weight::Medium,
                p,
                ang,
                if found {
                    Color::hex(0xf5a623)
                } else {
                    pal.label
                },
            );
        }
    }

    /// The stops' pins and names, the other players and the bus.
    fn city_marks(
        &mut self,
        ui: &mut Painter,
        f: &NavFrame,
        view: &CityView,
        (markers, stop_labels): (Vec<(usize, Vec2)>, Vec<(usize, String, Rect)>),
        taken: &mut Vec<Rect>,
        pal: &Palette,
    ) {
        let (win, s, phi, n_stops) = (view.win, view.s, view.phi, f.stops.len());
        for (k, p) in markers.into_iter().rev() {
            if self.city.mpp < 4.0 || k == 0 || k + 1 == n_stops {
                stop_pin(ui, &mut self.atlas, p, k == 0, k + 1 == n_stops, s);
            } else {
                ui.circle(p, 5.0 * s, Color::WHITE);
                ui.circle(p, 3.4 * s, Color::hex(0x5d6b80));
            }
        }
        for (k, name, r) in stop_labels {
            ui.shadow(r, 7.0 * s, 4.0 * s, Color::rgba(0, 0, 0, 0.12));
            ui.rounded(r, 7.0 * s, pal.card);
            ui.text_in(
                &mut self.atlas,
                &self.fonts,
                &name,
                12.5 * s,
                if k == 0 { Weight::Bold } else { Weight::Medium },
                r.pad(8.0 * s, 0.0),
                Align::Left,
                if k == 0 { pal.card_text } else { pal.card_dim },
            );
        }
        // (the bus's own tag keeps its place: it is drawn last, over whatever is there)
        self.own_tag = view.on_screen(f.bus).and_then(|p| self.own_place(p, s));
        taken.extend(self.own_tag);
        for pl in &f.players {
            let Some(p) = view.on_screen(pl.position).filter(|p| win.contains(*p)) else {
                continue;
            };
            let a = ((pl.heading as f64).to_radians() - phi) as f32;
            if self.player_badge(ui, pl, p, a, 1.1 * s, taken) {
                continue;
            }
            puck(ui, p, a, 8.5 * s, player_color(pl));
            let px = 11.0 * s;
            let name = self.fonts.fit(&pl.name, px, Weight::Bold, 140.0 * s);
            let tw = self.fonts.width(&name, px, Weight::Bold) + 12.0 * s;
            let r = Rect::new(p.x - tw * 0.5, p.y - 30.0 * s, tw, 16.0 * s);
            if taken.iter().any(|o| rects_overlap(o, &r)) {
                continue;
            }
            taken.push(r);
            ui.rounded(r, 8.0 * s, player_color(pl));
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
        if let Some(bp) = view.on_screen(f.bus) {
            let a = ((f.heading as f64).to_radians() - phi) as f32;
            self.own_arrow(ui, bp, a, s, pal.route);
        }
    }

    /// The trip, top left: its line, where it goes and the next stop.
    #[allow(clippy::too_many_arguments)]
    fn city_trip_card(
        &mut self,
        ui: &mut Painter,
        f: &NavFrame,
        net: Option<&Network>,
        w: f32,
        pad: f32,
        s: f32,
        pal: &Palette,
    ) -> Rect {
        let wd = &WORDS;
        let head = Rect::new(pad, pad, (w * 0.5).min(520.0 * s), 58.0 * s);
        ui.shadow(head, 14.0 * s, 10.0 * s, Color::rgba(0, 0, 0, 0.14));
        ui.rounded(head, 14.0 * s, pal.card);
        let mut x = head.x + 14.0 * s;
        if let Some(l) = f
            .line
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty() && self.destination.is_none())
        {
            let px = 13.0 * s;
            let l = self.fonts.fit(l, px, Weight::Bold, 60.0 * s);
            let lw = self.fonts.width(&l, px, Weight::Bold) + 14.0 * s;
            let r = Rect::new(x, head.y + 10.0 * s, lw, 20.0 * s);
            ui.rounded(r, 5.0 * s, BUS);
            ui.text_in(
                &mut self.atlas,
                &self.fonts,
                &l,
                px,
                Weight::Bold,
                r,
                Align::Center,
                Color::WHITE,
            );
            x += lw + 9.0 * s;
        }
        let title = self
            .destination
            .as_ref()
            .map(|d| format!("1/{} · {}", self.waypoints.len() + 1, d.name))
            .unwrap_or_else(|| {
                f.terminus
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| wd.no_duty.to_string())
            });
        let title = self
            .fonts
            .fit(&title, 15.0 * s, Weight::Bold, head.right() - x - 12.0 * s);
        ui.text_in(
            &mut self.atlas,
            &self.fonts,
            &title,
            15.0 * s,
            Weight::Bold,
            Rect::new(x, head.y + 8.0 * s, head.right() - x - 12.0 * s, 24.0 * s),
            Align::Left,
            pal.card_text,
        );
        let sub = if self.destination.is_some() {
            self.destination_info(net)
        } else {
            match f.stops.first() {
                Some(st) => {
                    let d = self
                        .next_dist
                        .map(|(_, d)| omsi_ui::units::Units::now().distance(d))
                        .unwrap_or_default();
                    format!(
                        "{}  ·  {}  ·  {:02}:{:02}",
                        st.name.trim(),
                        d,
                        (st.arrival / 3600.0) as i32 % 24,
                        ((st.arrival % 3600.0) / 60.0) as i32
                    )
                }
                None => omsi_ui::tr("Click map to navigate").into_owned(),
            }
        };
        let sub = self
            .fonts
            .fit(&sub, 12.5 * s, Weight::Medium, head.w - 28.0 * s);
        ui.text_in(
            &mut self.atlas,
            &self.fonts,
            &sub,
            12.5 * s,
            Weight::Medium,
            Rect::new(
                head.x + 14.0 * s,
                head.y + 32.0 * s,
                head.w - 28.0 * s,
                20.0 * s,
            ),
            Align::Left,
            pal.card_dim,
        );
        head
    }

    /// The buttons, top right: close apart, then a column (2D/3D, zoom in, zoom out, the bus).
    fn city_buttons(&mut self, ui: &mut Painter, close: Rect, s: f32, pal: &Palette) {
        self.city.buttons.clear();
        let bs = close.w;
        ui.shadow(close, bs * 0.5, 8.0 * s, Color::rgba(0, 0, 0, 0.14));
        ui.rounded(close, bs * 0.5, pal.card);
        ui.icon(
            &mut self.atlas,
            "close",
            close.center(),
            20.0 * s,
            pal.card_text,
        );
        self.city.buttons.push((close, 3));
        let col = Rect::new(close.x, close.bottom() + 12.0 * s, bs, bs * 4.0);
        ui.shadow(col, 12.0 * s, 8.0 * s, Color::rgba(0, 0, 0, 0.14));
        ui.rounded(col, 12.0 * s, pal.card);
        let three = self.city.three_d.unwrap_or(self.show_3d);
        for (k, id) in [4u8, 1, 2, 0].into_iter().enumerate() {
            let r = Rect::new(col.x, col.y + k as f32 * bs, bs, bs);
            if k > 0 {
                ui.rect(
                    Rect::new(r.x + 8.0 * s, r.y, r.w - 16.0 * s, 1.0),
                    pal.card_dim.alpha(0.25),
                );
            }
            match id {
                4 => {
                    ui.text_in(
                        &mut self.atlas,
                        &self.fonts,
                        if three { "3D" } else { "2D" },
                        13.0 * s,
                        Weight::Bold,
                        r,
                        Align::Center,
                        if three { pal.route } else { pal.card_text },
                    );
                }
                0 => ui.icon(
                    &mut self.atlas,
                    if self.city.follow {
                        "navigation"
                    } else {
                        "near_me"
                    },
                    r.center(),
                    20.0 * s,
                    if self.city.follow {
                        pal.route
                    } else {
                        pal.card_text
                    },
                ),
                1 => ui.icon(&mut self.atlas, "add", r.center(), 22.0 * s, pal.card_text),
                _ => ui.icon(
                    &mut self.atlas,
                    "remove",
                    r.center(),
                    22.0 * s,
                    pal.card_text,
                ),
            }
            self.city.buttons.push((r, id));
        }
    }

    /// A scale bar, bottom left (of the middle of the view), on a card.
    fn draw_scale_bar(&mut self, ui: &mut Painter, h: f32, pad: f32, s: f32, pal: &Palette) {
        let nice = [
            5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0,
        ];
        let metres = nice
            .iter()
            .copied()
            .find(|m| m / self.city.mpp > 60.0 * s as f64)
            .unwrap_or(5000.0);
        let len = (metres / self.city.mpp) as f32;
        let units = omsi_ui::units::Units::now();
        let label = units.distance(metres);
        let lw = self.fonts.width(&label, 11.5 * s, Weight::Medium);
        let card = Rect::new(pad, h - pad - 26.0 * s, len + lw + 30.0 * s, 26.0 * s);
        ui.rounded(card, 13.0 * s, pal.card);
        let by = card.center().y;
        ui.rect(
            Rect::new(card.x + 10.0 * s, by - 1.0 * s, len, 2.0 * s),
            pal.card_text,
        );
        ui.rect(
            Rect::new(card.x + 10.0 * s, by - 4.0 * s, 1.5 * s, 8.0 * s),
            pal.card_text,
        );
        ui.rect(
            Rect::new(
                card.x + 10.0 * s + len - 1.5 * s,
                by - 4.0 * s,
                1.5 * s,
                8.0 * s,
            ),
            pal.card_text,
        );
        ui.text(
            &mut self.atlas,
            &self.fonts,
            &label,
            11.5 * s,
            Weight::Medium,
            Vec2::new(card.x + 18.0 * s + len, by + 4.0 * s),
            Align::Left,
            pal.card_text,
        );
    }
}

impl CityMap {
    /// The city map's draws in their order. `ends` are where the background, the traffic and the
    /// cards end in buffer 5; `ln_n` is how much of the ticked lines' ways there is.
    fn draws(
        &self,
        [bg_end, traffic_end, end]: [u32; 3],
        ln_n: u32,
        (icon_n, icon_tex): (u32, usize),
    ) -> [Draw; 11] {
        let (ground_n, [shadow_n, solid_n, flat_n]) = self
            .ground
            .map(|g| (g.verts, g.houses))
            .unwrap_or((0, [0; 3]));
        let route_n = self.route.2;
        // (from the 2D view the houses are their flat roofs; as it tilts they rise)
        let stand = self.tilt > 0.03;
        [
            Draw {
                buffer: 5,
                range: 0..bg_end,
                layer: 0,
                texture: 0,
            },
            Draw {
                buffer: 7,
                range: 0..ground_n,
                layer: 1,
                texture: 0,
            },
            Draw {
                buffer: 15,
                range: 0..if stand { 0 } else { flat_n },
                layer: 1,
                texture: 0,
            },
            Draw {
                buffer: 14,
                range: 0..if stand { shadow_n } else { 0 },
                layer: 2,
                texture: 0,
            },
            Draw {
                buffer: 10,
                range: 0..if stand { solid_n } else { 0 },
                layer: 3,
                texture: 0,
            },
            Draw {
                buffer: 11,
                range: 0..if stand { route_n } else { 0 },
                layer: 1,
                texture: 0,
            },
            // (flat from above the route needs no depth: from far it fought with itself)
            Draw {
                buffer: 4,
                range: 0..route_n,
                layer: if stand { 4 } else { 1 },
                texture: 0,
            },
            Draw {
                buffer: 18,
                range: 0..ln_n,
                layer: if stand { 4 } else { 1 },
                texture: 0,
            },
            Draw {
                buffer: 5,
                range: bg_end..traffic_end,
                layer: 1,
                texture: 0,
            },
            Draw {
                buffer: 17,
                range: 0..icon_n,
                layer: 0,
                texture: icon_tex,
            },
            Draw {
                buffer: 5,
                range: traffic_end..end,
                layer: 0,
                texture: 0,
            },
        ]
    }
}
