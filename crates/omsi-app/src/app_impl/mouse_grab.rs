//! Mouse steering with the cursor caught: the wheel and the pedals go by the mouse's own
//! movement, which goes on where the cursor would stop at the edge of the window or of the
//! screen - the wheel reaches its full lock at any speed. While the mouse steers the cursor
//! is hidden and held: locked where it stands (macOS, Wayland: the raw movement steers), or
//! kept in the window and put back in its middle before it reaches an edge (Windows, X11:
//! the cursor's own movement steers, with the system's pointer speed). It is let go, where
//! the mouse steers, whenever the cursor is wanted: looking round, a menu, the plugins'
//! panels, another window.

use super::*;

/// How the window holds the cursor while the mouse steers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GrabMode {
    /// The cursor stands still and hidden; the mouse's raw movement steers.
    Locked,
    /// The cursor is hidden, kept in the window and put back in its middle before an edge.
    Warp,
    /// The cursor stays visible and free, by choice or when the system cannot hold it;
    /// its position steers.
    Plain,
}

/// The mouse steering's own point and the cursor's hold.
#[derive(Debug, Default)]
pub(crate) struct MouseGrab {
    /// Where the mouse steers, in the window's pixels: across the steering, up and down the
    /// pedals, as the cursor's place in the window - but it may lie past the window's left
    /// and right edges, as far as the full lock at the speed the bus goes.
    pub(crate) at: Option<(f32, f32)>,
    /// How the cursor is held (None: it is not).
    pub(crate) mode: Option<GrabMode>,
    /// The cursor's last place the system reported (its movement counts from there).
    last: Option<(f32, f32)>,
    /// The cursor was put back in the middle and the system's echo of that is awaited
    /// (an event from before the move still lies outside the middle and is not movement).
    warp_pending: bool,
    /// Reports outside the middle since the cursor was put back: a pointer that is not
    /// moved by putting it back (a graphics tablet's pen tells where it stands) never
    /// echoes, and every one of its reports was ignored - the wheel stood at full lock (#1945).
    stray: u8,
    /// Where the cursor was reported when this side put it back in the middle (None when it
    /// was caught or recentred from wherever it stood): a report from before the move lies
    /// near there, the echo of the move near the middle.
    warped_from: Option<(f32, f32)>,
    /// Where the system holds the cursor while it is locked (the middle it was put in):
    /// let go, the cursor is there - its reports go on from there.
    pub(crate) held_at: Option<(f32, f32)>,
    /// The old lock point can still be queued in the batch that released the cursor.
    released_from: Option<(f32, f32)>,
    /// A clear cursor that hides the kept one on Windows (`blank_cursor`).
    pub(crate) blank: Option<winit::window::CustomCursor>,
    /// The kept cursor shows `blank` now (the cursor's kind waits until it is let go).
    pub(crate) blanked: bool,
}

/// A clear cursor of one pixel. Windows clips a hidden cursor held in the window to the one
/// pixel in its middle (winit), and the kept cursor never moved, so nothing steered: it is
/// hidden by this cursor instead, and confined to the whole window (#4633).
#[cfg(windows)]
pub(crate) fn blank_cursor(
    event_loop: &winit::event_loop::ActiveEventLoop,
) -> Option<winit::window::CustomCursor> {
    let source = winit::window::CustomCursor::from_rgba(vec![0u8; 4], 1, 1, 0, 0).ok()?;
    Some(event_loop.create_custom_cursor(source))
}

/// Reports in a row that are neither the echo of putting the cursor back nor nearer the
/// middle after which it is put back again (the move or its echo was lost).
const REWARP_AFTER: u8 = 3;

/// A cursor event while the mouse steers.
#[derive(Debug, PartialEq)]
pub(crate) enum CursorStep {
    /// Not the hand's movement (a locked cursor, a report from before it was put back).
    Ignore,
    /// Taken; `warp`: put the cursor back in the middle of the window now.
    Moved { warp: bool },
    /// The pointer stays where the hand holds it whatever the window does (a tablet): hold
    /// it no longer and steer by where it is.
    Absolute,
}

impl MouseGrab {
    /// A warp need not send a confirmation. Don't discard a later return to the
    /// centre just because the user hasn't moved since releasing the cursor.
    pub(crate) fn finish_cursor_batch(&mut self) {
        self.released_from = None;
    }

    /// Keep the virtual point only until the held cursor is released. In Plain mode
    /// the visible system pointer already is the steering point.
    pub(crate) fn switch_steering(&mut self, keep: bool) {
        self.released_from = None;
        if !keep || !matches!(self.mode, Some(GrabMode::Locked | GrabMode::Warp)) {
            self.at = None;
        }
    }

    fn release_point(&mut self, focused: bool, size: (f32, f32)) -> Option<(f32, f32)> {
        let point = self.window_point(size);
        self.at = None;
        if focused { point } else { None }
    }

    fn restore(
        &mut self,
        point: (f32, f32),
        cursor: &mut (f32, f32),
        move_to: impl FnOnce(winit::dpi::PhysicalPosition<i32>) -> bool,
    ) {
        let target =
            winit::dpi::PhysicalPosition::new(point.0.round() as i32, point.1.round() as i32);
        if move_to(target) {
            *cursor = (target.x as f32, target.y as f32);
            self.released_from = self.held_at.take().filter(|&p| p != *cursor);
        }
    }

    /// The mouse moved by (dx, dy) window pixels; `from` is where it steers when it has no
    /// point yet (the cursor's place).
    pub(crate) fn add(&mut self, from: (f32, f32), dx: f32, dy: f32) {
        let (x, y) = self.at.unwrap_or(from);
        self.at = Some((x + dx, y + dy));
    }

