# The openOMSI relay: what it does with your data

When two players cannot connect directly, the relay passes the session's data between them. It is run by the openOMSI project, only for openOMSI.

**In short**

- **Nothing is sold, shared for advertising or used to profile you.** There is no advertising, no tracker and no account.
- **What you do in the game is not recorded.** Positions, chat, voice and files pass through and are not stored.
- **Your IP address is not written to the relay's log.** It is held in memory while you play, then forgotten.
- **The server is in the European Union**, in Barcelona, Spain.
- **The code is public**, the server's settings included: [`crates/omsi-relay`](../crates/omsi-relay). Anyone can check this page against it.
- **It is a last resort.** The game tries a direct connection first, and then nothing goes through the relay.

## What it handles

| What | Why | How long |
|---|---|---|
| IP address and port of the host and the players | To send each datagram to the right person, limit abuse, and let the host apply its bans | In memory only: a player's until 2 minutes after their last datagram, a host's until 45 seconds after its last sign of life |
| The session's data (positions, chat, voice, mods) | To pass it on | Not kept |
| A log line per session: a shortened random number, port, duration, megabytes | To find faults | Up to 1 month |
| Total traffic of the month | Not to exceed what the server is allowed | One number, about nobody |

The host sees the IP address of the players who join, as in a direct connection.

The machine also has its own security log. It notes the address of whoever tries to log in to the server or knocks on a closed port, for up to 1 month. Playing does neither.

## How it is protected

- The relay runs without administrator rights and cannot read the rest of the machine.
- It passes on openOMSI sessions only. It cannot be used as a proxy or a VPN.
- An address must prove that it is real before the relay opens a session for it, so the relay is of little use for attacking somebody else.
- Sessions, players and speed are limited for each address.
- The machine accepts administrator logins by key only, and installs security updates by itself.

## What it does not do

The relay is not end-to-end encryption. Positions, chat and voice are not encrypted today, over the relay or directly, so do not write a password or anything private in the chat. No server is perfectly secure: if you find a problem, [report it privately](../SECURITY.md).

## Your rights

Under the GDPR the project relies on its legitimate interest in letting players reach each other and in preventing abuse. The [privacy policy](https://openomsi.org/privacy/) says who is responsible, what your rights are and how to use them.

The server is hosted by [CubePath](https://cubepath.com/?utm_source=openomsi&utm_medium=referral&utm_campaign=opensource), which sponsors it. As the host of the machine, CubePath carries its network traffic.
