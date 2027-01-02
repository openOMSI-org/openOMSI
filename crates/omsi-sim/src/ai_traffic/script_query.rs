use super::TrafficSim;
use crate::collision::Obb;
use crate::traffic::LaneKind;
use glam::{DVec2, DVec3};

impl TrafficSim {
    pub fn path_info(&self, pos: DVec3, heading_deg: f64) -> Option<(f32, f32)> {
        let (idx, s, _) = self
            .net
            .lane_along(pos, heading_deg, LaneKind::Street, 10.0, 80.0)?;
        let lane = self.net.lanes.get(idx)?;
        let (lane_pos, lane_heading) = lane.at(s);
        let h = (lane_heading as f64).to_radians();
        let right = DVec2::new(h.cos(), -h.sin());
        let offset = (pos.truncate() - lane_pos.truncate()).dot(right) as f32;
        Some((lane.width, offset))
    }

    pub fn ai_boxes_near(&self, near: DVec3, radius: f64) -> Vec<Obb> {
        self.ai_boxes(near, radius).collect()
    }

    pub fn ai_boxes(&self, near: DVec3, radius: f64) -> impl Iterator<Item = Obb> + '_ {
        let r2 = radius * radius;
        self.cars
            .iter()
            .filter(move |c| (c.vehicle.position - near).length_squared() <= r2)
            .flat_map(|c| {
                let bb = c
                    .vehicle
                    .ty
                    .def
                    .crash_box()
                    .unwrap_or(super::control::CAR_BOX);
                let main = Obb::from_box(bb, c.vehicle.position, c.vehicle.body_heading());
                let trailers = c.vehicle.trailers.iter().filter_map(|t| {
                    t.ty.def
                        .crash_box()
                        .map(|tbb| Obb::from_box(tbb, t.position, t.body_heading()))
                });
                std::iter::once(main).chain(trailers)
            })
    }
}