    /// The system reports the cursor at (x, y) in a window of `size`.
    pub(crate) fn cursor_at(
        &mut self,
        x: f32,
        y: f32,
        from: (f32, f32),
        size: (f32, f32),
    ) -> CursorStep {
        if self.mode == Some(GrabMode::Locked) {
            return CursorStep::Ignore;
        }
        if self.mode == Some(GrabMode::Plain) {
            // The visible crosshair is the steering point. Counting deltas here keeps
            // an offset when steering recentres or the free cursor moves during a pause.
            self.at = Some((x, y));
            self.last = Some((x, y));
            return CursorStep::Moved { warp: false };
        }
        let centre = (size.0 * 0.5, size.1 * 0.5);
        let outer = (x - centre.0).abs() > size.0 * 0.25 || (y - centre.1).abs() > size.1 * 0.25;
        let warping = self.mode == Some(GrabMode::Warp);
        if warping && self.warp_pending && outer {
            // The echo of the move to the middle comes with the hand's way since: at a low
            // frame rate that way alone can reach the outer band (a quarter of the height is
            // a short push on the pedals). Nearer the middle than the place the cursor left,
            // it is the echo and counts; read as a report from before the move, every report
            // after it was ignored and nothing put the cursor back - the steering cross stood
            // still while the hand moved, until O was pressed.
            let echo = self.warped_from.is_some_and(|(fx, fy)| {
                (x - centre.0).hypot(y - centre.1) < (x - fx).hypot(y - fy)
            });
            if !echo {
                self.stray = self.stray.saturating_add(1);
                if self.stray > 60 {
                    self.warp_pending = false;
                    self.warped_from = None;
                    self.stray = 0;
                    self.at = Some((x, y));
                    self.last = Some((x, y));
                    return CursorStep::Absolute;
                }
                // (the move or its echo lost: put the cursor back again rather than wait
                // for an echo that does not come; the way since it left is not counted)
                if self.stray % REWARP_AFTER == 0 {
                    self.last = Some(centre);
                    self.warped_from = Some((x, y));
                    return CursorStep::Moved { warp: true };
                }
                return CursorStep::Ignore;
            }
        }
        self.warp_pending = false;
        self.stray = 0;
        let last = self.last.unwrap_or(from);
        self.add(from, x - last.0, y - last.1);
        if warping && outer {
            self.last = Some(centre);
            self.warp_pending = true;
            self.warped_from = Some((x, y));
            CursorStep::Moved { warp: true }
        } else {
            self.last = Some((x, y));
            self.warped_from = None;
            CursorStep::Moved { warp: false }
        }
    }

    /// The mouse stopped steering: the cursor's next report starts afresh.
    pub(crate) fn pause(&mut self) {
        self.last = None;
        self.warp_pending = false;
        self.warped_from = None;
    }

    /// Held (`mode`) with the cursor put at `centre` (None: it could not be moved).
    pub(crate) fn caught(&mut self, mode: GrabMode, centre: Option<(f32, f32)>) {
        self.mode = Some(mode);
        self.released_from = None;
        self.held_at = centre;
        self.warped_from = None;
        if centre.is_some() {
            self.last = centre;
            self.warp_pending = mode == GrabMode::Warp;
        }
    }

    /// The frame reset the steering point to `centre` after mouse steering was switched on.
    /// `moved` says the window system accepted putting the physical cursor there as well.
    /// In Warp mode its echo is still to come: an outer report queued before this frame stays
    /// stale until the echo arrives, and only the first real pedal move after it is counted
    /// (#4346). When the move failed the cursor is still where it was, so no echo is awaited
    /// and the next report counts from the last place the system reported, not from `centre`.
    pub(crate) fn recentred(&mut self, centre: (f32, f32), moved: bool) {
        self.at = Some(centre);
        self.stray = 0;
        self.warped_from = None;
        if moved {
            self.last = Some(centre);
            self.warp_pending = self.mode == Some(GrabMode::Warp);
        } else {
            self.last = None;
            self.warp_pending = false;
        }
    }

    /// The steering point within the full lock - `reach` half widths of the window either
    /// side of its middle (`steer_reach`) - and the pedals' range, the window's height: what
    /// the mouse moves on past that turns nothing and is not to be given back first.
    pub(crate) fn clamp(&mut self, size: (f32, f32), reach: f32) {
        if let Some((x, y)) = self.at.as_mut() {
            let half = size.0 * 0.5;
            *x = x.clamp(half - reach * half, half + reach * half);
            *y = y.clamp(0.0, size.1);
        }
    }

    /// The place in the window that stands for the steering point (what is under the
    /// cursor, a switch dragged): the point, held at the window's edges.
    pub(crate) fn window_point(&self, size: (f32, f32)) -> Option<(f32, f32)> {
        self.at.map(|(x, y)| {
            (
                x.clamp(0.0, (size.0 - 1.0).max(0.0)),
                y.clamp(0.0, (size.1 - 1.0).max(0.0)),
            )
        })
    }
}

/// How far from the middle of the window the mouse steers to the full lock, in half widths
/// of the window: one at walking pace, as Omsi.exe has the whole width for the lock (with
/// `mouse_sens` 1), more the faster the bus goes - OMSI divides the steering by the speed
/// in tens of km/h - and less never: the pedals and the cursor's place keep the window.
pub(crate) fn steer_reach(kmh: f32, sens: f32) -> f32 {
    ((kmh / 10.0).max(1.0) / sens.max(0.01)).max(1.0)
}

/// Whether the mouse's raw movement may steer (the cursor locked). Not on Windows: there the
/// raw movement is the mouse's own counts, without the pointer speed and the "Enhance pointer
/// precision" acceleration Windows gives the cursor, and Omsi.exe steers by the cursor - the
/// same hand movement turned the wheel several times as far, a slow one most of all (#4633).
/// winit locks the cursor on Windows too, so it is not asked to.
const RAW_STEERS: bool = !cfg!(windows);

