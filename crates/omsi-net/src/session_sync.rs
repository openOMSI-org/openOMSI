//! Script textures, sound events and variable synchronization for a session.
use super::*;

impl LanSession {
    pub(super) fn on_image_packet(&mut self, data: &[u8], from: SocketAddr) -> bool {
        match data.first() {
            Some(&scripttex::MAGIC) => self.on_script_texture(data, from),
            Some(&freetex::MAGIC) => self.on_freetex(data, from),
            _ => return false,
        }
        true
    }

    /// Released surfaces of our own vehicle. The transport retains an acknowledged
    /// baseline per subscriber and sends only pixel changes after initialization.
    pub fn set_script_textures(&mut self, table: u32, images: Vec<Option<scripttex::Image>>) {
        self.script_textures.set_local(table, images);
    }

    pub fn clear_script_textures(&mut self) {
        self.script_textures.clear_local();
    }

    pub fn subscribe_script_textures(&mut self, owner: u32, table: u32) -> u64 {
        self.script_textures.subscribe(owner, table)
    }

    pub fn unsubscribe_script_textures(&mut self, owner: u32) {
        self.script_textures.unsubscribe(owner);
    }

    pub fn take_script_textures(&mut self) -> Vec<scripttex::Incoming> {
        self.script_textures.take_incoming()
    }

    /// A sound of the vehicle at `at`, for the players near it only: each one acknowledges it.
    pub fn publish_sound(&mut self, event: sounds::Event, at: Option<[f64; 3]>) {
        if !self.connected || (event.ai != 0 && self.role != Role::Host) {
            return;
        }
        let peers: Vec<u32> = self
            .peers
            .iter()
            .filter(|(_, p)| {
                interest::apart(at, voice_net::place_of(&p.pose)) <= interest::NEAR_DETAILS
            })
            .map(|(id, _)| *id)
            .collect();
        self.sounds.publish(&peers, event);
    }

    pub fn take_sounds(&mut self) -> Vec<sounds::Incoming> {
        self.sounds
            .take_incoming()
            .into_iter()
            .filter(|s| s.event.ai == 0 || s.owner == 1)
            .collect()
    }

    pub(super) fn route_sound(&mut self, data: &[u8]) {
        let Some(a) = sounds::address(data, PROTOCOL as u8) else {
            return;
        };
        match self.role {
            Role::Host => self.pass(data, a.to),
            Role::Client => {
                if let Some(host) = self.host {
                    self.send(data, host);
                }
            }
        }
    }

    pub(super) fn on_sound(&mut self, data: &[u8], from: SocketAddr) {
        let Some(a) = sounds::address(data, PROTOCOL as u8) else {
            return;
        };
        if a.from == self.my_id || a.from == 0 || a.to == 0 {
            return;
        }
        match self.role {
            Role::Host => {
                // (an acknowledgement is a bare header with a bucket of its own: charged to the
                // sound rate, one dropped made its event be sent again, and again, past it)
                let (rate, traffic) = if sounds::is_ack(data, PROTOCOL as u8) {
                    (SOUND_ACK_RATE, PeerTraffic::SoundAcks)
                } else {
                    (SOUND_RATE, PeerTraffic::Sounds)
                };
                if self.checked_peer(a.from, from, rate, traffic).is_none() {
                    return;
                }
                if a.to != self.my_id {
                    self.route_sound(data);
                    return;
                }
            }
            Role::Client => {
                if a.to != self.my_id || !self.peers.contains_key(&a.from) {
                    return;
                }
            }
        }
        if let Some(reply) = self.sounds.receive(PROTOCOL as u8, self.my_id, data) {
            self.route_sound(&reply);
        }
    }

    pub(super) fn route_script_texture(&self, data: &[u8]) {
        let Some(a) = scripttex::address(data, PROTOCOL as u8) else {
            return;
        };
        match self.role {
            Role::Host => {
                if let Some(to) = self.peers.get(&a.to).and_then(|p| p.addr) {
                    self.send(data, to);
                }
            }
            Role::Client => {
                if let Some(host) = self.host {
                    self.send(data, host);
                }
            }
        }
    }

