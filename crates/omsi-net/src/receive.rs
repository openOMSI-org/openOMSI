//! Taking in the session's datagrams: the socket's loop, a host's wait between two steps, and
//! what each datagram is.

use super::*;

impl LanSession {
    pub(super) fn receive(&mut self, gone: &mut Vec<u32>) {
        let started = Instant::now();
        let mut packets = 0usize;
        loop {
            if self.receive_budget_yield(packets, started) {
                break;
            }
            let (n, from) = match self.socket.recv_from(&mut self.buf) {
                Ok(x) => x,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // an ICMP "port unreachable" from a host that is not running shows up here
                Err(e)
                    if e.kind() == std::io::ErrorKind::ConnectionReset
                        || e.kind() == std::io::ErrorKind::ConnectionRefused =>
                {
                    self.refused += 1;
                    continue;
                }
                Err(_) => break,
            };
            packets += 1;
            self.received += n as u64;
            // the bridge's own datagrams (a STUN answer, a punch): not the game's
            if bridge::is_bridge_packet(&self.buf[..n]) {
                let data = self.buf[..n].to_vec();
                if let Some(b) = self.bridge.as_mut() {
                    b.receive(&data);
                }
                continue;
            }
            // a client listens to its host only: a welcome, a rejection, a goodbye or a state
            // from anybody else is not the session's (discovery has its own socket)
            if self.role == Role::Client {
                // while the host's addresses are being tried, an answer may come from any of
                // them - or from another address of that computer, on the host's port (a
                // machine on several networks may answer from the one its route prefers)
                let trying = !self.connected
                    && (self.candidates.contains(&from)
                        || self.candidates.iter().any(|c| c.port() == from.port()));
                if Some(from) != self.host && !trying {
                    continue;
                }
            }
            let Some(data) = self.opened(n, from) else {
                continue;
            };
            if self.role == Role::Client && Some(from) == self.host {
                self.host_seen = Instant::now();
            }
            if self.role == Role::Client && data[0] == bundle::MAGIC {
                self.stats.get_mut().count_received(&data, n);
                for datagram in bundle::datagrams(&data) {
                    self.dispatch(datagram.to_vec(), from, datagram.len(), gone);
                }
            } else {
                self.dispatch(data, from, n, gone);
            }
        }
        self.flush_relays();
    }

