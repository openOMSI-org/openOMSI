//! The world drawn over: points and lines of the world put into the picture as the camera
//! drew it, with the tools' painter. Lines are not hidden behind what stands in front of
//! them (they are a look into the workings, not part of the scene); what is behind the
//! camera is cut off a hand's breadth in front of it.

use glam::{DVec3, Mat4, Vec2, Vec4};
use omsi_ui::kit::Ui;
use omsi_ui::paint::Align;
use omsi_ui::{Color, Rect, Weight};

/// How far in front of the camera a line is cut (m).
const NEAR: f32 = 0.05;

/// The camera as the picture was drawn: the view-projection relative to its own place and
/// the picture's size in points.
pub struct Screen {
    pub origin: DVec3,
    pub vp: Mat4,
    pub size: Vec2,
}

impl Screen {
    pub fn new(cam: &omsi_render::Camera, size: Vec2) -> Screen {
        Screen {
            origin: cam.position,
            vp: cam.view_proj(size.x / size.y.max(1.0), cam.position),
            size,
        }
    }

    fn clip(&self, p: DVec3) -> Vec4 {
        self.vp * (p - self.origin).as_vec3().extend(1.0)
    }

    fn to_screen(&self, c: Vec4) -> Vec2 {
        let ndc = c.truncate() / c.w;
        Vec2::new(
            (ndc.x * 0.5 + 0.5) * self.size.x,
            (0.5 - ndc.y * 0.5) * self.size.y,
        )
    }

    /// Where `p` is in the picture, None behind the camera.
    pub fn point(&self, p: DVec3) -> Option<Vec2> {
        let c = self.clip(p);
        (c.w > NEAR).then(|| self.to_screen(c))
    }

    /// The part of the line `a`-`b` in front of the camera, in the picture.
    pub fn segment(&self, a: DVec3, b: DVec3) -> Option<(Vec2, Vec2)> {
        let (mut ca, mut cb) = (self.clip(a), self.clip(b));
        if ca.w <= NEAR && cb.w <= NEAR {
            return None;
        }
        if ca.w < NEAR {
            ca = ca + (cb - ca) * ((NEAR - ca.w) / (cb.w - ca.w));
        } else if cb.w < NEAR {
            cb = cb + (ca - cb) * ((NEAR - cb.w) / (ca.w - cb.w));
        }
        Some((self.to_screen(ca), self.to_screen(cb)))
    }

    /// How far `p` is from the camera (m).
    pub fn distance(&self, p: DVec3) -> f64 {
        (p - self.origin).length()
    }
}

/// Draws into the tools' picture.
pub struct Pen<'u> {
    pub ui: &'u mut Ui,
    pub screen: &'u Screen,
}

impl Pen<'_> {
    pub fn line(&mut self, a: DVec3, b: DVec3, w: f32, c: Color) {
        if let Some((a, b)) = self.screen.segment(a, b) {
            // (a segment far off the picture is not drawn at all)
            let s = self.screen.size;
            let out = |p: Vec2| p.x < -s.x || p.x > 2.0 * s.x || p.y < -s.y || p.y > 2.0 * s.y;
            if out(a) && out(b) {
                return;
            }
            self.ui.p().line(a, b, w, c);
        }
    }

    pub fn polyline(&mut self, pts: &[DVec3], w: f32, c: Color) {
        for p in pts.windows(2) {
            self.line(p[0], p[1], w, c);
        }
    }

    pub fn dot(&mut self, p: DVec3, r: f32, c: Color) -> Option<Vec2> {
        let at = self.screen.point(p)?;
        self.ui.p().circle(at, r, c);
        Some(at)
    }

    pub fn label(&mut self, p: DVec3, text: &str, c: Color) {
        if let Some(at) = self.screen.point(p) {
            let at = at + Vec2::new(6.0, -4.0);
            let w = self.ui.width(text, 11.0, Weight::Medium);
            self.ui.p().rounded(
                Rect::new(at.x - 3.0, at.y - 11.0, w + 6.0, 15.0),
                3.0,
                Color::rgba(0, 0, 0, 0.55),
            );
            self.ui.text(text, at, 11.0, Weight::Medium, c, Align::Left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Screen {
        let cam = omsi_render::Camera {
            position: DVec3::new(1000.0, 2000.0, 1.7),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 5000.0,
        };
        Screen::new(&cam, Vec2::new(1600.0, 900.0))
    }

    #[test]
    fn a_point_ahead_is_in_the_picture_and_one_behind_is_not() {
        let s = screen();
        let ahead = s.point(DVec3::new(1000.0, 2010.0, 1.7)).unwrap();
        assert!((ahead - Vec2::new(800.0, 450.0)).length() < 0.5, "{ahead}");
        let p = s.point(DVec3::new(1001.0, 2010.0, 2.7)).unwrap();
        assert!(p.x > 800.0 && p.y < 450.0, "{p}");
        assert!(s.point(DVec3::new(1000.0, 1990.0, 1.7)).is_none());
    }

    #[test]
    fn a_line_through_the_camera_is_cut_in_front_of_it() {
        let s = screen();
        let (a, b) = s
            .segment(
                DVec3::new(1000.5, 1995.0, 1.7),
                DVec3::new(1000.5, 2005.0, 1.7),
            )
            .unwrap();
        assert!(a.x.is_finite() && b.x.is_finite());
        assert!((b.x - 800.0) > 0.0 && b.x < a.x, "{a} {b}");
        assert!(
            s.segment(
                DVec3::new(1000.0, 1990.0, 1.7),
                DVec3::new(1000.0, 1995.0, 1.7)
            )
            .is_none()
        );
    }
}
