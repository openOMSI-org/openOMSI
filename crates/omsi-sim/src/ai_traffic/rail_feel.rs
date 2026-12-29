//! What the AI's trams and trains tell their scripts of the track, as the player's does
//! (`vehicle/track_feel.rs`): how their bogies stand in a curve and what their contact shoes
//! touch, each coupled car its own.

use super::*;
use crate::vehicle::BogieGround;

/// Tell the rail vehicle `vehicle`, on the track where `state` and `body` have it, what its
/// bogies and its coupled cars' stand on. Nothing for a road vehicle.
pub(super) fn feel(net: &Network, state: &AiState, body: &AiBody, vehicle: &mut VehicleInstance) {
    if body.kind != MotionKind::Rail {
        return;
    }
    let (front, rear) = (body.front_long, body.rear_long);
    // (an AI vehicle drives the way its lane runs)
    let place = |d: f32| state.rail_at(net, d).map(|(lane, s)| (&net.lanes[lane], s));
    let turned = |d: f32| {
        place(d).map_or(0.0, |(lane, s)| {
            let track = lane.at(s).1 as f64;
            ((track - body.heading + 540.0).rem_euclid(360.0) - 180.0) as f32
        })
    };
    vehicle.bogie_turn = Some([turned(front), turned(rear)]);
    vehicle.feel_train_track(
        ((front + rear) * 0.5) as f64,
        ((front - rear) * 0.5) as f64,
        |rel, turned| match place(rel as f32) {
            Some((lane, s)) => BogieGround::new(lane.curvature_at(s), &lane.third_rails, !turned),
            None => BogieGround::new(0.0, &[], !turned),
        },
    );
}