    /// One datagram of the session, decrypted (`n`: its bytes as it came).
    fn dispatch(&mut self, mut data: Vec<u8>, from: SocketAddr, n: usize, gone: &mut Vec<u32>) {
        if data[0] == 0xEA {
            let expected = match self.role {
                Role::Client => self.rebind_secret,
                Role::Host => self
                    .peers
                    .values()
                    .find(|p| p.addr == Some(from))
                    .map(|p| p.secret),
            };
            if expected.is_none() || data.get(1..17) != expected.as_ref().map(|s| s.as_slice()) {
                return;
            }
            data.drain(..17);
            if !session_sync::session_bound(&data) {
                return;
            }
        } else if session_sync::session_bound(&data) {
            return;
        }
        self.stats.get_mut().count_received(&data, n);
        if data[0] == 0xEB {
            self.on_string_ack(&data, from);
            return;
        }
        // One gate for the game and the dedicated server alike: legacy 124-byte packets
        // (the old magic) and truncated ones never reach the AI-context decoder.
        if data.first() == Some(&ai_context::LEGACY_MAGIC) {
            return;
        }
        if ai_context::is_ours(&data) {
            if self.role == Role::Client && self.connected && self.ai_context_in.len() < 1024 {
                self.ai_context_in.push(data);
            }
            return;
        }
        if self.on_table_or_voice(&data, from) {
            return;
        }
        if data[0] == world::WORLD_MAGIC {
            self.on_world_datagram(&data, from, n);
            return;
        }
        if data[0] == wire::STATE_MAGIC {
            self.on_state(&data, from);
            return;
        }
        if data[0] == sounds::MAGIC {
            self.on_sound(&data, from);
            return;
        }
        if self.on_image_packet(&data, from) {
            return;
        }
        if data[0] == var_schema::MAGIC {
            let mut packet = data.to_vec();
            packet[0] = vars::VARS_MAGIC;
            self.on_variable_packet(&packet, from, session_sync::Channel::Schema);
            return;
        }
        if data[0] == vars::CAR_VARS_MAGIC {
            let mut packet = data.to_vec();
            packet[0] = vars::VARS_MAGIC;
            self.on_variable_packet(&packet, from, session_sync::Channel::Cars);
            return;
        }
        if data[0] == vars::VARS_MAGIC {
            self.on_vars(&data, from);
            return;
        }
        let Ok(text) = std::str::from_utf8(&data) else {
            return;
        };
        let parts: Vec<&str> = text.split('|').collect();
        match (parts[0], self.role) {
            ("DISCOVER", Role::Host)
                if addrs::is_local_peer(from) && self.secure.get_mut().may_be_found(from) =>
            {
                let msg = format!(
                    "HERE|{PROTOCOL}|{}|{}|{}|{}",
                    self.my_name,
                    session_hex(self.session),
                    clean_text(&self.world.map, 260),
                    self.peers.len() + 1
                );
                self.send(msg.as_bytes(), from);
            }
            ("HELLO", Role::Host) => {
                self.free_reused_socket(&parts, from, gone);
                self.on_hello(&parts, from)
            }
            // Ignore unexpected addresses: they must not impersonate a host or
            // end an in-progress join by injecting a fabricated welcome.
            ("WELCOME", Role::Client) if self.accepts_host_source(from) => {
                self.on_welcome(&parts, from)
            }
            ("CHALLENGE", Role::Client)
                if self.host == Some(from)
                    || (self.host.is_none() && self.candidates.contains(&from)) =>
            {
                self.on_challenge(&parts)
            }
            ("REALM", Role::Client)
                if self.host == Some(from)
                    || (self.host.is_none() && self.candidates.contains(&from)) =>
            {
                self.on_realm(&parts)
            }
            // Temporary server-side capacity limits are not permanent rejections.
            ("WAIT", Role::Client)
                if !self.connected
                    && field(&parts, 1).parse::<u32>().ok() == Some(PROTOCOL)
                    && self.accepts_host_source(from) =>
            {
                self.on_waiting_slot(from, field(&parts, 3) == "starting");
            }
            ("REJECT", Role::Client) if self.accepts_host_source(from) => {
                let reason = clean_text(field(&parts, 2), 300);
                // Different candidate IPs may belong to different computers. Keep
                // trying those, but a refusal from the one machine whose ports we
                // are scanning is final, just like an explicit-port refusal.
                if self.host.is_none()
                    && self
                        .candidates
                        .iter()
                        .any(|candidate| candidate.ip() != from.ip())
                {
                    if self.other_reject.is_none() {
                        log::info!(
                            "LAN: {from} turned us away ({reason}); still trying the host's other addresses"
                        );
                    }
                    self.other_reject = Some(format!("{from}: {reason}"));
                    return;
                }
                if self.rejected.is_none() {
                    log::warn!("LAN: the host turned us away: {reason}");
                    self.events.push(LanEvent::Notice(format!(
                        "the host turned us away: {reason}"
                    )));
                }
                // (the game ends on a door closed before it ever played there, or on a ban;
                // a reconnect refused for now - the session full, say - leaves it playing
                // on to `/reconnect` later)
                if self.welcomes == 0 || reason.contains("sent you away") {
                    self.turned_away = Some(reason.clone());
                }
                self.rejected = Some(reason);
                self.connected = false;
            }
            ("INFO", _) => self.on_info(&parts, from),
            ("PLACE", Role::Host) => self.on_place(&parts, from),
            ("NEAR", Role::Client) => {
                if field(&parts, 1).parse::<u32>().ok() == Some(self.my_id) && self.place.is_some()
                {
                    self.near = Some(
                        field(&parts, 2)
                            .split(';')
                            .filter_map(Footprint::decode)
                            .take(MAX_FOOTPRINTS)
                            .collect(),
                    );
                }
            }
            ("CLOCK", Role::Client) => {
                let world = WorldInfo::from_fields(&parts, 1);
                // (after the world's fields: how fast the host's clock runs)
                let speed = field(&parts, 6)
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1000.0)
                    .unwrap_or(1.0);
                self.clock_speed = speed;
                let from = field(&parts, 8).parse::<f32>().ok();
                self.hands_over_from = from.filter(|v| (0.0..=100.0).contains(v)).unwrap_or(0.0);
                let weather_secs = field(&parts, 7)
                    .parse::<f32>()
                    .ok()
                    .filter(|v| (0.0..=3600.0).contains(v))
                    .unwrap_or(WEATHER_CHANGE_SECS);
                if !world.date.is_empty() {
                    self.host_clock = Some(HostClock {
                        world,
                        at: Instant::now(),
                        speed,
                        weather_secs,
                    });
                }
            }
            ("CHAT", Role::Host) => self.on_chat(&parts, from),
            ("CMD", _) => self.on_command(&parts, from),
            ("KICK", Role::Client) => {
                let reason = clean_text(field(&parts, 1), 200);
                log::warn!("LAN: the host sent us away: {reason}");
                self.events.push(LanEvent::Notice(format!(
                    "the host sent you away: {reason}"
                )));
                self.rejected = Some(format!("the host sent you away: {reason}"));
                self.turned_away = Some(reason);
                self.connected = false;
            }
            ("WANT", Role::Host) | ("CLAIM", Role::Host) => {
                let Some(id) = field(&parts, 1).parse::<u32>().ok() else {
                    return;
                };
                if self
                    .checked_peer(id, from, MESSAGE_RATE, PeerTraffic::Message)
                    .is_none()
                {
                    return;
                }
                if parts[0] == "WANT" {
                    let list = world::EntityRef::parse_list(field(&parts, 2));
                    if !list.is_empty() && self.wants.len() < 64 {
                        self.wants.push((id, list));
                    }
                } else {
                    let list: Vec<u32> = field(&parts, 2)
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .take(64)
                        .collect();
                    if !list.is_empty() && self.claims.len() < 64 {
                        self.claims
                            .push((id, list, field(&parts, 3) == PAX_ESCROW_V1));
                    }
                }
            }
            ("DESC", Role::Host) => {
                let Some(id) = self
                    .peers
                    .iter()
                    .find(|(_, p)| p.addr == Some(from))
                    .map(|(id, _)| *id)
                else {
                    return;
                };
                if self
                    .checked_peer(id, from, MESSAGE_RATE, PeerTraffic::Message)
                    .is_none()
                {
                    return;
                }
                if let Some(d @ world::Desc::Person { .. }) = world::Desc::decode(&parts) {
                    if self.descs_up.len() < 256 {
                        self.descs_up.push((id, d));
                    }
                }
            }
            ("DESC", Role::Client) => {
                if let Some(d) = world::Desc::decode(&parts) {
                    self.world_received += n as u64;
                    if self.descs.len() < 1024 {
                        self.descs.push(d);
                    }
                }
            }
            ("GRANT", Role::Client) | ("DENY", Role::Client) => self.on_grant(&parts),
            ("PAXRETURN", Role::Host) | ("PAXBOARD", Role::Host) => {
                self.on_pax_message(&parts, from)
            }
            ("PAXACK", Role::Client) => self.on_pax_ack(&parts, from),
            ("SAY", Role::Client) => {
                let (Some(id), mut name, text) = (
                    field(&parts, 1).parse::<u32>().ok(),
                    clean_text(field(&parts, 2), MAX_NAME),
                    clean_text(field(&parts, 3), MAX_CHAT),
                ) else {
                    return;
                };
                if id != 1 {
                    name = admission::player_name(&name);
                    if name.is_empty() {
                        name = format!("player {id}");
                    }
                }
                if !text.is_empty() {
                    log::info!("LAN chat <{name}> {text}");
                    self.events.push(LanEvent::Chat {
                        id,
                        name,
                        text,
                        mine: false,
                    });
                }
            }
            ("PING", Role::Client) => self.on_pings(field(&parts, 1), field(&parts, 2)),
            ("NOTE", Role::Client) => {
                let text = clean_text(field(&parts, 1), 200);
                if !text.is_empty() {
                    log::info!("LAN: {text}");
                    self.events.push(LanEvent::Notice(text));
                }
            }
            ("BYE", _) => self.on_bye(&parts, from, text, gone),
            ("HELLO", Role::Client) | ("DISCOVER", Role::Client) => {}
            // an older game that got past the hello somehow (or sends its poses blindly)
            ("POSE", Role::Host) if !self.peers.values().any(|p| p.addr == Some(from)) => {
                self.reject(from, &format!("the host runs LAN protocol {PROTOCOL}, your game an older one - both players need the same version of the game"));
            }
            _ => {}
        }
    }

    /// Waits `time` as a sleep would. A host goes on passing on what its players send (on
    /// Unix): asleep until its next step, it kept each state for 8 ms on average at 60 steps
    /// a second, and for a whole step at worst.
    pub fn sleep(&mut self, time: Duration) {
        let until = Instant::now() + time;
        while self.role == Role::Host && readable(&self.socket, until) {
            // (what the others send within this moment leaves in the same bundles)
            std::thread::sleep(GATHER.min(until.saturating_duration_since(Instant::now())));
            self.pass_on();
        }
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    }

    /// A host passes on what its players have sent by now, without waiting: between the
    /// parts of a step that outlasts their states' beat.
    pub fn pass_on(&mut self) {
        if self.role == Role::Host {
            let mut gone = std::mem::take(&mut self.gone_asleep);
            self.receive(&mut gone);
            self.gone_asleep = gone;
        }
    }
}

/// How long a host that waits for its step (`LanSession::sleep`) keeps the first datagram to
/// come: at 1 ms, 64 players' states left in half-empty bundles and the slowest came later.
const GATHER: Duration = Duration::from_millis(5);

/// Waits for a datagram on `socket`: false when none came until a millisecond before `until`
/// (the rest is slept), and anywhere but on Unix, whose `poll` wakes on time.
#[cfg(unix)]
fn readable(socket: &UdpSocket, until: Instant) -> bool {
    use std::os::fd::AsRawFd;
    let ms = until.saturating_duration_since(Instant::now()).as_millis() as i32;
    let mut fd = libc::pollfd {
        fd: socket.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `fd` is one valid `pollfd` for the length of the call.
    ms > 0 && unsafe { libc::poll(&mut fd, 1, ms) } > 0 && fd.revents & libc::POLLIN != 0
}

#[cfg(not(unix))]
fn readable(_: &UdpSocket, _: Instant) -> bool {
    false
}
