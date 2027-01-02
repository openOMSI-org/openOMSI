//! What another game's command (`LanSession::command`) tells this one, read once into what it
//! means (`Command::parse`); the game carries out what is its own (the app's `lan_command`).
//! The words are the session's: most come from the host (player 1) alone, and one of those
//! from anybody else is not taken. See the app's `admin` for the administration's part.

use glam::DVec3;
use omsi_net::VoicePolicy;

/// A command from another game.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A passenger of ours works this switch of our bus (`passenger::may_work` says whether
    /// they may).
    Trigger(String),
    /// The driver of a bus says who serves its cash desk - `crew <id>`, `crew none` (#2859).
    /// From any player, since every player drives a bus of their own; `crew` is the driver's,
    /// not the host's.
    Crew(Option<u32>),
    /// A game asks the host what the session allows of voice chat.
    VoiceAsked,
    /// A player asks the host for the optional RP speed limit.
    SpeedLimitAsked,
    /// (host) what the session allows of voice chat.
    Voice(VoicePolicy),
    /// The server's RP speed limit (0: no governor).
    SpeedLimit(u32),
    /// (host) an administrator silenced our voice chat (true) or allowed it again.
    VoiceMuted(bool),
    /// (host) our bus put there, stopped.
    Teleport { at: DVec3, heading: f64 },
    /// (host) the host's object editor: object `id` moved, turned or deleted...
    ObjectEdit {
        id: i64,
        moved: DVec3,
        turned: f64,
        deleted: bool,
    },
    /// (host) ... or a copy of an object (the file `file`) where it stands now, or taken
    /// away again (`removed`).
    ObjectAdd {
        id: i64,
        at: DVec3,
        heading: f64,
        removed: bool,
        file: String,
    },
    /// (host) a service for our bus: `repair`, `refuel` or `wash`.
    Service(String),
    /// (host) our bus back on its wheels.
    Unstick,
    /// (server) the admin password proven without sending it: the challenge's words
    /// (`admin::answer`).
    AdminChallenge(String),
    /// (host) a duty from the dispatch: (line, tour, trip, stop), see `admin::duty_arg` -
    /// None: one this game cannot read (answered `duty-no malformed`).
    Duty(Option<(String, String, usize, usize)>),
    /// (host) a notice over the navigator for a few seconds: `<id> <seconds> <info|warn|alert>
    /// <text>` (answered `notify-seen <id>`).
    Notify(String),
    /// (host) the duty taken back by the server's dispatch.
    DutyOff,
    /// (server) too many wrong admin passwords lately.
    AdminLocked,
    /// (server) the admin password was right: the administration menu is ours, with this role
    /// (None: a server before the roles).
    AdminOk(Option<omsi_admin::Role>),
    /// (server) what became of an administration operation: its record, its status, why.
    AdminResult {
        record: u64,
        status: omsi_admin::Status,
        message: String,
    },
    /// (server) one of its players, for its admin's menu (`admin-list`)...
    AdminPlayer(omsi_admin::Player),
    /// ... and the end of the list: how many were listed, how many there are.
    AdminListEnd { found: usize, total: usize },
    /// (server) its state for its admin's menu (`admin-state`): `key=value` words.
    AdminState(Vec<(String, String)>),
    /// (server) a wrong admin password.
    AdminNo,
    /// (server) one of its hardware bans, for its admin's menu (`admin-bans`)...
    AdminBan(omsi_admin::BanView),
    /// ... and the end of that list: how many were listed, how many hold.
    AdminBansEnd { found: usize, total: usize },
    /// A game we host by code showed our notice (its id).
    NotifySeen(String),
}