/// How the cursor is held while the mouse steers: locked where `raw_steers` and the system
/// `lock`s it, else kept in the window and put back in its middle when it could be moved
/// there (`warped`), else left free.
fn hold_mode(raw_steers: bool, lock: impl FnOnce() -> bool, warped: bool) -> GrabMode {
    if raw_steers && lock() {
        GrabMode::Locked
    } else if warped {
        GrabMode::Warp
    } else {
        GrabMode::Plain
    }
}

impl App {
    /// Whether the mouse steers now: mouse steering on, a view of the bus, and the cursor not
    /// wanted for anything else (looking round, a menu, the plugins' panels, the window in
    /// the background).
    pub(crate) fn mouse_steering_now(&self) -> bool {
        if self.has_process_permission_prompt() {
            return false;
        }
        self.input.mouse_drive
            && self.mouse_steers_in_view()
            && !self.input.mouse_look
            && !self.input.input_away
            && !self.integrations.plugin_focus()
            && !self.game_panels_mouse()
            && !self.menus.hud_arrange
            && self.menus.game_menu.is_none()
            && self.photo.is_none()
    }

    /// Looking round with a mouse button held (the right, the middle, a drag in the photo
    /// mode): the cursor is locked where it stands and shows OMSI's four arrows, and the view
    /// turns by the mouse's own movement (`look_raw`) - nothing moves the cursor, so it
    /// neither stops at the screen's edge nor jumps anywhere when the button comes up, and
    /// the steering's locked cursor simply stays locked and hidden. Where the system
    /// cannot lock it (Windows, X11) the cursor's way turns the view as before.
    pub(crate) fn sync_look_hold(&mut self) {
        let photo_look = self.photo.as_ref().is_some_and(|p| p.looking);
        let want = (photo_look || (self.input.mouse_look && self.input.both_drag.is_none()))
            && self.input.window_focused
            && !self.input.input_away
            && !self.input.touch.enabled
            && self.xr.vr_nav_edit.is_none()
            && !omsi_cfg::flags::OMSI_BACKGROUND.is_set()
            && !omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set();
        if want == self.input.look_lock.is_some() {
            return;
        }
        if want {
            let Some(win) = self.window.as_ref() else {
                return;
            };
            if self.input.mouse_grab.mode == Some(GrabMode::Locked) {
                self.input.look_lock = Some(false);
            } else if win
                .set_cursor_grab(winit::window::CursorGrabMode::Locked)
                .is_ok()
            {
                self.input.look_lock = Some(true);
            } else {
                return;
            }
            // (the cursor shows the four arrows where it stands; the steering's held cursor
            // stays hidden - it stands near the middle of the window, and the steering cross
            // is the mouse's place meanwhile)
            if self.input.look_lock == Some(true)
                && self.input.mouse_grab.mode != Some(GrabMode::Warp)
            {
                win.set_cursor_visible(true);
                self.set_cursor_kind(3);
            }
            return;
        }
        match self.input.look_lock.take() {
            Some(true) => {
                if let Some(win) = self.window.as_ref() {
                    let _ = win.set_cursor_grab(winit::window::CursorGrabMode::None);
                }
                if self.input.mouse_grab.mode == Some(GrabMode::Plain) && !self.settings.mouse_hold
                {
                    self.confine_cursor();
                }
                // (the steering's kept cursor goes back in the window: the look's lock replaced
                // its confinement)
                if self.input.mouse_grab.mode == Some(GrabMode::Warp) {
                    if let Some(win) = self.window.as_ref() {
                        let _ = win.set_cursor_grab(winit::window::CursorGrabMode::Confined);
                    }
                }
            }
            Some(false) | None => {}
        }
        self.set_cursor_kind(0);
        // (the steering's hold as it is to be now, and the cursor's shape)
        self.sync_mouse_grab();
        if self.photo.is_none() {
            self.update_hover();
        }
    }

    /// Where the interface draws the steering cross while the cursor is hidden and held
    /// (the system's own crosshair cursor showed it before the cursor was held): the
    /// steering point, kept in the window. None while the cursor shows itself.
    pub(crate) fn steer_cross_point(&self) -> Option<(f32, f32)> {
        let hidden = matches!(
            self.input.mouse_grab.mode,
            Some(GrabMode::Locked | GrabMode::Warp)
        );
        // (looking round with the cursor locked the wheel stays where the cross shows it)
        let looking = self.input.look_lock == Some(false)
            && self.input.mouse_drive
            && self.mouse_steers_in_view()
            && self.menus.game_menu.is_none()
            && self.photo.is_none();
        if !hidden || !(self.mouse_steering_now() || looking) {
            return None;
        }
        self.input.mouse_grab.window_point(self.window_size()?)
    }

    fn window_size(&self) -> Option<(f32, f32)> {
        self.gfx
            .surface
            .as_ref()
            .map(|s| (s.config.width as f32, s.config.height as f32))
    }

    /// Catch the cursor while the mouse steers in the window that has the focus, and let it
    /// go when it does not.
    pub(crate) fn sync_mouse_grab(&mut self) {
        if self.input.input_away || !self.input.window_focused {
            self.input.mouse_grab.released_from = None;
        }
        // (looking round holds the cursor locked meanwhile: `sync_look_hold`)
        if self.input.look_lock.is_some() {
            return;
        }
        // (the VR navigator's editor holds the cursor itself)
        if self.xr.vr_nav_edit.is_some() {
            self.input.mouse_grab.mode = None;
            self.input.mouse_grab.pause();
            return;
        }
        let steering = self.mouse_steering_now();
        if !steering {
            self.input.mouse_grab.pause();
        }
        #[cfg(windows)]
        let vr_on = self.xr.vr.is_some();
        #[cfg(not(windows))]
        let vr_on = false;
        // (not a test window in the background, OMSI_BACKGROUND: the cursor is whoever's
        // works at the screen)
        let want = steering
            && self.input.window_focused
            && !vr_on
            && !self.input.touch.enabled
            && !omsi_cfg::flags::OMSI_BACKGROUND.is_set()
            && !omsi_cfg::flags::OMSI_HIDDEN_WINDOW.is_set();
        // (the setting off: the cursor stays the system's crosshair, free and shown - it
        // shows the point without the frame's delay, #1948 - and its place steers)
        if want && !self.settings.mouse_hold {
            match self.input.mouse_grab.mode {
                Some(GrabMode::Plain) => {}
                Some(mode) => {
                    self.free_cursor(mode);
                    self.confine_cursor();
                }
                None => self.confine_cursor(),
            }
            return;
        }
        match (self.input.mouse_grab.mode, want) {
            (None, true) => self.catch_cursor(),
            (Some(mode), false) => self.free_cursor(mode),
            _ => {}
        }
    }

