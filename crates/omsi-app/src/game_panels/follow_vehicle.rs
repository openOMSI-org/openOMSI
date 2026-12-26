//! Following an AI vehicle with the map camera (#5274): the camera goes to it and rides
//! along, as OMSI 2's outside view does for a vehicle clicked on, and still turns and flies.
//! The two questions of a click on a vehicle (`take_control`, `remove_car`) carry the button.

use super::{button, grow_row};
use omsi_plugin::ui::Element;

/// Where the camera starts: behind the vehicle and above it (m), looking down at it (degrees).
const BEHIND: f64 = 16.0;
const ABOVE: f64 = 7.0;
const PITCH: f32 = -16.0;

/// The button's row for vehicle `id`; None where the map camera is not the view (the question
/// also comes for the bus the player rides in).
pub(super) fn row(app: &crate::App, id: u64) -> Option<Element> {
    let label = if app.cam.follow == Some(id) {
        "Stop following"
    } else {
        "Follow it"
    };
    let row = || {
        grow_row(vec![button(
            "follow",
            &omsi_ui::tr(label),
            Some("videocam"),
        )])
    };
    (app.view == "free").then(row)
}

/// The button: the camera goes to the vehicle and rides along, or lets it go.
pub(super) fn toggle(app: &mut crate::App, id: u64) {
    if app.cam.follow.take() == Some(id) {
        return;
    }
    let traffic = app.session.traffic.as_ref();
    let Some((at, heading)) = traffic.and_then(|t| t.drawn_pose(id)) else {
        return;
    };
    if let Some(cam) = app.camera.as_mut() {
        let h = heading.to_radians();
        cam.position = at + glam::DVec3::new(-h.sin() * BEHIND, -h.cos() * BEHIND, ABOVE);
        (cam.yaw, cam.pitch) = (heading as f32, PITCH);
    }
    app.cam.follow = Some(id);
    app.cam.follow_ride = Default::default();
    let told = omsi_ui::tr("The camera goes with this vehicle until you change the view");
    app.service_msg = Some((told.into_owned(), 4.0));
}

impl crate::App {
    /// Where the vehicle followed is drawn this frame, for the camera of the next one; one
    /// that has left the road is followed no more.
    pub(crate) fn note_followed(&mut self) {
        let Some(id) = self.cam.follow else {
            return;
        };
        let traffic = self.session.traffic.as_ref();
        let pose = traffic.and_then(|t| t.drawn_pose(id));
        self.cam.follow_ride.drawn = pose.map(|(at, heading)| (id, at, heading));
        if pose.is_none() {
            self.cam.follow = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_vehicle_that_has_left_is_followed_no_more() {
        let args = <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, Default::default());
        app.view = "free".into();
        assert!(super::row(&app, 42).is_some());
        super::toggle(&mut app, 42);
        assert_eq!(app.cam.follow, None, "no such vehicle");
        app.cam.follow = Some(42);
        app.note_followed();
        assert_eq!(app.cam.follow, None);
        app.view = "foot".into();
        assert!(
            super::row(&app, 42).is_none(),
            "only the map camera follows"
        );
    }
}
