# The openOMSI relay: what it does with your data

When two players cannot connect directly, the relay passes the session's data between them. It is run by the openOMSI project, only for openOMSI.

**In short**

- **Nothing is sold, shared for advertising or used to profile you.** There is no advertising and no tracker, and the relay knows no account.
- **What you do in the game is not recorded.** Positions, chat, voice and files pass through and are not stored.
- **Your IP address is not written to the relay's log.** It is held in memory while you play, then forgotten.
- **The relay cannot read the session.** Positions, chat, voice and mods are encrypted between each player and the host.
- **The server is in the European Union**, in Barcelona, Spain.
- **The code is public**, the server's settings included: [`crates/omsi-relay`](../crates/omsi-relay). Anyone can check this page against it.
- **It is a last resort.** The game tries a direct connection first, and then nothing goes through the relay.

## What it handles

| What | Why | How long |
|---|---|---|
| IP address and port of the host and the players | To send each datagram to the right person, limit abuse, and let the host apply its bans | In memory only: a player's until 2 minutes after their last datagram, a host's until 45 seconds after its last sign of life |
| The session's data (positions, chat, voice, mods), encrypted | To pass it on | Not kept |
| A log line per session: a shortened random number, port, duration, megabytes | To find faults | Up to 1 month |
| Total traffic of the month | Not to exceed what the server is allowed | One number, about nobody |

The host sees the IP address of the players who join, as in a direct connection.

The machine also has its own security log. It notes the address of whoever tries to log in to the server or knocks on a closed port, for up to 1 month. Playing does neither.

## How it is protected

- The relay runs without administrator rights and cannot read the rest of the machine.
- It passes on openOMSI sessions only. It cannot be used as a proxy or a VPN.
- An address must prove that it is real before the relay opens a session for it or lets it into one, so the relay is of little use for attacking somebody else.
- Only the host that opened a session can move or close it on the relay. Its messages are signed, and a copy of one is refused.
- Sessions, players and speed are limited for each address.
- The machine accepts administrator logins by key only, and installs security updates by itself.

## What it does not do

It does not hide the session from the host. The host's game runs the session, so it can read everything in it, chat and voice included: do not write a password or anything private in the chat.

It does see who talks to whom: the IP addresses, when, and how much data. No server is perfectly secure: if you find a problem, [report it privately](../SECURITY.md).

## How a session is encrypted

This is so with or without the relay, from network protocol 20 on.

- Each connection agrees on its own keys (X25519, HKDF-SHA256). They are never stored, so a recording cannot be read later.
- Everything after that is ChaCha20-Poly1305. A datagram that was changed or repeated is dropped. There is no fallback to plain text.
- The host signs the agreement with its session key (Ed25519). The session code holds a fingerprint of that key, so nobody on the way can pretend to be the host.
- Two limits. The fingerprint is 48 bits long, which keeps the code short: forging it takes a very large effort, not an impossible one. And when you join by IP address, without a code, nothing proves whose key it is.

The code is in [`secure.rs`](../crates/omsi-net/src/secure.rs). It has not been audited by an outside party.

## Your rights

Under the GDPR the project relies on its legitimate interest in letting players reach each other and in preventing abuse. The [privacy policy](https://openomsi.org/privacy/) says who is responsible, what your rights are and how to use them.

The server is hosted by [CubePath](https://cubepath.com/?utm_source=openomsi&utm_medium=referral&utm_campaign=opensource), which sponsors it. As the host of the machine, CubePath carries its network traffic.
