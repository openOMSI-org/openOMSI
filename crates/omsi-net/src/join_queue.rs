//! Bounded, fair multiplayer join admission.
//! Separate from the packet parser to respect the project's file/function budgets.

use super::*;

/// A loading player heard from less than this long ago holds a loading slot; one silent
/// longer (its game closed or stuck) no longer keeps the others waiting - it is still timed
/// out after `LOAD_TIMEOUT`.
pub const LOADING_ALIVE: Duration = Duration::from_secs(15);

/// The loading slots one address may hold; the rest stay open to the others. Its next players
/// wait, as behind a full batch.
pub(super) const MAX_JOINING_PER_SOURCE: usize = MAX_JOINING - 2;
/// A player who still has no vehicle after this long stays, but holds no loading slot.
pub(super) const LOADING_MOST: Duration = Duration::from_secs(300);
/// The players one address may bring in a minute; the next ones wait. A group that joins
/// together loads a few at a time and brings fewer.
pub(super) const JOINS_A_MINUTE: u32 = 60;
pub(super) const RETIRED_NONCES: usize = 256;

impl LanSession {
    /// Only the address currently being contacted (or an advertised rendezvous
    /// candidate before an address wins) may answer a joining player.
    pub(super) fn accepts_host_source(&self, from: SocketAddr) -> bool {
        self.host == Some(from) || (self.host.is_none() && self.candidates.contains(&from))
    }

    pub(super) fn on_waiting_slot(&mut self, from: SocketAddr, starting: bool) {
        if !self.waiting_for_slot {
            if starting {
                log::info!("LAN: {from} is still loading its world; retrying automatically");
                self.events.push(LanEvent::Notice(
                    "the server is still loading its world; waiting for it".into(),
                ));
            } else {
                log::info!("LAN: {from} is admitting other players; retrying automatically");
                self.events.push(LanEvent::Notice(
                    "the host is admitting other players; waiting for a loading slot".into(),
                ));
            }
        }
        self.waiting_for_slot = true;
    }

    /// A dedicated server loading its world (`true`): new players are told to wait - one let
    /// in then met an empty world and was told of none of its vehicles - and come in once it
    /// is ready (`false`). Players already here stay.
    pub fn set_starting(&mut self, on: bool) {
        if self.starting && !on {
            log::info!("LAN: the world is ready: letting players in");
        }
        self.starting = on;
    }

    /// This machine's address as the internet sees it (STUN, or the router's forwarding),
    /// once the bridge has found it out.
    pub fn public_addr(&self) -> Option<SocketAddr> {
        self.bridge.as_ref().and_then(|b| b.public())
    }

    /// The players loading now that hold a loading slot: those heard from lately.
    fn loading(&self) -> impl Iterator<Item = &Peer> {
        let now = Instant::now();
        self.peers.values().filter(move |p| {
            !p.has_pose
                && now.duration_since(p.last_seen) < LOADING_ALIVE
                && now.duration_since(p.joined) < LOADING_MOST
        })
    }

    pub(super) fn loading_now(&self) -> usize {
        self.loading().count()
    }

    /// Whether the address of `from` has a loading slot left (always where it is not known).
    fn has_slot_left(&self, from: SocketAddr) -> bool {
        source_ip(from).is_none_or(|ip| {
            self.loading().filter(|p| p.source == Some(ip)).count() < MAX_JOINING_PER_SOURCE
        })
    }

    /// Counts one more player let in from the address of `from` (from that socket where the
    /// address is not known), unless it had its minute's share.
    pub(super) fn may_join(&mut self, from: SocketAddr) -> bool {
        let (since, each) = &mut self.joins;
        if since.elapsed() >= Duration::from_secs(60) {
            *since = Instant::now();
            each.clear();
        }
        let source = source_ip(from).map_or(from, |ip| SocketAddr::new(ip, 0));
        let joins = each.entry(source).or_default();
        *joins += 1;
        *joins <= JOINS_A_MINUTE
    }

