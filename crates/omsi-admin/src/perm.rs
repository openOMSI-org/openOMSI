//! Who may do what. A role comes from the password that was given (`admin_password`,
//! `moderator_password` or `dispatcher_password` of `server.cfg`), decided by the server
//! alone: nothing a client sends names or raises it.

use serde::Serialize;

/// What an operation needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Perm {
    /// See the server: its state, its players (with what they drive), the events.
    View,
    /// The service: a duty given or taken back, a word to everybody or one.
    Dispatch,
    /// The players: send one away, ban one, a service.
    Moderate,
    /// The shared world: the clock and its speed, the weather, the traffic, the passengers.
    World,
}

/// An admin's role, the lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Sees the players, gives them their duties and talks to them (web panel only).
    Dispatcher,
    /// Sees the server and moderates its players; leaves the world alone.
    Moderator,
    /// Everything.
    Admin,
}

impl Role {
    pub fn allows(self, p: Perm) -> bool {
        match self {
            Role::Admin => true,
            Role::Moderator => p != Perm::World,
            Role::Dispatcher => matches!(p, Perm::View | Perm::Dispatch),
        }
    }

    /// What the role may do, for the panels (which hide what is not allowed - the server
    /// checks every operation all the same).
    pub fn perms(self) -> Vec<Perm> {
        [Perm::View, Perm::Dispatch, Perm::Moderate, Perm::World]
            .into_iter()
            .filter(|p| self.allows(*p))
            .collect()
    }

    pub fn name(self) -> &'static str {
        match self {
            Role::Dispatcher => "dispatcher",
            Role::Moderator => "moderator",
            Role::Admin => "admin",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        match s.trim() {
            "dispatcher" => Some(Role::Dispatcher),
            "moderator" => Some(Role::Moderator),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moderator_leaves_the_world_alone() {
        assert!(
            Role::Admin.allows(Perm::World)
                && Role::Admin.allows(Perm::Moderate)
                && Role::Admin.allows(Perm::View)
        );
        assert!(Role::Moderator.allows(Perm::View) && Role::Moderator.allows(Perm::Moderate));
        assert!(!Role::Moderator.allows(Perm::World));
        assert_eq!(
            Role::Moderator.perms(),
            vec![Perm::View, Perm::Dispatch, Perm::Moderate]
        );
        assert_eq!(Role::parse(Role::Admin.name()), Some(Role::Admin));
        assert_eq!(Role::parse("root"), None);
    }

    #[test]
    fn a_dispatcher_only_sees_and_dispatches() {
        assert_eq!(Role::Dispatcher.perms(), vec![Perm::View, Perm::Dispatch]);
        assert!(Role::Dispatcher < Role::Moderator && Role::Moderator < Role::Admin);
        assert_eq!(Role::parse(Role::Dispatcher.name()), Some(Role::Dispatcher));
    }
}