    pub(super) fn on_script_texture(&mut self, data: &[u8], from: SocketAddr) {
        let Some(a) = scripttex::address(data, PROTOCOL as u8) else {
            return;
        };
        if a.from == self.my_id || a.from == 0 || a.to == 0 {
            return;
        }
        match self.role {
            Role::Host => {
                if self
                    .checked_peer(a.from, from, TEXTURE_RATE, PeerTraffic::Textures)
                    .is_none()
                {
                    return;
                }
                if a.to != self.my_id {
                    self.route_script_texture(data);
                    return;
                }
            }
            Role::Client => {
                if a.to != self.my_id || !self.peers.contains_key(&a.from) {
                    return;
                }
            }
        }
        for reply in self
            .script_textures
            .receive(PROTOCOL as u8, self.my_id, data)
        {
            self.route_script_texture(&reply);
        }
    }

    /// Every script variable of our vehicle (see `vars.rs`): `float_ids[k]` holds
    /// `floats[k]`, the same for the strings, `table` names them (a hash of their names). Called
    /// every frame; it sends what is due.
    #[allow(clippy::too_many_arguments)]
    pub fn send_vars(
        &mut self,
        table: u32,
        float_ids: &[u16],
        floats: &[f32],
        string_ids: &[u16],
        strings: &[String],
        dt: f32,
    ) {
        self.var_sender
            .subscribers(&self.peers.keys().copied().collect::<Vec<_>>());
        let msgs = self.var_sender.tick(
            PROTOCOL as u8,
            self.my_id,
            table,
            float_ids,
            floats,
            string_ids,
            strings,
            dt,
        );
        for m in msgs {
            match self.role {
                Role::Host => self.broadcast(&m, None),
                Role::Client => {
                    if let Some(h) = self.host {
                        self.send(&m, h);
                    }
                }
            }
        }
    }

    /// The own variables of our vehicle's coupled cars, as [`LanSession::send_vars`] sends
    /// the leading vehicle's: `table` names them (the game's hash of the cars' tables, in
    /// the train's order), `floats` and `strings` hold them all in that order.
    pub fn send_car_vars(&mut self, table: u32, floats: &[f32], strings: &[String], dt: f32) {
        self.car_sender
            .subscribers(&self.peers.keys().copied().collect::<Vec<_>>());
        let float_ids: Vec<u16> = (0..floats.len().min(u16::MAX as usize + 1))
            .map(|i| i as u16)
            .collect();
        let string_ids: Vec<u16> = (0..strings.len().min(u16::MAX as usize + 1))
            .map(|i| i as u16)
            .collect();
        let floats = &floats[..float_ids.len()];
        let strings = &strings[..string_ids.len()];
        for mut packet in self.car_sender.tick(
            PROTOCOL as u8,
            self.my_id,
            table,
            &float_ids,
            floats,
            &string_ids,
            strings,
            dt,
        ) {
            packet[0] = vars::CAR_VARS_MAGIC;
            match self.role {
                Role::Host => self.broadcast(&packet, None),
                Role::Client => {
                    if let Some(host) = self.host {
                        self.send(&packet, host);
                    }
                }
            }
        }
    }

    /// The others' coupled cars' own variables that came since the last call, oldest first.
    pub fn take_car_vars(&mut self) -> Vec<vars::VarsIn> {
        std::mem::take(&mut self.cars_in)
    }

    /// Model animation variables, sampled on the same clock as the vehicle pose.
    pub fn send_animation_vars(&mut self, table: u32, values: &[(u16, f32)], dt: f32) {
        let sent_ms = self.stamp_ms();
        for packet in
            self.animation_sender
                .tick(PROTOCOL as u8, self.my_id, table, sent_ms, values, dt)
        {
            match self.role {
                Role::Host => self.broadcast(&packet, None),
                Role::Client => {
                    if let Some(host) = self.host {
                        self.send(&packet, host);
                    }
                }
            }
        }
    }