    fn confine_cursor(&mut self) {
        self.input.mouse_grab.mode = Some(GrabMode::Plain);
        if let Some(win) = self.window.as_ref() {
            let _ = win.set_cursor_grab(winit::window::CursorGrabMode::Confined);
        }
    }

    fn catch_cursor(&mut self) {
        let (Some(win), Some((w, h))) = (self.window.as_ref(), self.window_size()) else {
            return;
        };
        let g = &mut self.input.mouse_grab;
        if g.at.is_none() {
            g.at = Some(self.input.cursor);
        }
        // (the cursor into the middle first: a locked cursor stands where it is, and a click
        // must not land outside the window; on macOS moving it unlocks it, so it is moved
        // before it is locked)
        let centre = (w * 0.5, h * 0.5);
        let warped = win
            .set_cursor_position(winit::dpi::PhysicalPosition::new(
                centre.0 as f64,
                centre.1 as f64,
            ))
            .is_ok();
        let mode = hold_mode(
            RAW_STEERS,
            || {
                win.set_cursor_grab(winit::window::CursorGrabMode::Locked)
                    .is_ok()
            },
            warped,
        );
        if mode == GrabMode::Warp {
            let _ = win.set_cursor_grab(winit::window::CursorGrabMode::Confined);
        }
        match (&g.blank, mode) {
            (Some(blank), GrabMode::Warp) => {
                win.set_cursor(blank.clone());
                g.blanked = true;
            }
            (_, GrabMode::Plain) => {}
            _ => win.set_cursor_visible(false),
        }
        g.caught(mode, warped.then_some(centre));
        log::info!("mouse steering: cursor held ({mode:?})");
    }

    fn free_cursor(&mut self, mode: GrabMode) {
        self.input.mouse_grab.mode = None;
        self.input.mouse_grab.pause();
        let Some(win) = self.window.as_ref() else {
            if !self.input.mouse_drive {
                self.input.mouse_grab.at = None;
            }
            self.input.mouse_grab.held_at = None;
            return;
        };
        let released = win
            .set_cursor_grab(winit::window::CursorGrabMode::None)
            .is_ok();
        if std::mem::take(&mut self.input.mouse_grab.blanked) {
            win.set_cursor(super::hover::cursor_icon(self.input.cursor_kind));
        }
        if mode == GrabMode::Plain {
            return;
        }
        win.set_cursor_visible(true);
        // Only an explicit switch off can leave a steering point here. A menu or
        // focus change while still steering must preserve it for the next frame.
        if !self.input.mouse_drive && self.input.mouse_grab.at.is_some() {
            let size = win.inner_size();
            let focused = released && self.input.window_focused && win.has_focus();
            let grab = &mut self.input.mouse_grab;
            if let Some(point) =
                grab.release_point(focused, (size.width as f32, size.height as f32))
            {
                grab.restore(point, &mut self.input.cursor, |p| {
                    win.set_cursor_position(p).is_ok()
                });
            }
            // On failure a locked pointer is still where it was caught. Do not retry
            // with a virtual coordinate or move a pointer belonging to another window.
            if let Some(old) = grab.held_at.take().filter(|_| mode == GrabMode::Locked) {
                self.input.cursor = old;
            }
            return;
        }
        // A locked cursor stands where it was put when it was caught, and that is where the
        // system reports it from once it is let go: the cursor's place is taken from there,
        // and it is not moved. (Moved to where the mouse steered, the first report still came
        // from the middle, and looking round with the right button turned the view back by
        // that much and forward again on the next report, as the button went down.)
        if mode == GrabMode::Locked {
            if let Some(c) = self.input.mouse_grab.held_at.take() {
                self.input.cursor = c;
                log::info!("mouse steering: cursor let go");
                return;
            }
        }
        // the cursor shows where the mouse steered (held at the window's edges) - not when
        // the focus went to another window: the cursor is that one's
        if self.input.window_focused && win.has_focus() {
            let (x, y) = self.input.cursor;
            let _ = win.set_cursor_position(winit::dpi::PhysicalPosition::new(x as f64, y as f64));
        }
        log::info!("mouse steering: cursor let go");
    }

