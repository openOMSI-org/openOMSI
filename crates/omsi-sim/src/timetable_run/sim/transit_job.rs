//! The tracks of a map's `transport` folder, found on a worker: the routes run over the whole
//! map, not only over its loaded tiles, and reading that network takes a while. The game and
//! the dedicated server both start it with a way to read the network, and install what it found.

use super::transit::{Routed, route_all, route_blocks};
use super::*;
use crate::ai_traffic::blocks::BlockDef;
use crate::traffic::{LINK_TOLERANCE, Lane, Network};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The whole map: its lanes, and where its objects stand.
pub type WholeMap = (Vec<Lane>, hashbrown::HashMap<i64, glam::DVec3>);

/// What the worker found: the trips' tracks and the blocks' lanes.
struct Solved {
    trips: Vec<(String, Result<Routed, String>)>,
    blocks: Vec<(String, Result<BlockDef, String>)>,
}

/// The worker looking for the tracks.
pub struct TransitJob(Receiver<Solved>);

impl TransitJob {
    /// Look for the tracks and signal blocks of `transit` on the map `read` gives; None when it
    /// has none.
    pub fn start(
        sim: &ScheduleSim,
        transit: Arc<omsi_transit::TransitData>,
        read: impl FnOnce() -> WholeMap + Send + 'static,
    ) -> Option<TransitJob> {
        let blocks = &transit.signals.blocks;
        let has_blocks = blocks.iter().any(|b| b.from.is_some() && b.to.is_some());
        if !(sim.transit_pending() || has_blocks) {
            return None;
        }
        let wanted = sim.transit_wanted();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("transport routes".into())
            .spawn(move || {
                let (lanes, places) = read();
                let mut net = Network {
                    lanes,
                    ..Default::default()
                };
                net.link(LINK_TOLERANCE);
                let _ = tx.send(Solved {
                    trips: route_all(&net, &places, &wanted),
                    blocks: route_blocks(&net, &transit.signals),
                });
            })
            .ok()?;
        Some(TransitJob(rx))
    }

    /// Install what the worker found, once it has finished: the trips' tracks go into the
    /// timetable, the blocks are returned for the traffic (`TrafficSim::set_blocks`). None: it
    /// is still looking.
    pub fn poll(&self, sim: &mut ScheduleSim) -> Option<Vec<BlockDef>> {
        let done = match self.0.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Solved {
                // (the worker died: give the trips up rather than hold their departures for ever)
                trips: sim
                    .transit_wanted()
                    .into_iter()
                    .map(|t| (t.trip, Err("the router stopped".to_string())))
                    .collect(),
                blocks: Vec::new(),
            },
        };
        sim.install_transit(done.trips);
        let mut defs = Vec::new();
        for (id, found) in done.blocks {
            match found {
                Ok(d) => defs.push(d),
                Err(why) => log::warn!("signal block {id}: {why}"),
            }
        }
        if !defs.is_empty() {
            log::info!("signal blocks: {} found on the track", defs.len());
        }
        Some(defs)
    }
}