    /// Repeat the name manifest using independently recovered string fragments.
    pub fn send_var_schema(&mut self, table: u32, schema: &str, dt: f32) {
        self.schema_sender
            .subscribers(&self.peers.keys().copied().collect::<Vec<_>>());
        let texts = [schema.to_owned()];
        for mut packet in self.schema_sender.tick(
            PROTOCOL as u8,
            self.my_id,
            table,
            &[],
            &[],
            &[0],
            &texts,
            dt,
        ) {
            packet[0] = var_schema::MAGIC;
            match self.role {
                Role::Host => self.broadcast(&packet, None),
                Role::Client => {
                    if let Some(host) = self.host {
                        self.send(&packet, host);
                    }
                }
            }
        }
    }

    pub fn take_var_schemas(&mut self) -> Vec<vars::VarsIn> {
        std::mem::take(&mut self.schemas_in)
    }

    /// Host-only AI script context pages, alongside the shared world poses.
    pub fn send_ai_context(&self, to: u32, data: &[u8]) {
        if self.role != Role::Host || data.len() > MAX_DATAGRAM {
            return;
        }
        if let Some(addr) = self.peers.get(&to).and_then(|p| p.addr) {
            self.send(data, addr);
        }
    }

    pub fn take_ai_contexts(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.ai_context_in)
    }

    /// The others' vehicle variables that came since the last call, oldest first.
    pub fn take_vars(&mut self) -> Vec<vars::VarsIn> {
        std::mem::take(&mut self.vars_in)
    }

    pub(super) fn on_vars(&mut self, data: &[u8], from: SocketAddr) {
        self.on_variable_packet(data, from, Channel::Vars);
    }

    pub(super) fn on_variable_packet(&mut self, data: &[u8], from: SocketAddr, channel: Channel) {
        let schema = channel == Channel::Schema;
        let Some(v) = vars::decode(data, PROTOCOL as u8) else {
            return;
        };
        if v.id == self.my_id || v.id == 0 {
            return;
        }
        match self.role {
            // (as a state: only a player we welcomed, from its address, within its rate)
            Role::Host => {
                let (rate, traffic) = if channel == Channel::Cars {
                    (CAR_VAR_RATE, PeerTraffic::CarVariables)
                } else if !schema && v.sent_ms != 0 {
                    (ANIMATION_RATE, PeerTraffic::Animations)
                } else {
                    (VAR_RATE, PeerTraffic::Variables)
                };
                let Some(owner) = self.checked_peer(v.id, from, rate, traffic).map(|p| p.conn)
                else {
                    return;
                };
                let mut packet = data.to_vec();
                packet[0] = channel.magic();
                match vars::fragment(data) {
                    Some((index, version, offset)) => {
                        let string = interest::LongString {
                            owner,
                            channel: channel as u8,
                            index,
                            table: v.table,
                            version,
                        };
                        // (who holds it is not sent it again; each time its owner begins anew
                        // the host says so in their place, or the owner never went on to its
                        // next string)
                        let holders: Vec<u32> = self
                            .peers
                            .iter()
                            .filter(|(id, p)| **id != v.id && p.holds(string))
                            .map(|(id, _)| *id)
                            .collect();
                        for holder in holders.into_iter().filter(|_| offset == 0) {
                            let ack = string_ack(holder, v.id, v.table, index, version, channel);
                            self.pass(&ack, v.id);
                        }
                        self.relay(&packet, v.id, |peer, _| !peer.holds(string));
                    }
                    None if schema => self.relay(&packet, v.id, |_, _| true),
                    None => self.relay(&packet, v.id, |_, apart| apart <= interest::NEAR_DETAILS),
                }
            }
            Role::Client => {
                if !self.peers.contains_key(&v.id) {
                    return;
                }
            }
        }
        let receiver = match channel {
            Channel::Vars => &mut self.var_receiver,
            Channel::Schema => &mut self.schema_receiver,
            Channel::Cars => &mut self.car_receiver,
        };
        let Some(v) = receiver.receive(data, PROTOCOL as u8) else {
            return;
        };
        if let Some((index, version)) = receiver.completed_fragment(data) {
            let ack = string_ack(self.my_id, v.id, v.table, index, version, channel);
            self.route_string_ack(&ack, v.id);
        }
        if schema {
            if self.schemas_in.len() < 128 && !v.strings.is_empty() {
                self.schemas_in.push(v);
            }
            return;
        }
        if channel == Channel::Cars {
            if self.cars_in.len() < 1024 {
                self.cars_in.push(v);
            }
            return;
        }
        // (a game that stopped reading does not pile them up without end)
        if self.vars_in.len() < 1024 {
            self.vars_in.push(v);
        }
    }
}

