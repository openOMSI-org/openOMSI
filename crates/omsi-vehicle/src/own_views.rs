//! The player's own changes to a bus's views (#5150): the driver's and the passengers' cameras
//! moved and turned from where the `.bus` file puts them, and views added to them. The file of
//! the bus is never changed, so taking a change back is dropping it.

use crate::Camera;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// How far a view is from its camera in the bus's file.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shift {
    /// Metres in the bus's frame.
    pub pos: [f32; 3],
    /// Degrees.
    pub yaw: f32,
    pub pitch: f32,
    /// None: the camera's own field of view.
    pub fov: Option<f32>,
}

impl Shift {
    pub fn of(&self, c: &Camera) -> Camera {
        Camera {
            pos: std::array::from_fn(|k| c.pos[k] + self.pos[k]),
            yaw: c.yaw + self.yaw,
            pitch: (c.pitch + self.pitch).clamp(-89.0, 89.0),
            fov: self.fov.unwrap_or(c.fov),
            ..c.clone()
        }
    }
}

/// Which of the bus's views, by its place in the list the camera keys go through: over the
/// whole bus, the front's first and then each coupled part's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ViewId {
    Driver(usize),
    Passenger(usize),
    /// One the player added.
    Added(usize),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct OwnViews {
    moved: BTreeMap<ViewId, Shift>,
    /// The views added, as they were when added, each with the part of the bus it is fixed to:
    /// 0 the front, then the coupled ones.
    added: Vec<(usize, Camera)>,
}

impl OwnViews {
    pub fn shift(&self, id: ViewId) -> Shift {
        self.moved.get(&id).copied().unwrap_or_default()
    }

    pub fn set(&mut self, id: ViewId, shift: Shift) {
        if shift == Shift::default() {
            self.moved.remove(&id);
        } else {
            self.moved.insert(id, shift);
        }
    }

    /// The bus's camera `c`, which is the view `id`, as the player has it.
    pub fn view(&self, id: ViewId, c: &Camera) -> Camera {
        self.shift(id).of(c)
    }

    /// An added view and the part it is fixed to.
    pub fn added(&self, i: usize) -> Option<(usize, Camera)> {
        let (part, c) = self.added.get(i)?;
        Some((*part, self.view(ViewId::Added(i), c)))
    }

    pub fn added_count(&self) -> usize {
        self.added.len()
    }

    pub fn add(&mut self, part: usize, c: Camera) {
        self.added.push((part, c));
    }

    pub fn remove(&mut self, i: usize) {
        if i >= self.added.len() {
            return;
        }
        self.added.remove(i);
        // (the changes of those after it go with them, one place down)
        let moved = std::mem::take(&mut self.moved);
        self.moved = moved
            .into_iter()
            .filter(|(id, _)| *id != ViewId::Added(i))
            .map(|(id, s)| match id {
                ViewId::Added(k) if k > i => (ViewId::Added(k - 1), s),
                _ => (id, s),
            })
            .collect();
    }

    /// The field of view the player gave the view `id`; None leaves it to the camera and the
    /// field of view setting.
    pub fn fov(&self, id: ViewId) -> Option<f32> {
        let added = match id {
            ViewId::Added(i) => self.added.get(i).map(|(_, c)| c.fov),
            _ => None,
        };
        self.shift(id).fov.or(added)
    }

