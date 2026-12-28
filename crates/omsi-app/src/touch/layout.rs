use super::*;

const MANUAL: [(&str, &str); 10] = [
    ("kw_s_R", "R"),
    ("kw_s_N", "N"),
    ("kw_s_1", "1"),
    ("kw_s_2", "2"),
    ("kw_s_3", "3"),
    ("kw_s_4", "4"),
    ("kw_s_5", "5"),
    ("kw_s_6", "6"),
    ("kw_s_7", "7"),
    ("kw_s_8", "8"),
];

/// A switch of the cab panel: its button, its icon, its name and whether it is on.
pub(super) type Item = (Btn, &'static str, &'static str, bool);

pub(super) fn rb(x: f32, y: f32, r: f32) -> Rect {
    Rect::new(x - r, y - r, r * 2.0, r * 2.0)
}

pub(super) fn dot(
    b: &mut Vec<Button>,
    btn: Btn,
    (x, y, r): (f32, f32, f32),
    icon: &'static str,
    on: bool,
) {
    push(b, btn, rb(x, y, r), icon, "", on, true);
}

pub(super) fn push(
    b: &mut Vec<Button>,
    btn: Btn,
    rect: Rect,
    icon: &'static str,
    label: &str,
    on: bool,
    round: bool,
) {
    b.push(Button {
        btn,
        rect,
        icon,
        label: label.to_string(),
        on,
        round,
    });
}

fn touch_gears(p: &crate::player::Player) -> (bool, Vec<(&'static str, &'static str)>) {
    let has = |name: &str| {
        p.vehicle.ty.program.trigger(name).is_some()
            || p.bound_actions()
                .iter()
                .any(|a| a.eq_ignore_ascii_case(name))
    };
    let scripted = |name: &str| p.vehicle.ty.program.trigger(name).is_some();
    let program = &p.vehicle.ty.program;
    let manual = program.manual_gearbox();
    let count = p
        .vehicle
        .ty
        .program
        .constant("antrieb_number_gears")
        .map(|n| n.round() as usize)
        .filter(|n| (1..=8).contains(n));
    let gears: Vec<(&'static str, &'static str)> = if manual {
        MANUAL
            .iter()
            .copied()
            .enumerate()
            .filter(|(k, (a, _))| {
                matches!(*a, "kw_s_N") || (scripted(a) && count.is_none_or(|n| *k < n + 2))
            })
            .map(|(_, g)| g)
            .collect()
    } else if has("automatic_D") {
        vec![
            ("automatic_R", "R"),
            ("automatic_N", "N"),
            ("automatic_D", "D"),
        ]
    } else if has("kw_s_plus") {
        vec![("kw_s_minus", "-"), ("kw_s_N", "N"), ("kw_s_plus", "+")]
    } else {
        vec![("kw_s_R", "R"), ("kw_s_N", "N"), ("kw_s_1", "1")]
    };
    (manual, gears)
}

