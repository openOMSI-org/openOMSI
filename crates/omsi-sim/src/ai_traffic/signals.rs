use super::*;

pub(super) fn update_blinker(car: &mut AiCar, net: &Network, recklessness: f32) {
    car.state.update_blinker(net, recklessness);
    let lane = &net.lanes[car.state.lane];
    let planned_turn = car
        .state
        .planned_next
        .and_then(|next| net.lanes.get(next))
        .is_some_and(|lane| lane.turn != 0);
    if !car.is_bus()
        && lane.kind == LaneKind::Street
        && car.state.blinker < 3
        && turn_signal_due(car.state.change.is_some(), planned_turn, lane.turn != 0)
        && random::event(
            car.seed,
            0x5349_474e_414c_5f4c ^ car.state.lane as u64,
            recklessness * 0.25,
        )
    {
        car.state.blinker = 0;
    }
    if matches!(
        car.bus.as_ref().map(|b| b.phase),
        Some(Phase::Boarding | Phase::Waiting)
    ) {
        car.state.blinker = 0;
    }
}

fn turn_signal_due(lane_change: bool, planned_turn: bool, on_turn_lane: bool) -> bool {
    lane_change || planned_turn || on_turn_lane
}

#[cfg(test)]
mod tests {
    use super::turn_signal_due;

    #[test]
    fn recklessness_can_suppress_signals_through_a_turn_lane() {
        assert!(turn_signal_due(false, true, false), "approaching a turn");
        assert!(
            turn_signal_due(false, false, true),
            "still turning after planned_next is cleared"
        );
        assert!(turn_signal_due(true, false, false), "changing lanes");
        assert!(!turn_signal_due(false, false, false), "ordinary lane");
    }
}