    /// As lines of `views.cfg`: `[added_view]` with its part and a camera's seven numbers as in a
    /// `.bus` file, `[moved_view]` with the kind, the place and what [`Shift`] holds (field of view 0: none).
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (part, c) in &self.added {
            let [x, y, z] = c.pos;
            let _ = writeln!(
                out,
                "[added_view]\n{part}\n{x}\n{y}\n{z}\n{}\n{}\n{}\n{}",
                c.dist, c.fov, c.yaw, c.pitch
            );
        }
        for (id, s) in &self.moved {
            let (kind, i) = match id {
                ViewId::Driver(i) => ("driver", i),
                ViewId::Passenger(i) => ("passenger", i),
                ViewId::Added(i) => ("added", i),
            };
            let [x, y, z] = s.pos;
            let fov = s.fov.unwrap_or(0.0);
            let _ = writeln!(
                out,
                "[moved_view]\n{kind}\n{i}\n{x}\n{y}\n{z}\n{}\n{}\n{fov}",
                s.yaw, s.pitch
            );
        }
        out
    }

    /// Read back from the lines of one bus; other entries among them are passed over.
    pub fn from_text(text: &str) -> Self {
        let mut own = Self::default();
        let mut lines = text.lines().map(str::trim);
        while let Some(l) = lines.next() {
            match l {
                "[added_view]" => {
                    let Some(part) = lines.next().and_then(|i| i.parse().ok()) else {
                        continue;
                    };
                    if let Some([x, y, z, dist, fov, yaw, pitch]) = numbers(&mut lines) {
                        let camera = Camera {
                            pos: [x, y, z],
                            dist,
                            fov: fov.clamp(8.0, 120.0),
                            yaw,
                            pitch,
                            ..Default::default()
                        };
                        own.add(part, camera);
                    }
                }
                "[moved_view]" => {
                    let kind = lines.next();
                    let Some(i) = lines.next().and_then(|i| i.parse().ok()) else {
                        continue;
                    };
                    let id = match kind {
                        Some("driver") => ViewId::Driver(i),
                        Some("passenger") => ViewId::Passenger(i),
                        Some("added") => ViewId::Added(i),
                        _ => continue,
                    };
                    if let Some([x, y, z, yaw, pitch, fov]) = numbers(&mut lines) {
                        let fov = (fov >= 8.0).then_some(fov.min(120.0));
                        let pos = [x, y, z];
                        own.set(
                            id,
                            Shift {
                                pos,
                                yaw,
                                pitch,
                                fov,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        own
    }
}

/// The next `N` lines as numbers; None when one is missing or none.
fn numbers<'a, const N: usize>(lines: &mut impl Iterator<Item = &'a str>) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for x in &mut out {
        *x = lines
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(x: f32) -> Camera {
        Camera {
            pos: [x, 2.0, 1.5],
            fov: 50.0,
            yaw: 10.0,
            ..Default::default()
        }
    }

    #[test]
    fn own_views_are_kept_beside_the_buses_entries() {
        let mut own = OwnViews::default();
        own.add(1, camera(0.5));
        own.set(
            ViewId::Passenger(2),
            Shift {
                pos: [0.1, 0.0, -0.2],
                yaw: -30.0,
                pitch: 4.5,
                fov: Some(70.0),
            },
        );
        let seat = "[add_camera_driver]\n-0.6\n5.1\n1.9\n0\n62\n4.5\n-5\n";
        let text = format!("{seat}{}", own.to_text());
        assert_eq!(OwnViews::from_text(&text), own);
        assert_eq!(OwnViews::from_text(seat), OwnViews::default());
        // cut short, or no numbers: passed over
        assert_eq!(
            OwnViews::from_text("[added_view]\n0\n1\n2\n[moved_view]\ndriver\nx\n"),
            OwnViews::default()
        );
    }

    #[test]
    fn a_view_moves_from_its_camera_and_back() {
        let (mut own, id) = (OwnViews::default(), ViewId::Driver(1));
        assert_eq!(own.view(id, &camera(1.0)), camera(1.0));
        let up = Shift {
            pos: [0.0, 0.0, 0.5],
            yaw: 5.0,
            ..Default::default()
        };
        own.set(id, up);
        let seen = own.view(id, &camera(1.0));
        assert_eq!(
            (seen.pos, seen.yaw, seen.fov),
            ([1.0, 2.0, 2.0], 15.0, 50.0)
        );
        assert_eq!(own.fov(id), None, "the field of view setting still counts");
        own.set(id, Shift::default());
        assert_eq!(own, OwnViews::default());
    }

    #[test]
    fn a_view_taken_away_leaves_the_others_theirs() {
        let mut own = OwnViews::default();
        for x in [1.0, 2.0, 3.0] {
            own.add(0, camera(x));
        }
        let turned = Shift {
            yaw: 20.0,
            ..Default::default()
        };
        own.set(ViewId::Added(0), turned);
        own.set(ViewId::Added(2), turned);
        own.remove(0);
        assert_eq!(own.added_count(), 2);
        assert_eq!(own.added(0).unwrap().1.yaw, 10.0);
        let (_, last) = own.added(1).unwrap();
        assert_eq!((last.pos[0], last.yaw), (3.0, 30.0));
        assert_eq!(own.fov(ViewId::Added(1)), Some(50.0));
    }
}
