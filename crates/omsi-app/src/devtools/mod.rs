//! The game's side of the developer tools (`omsi_devtools`): made once there is a window,
//! given the game's input, its frame and its measurements, and drawn over everything (see
//! `present`). What they ask of the game - a setting, the time, a bus file read again - is
//! carried out in `game_vars` and `reload`.

mod game_vars;
mod reload;

use omsi_devtools::DevTools;
use winit::keyboard::KeyCode;

use crate::App;

impl App {
    /// Shift, Ctrl (Cmd on a Mac as well) and Alt held.
    fn devtools_modifiers(&self) -> (bool, bool, bool, bool) {
        let k = &self.input.keys;
        let held = |a, b| k.contains(&a) || k.contains(&b);
        (
            held(KeyCode::ShiftLeft, KeyCode::ShiftRight),
            held(KeyCode::ControlLeft, KeyCode::ControlRight),
            held(KeyCode::AltLeft, KeyCode::AltRight),
            held(KeyCode::SuperLeft, KeyCode::SuperRight),
        )
    }

    /// The tools, made when first needed (with the game's variables and commands).
    pub(crate) fn devtools_mut(&mut self) -> &mut DevTools {
        if self.devtools.is_none() {
            let mut d = Box::new(DevTools::new());
            game_vars::define(self, &mut d);
            self.devtools = Some(d);
        }
        self.devtools.as_deref_mut().expect("made above")
    }

    /// `on_key` for the tools: the devtools shortcut (Ctrl+Shift+D) shows them or hides
    /// them, and the keys of a text field of theirs go there. True when the key was
    /// theirs.
    pub(crate) fn devtools_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        self.devtools_hold_modifier(code, pressed);
        if pressed && self.devtools_shortcut(code, repeat) {
            return true;
        }
        // (an input script's keys come without text: the tools make it of the key)
        self.devtools
            .as_deref_mut()
            .is_some_and(|d| d.key(code, pressed, None))
    }

    /// A key pressed while a text field of the tools has the keyboard: it types there (`text`:
    /// what the keyboard layout made of it) and goes nowhere else.
    pub(crate) fn devtools_typing(
        &mut self,
        code: KeyCode,
        text: Option<&str>,
        repeat: bool,
    ) -> bool {
        let (_, ctrl, _, cmd) = self.devtools_modifiers();
        if !self.devtools.as_deref().is_some_and(|d| d.wants_keyboard()) {
            return false;
        }
        self.devtools_hold_modifier(code, true);
        // the shortcut hides the tools from their own text field as well (it would type a "d")
        if self.devtools_shortcut(code, repeat) {
            return true;
        }
        let Some(d) = self.devtools.as_deref_mut() else {
            return false;
        };
        if code == KeyCode::KeyV && (ctrl || cmd) {
            if let Some(t) = paste_text() {
                d.paste(t);
            }
        }
        d.key(code, true, text)
    }

    /// A modifier the tools' text field takes is still known as held, as the VR navigator's
    /// editor does it: the shortcut and the game's chords look at `input.keys`, and without
    /// it Ctrl+Shift+D typed a "d" into the console.
    fn devtools_hold_modifier(&mut self, code: KeyCode, pressed: bool) {
        if !omsi_input::keys::is_modifier(code) {
            return;
        }
        if pressed {
            self.input.keys.insert(code);
        } else {
            self.input.keys.remove(&code);
        }
    }

    /// A press of the devtools shortcut (Ctrl+Shift+D) shows the tools or hides them; a
    /// held key's repeats do nothing. True when the key was the shortcut.
    fn devtools_shortcut(&mut self, code: KeyCode, repeat: bool) -> bool {
        let (shift, ctrl, alt, _) = self.devtools_modifiers();
        // (not where the player bound the devtools shortcut to something, #2478)
        if !self.shortcut_hit("devtools", code, shift, ctrl, alt)
            || self.chord_bound(code, shift, ctrl, alt)
        {
            return false;
        }
        if !repeat {
            self.devtools_mut().run("bar toggle");
        }
        true
    }

    /// The cursor moved (physical pixels).
    pub(crate) fn devtools_pointer(&mut self, x: f32, y: f32) {
        if let Some(d) = self.devtools.as_deref_mut() {
            d.pointer(x, y);
        }
    }

    /// The left button: the tools' when pressed over the bar or a window (or let go after
    /// that). True when it was theirs.
    pub(crate) fn devtools_click(&mut self, pressed: bool) -> bool {
        self.devtools
            .as_deref_mut()
            .is_some_and(|d| d.button(true, pressed))
    }

    pub(crate) fn devtools_right(&mut self, pressed: bool) -> bool {
        self.devtools
            .as_deref_mut()
            .is_some_and(|d| d.button(false, pressed))
    }

    /// The wheel over the tools scrolls them.
    pub(crate) fn devtools_wheel(&mut self, amount: f32) -> bool {
        self.devtools
            .as_deref_mut()
            .is_some_and(|d| d.wheel(amount))
    }

    pub(crate) fn devtools_wants_mouse(&self) -> bool {
        self.devtools.as_deref().is_some_and(DevTools::wants_mouse)
    }

    /// The input scripts' `devtools <line>`: a console line.
    pub(crate) fn devtools_command(&mut self, line: &str) {
        self.devtools_mut().run(line);
    }

    /// A frame measured (`timing`): its time, the profile's stages and the draws.
    pub(crate) fn devtools_sample(&mut self, raw_dt: f32, draws: (usize, usize)) {
        let Some(d) = self.devtools.as_deref_mut() else {
            return;
        };
        let totals = self.perf.profile.iter().map(|(k, v)| (k.name(), v));
        let stages = d.perf.stage_deltas(totals);
        d.perf.frame(&omsi_devtools::perf::Sample {
            dt: raw_dt,
            stages: &stages,
            draws,
        });
    }

    /// The tools' frame: what they asked for run, the world shown to them, the bar and the
    /// windows drawn (put on the screen in `present`).
    pub(crate) fn frame_devtools(&mut self, dt: f32) {
        let Some(s) = self.gfx.surface.as_ref() else {
            return;
        };
        let (w, h) = (s.config.width as f32, s.config.height as f32);
        let dpi = self
            .window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32);
        let (shift, ctrl, alt, cmd) = self.devtools_modifiers();
        if self.devtools_mut().slow_tick(dt) {
            game_vars::publish(self);
            self.devtools_counters();
        }
        let status = if self.devtools.as_deref().is_some_and(DevTools::shows_status) {
            game_vars::status(self)
        } else {
            Vec::new()
        };
        // (the bus where it is drawn, as the overlays show it)
        let pose = self.player_to_drawn_pose();
        let Some(d) = self.devtools.as_deref_mut() else {
            return;
        };
        d.modifiers(shift, ctrl || cmd, alt);
        let mut world = omsi_devtools::World {
            camera: self.camera.as_ref(),
            bus: self.player.as_mut().map(|p| omsi_devtools::Bus {
                vehicle: &mut p.vehicle,
                mirror_shifts: &mut p.mirror_shifts,
                mirror_offsets: &mut p.mirror_offsets,
                mirror_fovs: &mut p.mirror_fovs,
                mirrors_dirty: &mut p.mirrors_dirty,
            }),
            traffic: self.session.traffic.as_ref().map(|t| &t.sim),
            people: self.session.humans.as_ref().map(|h| &h.sim),
            status,
        };
        d.frame(&mut world, w, h, dpi, dt);
        drop(world);
        let (changes, calls, clip) = (d.take_changes(), d.take_calls(), d.clipboard.take());
        self.player_back_to_sim_pose(pose);
        for (name, value) in changes {
            game_vars::change(self, &name, &value);
        }
        for line in calls {
            game_vars::call(self, &line);
        }
        if let Some(t) = clip {
            copy_text(&t);
        }
    }

    /// Twice a second: the game's counters and the GPU passes' times for the tracker.
    fn devtools_counters(&mut self) {
        let Some(d) = self.devtools.as_deref_mut() else {
            return;
        };
        let p = &mut d.perf;
        if let Some(t) = self.session.traffic.as_ref() {
            p.counter("AI vehicles", t.sim.cars.len() as f64);
            p.counter("AI vehicles out of range", t.sim.dormant.len() as f64);
            p.counter("Traffic lanes", t.sim.net.lanes.len() as f64);
        }
        if let Some(h) = self.session.humans.as_ref() {
            p.counter("People", h.sim.people.len() as f64);
        }
        if let Some(r) = self.renderer.as_ref() {
            p.gpu_totals(&r.gpu_pass_times());
            if let Some(scene) = self.scene.as_ref() {
                p.counter("Texture memory (MB)", r.texture_bytes(scene) as f64 / 1.0e6);
            }
        }
        p.counter("Game fps", self.perf.fps as f64);
    }

    /// Everything of the tools kept (the game is closing).
    pub(crate) fn save_devtools(&mut self) {
        if let Some(d) = self.devtools.as_deref_mut() {
            d.save();
        }
    }
}