impl App {
    pub(super) fn touch_layout_in(&mut self, w: f32, h: f32) {
        let dpi = self
            .window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(1.0)
            .max(0.5);
        // (a point is the screen's density, a little larger on a big tablet and smaller
        // on a small phone)
        let short = w.min(h) / dpi;
        let mut u = dpi * (short / 400.0).clamp(0.85, 1.35);
        // ... and no larger than the bottom row fits across: the wheel and the horn on the
        // left, the speed in the middle, the brakes, the pedals (a manual's clutch too) on
        // the right - in points of the layout below. On a tablet held upright (an iPad mini's
        // 744 points) the clutch pedal ran under the speed and the horn.
        let clutch = self
            .player
            .as_ref()
            .is_some_and(|p| p.vehicle.ty.program.manual_gearbox())
            && !self.settings.auto_clutch;
        // (Android only: the walking layout stays as it was everywhere else)
        let on_foot_hud = cfg!(target_os = "android")
            && self.settings.touch_on_foot_hud
            && self.player.is_some()
            && self.session.on_foot.is_some()
            && self.view == "foot";
        let side = if clutch { 300.0 } else { 238.0 };
        // (only where that row is: the free camera and walking have a stick and a few buttons)
        if self.player.is_some()
            && self.photo.is_none()
            && (matches!(self.view.as_str(), "driver" | "outside" | "pax") || on_foot_hud)
        {
            u = u.min(w / (2.0 * (side + 67.0) + 28.0)).max(dpi * 0.7);
        }
        let pad = 14.0 * u;
        let t = &mut self.input.touch;
        // (none of them takes a finger unless it is laid out again below)
        t.driving = false;
        t.wheel_r = 0.0;
        for r in [&mut t.throttle_r, &mut t.brake_r, &mut t.clutch_r] {
            *r = Rect::default();
        }
        if self.photo.is_some() {
            self.touch_photo_layout(w, h, pad, u);
            return;
        }
        let t = &mut self.input.touch;
        t.u = u;
        t.size = (w, h);
        t.top_gap = None;
        let hud = &self.settings.touch_hud;
        t.classic = [hud.classic_wheel, hud.classic_pedals];
        let mut b: Vec<Button> = Vec::new();
        if self.trip_report_shown() {
            self.input.touch.stick_r = 0.0;
            self.input.touch.buttons = b;
            return;
        }
        if self.touch_menu_mode() {
            self.touch_layout_menu(&mut b, w, pad, u);
            self.input.touch.buttons = b;
            return;
        }
        let (r, left_end, right, hidden, driving, free) =
            self.touch_layout_top_bar(&mut b, w, h, pad, u);
        if hidden {
            self.input.touch.info_room = Some(info_room(w, pad, left_end, right, pad + r * 2.0, u));
            self.input.touch.buttons = b;
            return;
        }
        if driving {
            self.input.touch.stick_r = 0.0;
            self.touch_layout_driving(&mut b, w, h, pad, r, u);
        } else {
            self.touch_layout_walking(&mut b, w, h, pad, u, free);
            if on_foot_hud {
                // (the walking controls keep the bottom row; the vehicle's sit above them,
                // smaller so that the two rows fit a phone held across as well; only what
                // drives it - the wheel, the pedals and the gears - as each control drawn
                // costs every frame)
                self.touch_layout_wheel_and_pedals(&mut b, w, h - 150.0 * u, pad, u * 0.7);
            }
        }
        if free && self.input.touch.panel && !driving {
            self.touch_layout_free_panel(&mut b, w, h, pad, r, u);
        }
        self.input.touch.buttons = b;
    }

    /// A menu, a list, the city map or the trip's report has the screen.
    pub(super) fn touch_menu_mode(&self) -> bool {
        self.menu_or_map_open() || self.trip_report_shown()
    }