    /// The system reports the cursor at (x, y): while the mouse steers, its movement goes
    /// to the steering point. The place the rest of the game is to take as the cursor's, or
    /// None when the report is no movement of the hand.
    pub(crate) fn steer_cursor_event(&mut self, x: f32, y: f32) -> Option<(f32, f32)> {
        // The destination echo can arrive before queued reports from the lock.
        // A move elsewhere ends the guard even within this batch.
        if self.input.mouse_grab.released_from == Some((x, y)) {
            return None;
        }
        if (x, y) != self.input.cursor {
            self.input.mouse_grab.finish_cursor_batch();
        }
        // (the cursor locked for looking round: its reports are no movement)
        if self.input.look_lock.is_some() {
            return None;
        }
        if !self.mouse_steering_now() {
            // (still held: let go at once - the report is the held cursor's)
            if let Some(mode) = self
                .input
                .mouse_grab
                .mode
                .filter(|_| self.xr.vr_nav_edit.is_none())
            {
                self.free_cursor(mode);
                return None;
            }
            self.input.mouse_grab.pause();
            return Some((x, y));
        }
        // (a finger on the screen steers where it touches, as the cursor did)
        if self.input.touch.enabled {
            self.input.mouse_grab.at = None;
            return Some((x, y));
        }
        let Some(size) = self.window_size() else {
            return Some((x, y));
        };
        let from = self.input.cursor;
        match self.input.mouse_grab.cursor_at(x, y, from, size) {
            CursorStep::Ignore => None,
            CursorStep::Absolute => {
                // (shown and free, and its place steers: the `Plain` hold)
                if let Some(win) = self.window.as_ref() {
                    let _ = win.set_cursor_grab(winit::window::CursorGrabMode::None);
                    win.set_cursor_visible(true);
                    // (the clear cursor that hid the kept one goes: the free cursor is the
                    // steering point now and nothing else draws it)
                    if std::mem::take(&mut self.input.mouse_grab.blanked) {
                        win.set_cursor(super::hover::cursor_icon(self.input.cursor_kind));
                    }
                }
                self.input.mouse_grab.mode = Some(GrabMode::Plain);
                log::info!(
                    "mouse steering: the pointer does not follow the window (a tablet?); steering by where it is"
                );
                self.steer_point_moved(size)
            }
            CursorStep::Moved { warp } => {
                if warp {
                    let moved = self.window.as_ref().is_some_and(|win| {
                        win.set_cursor_position(winit::dpi::PhysicalPosition::new(
                            (size.0 * 0.5) as f64,
                            (size.1 * 0.5) as f64,
                        ))
                        .is_ok()
                    });
                    if !moved {
                        self.input.mouse_grab.pause();
                    }
                }
                self.steer_point_moved(size)
            }
        }
    }

    /// The mouse moved by (dx, dy) window pixels with the cursor locked (or an `OMSI_INPUT`
    /// script's `rawmouse`).
    pub(crate) fn steer_by(&mut self, dx: f32, dy: f32) {
        if !self.mouse_steering_now() {
            return;
        }
        let Some(size) = self.window_size() else {
            return;
        };
        let from = self.input.cursor;
        self.input.mouse_grab.add(from, dx, dy);
        if let Some((x, y)) = self.steer_point_moved(size) {
            self.cursor_moved_to(x, y);
        }
    }

    /// The steering point kept within the full lock; its place in the window.
    fn steer_point_moved(&mut self, size: (f32, f32)) -> Option<(f32, f32)> {
        let reach = steer_reach(self.input.mouse_kmh, self.settings.mouse_sens);
        self.input.mouse_grab.clamp(size, reach);
        self.input.mouse_grab.window_point(size)
    }
}

#[cfg(test)]
mod tests {
    use super::{CursorStep, GrabMode, MouseGrab, RAW_STEERS, hold_mode, steer_reach};

    const SIZE: (f32, f32) = (1600.0, 900.0);