/// The variables held by the tools, put into the bus before its scripts run and after.
pub(crate) fn apply_holds(d: Option<&DevTools>, v: &mut omsi_sim::VehicleInstance) {
    if let Some(d) = d.filter(|d| d.modding.holds_any()) {
        d.modding.apply_holds(v);
    }
}

/// The tools as this frame drew them, alone over a clear picture (RGBA, the colours already
/// weighed by their alpha): for an input script's `shot`.
pub(crate) fn picture(
    d: &mut DevTools,
    r: &omsi_render::Renderer,
    w: u32,
    h: u32,
) -> Option<Vec<u8>> {
    if !d.showing() {
        return None;
    }
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("developer tools shot"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    d.render(&r.device, &r.queue, format, &view, w, h);
    let enc = r.device.create_command_encoder(&Default::default());
    Some(crate::shell::read_back(r, enc, &tex, w, h))
}

/// Text onto the system's clipboard; false where there is none.
fn copy_text(text: &str) -> bool {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        CLIPBOARD.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = arboard::Clipboard::new().ok();
            }
            c.as_mut()
                .is_some_and(|cb| cb.set_text(text.to_string()).is_ok())
        })
    }
    #[cfg(target_os = "ios")]
    {
        crate::apple::set_clipboard(text)
    }
    #[cfg(target_os = "android")]
    {
        crate::android::set_clipboard(text)
    }
}

/// The text on the system's clipboard (Ctrl+V into a field of the tools).
fn paste_text() -> Option<String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        CLIPBOARD.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = arboard::Clipboard::new().ok();
            }
            c.as_mut().and_then(|cb| cb.get_text().ok())
        })
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        None
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
thread_local! {
    // (kept alive: on X11 the text is gone when the clipboard is dropped)
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}
