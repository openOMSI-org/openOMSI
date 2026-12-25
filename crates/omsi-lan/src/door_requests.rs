//! A walking player's request for a door of a bus another machine simulates: the owner of the
//! bus takes it, a player's game for its bus, the host (a game or a server) for the AI's.

use glam::DVec3;
use omsi_net::LanSession;
use omsi_net::traffic_table::{TrafficId, TrafficTable};
use omsi_sim::people::{BusId, DoorRequest, PeopleSim};

/// How near the door the player has to be (m).
pub const REACH: f64 = 3.2;
/// How long a request holds without being asked again (s).
pub const LEASE: f32 = 1.0;

/// CMD already authenticates and routes the source. Only the vehicle's simulation
/// owner applies a request, after checking the sender's latest walker position.
/// `traffic`: the host's table, whose ids the players know the AI's buses by.
pub fn receive(
    lan: &LanSession,
    h: &mut PeopleSim,
    traffic: Option<&TrafficTable>,
    from: u32,
    text: &str,
) {
    let Some(walker) = lan
        .peers()
        .find(|p| p.pose.id == from)
        .and_then(|p| p.pose.walker)
    else {
        return;
    };
    let Some(mut request) = parse(text, lan.role == omsi_net::Role::Host) else {
        return;
    };
    if let BusId::Ai(told) = request.bus {
        let row = u32::try_from(told)
            .ok()
            .and_then(TrafficId::from_raw)
            .and_then(|id| traffic?.get(id));
        let Some(row) = row else { return };
        request.bus = BusId::Ai(crate::coupled::car_of(row.key));
    }
    let mut at = DVec3::new(walker.x, walker.y, walker.z);
    let inside = if request.exit {
        match request.bus {
            BusId::Player => {
                let Some(aboard) = walker.aboard.filter(|a| a.owner == lan.my_id) else {
                    return;
                };
                let Some(bus) = h.last_buses.iter().find(|b| b.id == BusId::Player) else {
                    return;
                };
                at = bus.world(glam::Vec3::from_array(aboard.local));
            }
            // AI riders' walker poses are world positions; AI buses are host-owned.
            BusId::Ai(_) if walker.aboard.is_none() => {}
            _ => return,
        }
        Some(request.bus)
    } else {
        if walker.aboard.is_some() {
            return;
        }
        None
    };
    // Allow one metre for the delay between the remote avatar and bus snapshots.
    if h.door_request_near(request, at, inside, REACH + 1.0) && !h.requested_door_open(request) {
        h.set_manual_door_request(from, request, LEASE);
    }
}

fn parse(text: &str, host: bool) -> Option<DoorRequest> {
    let mut words = text.split_whitespace();
    let kind = words.next()?;
    let id = words.next()?.parse::<u64>().ok()?;
    let bus = match (kind, id) {
        ("player", 0) => BusId::Player,
        ("ai", id) if host && id > 0 && id <= omsi_net::world::MAX_ID as u64 => BusId::Ai(id),
        _ => return None,
    };
    let exit = match words.next()? {
        "entry" => false,
        "exit" => true,
        _ => return None,
    };
    let index = words.next()?.parse::<usize>().ok()?;
    if index > u16::MAX as usize || words.next().is_some() {
        return None;
    }
    Some(DoorRequest { bus, exit, index })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_only_target_an_owners_player_bus_or_the_hosts_ai() {
        assert_eq!(
            parse("player 0 entry 2", false),
            Some(DoorRequest {
                bus: BusId::Player,
                exit: false,
                index: 2
            })
        );
        assert_eq!(
            parse("ai 7 exit 1", true),
            Some(DoorRequest {
                bus: BusId::Ai(7),
                exit: true,
                index: 1
            })
        );
        assert!(parse("ai 7 exit 1", false).is_none());
        for invalid in [
            "player 3 exit 1",
            "ai 0 entry 0",
            "ai 1099511627776 entry 0",
            "player 0 entry 65536",
            "player 0 entry 0 extra",
            "player 0 open 0",
        ] {
            assert!(parse(invalid, true).is_none());
        }
    }
}