/// The variable channels (`vars.rs`): the leading vehicle's variables, their name
/// manifest, the coupled cars' own variables. The value is the last byte of a string
/// acknowledgement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Channel {
    Vars = 0,
    Schema = 1,
    Cars = 2,
}

impl Channel {
    fn magic(self) -> u8 {
        match self {
            Channel::Vars => vars::VARS_MAGIC,
            Channel::Schema => var_schema::MAGIC,
            Channel::Cars => vars::CAR_VARS_MAGIC,
        }
    }
}

/// The player `from` holds the long string of the player `to` that the rest names.
fn string_ack(
    from: u32,
    to: u32,
    table: u32,
    index: u16,
    version: u64,
    channel: Channel,
) -> Vec<u8> {
    let mut ack = vec![0xEB, PROTOCOL as u8];
    ack.extend_from_slice(&from.to_le_bytes());
    ack.extend_from_slice(&to.to_le_bytes());
    ack.extend_from_slice(&table.to_le_bytes());
    ack.extend_from_slice(&index.to_le_bytes());
    ack.extend_from_slice(&version.to_le_bytes());
    ack.push(channel as u8);
    ack
}

/// Bind versioned traffic to the freshly issued connection secret. Relays unwrap and
/// rewrap for the destination, so old sessions cannot poison a retained peer's state.
pub(super) fn session_bound(data: &[u8]) -> bool {
    data.first().is_some_and(|b| {
        [
            sounds::MAGIC,
            voice_net::MAGIC,
            vars::VARS_MAGIC,
            var_schema::MAGIC,
            vars::CAR_VARS_MAGIC,
            0xEB,
        ]
        .contains(b)
    })
}

impl LanSession {
    pub(super) fn reset_peer_sync(&mut self, id: u32) {
        let keep: Vec<_> = self.peers.keys().copied().filter(|p| *p != id).collect();
        self.sounds.retain_peers(&keep);
        self.var_receiver.retain_peers(&keep);
        self.schema_receiver.retain_peers(&keep);
        self.car_receiver.retain_peers(&keep);
        self.vars_in.retain(|v| v.id != id);
        self.schemas_in.retain(|v| v.id != id);
        self.cars_in.retain(|v| v.id != id);
        if self.role == Role::Client {
            self.var_sender = vars::VarSender::default();
            self.schema_sender = vars::VarSender::default();
            self.car_sender = vars::VarSender::default();
            self.animation_sender = vars::AnimationSender::default();
        }
    }
}

impl LanSession {
    fn route_string_ack(&mut self, data: &[u8], to: u32) {
        match (self.role, self.host) {
            (Role::Host, _) => self.pass(data, to),
            (Role::Client, Some(host)) => self.send(data, host),
            (Role::Client, None) => {}
        }
    }

    pub(super) fn on_string_ack(&mut self, data: &[u8], from: SocketAddr) {
        if data.len() != 25 || data[1] != PROTOCOL as u8 || data[24] > Channel::Cars as u8 {
            return;
        }
        let sender = u32::from_le_bytes(data[2..6].try_into().unwrap());
        let to = u32::from_le_bytes(data[6..10].try_into().unwrap());
        let table = u32::from_le_bytes(data[10..14].try_into().unwrap());
        let index = u16::from_le_bytes(data[14..16].try_into().unwrap());
        let version = u64::from_le_bytes(data[16..24].try_into().unwrap());
        if self.role == Role::Host {
            let owner = self.peers.get(&to).map(|p| p.conn);
            let traffic = PeerTraffic::StringAcks;
            let Some(peer) = self.checked_peer(sender, from, STRING_ACK_RATE, traffic) else {
                return;
            };
            if let Some(owner) = owner {
                peer.hold(interest::LongString {
                    owner,
                    channel: data[24],
                    index,
                    table,
                    version,
                });
            }
        }
        if to != self.my_id {
            if self.role == Role::Host {
                self.route_string_ack(data, to);
            }
            return;
        }
        let tx = match data[24] {
            1 => &mut self.schema_sender,
            2 => &mut self.car_sender,
            _ => &mut self.var_sender,
        };
        tx.acknowledge(sender, table, index, version);
    }
}