    #[test]
    fn switching_off_during_a_look_waits_for_the_release() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.input.window_focused = true;
        app.settings.mouse_steering = false;
        app.settings.mouse_keep_cursor = true;
        app.input.mouse_drive = true;
        app.input.look_lock = Some(false);
        app.input
            .mouse_grab
            .caught(GrabMode::Locked, Some((800.0, 450.0)));
        app.input.mouse_grab.at = Some((250.0, 350.0));
        app.set_mouse_drive(false);
        assert_eq!(
            app.input.mouse_grab.release_point(true, SIZE),
            Some((250.0, 350.0))
        );
    }

    #[test]
    fn release_is_consumed_even_without_a_window() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.input.window_focused = true;
        app.settings.mouse_keep_cursor = true;
        app.settings.mouse_steering = false;
        app.input.mouse_drive = true;
        app.input
            .mouse_grab
            .caught(GrabMode::Locked, Some((800., 450.)));
        app.input.mouse_grab.at = Some((270., 240.));
        app.set_mouse_drive(false);
        assert!(app.input.mouse_grab.at.is_none());
        assert!(app.input.mouse_grab.held_at.is_none());
    }

    #[test]
    fn release_echo_does_not_expose_a_queued_lock_report() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        for mode in [GrabMode::Warp, GrabMode::Locked] {
            let input = &mut app.input;
            let g = &mut input.mouse_grab;
            g.caught(mode, Some((800., 450.)));
            g.mode = None;
            g.restore((305., 610.), &mut input.cursor, |_| true);
            app.on_mouse_moved(305., 610.);
            app.on_mouse_moved(800., 450.);
            assert_eq!(app.input.cursor, (305., 610.));
            app.input.mouse_grab.finish_cursor_batch();
            app.on_mouse_moved(800., 450.);
            assert_eq!(app.input.cursor, (800., 450.));
        }
    }

    #[test]
    fn returning_to_the_centre_without_a_release_echo_is_a_real_move() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        app.input.window_focused = true;
        app.input.input_away = false;
        let input = &mut app.input;
        let g = &mut input.mouse_grab;
        g.caught(GrabMode::Locked, Some((800., 450.)));
        g.mode = None;
        g.restore((305., 610.), &mut input.cursor, |_| true);
        app.input.mouse_grab.finish_cursor_batch();
        app.on_mouse_moved(800., 450.);
        assert_eq!(app.input.cursor, (800., 450.));
    }

    #[test]
    fn a_late_lock_report_does_not_move_the_free_pointer() {
        use clap::Parser;
        let mut app =
            crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
        for mode in [GrabMode::Warp, GrabMode::Locked] {
            let input = &mut app.input;
            let g = &mut input.mouse_grab;
            g.caught(mode, Some((800., 450.)));
            g.mode = None;
            input.cursor = (800., 450.);
            g.restore((352.6, 220.), &mut input.cursor, |_| false);
            assert_eq!(input.cursor, (800., 450.));
            assert_eq!(g.released_from, None);
            g.restore((352.6, 220.), &mut input.cursor, |p| {
                (p.x, p.y) == (353, 220)
            });
            assert_eq!(input.cursor, (353., 220.));
            assert_eq!(app.steer_cursor_event(800., 450.), None);
            assert_eq!(app.steer_cursor_event(800., 450.), None);
            assert_eq!(app.steer_cursor_event(354., 221.), Some((354., 221.)));
            assert_eq!(app.steer_cursor_event(800., 450.), Some((800., 450.)));
        }
    }

    #[test]
    fn switching_back_cancels_the_old_release() {
        let mut g = MouseGrab::default();
        for n in 0..10_000 {
            g.caught(GrabMode::Warp, Some((800., 450.)));
            g.at = Some((n as f32, 321.));
            g.switch_steering(true);
            g.switch_steering(false);
            assert_eq!(g.release_point(true, SIZE), None);
            g.recentred((800., 450.), true);
            assert_eq!(g.at, Some((800., 450.)));
            assert!(g.warp_pending);
        }
    }

    #[test]
    fn releasing_the_cross_uses_its_last_visible_pixel_once() {
        for mode in [GrabMode::Locked, GrabMode::Warp] {
            for (at, expected) in [
                ((255.0, 100.0), (255.0, 100.0)),
                ((-800.0, 900.0), (0.0, 899.0)),
                ((3200.0, -80.0), (1599.0, 0.0)),
            ] {
                let mut g = MouseGrab::default();
                g.caught(mode, Some((800.0, 450.0)));
                g.at = Some(at);
                g.switch_steering(true);
                g.pause();
                assert!(!g.warp_pending);
                assert_eq!(g.release_point(true, SIZE), Some(expected));
                assert_eq!(g.release_point(true, SIZE), None);
            }
        }
    }

    #[test]
    fn plain_default_and_focus_loss_do_not_request_a_move() {
        for (mode, keep, focused) in [
            (GrabMode::Plain, true, true),
            (GrabMode::Locked, false, true),
            (GrabMode::Warp, false, true),
            (GrabMode::Warp, true, false),
        ] {
            let mut g = MouseGrab::default();
            g.caught(mode, Some((800.0, 450.0)));
            g.at = Some((60.0, 200.0));
            g.switch_steering(keep);
            assert_eq!(g.release_point(focused, SIZE), None);
            assert!(g.at.is_none());
        }
    }

    #[test]
    fn windows_steers_by_the_cursor_not_the_raw_movement() {
        // (#4633: the raw counts skip the pointer speed and its acceleration Omsi.exe steers by)
        assert_eq!(RAW_STEERS, !cfg!(windows));
        // not raw: the system is not even asked to lock the cursor
        let no_lock = || -> bool { panic!("the cursor was locked") };
        assert_eq!(hold_mode(false, no_lock, true), GrabMode::Warp);
        assert_eq!(hold_mode(false, no_lock, false), GrabMode::Plain);
        // raw: locked where the system can, else kept or left free as before
        assert_eq!(hold_mode(true, || true, true), GrabMode::Locked);
        assert_eq!(hold_mode(true, || false, true), GrabMode::Warp);
        assert_eq!(hold_mode(true, || false, false), GrabMode::Plain);
    }

    #[test]
    fn locked_movement_goes_on_past_the_window_edge_to_the_full_lock() {
        let mut g = MouseGrab {
            mode: Some(GrabMode::Locked),
            ..Default::default()
        };
        // the locked cursor's own reports are no movement
        assert_eq!(
            g.cursor_at(10.0, 10.0, (800.0, 450.0), SIZE),
            CursorStep::Ignore
        );
        assert_eq!(g.at, None);
        // standing: the whole width is the lock, as with the cursor (same pixels per degree)
        g.add((800.0, 450.0), 400.0, 0.0);
        assert_eq!(g.at, Some((1200.0, 450.0)));
        // far past the right edge: held at the full lock, nothing to give back first
        g.add((0.0, 0.0), 5000.0, 0.0);
        g.clamp(SIZE, steer_reach(0.0, 1.0));
        assert_eq!(g.at, Some((1600.0, 450.0)));
        assert_eq!(g.window_point(SIZE), Some((1599.0, 450.0)));
        g.add((0.0, 0.0), -100.0, 0.0);
        assert_eq!(g.at, Some((1500.0, 450.0)));
        // and to the left lock the same
        g.add((0.0, 0.0), -9000.0, 0.0);
        g.clamp(SIZE, steer_reach(0.0, 1.0));
        assert_eq!(g.at.unwrap().0, 0.0);
    }

    /// With the hold off, the visible system cursor is the steering point: each report is taken
    /// at once, with no warp to wait for (#1948).
    #[test]
    fn the_plain_cursor_steers_from_its_own_position_without_a_warp() {
        let mut g = MouseGrab {
            mode: Some(GrabMode::Plain),
            ..Default::default()
        };
        assert_eq!(
            g.cursor_at(1200.0, 300.0, (800.0, 450.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((1200.0, 300.0)));
        assert_eq!(g.last, Some((1200.0, 300.0)));
        assert!(!g.warp_pending);
        // even when the cursor stands outside the central quarter: no recentring
        assert_eq!(
            g.cursor_at(20.0, 880.0, (1200.0, 300.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((20.0, 880.0)));
        assert!(!g.warp_pending);
    }

    /// A tablet's pen reports where it stands, wherever the window puts the cursor: after a
    /// few reports that never come back to the middle the steering follows the pen (#1945).
    #[test]
    fn a_pointer_that_is_not_put_back_steers_by_where_it_is() {
        let mut g = MouseGrab::default();
        g.caught(GrabMode::Warp, Some((800.0, 450.0)));
        // the pen far right: the cursor put back in the middle, and the pen is there again
        let reports: Vec<CursorStep> = (0..62)
            .map(|_| g.cursor_at(1500.0, 450.0, (800.0, 450.0), SIZE))
            .collect();
        // (put back again every third report, in case the move was lost: the pen stays)
        assert_eq!(
            reports.iter().filter(|r| **r == CursorStep::Ignore).count(),
            40
        );
        assert_eq!(
            reports[..60]
                .iter()
                .filter(|r| **r == CursorStep::Moved { warp: true })
                .count(),
            20
        );
        assert_eq!(reports[60], CursorStep::Absolute);
        assert_eq!(g.at, Some((1500.0, 450.0)));
    }

    /// At a low frame rate the echo of putting the cursor back comes with the hand's way
    /// since, already in the outer band (a push up to the throttle). It counts from the
    /// middle and the cursor is put back again: it was taken for a report from before the
    /// move, and every report after it was ignored - the steering cross stood still.
    #[test]
    fn an_echo_that_comes_back_out_in_the_outer_band_still_steers() {
        let centre = (800.0, 450.0);
        let mut g = MouseGrab::default();
        g.caught(GrabMode::Warp, Some(centre));
        g.at = Some(centre);
        assert_eq!(
            g.cursor_at(centre.0, centre.1, centre, SIZE),
            CursorStep::Moved { warp: false }
        );
        // up into the outer band: counted, put back
        assert_eq!(
            g.cursor_at(800.0, 200.0, centre, SIZE),
            CursorStep::Moved { warp: true }
        );
        assert_eq!(g.at, Some((800.0, 200.0)));
        // a report from before the move (a little further up): no movement
        assert_eq!(g.cursor_at(800.0, 190.0, centre, SIZE), CursorStep::Ignore);
        // the echo with the way since: 300 px down from the middle, out in the band again
        assert_eq!(
            g.cursor_at(800.0, 750.0, centre, SIZE),
            CursorStep::Moved { warp: true }
        );
        assert_eq!(g.at, Some((800.0, 500.0)));
        // the next echo far from the middle again, next to where the cursor was put back
        // from: it cannot be told from a report from before the move, but the cursor is put
        // back within a few reports - the steering never stands still for good
        let steps: Vec<CursorStep> = (0..3)
            .map(|_| g.cursor_at(800.0, 760.0, centre, SIZE))
            .collect();
        assert!(
            steps.contains(&CursorStep::Moved { warp: true }),
            "{steps:?}"
        );
        // and a push nearer the middle than that counts at once
        assert_eq!(
            g.cursor_at(800.0, 600.0, centre, SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((800.0, 650.0)));
    }

    /// A move to the middle that the system lost (or whose echo it dropped): the cursor
    /// stays out in the band and is put back again after a few reports, instead of every
    /// report being ignored until O is pressed.
    #[test]
    fn a_lost_move_to_the_middle_is_made_again() {
        let centre = (800.0, 450.0);
        let mut g = MouseGrab::default();
        g.caught(GrabMode::Warp, Some(centre));
        g.at = Some(centre);
        g.cursor_at(centre.0, centre.1, centre, SIZE);
        assert_eq!(
            g.cursor_at(1250.0, 450.0, centre, SIZE),
            CursorStep::Moved { warp: true }
        );
        // the cursor still out there, moving on a little
        assert_eq!(g.cursor_at(1255.0, 450.0, centre, SIZE), CursorStep::Ignore);
        assert_eq!(g.cursor_at(1260.0, 450.0, centre, SIZE), CursorStep::Ignore);
        assert_eq!(
            g.cursor_at(1265.0, 450.0, centre, SIZE),
            CursorStep::Moved { warp: true }
        );
        // (the way it went meanwhile is not counted twice)
        assert_eq!(g.at, Some((1250.0, 450.0)));
        // this time the echo comes: steering goes on from the middle
        assert_eq!(
            g.cursor_at(850.0, 450.0, centre, SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((1300.0, 450.0)));
    }

    /// Switching mouse steering off and on again leaves the cursor at the pedal it held.
    /// The frame recentres the steering point; a report from before that move can still arrive
    /// after it and before the echo, and only the first deliberate move after the echo is
    /// the hand's (#4346).
    #[test]
    fn a_pedal_move_after_reenabling_is_not_a_stale_warp_report() {
        let centre = (800.0, 450.0);
        let mut g = MouseGrab::default();
        // switching on catches the cursor where it was left: a warp's echo is expected
        g.caught(GrabMode::Warp, Some(centre));
        g.at = Some((800.0, 150.0));
        assert_eq!(g.cursor_at(800.0, 150.0, centre, SIZE), CursorStep::Ignore);
        // the frame puts the steering point and the cursor in the middle; its echo is pending
        g.recentred(centre, true);
        // a stale report queued before the frame, delivered after it: still no movement
        assert_eq!(g.cursor_at(800.0, 150.0, centre, SIZE), CursorStep::Ignore);
        // the echo of the move to the middle: no movement either
        assert_eq!(
            g.cursor_at(centre.0, centre.1, centre, SIZE),
            CursorStep::Moved { warp: false }
        );
        // up into the throttle band again: counted at once, with the cursor put back
        assert_eq!(
            g.cursor_at(800.0, 150.0, centre, SIZE),
            CursorStep::Moved { warp: true }
        );
        assert_eq!(g.at, Some((800.0, 150.0)));
    }

    /// If the window system refuses the recentring move the cursor is still out at the pedal:
    /// no echo is to be awaited, and its report must not be read as the way from the middle
    /// to the pedal (#4346).
    #[test]
    fn a_failed_recentre_does_not_claim_the_cursor_moved() {
        let centre = (800.0, 450.0);
        let mut g = MouseGrab::default();
        g.caught(GrabMode::Warp, Some(centre));
        g.at = Some((800.0, 150.0));
        g.recentred(centre, false);
        // the cursor stayed where the system last saw it; a report from there adds no travel
        assert_eq!(
            g.cursor_at(800.0, 150.0, (800.0, 150.0), SIZE),
            CursorStep::Moved { warp: true }
        );
        assert_eq!(g.at, Some(centre));
    }

    #[test]
    fn at_speed_the_lock_lies_past_the_window_and_is_reached() {
        let mut g = MouseGrab {
            mode: Some(GrabMode::Locked),
            at: Some((800.0, 450.0)),
            ..Default::default()
        };
        // 50 km/h: OMSI divides by 5, so the full lock is five half widths out
        let reach = steer_reach(50.0, 1.0);
        assert!((reach - 5.0).abs() < 1e-6);
        g.add((0.0, 0.0), 2.0 * 800.0 * 5.0, 0.0);
        g.clamp(SIZE, reach);
        let x = g.at.unwrap().0;
        assert_eq!(x, 800.0 + 5.0 * 800.0);
        assert!((crate::player::mouse_steering(x, SIZE.0, 50.0) - 1.0).abs() < 1e-6);
        // a lower sensitivity reaches further, a higher one keeps the window
        assert!((steer_reach(0.0, 0.5) - 2.0).abs() < 1e-6);
        assert_eq!(steer_reach(0.0, 3.0), 1.0);
    }

    #[test]
    fn pedals_reach_the_full_throttle_and_brake_past_the_top_and_bottom() {
        let mut g = MouseGrab {
            at: Some((800.0, 450.0)),
            ..Default::default()
        };
        g.add((0.0, 0.0), 0.0, -3000.0);
        g.clamp(SIZE, 1.0);
        assert_eq!(g.at, Some((800.0, 0.0)));
        g.add((0.0, 0.0), 0.0, 450.0);
        assert_eq!(g.at, Some((800.0, 450.0)));
        g.add((0.0, 0.0), 0.0, 3000.0);
        g.clamp(SIZE, 1.0);
        assert_eq!(g.at, Some((800.0, 900.0)));
    }

    #[test]
    fn a_kept_cursor_is_put_back_in_the_middle_and_its_way_counted() {
        let mut g = MouseGrab::default();
        g.caught(GrabMode::Warp, Some((800.0, 450.0)));
        g.at = Some((800.0, 450.0));
        // the system's echo of putting the cursor in the middle: no movement
        assert_eq!(
            g.cursor_at(800.0, 450.0, (0.0, 0.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((800.0, 450.0)));
        // the hand moves 300 px right, then on into the outer band: counted, put back
        assert_eq!(
            g.cursor_at(1100.0, 450.0, (0.0, 0.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(
            g.cursor_at(1250.0, 450.0, (0.0, 0.0), SIZE),
            CursorStep::Moved { warp: true }
        );
        assert_eq!(g.at, Some((1250.0, 450.0)));
        // a report from before the move back (still out there) is no movement
        assert_eq!(
            g.cursor_at(1260.0, 450.0, (0.0, 0.0), SIZE),
            CursorStep::Ignore
        );
        // the next from the middle counts from the middle: the way goes on past the edge
        assert_eq!(
            g.cursor_at(900.0, 450.0, (0.0, 0.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((1350.0, 450.0)));
        for _ in 0..10 {
            g.cursor_at(1250.0, 450.0, (0.0, 0.0), SIZE);
            g.cursor_at(800.0, 450.0, (0.0, 0.0), SIZE);
        }
        g.clamp(SIZE, 1.0);
        assert_eq!(g.at, Some((1600.0, 450.0)));
    }

    #[test]
    fn a_free_cursor_steers_by_its_way_from_where_it_was() {
        let mut g = MouseGrab::default();
        // the first report after the steering (re)starts counts from the cursor's place
        assert_eq!(
            g.cursor_at(820.0, 450.0, (800.0, 450.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((820.0, 450.0)));
        // no putting back without a hold, even at the edge
        assert_eq!(
            g.cursor_at(1599.0, 450.0, (0.0, 0.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        // (a script's raw movement on past the edge)
        g.add((0.0, 0.0), 300.0, 0.0);
        assert_eq!(g.at, Some((1899.0, 450.0)));
        // paused (looking round): the cursor goes elsewhere and is put back; the point stays
        // and the way counts from the cursor's place again
        g.pause();
        assert_eq!(
            g.cursor_at(1590.0, 450.0, (1599.0, 450.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((1890.0, 450.0)));
    }

    #[test]
    fn legacy_cursor_stays_aligned_after_reenabling_and_recentering() {
        let centre = (800.0, 450.0);
        for before in [(1400.0, 700.0), (200.0, 200.0)] {
            let mut g = MouseGrab {
                mode: Some(GrabMode::Plain),
                ..Default::default()
            };
            g.cursor_at(before.0, before.1, centre, SIZE);
            // O or right-click releases the cursor and clears the steering point.
            g.pause();
            g.at = None;
            // A cursor report can arrive after re-enabling, before the next frame
            // recentres the steering point and the system cursor.
            g.cursor_at(before.0, before.1, before, SIZE);
            g.at = Some(centre);
            assert_eq!(
                g.cursor_at(centre.0, centre.1, centre, SIZE),
                CursorStep::Moved { warp: false }
            );
            assert_eq!(g.at, Some(centre));
            assert_eq!(g.window_point(SIZE), Some(centre));
            assert_eq!(
                crate::player::mouse_steering(g.at.unwrap().0, SIZE.0, 0.0),
                0.0
            );

            g.cursor_at(900.0, 500.0, centre, SIZE);
            assert_eq!(g.at, Some((900.0, 500.0)));
        }
    }

    #[test]
    fn legacy_cursor_resumes_at_its_actual_position_after_a_pause() {
        let mut g = MouseGrab {
            mode: Some(GrabMode::Plain),
            at: Some((1400.0, 700.0)),
            ..Default::default()
        };
        g.pause();
        // A menu or look-around moved the free cursor while steering was paused.
        assert_eq!(
            g.cursor_at(300.0, 200.0, (300.0, 200.0), SIZE),
            CursorStep::Moved { warp: false }
        );
        assert_eq!(g.at, Some((300.0, 200.0)));
        g.cursor_at(800.0, 450.0, (300.0, 200.0), SIZE);
        assert_eq!(g.at, Some((800.0, 450.0)));
    }
}
