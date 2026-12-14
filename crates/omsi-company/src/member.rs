//! The people of a company and the certificate that says so.

use super::keys;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    #[default]
    Driver,
}

/// How the people who have the invitation code get in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InviteMode {
    /// Every one who asks waits for the owner to accept.
    #[default]
    Approve,
    /// Whoever has the code gets in.
    Open,
}

/// What the owner has given a member to drive: a line of the company's and a bus of its
/// fleet, each by the id it has in the company; empty is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Assignment {
    /// A [`LineRule`](super::LineRule)'s id.
    pub line: String,
    /// A [`FleetEntry`](super::FleetEntry)'s id.
    pub bus: String,
    /// The member's shift: the days of the week they are due (Monday is bit 0, as a line's
    /// `days`; 0 is no shift) between `start` and `end`, in minutes from midnight. A shift
    /// is told to the member; it does not keep them out of a session.
    #[serde(skip_serializing_if = "is_zero_days")]
    pub days: u8,
    #[serde(skip_serializing_if = "is_zero_minutes")]
    pub start: u16,
    #[serde(skip_serializing_if = "is_zero_minutes")]
    pub end: u16,
}

fn is_zero_days(n: &u8) -> bool {
    *n == 0
}

fn is_zero_minutes(n: &u16) -> bool {
    *n == 0
}

impl Assignment {
    pub fn is_empty(&self) -> bool {
        self.line.is_empty() && self.bus.is_empty() && self.days == 0
    }

    /// The shift in words, as "Mon-Fri 06:00-14:00" (`names`: the seven day names from
    /// Monday); empty when there is none.
    pub fn shift_text(&self, names: &[&str; 7]) -> String {
        if self.days == 0 {
            return String::new();
        }
        let on: Vec<usize> = (0..7).filter(|d| self.days >> d & 1 == 1).collect();
        let days = match (on.first(), on.last()) {
            (Some(&a), Some(&b)) if b - a + 1 == on.len() && on.len() > 2 => {
                format!("{}-{}", names[a], names[b])
            }
            _ => on.iter().map(|&d| names[d]).collect::<Vec<_>>().join(", "),
        };
        format!(
            "{days} {:02}:{:02}-{:02}:{:02}",
            self.start / 60,
            self.start % 60,
            self.end / 60,
            self.end % 60
        )
    }
}

/// A member in the company's list (signed with the company).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    /// The short name of the key (`keys::member_id`).
    pub id: String,
    /// The member's public key.
    pub key: String,
    /// The name the member gave when asking in.
    pub name: String,
    pub role: Role,
    pub joined: u64,
    /// Left out of the signed text while it is empty: a company signed before there were
    /// assignments still holds.
    #[serde(skip_serializing_if = "Assignment::is_empty")]
    pub assignment: Assignment,
}

/// What a member holds to show that the owner took them in: signed by the owner.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Membership {
    pub company: String,
    /// The owner's public key.
    pub owner: String,
    /// The member's public key.
    pub member: String,
    pub name: String,
    pub role: Role,
    pub issued: u64,
    pub signature: String,
}

const PURPOSE: &str = "membership.v1";

impl Membership {
    /// The certificate of `member` (a public key), signed by `owner`.
    pub fn issue(
        owner: &keys::Key,
        company: &str,
        member: &str,
        name: &str,
        role: Role,
        issued: u64,
    ) -> Membership {
        let mut m = Membership {
            company: company.to_string(),
            owner: owner.public(),
            member: member.to_string(),
            name: name.to_string(),
            role,
            issued,
            signature: String::new(),
        };
        m.signature = owner.sign(PURPOSE, &m.body());
        m
    }

    /// What the signature covers: the fields in the order they are written.
    fn body(&self) -> Vec<u8> {
        serde_json::to_vec(&(
            &self.company,
            &self.owner,
            &self.member,
            &self.name,
            self.role,
            self.issued,
        ))
        .unwrap_or_default()
    }

    /// Whether the owner it names signed it.
    pub fn verify(&self) -> bool {
        keys::verify(&self.owner, PURPOSE, &self.body(), &self.signature)
    }
}