/// Last valid speed policy sent by the host. Only host-sourced commands set this.
static ACTIVE_SPEED_LIMIT_KMH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn speed_limit_kmh() -> u32 {
    ACTIVE_SPEED_LIMIT_KMH.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_speed_limit_kmh(value: u32) {
    if matches!(value, 0 | 60 | 75 | 80) {
        ACTIVE_SPEED_LIMIT_KMH.store(value, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The host's number in every session.
const HOST: u32 = 1;

impl Command {
    /// The command `text` from player `from`, or None: one this game does not take.
    pub fn parse(from: u32, text: &str) -> Option<Command> {
        if let Some(ev) = text.strip_prefix("trigger ") {
            return Some(Command::Trigger(ev.trim().to_string()));
        }
        // (#2859) any player's, not the host's: each bus's driver says who serves its desk
        if let Some(c) = text.strip_prefix("crew ") {
            let c = c.trim();
            return match c {
                "none" => Some(Command::Crew(None)),
                id => id
                    .parse::<u32>()
                    .ok()
                    .filter(|id| *id != 0 && *id != from)
                    .map(|id| Command::Crew(Some(id))),
            };
        }
        if text == "speed-limit?" {
            return Some(Command::SpeedLimitAsked);
        }
        if text == "voice?" {
            return Some(Command::VoiceAsked);
        }
        let host = from == HOST;
        if let Some(m) = text.strip_prefix("voice-muted ") {
            return host.then(|| Command::VoiceMuted(m.trim() == "1"));
        }
        if text.starts_with("voice ") {
            return VoicePolicy::parse_command(text)
                .filter(|_| host)
                .map(Command::Voice);
        }
        let (verb, arg) = text.split_once(' ').unwrap_or((text, ""));
        let numbers = |s: &str| {
            s.split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect::<Vec<f64>>()
        };
        let in_range = |v: &[f64]| v.iter().all(|v| v.abs() <= 10_000_000.0);
        Some(match verb {
            "notify-seen" => Command::NotifySeen(arg.trim().to_string()),
            _ if !host => return None,
            "speed-limit" => match arg.trim().parse::<u32>().ok() {
                Some(v @ (0 | 60 | 75 | 80)) => Command::SpeedLimit(v),
                _ => return None,
            },
            "teleport" => {
                let (at, heading) = crate::admin::parse_self_teleport(arg)?;
                Command::Teleport { at, heading }
            }
            "objedit" => match numbers(arg)[..] {
                [id, x, y, z, turned, deleted] if in_range(&[x, y, z, turned]) => {
                    Command::ObjectEdit {
                        id: id as i64,
                        moved: DVec3::new(x, y, z),
                        turned,
                        deleted: deleted > 0.5,
                    }
                }
                _ => return None,
            },
            "objadd" => {
                let mut it = arg.splitn(7, ' ');
                let n: Vec<f64> = (0..6)
                    .filter_map(|_| it.next().and_then(|x| x.parse().ok()))
                    .collect();
                let file = omsi_net::object_path(it.next().unwrap_or(""))?;
                if n.len() != 6 || !in_range(&n[1..5]) {
                    return None;
                }
                Command::ObjectAdd {
                    id: n[0] as i64,
                    at: DVec3::new(n[1], n[2], n[3]),
                    heading: n[4],
                    removed: n[5] >= 0.5,
                    file,
                }
            }
            "service" if matches!(arg.trim(), "repair" | "refuel" | "wash") => {
                Command::Service(arg.trim().to_string())
            }
            "unstick" => Command::Unstick,
            "admin-challenge" => Command::AdminChallenge(arg.to_string()),
            "duty" => Command::Duty(crate::admin::parse_duty(arg)),
            "notify" => Command::Notify(arg.to_string()),
            "duty-off" => Command::DutyOff,
            "admin-locked" => Command::AdminLocked,
            "admin-ok" => Command::AdminOk(omsi_admin::Role::parse(arg)),
            "admin-result" => {
                let mut w = arg.splitn(3, ' ');
                let record = w.next()?.parse().ok()?;
                let status = omsi_admin::Status::parse(w.next()?)?;
                Command::AdminResult {
                    record,
                    status,
                    message: w.next().unwrap_or("").trim().to_string(),
                }
            }
            "admin-p" => Command::AdminPlayer(crate::admin::parse_player(arg)?),
            "admin-end" => {
                let mut w = arg.split_whitespace().map(|n| n.parse::<usize>().ok());
                Command::AdminListEnd {
                    found: w.next().flatten()?,
                    total: w.next().flatten()?,
                }
            }
            "admin-s" => Command::AdminState(
                arg.split_whitespace()
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            ),
            "admin-no" => Command::AdminNo,
            "admin-b" => Command::AdminBan(crate::admin::reply::parse_ban(arg)?),
            "admin-bend" => {
                let mut w = arg.split_whitespace().map(|n| n.parse::<usize>().ok());
                Command::AdminBansEnd {
                    found: w.next().flatten()?,
                    total: w.next().flatten()?,
                }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The host's commands read as what they mean, and are not taken from anybody else.
    #[test]
    fn only_host_announces_valid_rp_limits() {
        assert_eq!(
            Command::parse(2, "speed-limit?"),
            Some(Command::SpeedLimitAsked)
        );
        assert_eq!(
            Command::parse(1, "speed-limit 60"),
            Some(Command::SpeedLimit(60))
        );
        assert_eq!(
            Command::parse(1, "speed-limit 0"),
            Some(Command::SpeedLimit(0))
        );
        assert_eq!(Command::parse(2, "speed-limit 60"), None);
        assert_eq!(Command::parse(1, "speed-limit 63"), None);
    }

    #[test]
    fn the_hosts_commands_and_nobody_elses() {
        assert_eq!(
            Command::parse(1, "teleport 1.5 2 3 90"),
            Some(Command::Teleport {
                at: DVec3::new(1.5, 2.0, 3.0),
                heading: 90.0
            })
        );
        assert_eq!(
            Command::parse(2, "teleport 1.5 2 3 90"),
            None,
            "only the host moves our bus"
        );
        assert_eq!(Command::parse(1, "teleport 1 2 3"), None);
        assert_eq!(Command::parse(1, "teleport 1 2 3 NaN"), None);
        assert_eq!(Command::parse(1, "teleport 1 inf 3 90"), None);
        assert_eq!(Command::parse(1, "objedit 7 1 NaN 3 45 0"), None);
        assert_eq!(Command::parse(1, "objedit 7 1 2 3 1e300 0"), None);
        assert_eq!(
            Command::parse(1, "objadd 8 1 inf 3 90 0 Sceneryobjects/A/a.sco"),
            None
        );
        for file in ["", "../A/a.sco", "//A/B/a.sco", "Sceneryobjects/A/a.txt"] {
            let line = format!("objadd 8 1 2 3 90 0 {file}");
            assert_eq!(Command::parse(1, &line), None, "{file}");
        }
        assert_eq!(
            Command::parse(1, "objedit 7 1 2 3 45 1"),
            Some(Command::ObjectEdit {
                id: 7,
                moved: DVec3::new(1.0, 2.0, 3.0),
                turned: 45.0,
                deleted: true
            })
        );
        assert_eq!(
            Command::parse(1, "objadd 8 1 2 3 90 0 Sceneryobjects/A/a b.sco"),
            Some(Command::ObjectAdd {
                id: 8,
                at: DVec3::new(1.0, 2.0, 3.0),
                heading: 90.0,
                removed: false,
                file: "Sceneryobjects/A/a b.sco".into()
            })
        );
        assert_eq!(
            Command::parse(1, "service wash"),
            Some(Command::Service("wash".into()))
        );
        assert_eq!(Command::parse(1, "service paint"), None);
        assert_eq!(
            Command::parse(1, "duty 12 A 1 0"),
            Some(Command::Duty(Some(("12".into(), "A".into(), 1, 0))))
        );
        assert_eq!(
            Command::parse(1, "duty x"),
            Some(Command::Duty(None)),
            "answered as malformed"
        );
        assert_eq!(Command::parse(1, "admin-ok"), Some(Command::AdminOk(None)));
        assert_eq!(
            Command::parse(1, "admin-ok moderator"),
            Some(Command::AdminOk(Some(omsi_admin::Role::Moderator)))
        );
        assert_eq!(Command::parse(3, "admin-ok"), None);
        // the administration's answers, from the server only
        assert_eq!(
            Command::parse(1, "admin-result 7 rejected no player 9 on the server"),
            Some(Command::AdminResult {
                record: 7,
                status: omsi_admin::Status::Rejected,
                message: "no player 9 on the server".into()
            })
        );
        assert_eq!(Command::parse(1, "admin-result x applied"), None);
        assert_eq!(
            Command::parse(1, "admin-end 2 5"),
            Some(Command::AdminListEnd { found: 2, total: 5 })
        );
        assert!(
            matches!(Command::parse(1, "admin-p 2 17 driving - - 60 - Pichau"), Some(Command::AdminPlayer(p)) if p.name == "Pichau" && p.conn == 17)
        );
        assert_eq!(
            Command::parse(1, "admin-s role=admin rt=1"),
            Some(Command::AdminState(vec![
                ("role".into(), "admin".into()),
                ("rt".into(), "1".into())
            ]))
        );
        assert_eq!(Command::parse(4, "admin-result 7 applied forged"), None);
        assert_eq!(
            Command::parse(4, "admin-p 2 17 driving - - 60 - Pichau"),
            None
        );
        assert_eq!(
            Command::parse(3, "notify-seen 9"),
            Some(Command::NotifySeen("9".into())),
            "anybody's game says it saw a notice"
        );
        assert_eq!(
            Command::parse(3, "trigger int_haltewunsch"),
            Some(Command::Trigger("int_haltewunsch".into()))
        );
        assert_eq!(Command::parse(3, "voice?"), Some(Command::VoiceAsked));
        assert_eq!(
            Command::parse(1, "voice 1 0 60"),
            Some(Command::Voice(VoicePolicy {
                enabled: true,
                radio: false,
                range: 60.0
            }))
        );
        assert_eq!(
            Command::parse(4, "voice 1 0 60"),
            None,
            "only the host sets the policy"
        );
        assert_eq!(
            Command::parse(1, "voice-muted 1"),
            Some(Command::VoiceMuted(true))
        );
        assert_eq!(Command::parse(4, "voice-muted 1"), None);
        assert_eq!(Command::parse(1, "dance"), None);
    }
}