    /// The system gives a gateway's socket to another connection soon after one has ended: a
    /// hello with another nonce from there is another player's, and the one before is gone.
    pub(super) fn free_reused_socket(
        &mut self,
        parts: &[&str],
        from: SocketAddr,
        gone: &mut Vec<u32>,
    ) {
        let nonce = u64::from_str_radix(field(parts, 10), 16).ok();
        let before = self
            .peers
            .iter()
            .find(|(_, p)| p.addr == Some(from) && p.nonce != nonce);
        let Some(id) = before.map(|(id, _)| *id) else {
            return;
        };
        if ws::gateway_client(from).is_some()
            && let Some(p) = self.peers.remove(&id)
        {
            log::info!("LAN: player {id}'s connection ended; another player has its socket");
            self.lost(id, p, gone);
        }
    }

    /// New keys from a gateway's socket may be another player's, who was given it: nothing more
    /// is taken for the player there before their hello, which is asked for.
    pub(super) fn on_new_keys(&mut self, from: SocketAddr) {
        if self.role != Role::Host || ws::gateway_client(from).is_none() {
            return;
        }
        let Some(p) = self.peers.values_mut().find(|p| p.addr == Some(from)) else {
            return;
        };
        p.unproven = true;
        if let Some(n) = p.nonce {
            let challenge = self.rebind.challenge(n, from);
            self.send(format!("CHALLENGE|{challenge:016x}").as_bytes(), from);
        }
    }

    /// Tells everybody that `p`, no longer among the players, lost the connection; coming back
    /// soon they have their number again.
    pub(super) fn lost(&mut self, id: u32, p: Peer, gone: &mut Vec<u32>) {
        self.forget_variables(id);
        gone.push(id);
        self.gone_lately
            .push((p.nonce, p.pose.name.clone(), id, Instant::now()));
        if self.role == Role::Host {
            self.broadcast(format!("BYE|{id}").as_bytes(), None);
            self.notice(format!("{} lost the connection", p.label()), None);
        }
    }

    /// Returns true if the incoming HELLO must retry later.
    /// Stale entries expire after six seconds; new entries have a bounded FIFO.
    pub(super) fn defer_new_join(&mut self, from: SocketAddr, supports_wait: bool) -> bool {
        let now = Instant::now();
        if self.starting {
            if supports_wait {
                self.send(format!("WAIT|{PROTOCOL}|2|starting").as_bytes(), from);
            } else {
                self.reject(
                    from,
                    "the server is still loading its world - try again in a minute",
                );
            }
            return true;
        }
        self.waiting_joins
            .retain(|(_, seen)| now.duration_since(*seen) < Duration::from_secs(6));
        let queued = self
            .waiting_joins
            .iter()
            .position(|(addr, _)| *addr == from);
        if let Some(i) = queued {
            self.waiting_joins[i].1 = now;
        } else if self.loading_now() >= MAX_JOINING
            || !self.waiting_joins.is_empty()
            || !self.has_slot_left(from)
        {
            if !supports_wait {
                self.reject(
                    from,
                    "the host is admitting other players - try again in a minute",
                );
                return true;
            }
            let source = |a: SocketAddr| ws::source_key(ws::source_of(a));
            let own = source(from);
            if self
                .waiting_joins
                .iter()
                .filter(|(a, _)| source(*a) == own)
                .count()
                >= 32
            {
                self.reject(
                    from,
                    "too many players from this address are waiting - retry later",
                );
                return true;
            }
            if self.waiting_joins.len() >= MAX_PEERS {
                self.reject(
                    from,
                    "the host has too many players waiting to join - retry later",
                );
                return true;
            }
            self.waiting_joins.push_back((from, now));
        }
        let waiting = &self.waiting_joins;
        let place = waiting.iter().position(|(addr, _)| *addr == from);
        let next = waiting
            .iter()
            .position(|(addr, _)| self.has_slot_left(*addr));
        if self.loading_now() >= MAX_JOINING || place != next {
            self.send(format!("WAIT|{PROTOCOL}|2").as_bytes(), from);
            return true;
        }
        if let Some(i) = place {
            self.waiting_joins.remove(i);
        }
        false
    }
}