    fn touch_layout_menu(&mut self, b: &mut Vec<Button>, w: f32, pad: f32, u: f32) {
        let r = 24.0 * u;
        let close = self.menus.game_menu.is_some() || self.menus.chooser.is_some();
        dot(
            b,
            if close { Btn::CloseMenu } else { Btn::Map },
            (w - pad - r, 6.0 * u + r, r),
            "close",
            false,
        );
        self.input.touch.info_room =
            Some(info_room(w, pad, pad, w - pad - r * 2.0, pad + r * 2.0, u));
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_top_bar(
        &mut self,
        b: &mut Vec<Button>,
        w: f32,
        h: f32,
        pad: f32,
        u: f32,
    ) -> (f32, f32, f32, bool, bool, bool) {
        // (the buttons shrink to fit the screen's width: on a narrow phone the two groups ran
        // into each other where the free camera and walking, with a larger `u`, had them)
        // (the arrows only where dragging cannot turn the head: the rest of the bar's old
        // buttons - pause, the screenshot - are in the cab panel)
        let driving =
            self.player.is_some() && matches!(self.view.as_str(), "driver" | "outside" | "pax");
        let ahead = driving && !self.input.touch.hidden;
        let arrows = self.settings.touch_camera_mode == "arrows" && ahead;
        let duty = self.session.duty.is_some() || self.input.touch.edit.is_some();
        let count = if arrows { 4.0 } else { 2.0 }
            + ahead as u8 as f32
            + if self.input.touch.hidden {
                1.0
            } else if duty {
                4.0
            } else {
                3.0
            };
        let fit = ((w - 2.0 * pad - 8.0 * u) / (count * 52.0 * u))
            .clamp(if arrows { 0.35 } else { 0.72 }, 1.0);
        let r = 21.0 * u * fit;
        let y = pad + r;
        let step = r * 2.0 + 10.0 * u * fit;
        let mut x = pad + r;
        for (btn, icon) in [(Btn::Menu, "menu"), (Btn::Camera, "videocam")] {
            dot(b, btn, (x, y, r), icon, false);
            x += step;
        }
        if ahead {
            dot(b, Btn::LookReset, (x, y, r), "360", false);
            x += step;
        }
        if arrows {
            for (btn, icon) in [
                (Btn::LookLeft, "chevron_left"),
                (Btn::LookRight, "chevron_right"),
            ] {
                dot(b, btn, (x, y, r), icon, false);
                x += step;
            }
        }
        let left_end = x - step + r;
        // (the navigator has the top right corner: the right group sits left of it)
        let nav_w = self
            .menus
            .navigator
            .as_ref()
            .filter(|n| n.enabled)
            .map(|n| n.panel_width())
            .filter(|nw| *nw > 0.0)
            .map_or(0.0, |nw| nw + 8.0 * u);
        // (open to the right: the navigator's corner is the whole screen's, past the safe area)
        self.input.touch.top_gap = Some([left_end + 6.0 * u, f32::MAX, pad + r * 2.0]);
        let mut x = w - pad - r - nav_w;
        let hidden = self.input.touch.hidden;
        dot(
            b,
            Btn::Hide,
            (x, y, r),
            if hidden { "visibility" } else { "visibility" },
            hidden,
        );
        let free = self.view == "free";
        if hidden {
            self.input.touch.stick_r = 0.0;
            // (the free camera's way back stays when the controls are hidden: nothing else of the
            // screen is a button then)
            if free {
                push(
                    b,
                    Btn::FreeCam,
                    Rect::new(w - pad - 178.0 * u, h * 0.5 - 22.0 * u, 178.0 * u, 44.0 * u),
                    "close",
                    "Exit free camera",
                    false,
                    false,
                );
            }
            return (r, left_end, x - r, hidden, false, free);
        }
        x -= step;
        dot(b, Btn::Panel, (x, y, r), "tune", self.input.touch.panel);
        x -= step;
        dot(b, Btn::Map, (x, y, r), "map", false);
        if duty {
            x -= step;
            dot(
                b,
                Btn::Timetable,
                (x, y, r),
                "departure_board",
                self.menus.timetable,
            );
        }
        self.input.touch.info_room = Some(info_room(w, pad, left_end, x - r, pad + r * 2.0, u));
        (r, left_end, x - r, hidden, driving, free)
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_walking(
        &mut self,
        b: &mut Vec<Button>,
        w: f32,
        h: f32,
        pad: f32,
        u: f32,
        free: bool,
    ) {
        self.input.touch.stick_r = 62.0 * u;
        self.input.touch.stick_c = Vec2::new(
            pad + self.input.touch.stick_r + 10.0 * u,
            h - pad - self.input.touch.stick_r - 10.0 * u,
        );
        if let Some(f) = self
            .session
            .on_foot
            .as_ref()
            .filter(|f| f.cam == crate::on_foot::FootCam::First && f.seat.is_none())
        {
            let kr = 26.0 * u;
            if f.can_touch_sit() {
                push(
                    b,
                    Btn::Sit,
                    rb(w - pad - kr, h - pad - kr * 3.0 - 12.0 * u, kr),
                    "airline_seat_recline_normal",
                    "Sit down",
                    false,
                    true,
                );
            }
            dot(
                b,
                Btn::Kneel,
                (w - pad - kr, h - pad - kr, kr),
                "keyboard_arrow_down",
                f.kneel,
            );
        }
        if free {
            // the free camera: the stick moves it, a drag looks, a pinch zooms; up and
            // down and the speed beside them in the corner, the way back at the side
            // (what the walk of `cam.ego` has no use for: it keeps to the ground)
            if !self.input.touch.panel {
                push(
                    b,
                    Btn::FreeCam,
                    Rect::new(w - pad - 178.0 * u, h * 0.5 - 22.0 * u, 178.0 * u, 44.0 * u),
                    "close",
                    "Exit free camera",
                    false,
                    false,
                );
            }
            if !self.cam.ego {
                let fr = 26.0 * u;
                let (x1, y0) = (w - pad - fr, h - pad - fr);
                let (x0, y1) = (x1 - fr * 2.0 - 12.0 * u, y0 - fr * 2.0 - 12.0 * u);
                dot(b, Btn::FlyDown, (x1, y0, fr), "keyboard_arrow_down", false);
                dot(b, Btn::FlyUp, (x1, y1, fr), "keyboard_arrow_up", false);
                dot(b, Btn::FlySlower, (x0, y0, fr), "remove", false);
                dot(b, Btn::FlyFaster, (x0, y1, fr), "add", false);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_driving(
        &mut self,
        b: &mut Vec<Button>,
        w: f32,
        h: f32,
        pad: f32,
        r: f32,
        u: f32,
    ) {
        let gy = self.touch_layout_wheel_and_pedals(b, w, h, pad, u);
        // (the cab panel lies over the driving buttons: they are away while it is open)
        if self.input.touch.panel {
            b.retain(|x| !matches!(x.btn, Btn::Gear(..)));
            self.input.touch.put_driving_away();
            self.touch_layout_cab_panel(b, w, h, pad, r, u);
        } else {
            self.touch_layout_doors_and_signals(b, h, pad, u, gy);
        }
    }

    /// The wheel (bottom left), the pedals (bottom right) and the gears above them; the top
    /// of the gears is returned.
    fn touch_layout_wheel_and_pedals(
        &mut self,
        b: &mut Vec<Button>,
        w: f32,
        h: f32,
        pad: f32,
        u: f32,
    ) -> f32 {
        let (manual, gears) = {
            let p = self.player.as_ref().unwrap();
            touch_gears(p)
        };
        self.input.touch.driving = true;
        // --- the wheel, bottom left
        self.input.touch.wheel_r = 78.0 * u;
        // (room on its left for the left indicator)
        self.input.touch.wheel_c = Vec2::new(
            pad + self.input.touch.wheel_r + 30.0 * u,
            h - pad - self.input.touch.wheel_r,
        );
        // --- the pedals, bottom right
        // (as long as the settings make them, within what the screen's height leaves)
        let long = self
            .settings
            .touch_pedal_length
            .clamp(0.8, 1.6)
            .min((h * 0.45 / (150.0 * u)).max(0.8));
        let th = 150.0 * u * long;
        self.input.touch.throttle_r = Rect::new(w - pad - 64.0 * u, h - pad - th, 64.0 * u, th);
        let bh = 112.0 * u * long;
        self.input.touch.brake_r = Rect::new(
            self.input.touch.throttle_r.x - 14.0 * u - 80.0 * u,
            h - pad - bh,
            80.0 * u,
            bh,
        );
        self.touch_layout_gears(b, h, pad, u, manual, gears)
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_gears(
        &mut self,
        b: &mut Vec<Button>,
        h: f32,
        pad: f32,
        u: f32,
        manual: bool,
        gears: Vec<(&'static str, &'static str)>,
    ) -> f32 {
        // the gearbox above the pedals: an automatic's R N D, a sequential lever's - N +,
        // else a manual's whole gate - R, N and every gear its script has (`kw_s_1` ...),
        // in two rows as the H of the lever (R 1 3 5 over N 2 4 6)
        let gy;
        if manual && gears.len() > 3 {
            // the gear engaged, as the lever's script has it
            let p = self.player.as_ref().unwrap();
            let engaged = p
                .vehicle
                .var("antrieb_getr_aktugang")
                .or_else(|| p.vehicle.var("antrieb_getr_gang"))
                .map(|g| g.round() as i32);
            let label_of = |g: i32| match g {
                -1 => "R",
                0 => "N",
                g => MANUAL.get(g as usize + 1).map(|x| x.1).unwrap_or(""),
            };
            let cols = gears.len().div_ceil(2);
            let gw =
                (self.input.touch.throttle_r.right() - self.input.touch.brake_r.x) / cols as f32;
            let gh = 36.0 * u;
            let top = self.input.touch.throttle_r.y - 10.0 * u - 2.0 * gh - 6.0 * u;
            gy = top;
            for (k, (action, letter)) in gears.iter().enumerate() {
                let (col, row) = (k / 2, k % 2);
                let on = match engaged {
                    Some(g) => label_of(g) == *letter,
                    None => self.input.touch.gear == Some(*letter),
                };
                push(
                    b,
                    Btn::Gear(action, letter),
                    Rect::new(
                        self.input.touch.brake_r.x + gw * col as f32 + 3.0 * u,
                        top + row as f32 * (gh + 6.0 * u),
                        gw - 6.0 * u,
                        gh,
                    ),
                    "",
                    letter,
                    on,
                    false,
                );
            }
        } else {
            let gw = (self.input.touch.throttle_r.right() - self.input.touch.brake_r.x) / 3.0;
            gy = self.input.touch.throttle_r.y - 10.0 * u - 40.0 * u;
            for (k, (action, letter)) in gears.iter().enumerate() {
                let on =
                    self.input.touch.gear == Some(*letter) && matches!(*letter, "R" | "N" | "D");
                push(
                    b,
                    Btn::Gear(action, letter),
                    Rect::new(
                        self.input.touch.brake_r.x + gw * k as f32 + 3.0 * u,
                        gy,
                        gw - 6.0 * u,
                        40.0 * u,
                    ),
                    "",
                    letter,
                    on,
                    false,
                );
            }
        }
        // a manual without the automatic clutch of the settings: its clutch pedal, left of
        // the brake's buttons
        self.input.touch.clutch_r = if manual && !self.settings.auto_clutch {
            let ch = 112.0 * u;
            Rect::new(
                self.input.touch.brake_r.x - 14.0 * u - 50.0 * u - 14.0 * u - 64.0 * u,
                h - pad - ch,
                64.0 * u,
                ch,
            )
        } else {
            Rect::new(0.0, 0.0, 0.0, 0.0)
        };
        gy
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_doors_and_signals(
        &mut self,
        b: &mut Vec<Button>,
        h: f32,
        pad: f32,
        u: f32,
        gy: f32,
    ) {
        // the brakes left of the brake pedal
        let p = self.player.as_ref().unwrap();
        let br = 25.0 * u;
        let bx = self.input.touch.brake_r.x - 14.0 * u - br;
        let pb_on = p
            .vehicle
            .var("parkingbrake")
            .or_else(|| p.vehicle.var("Handbremse"))
            .or_else(|| p.vehicle.var("parking_brake"))
            .is_some_and(|v| v > 0.5);
        dot(
            b,
            Btn::ParkingBrake,
            (bx, h - pad - br, br),
            "local_parking",
            pb_on,
        );
        let sb_on = p
            .vehicle
            .var("bremse_halte_sw")
            .or_else(|| p.vehicle.var("haltestellenbremse"))
            .is_some_and(|v| v > 0.5);
        dot(
            b,
            Btn::StopBrake,
            (bx, h - pad - br * 3.0 - 10.0 * u, br),
            "back_hand",
            sb_on,
        );
        // Preserve the current door detection in Standard mode. Direct mode
        // uses 0, 1 and combined 2+3; the fourth trigger button is not shown.
        let door_buttons: Vec<Btn> = if self.settings.touch_door_mode == "direct" {
            super::direct_door_buttons(p.vehicle.ty.program.triggers.keys().map(String::as_str))
                .into_iter()
                .map(Btn::DirectDoor)
                .collect()
        } else {
            (1..=p.door_groups.len().clamp(1, 4))
                .map(Btn::Door)
                .collect()
        };
        let doors = door_buttons.len();
        let dr = 23.0 * u;
        let dy = gy - 12.0 * u - dr;
        for (k, action) in door_buttons.into_iter().enumerate() {
            let dx = self.input.touch.throttle_r.right()
                - dr
                - (doors - 1 - k) as f32 * (dr * 2.0 + 10.0 * u);
            push(
                b,
                action,
                rb(dx, dy, dr),
                "door_sliding",
                &(k + 1).to_string(),
                false,
                true,
            );
        }
        // the indicators on an arc round the wheel's top, either side of the hazards (as its
        // stalks: left on the left, right on the right); the horn is the wheel's hub
        let (wc, wr) = (self.input.touch.wheel_c, self.input.touch.wheel_r);
        let (ir, hr) = (21.0 * u, 18.0 * u);
        let on_arc = |deg: f32, r: f32| {
            let (sin, cos) = deg.to_radians().sin_cos();
            let d = wr + r + 6.0 * u;
            Vec2::new(wc.x + d * sin, wc.y - d * cos)
        };
        let blink = p
            .vehicle
            .var("lights_sw_blinker")
            .map(|v| v.round() as i32)
            .unwrap_or(0);
        let warn = p
            .vehicle
            .var("lights_sw_warnblinker")
            .is_some_and(|v| v > 0.5);
        for (btn, deg, r, icon, on) in [
            (Btn::BlinkLeft, -40.0, ir, "turn_left", blink == 1),
            (Btn::Hazard, 0.0, hr, "warning", warn),
            (Btn::BlinkRight, 40.0, ir, "turn_right", blink == 2),
        ] {
            let c = on_arc(deg, r);
            dot(b, btn, (c.x, c.y, r), icon, on);
        }
        let horn = if self.input.touch.classic[0] {
            let r = 26.0 * u;
            (wc.x + wr + 18.0 * u + r, h - pad - r, r)
        } else {
            (wc.x, wc.y, wr * 0.25)
        };
        dot(b, Btn::Horn, horn, "campaign", false);
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_cab_panel(
        &mut self,
        b: &mut Vec<Button>,
        w: f32,
        h: f32,
        pad: f32,
        r: f32,
        u: f32,
    ) {
        // --- the cab panel: the rest of the switches, over the middle
        let items = self.cab_items();
        for (rect, (btn, icon, label, on)) in panel_rects(items.len(), w, h, pad, r, u)
            .into_iter()
            .zip(items)
        {
            push(b, btn, rect, icon, label, on, false);
        }
    }

    pub(super) fn cab_items(&self) -> Vec<Item> {
        let Some(p) = self.player.as_ref() else {
            return Vec::new();
        };
        let t = &self.input.touch;
        let mut items: Vec<Item> = vec![
            (
                Btn::Pause,
                if self.paused { "play_arrow" } else { "pause" },
                if self.paused && self.input.touch.edit.is_none() {
                    "Resume"
                } else {
                    "Pause"
                },
                self.paused,
            ),
            (
                Btn::Battery,
                "power_settings_new",
                "Battery",
                p.vehicle
                    .var("elec_busbar_main")
                    .or_else(|| p.vehicle.var("bat_switch"))
                    .is_some_and(|v| v > 0.5),
            ),
            (
                Btn::Engine,
                "key",
                "Engine start (hold)",
                p.vehicle.var("engine_on").is_some_and(|v| v > 0.5),
            ),
            (
                Btn::AutoStart,
                "autorenew",
                "Start the bus by itself",
                false,
            ),
            (
                Btn::Headlights,
                "light",
                "Headlights",
                p.vehicle
                    .var("lights_fern")
                    .or_else(|| p.vehicle.var("lights_sw_licht"))
                    .is_some_and(|v| v > 0.5),
            ),
            (Btn::HighBeam, "flashlight_on", "High beam", false),
            (
                Btn::Wipers,
                "water_drop",
                "Wipers",
                p.vehicle.var("wiper_sw").is_some_and(|v| v > 0.5),
            ),
            (Btn::SaloonLights, "highlight", "Saloon lights", false),
            (Btn::Ticket, "confirmation_number", "Sell ticket", false),
            (Btn::Announce, "campaign", "Announcement (Q)", false),
            (Btn::Stop(-1), "chevron_left", "Previous stop", false),
            (Btn::Stop(1), "chevron_right", "Next stop", false),
            (
                Btn::VoiceNearby,
                "record_voice_over",
                "Voice: nearby (hold)",
                t.voice_held[0],
            ),
            (
                Btn::VoiceRadio,
                "settings_voice",
                "Voice: radio (hold)",
                t.voice_held[1],
            ),
            (
                Btn::InteriorCam,
                "airline_seat_recline_normal",
                "Next seat view",
                false,
            ),
            (Btn::CabCamLeft, "arrow_back", "Cab camera left", false),
            (Btn::CabCamRight, "arrow_forward", "Cab camera right", false),
            (Btn::FreeCam, "videocam", "Free camera", false),
            (
                Btn::Navigator,
                "navigation",
                "Navigator",
                self.menus.navigator.as_ref().is_some_and(|n| n.enabled),
            ),
            (Btn::Info, "info", "Information bar", self.menus.info_bar),
            (Btn::Screenshot, "photo_camera", "Screenshot", false),
            (Btn::Tilt, "screen_rotation", "Tilt steering", t.tilt),
            (Btn::Arrange, "open_with", "Arrange the controls", false),
        ];
        // (the talk buttons only where voice chat is on, in a session)
        let voice_on = self.settings.voice_enabled && self.net.lan.is_some();
        items.retain(|i| voice_on || !matches!(i.0, Btn::VoiceNearby | Btn::VoiceRadio));
        items
    }

    #[allow(clippy::too_many_arguments)]
    fn touch_layout_free_panel(
        &mut self,
        b: &mut Vec<Button>,
        w: f32,
        h: f32,
        pad: f32,
        r: f32,
        u: f32,
    ) {
        // the free camera's own panel: the way back, the speed, what the cab panel has of the
        // screen's furniture
        let items: Vec<(Btn, &'static str, &str, bool)> = vec![
            (Btn::FreeCam, "close", "Exit free camera", false),
            (Btn::FlySlower, "remove", "Slower", false),
            (Btn::FlyFaster, "add", "Faster", false),
            (
                Btn::Navigator,
                "navigation",
                "Navigator",
                self.menus.navigator.as_ref().is_some_and(|n| n.enabled),
            ),
            (Btn::Info, "info", "Information bar", self.menus.info_bar),
        ];
        for (rect, (btn, icon, label, on)) in panel_rects(items.len(), w, h, pad, r, u)
            .into_iter()
            .zip(items)
        {
            push(b, btn, rect, icon, label, on, false);
        }
    }
}

impl super::Touch {
    /// How wide the pedals, the doors and the gears are along the right edge (0: none shown).
    pub(crate) fn right_side(&self) -> f32 {
        let (w, top) = (self.size.0, self.top_gap.map_or(0.0, |g| g[2]));
        if !self.enabled || !self.driving || self.panel {
            return 0.0;
        }
        let pedals = [self.throttle_r, self.brake_r, self.clutch_r];
        let left = (self.buttons.iter().map(|b| b.rect))
            .chain(pedals.into_iter().filter(|r| r.w > 0.0))
            .filter(|r| r.x > w * 0.5 && r.y >= top)
            .fold(w, |x, r| x.min(r.x));
        w - left
    }

    /// The wheel and the pedals away under the open cab panel: not drawn, so not touched
    /// either, and what they held let go.
    /// The part of `whole` (x, y, w, h) without a control, for the plugins' panels: the
    /// controls take a finger first, so a button of a panel under one could not be pressed.
    pub(crate) fn free_room(&self, whole: [f32; 4]) -> [f32; 4] {
        let Some([.., bar]) = self
            .top_gap
            .filter(|_| self.enabled && !self.panel && self.edit.is_none())
        else {
            return whole;
        };
        let round = |c: Vec2, r: f32| Rect::new(c.x - r, c.y - r, r * 2.0, r * 2.0);
        let wheel = if self.tilt { 0.0 } else { self.wheel_r };
        let controls = self.buttons.iter().map(|b| b.rect).chain([
            round(self.wheel_c, wheel),
            round(self.stick_c, self.stick_r),
            self.throttle_r,
            self.brake_r,
            self.clutch_r,
        ]);
        let gap = 6.0 * self.u;
        let [x0, y0, w, h] = whole;
        let y0 = y0.max(bar + gap);
        let (mut left, mut right, mut top) = (x0, x0 + w, whole[1] + h);
        for r in controls.filter(|r| r.w > 0.0 && r.center().y > bar) {
            if r.center().x < x0 + w * 0.5 {
                left = left.max(r.right() + gap);
            } else {
                right = right.min(r.x - gap);
            }
            top = top.min(r.y - gap);
        }
        let between = [left, y0, (right - left).max(0.0), whole[1] + h - y0];
        let above = [x0, y0, w, (top - y0).max(0.0)];
        let best = if between[2] * between[3] >= above[2] * above[3] {
            between
        } else {
            above
        };
        // (controls moved all over the screen leave no room worth the name)
        if best[2] < 200.0 * self.u || best[3] < 100.0 * self.u {
            return whole;
        }
        best
    }

    pub(super) fn put_driving_away(&mut self) {
        self.driving = false;
        self.wheel_r = 0.0;
        self.throttle_r = Rect::default();
        self.brake_r = Rect::default();
        self.clutch_r = Rect::default();
        for f in &mut self.fingers {
            if matches!(
                f.role,
                super::Role::Wheel(..)
                    | super::Role::Throttle
                    | super::Role::Brake
                    | super::Role::Clutch
            ) {
                f.role = super::Role::Look;
            }
        }
        self.steering = false;
        self.throttle = 0.0;
        self.brake = 0.0;
        self.clutch = 0.0;
    }
}