impl LanSession {
    pub(super) fn send(&self, data: &[u8], to: SocketAddr) {
        let mut framed = Vec::new();
        if session_sync::session_bound(data) {
            let secret = match self.role {
                Role::Client => self.rebind_secret,
                Role::Host => self
                    .peers
                    .values()
                    .find(|p| p.addr == Some(to))
                    .map(|p| p.secret),
            };
            let Some(secret) = secret else {
                return;
            };
            framed.push(0xEA);
            framed.extend_from_slice(&secret);
            framed.extend_from_slice(data);
        }
        let wire = if framed.is_empty() { data } else { &framed };
        let plain = self.may_be_plain(wire);
        let secure = &mut self.secure.borrow_mut();
        let bytes = post(&self.socket, secure, &self.sent, plain, wire, to);
        if bytes > 0 {
            self.stats.borrow_mut().count_sent(data, bytes);
        }
    }

    /// The answer to a search, and a game of another version turned away (`secure`).
    fn may_be_plain(&self, data: &[u8]) -> bool {
        self.keyless()
            || self.role == Role::Host
                && (data.starts_with(b"HERE|") || data.starts_with(b"REJECT|"))
    }

    /// A session of the tests, which may go without keys.
    pub(super) fn keyless(&self) -> bool {
        #[cfg(test)]
        return self.plain;
        #[cfg(not(test))]
        false
    }

    /// Returns the bytes sent (0: the system refused).
    pub(super) fn send_plain(&self, data: &[u8], to: SocketAddr) -> usize {
        if self.socket.send_to(data, to).is_err() {
            return 0;
        }
        self.sent.set(self.sent.get() + data.len() as u64);
        data.len()
    }
}

/// Encrypts `data` for `to` and sends it; `plain`: as it is where `to` has no keys. The
/// session's parts one by one, for where its players are borrowed (`bundle`). The bytes sent
/// (0: none).
pub(super) fn post(
    socket: &UdpSocket,
    secure: &mut secure::Secure,
    sent: &Cell<u64>,
    plain: bool,
    data: &[u8],
    to: SocketAddr,
) -> usize {
    let sealed = secure.seal(data, to);
    let out = match &sealed {
        Some(sealed) => sealed,
        None if plain => data,
        None => return 0,
    };
    if socket.send_to(out, to).is_err() {
        return 0;
    }
    sent.set(sent.get() + out.len() as u64);
    out.len()
}

impl LanSession {
    pub(super) fn welcome_session(&self, to: SocketAddr, named: bool) -> String {
        if named || self.strangers_told || addrs::is_local_peer(to) {
            session_hex(self.session)
        } else {
            "-".to_string()
        }
    }

    pub(super) fn send_welcome(
        &self,
        id: u32,
        to: SocketAddr,
        named: bool,
        badge_endpoint: Option<&str>,
    ) {
        let session = self.welcome_session(to, named);
        let msg = format!(
            "WELCOME|{PROTOCOL}|{id}|{}|{}|{}|{}",
            session,
            self.my_name,
            self.world.fields(),
            self.peers.len() + 1
        );
        let msg = match self.peers.get(&id) {
            Some(p) if p.home == Some(to) => {
                let echo = p.nonce.map_or("0".repeat(16), |n| format!("{n:016x}"));
                let msg = format!("{msg}|{}|{echo}", admission::secret_hex(&p.secret));
                // Use an independent, per-session badge key so a private game
                // session code remains private even on direct address joins.
                if let Some(nonce) = p.nonce
                    && let Some(endpoint) = badge_endpoint
                    && let Some(seal) = self.badge_host_seal(
                        parse_session_hex(&session).unwrap_or(0),
                        id,
                        nonce,
                        &p.secret,
                        endpoint,
                        to,
                    )
                {
                    if msg.len() + 1 + seal.len() <= MAX_DATAGRAM {
                        return self.send(format!("{msg}|{seal}").as_bytes(), to);
                    }
                }
                msg
            }
            _ => msg,
        };
        self.send(msg.as_bytes(), to);
    }
}
