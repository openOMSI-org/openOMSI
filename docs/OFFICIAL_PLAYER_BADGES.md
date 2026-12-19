# Official player badge

The blue check beside a multiplayer name identifies a player who proved possession of an approved official-player credential. It is cosmetic: it does not grant administration, moderation, teleport, or game privileges. It uses existing peer-to-peer command relaying. The host and both clients must support the authenticated badge handshake. Older hosts still support normal multiplayer, but badges fail closed when the host cannot be authenticated. A badge decorates existing name tags only; it does not change which players have tags.

## Installing a credential

1. Receive one individual `official-player.pk8` file privately from an authorized project maintainer. Never share this private key with anyone else.
2. Copy it into the settings directory used by openOMSI (normally `%USERPROFILE%\.openomsi` on Windows or `~/.openomsi` on Linux/macOS; the configured settings directory or `OMSI_USER_DIR` takes precedence).
3. Restart the game. In a multiplayer session, compatible peers verify the claim automatically; keep name tags enabled to see it.

## Enrollment and revocation

Maintain the approved numbered public Ed25519 keys in `crates/omsi-net/src/official_player_keys.txt`. Never commit a private key. Distribute each credential to only one member; keep the number-to-recipient assignment private. Remove a public key to revoke it in subsequent client releases. This list is built into the client: old versions will still trust removed keys until updated. A stolen key can be used by its holder until revoked; this is not account authentication.

Before presenting or checking a badge, a client verifies a host-signed extension to WELCOME. Each host generates a separate ephemeral Ed25519 badge key for the session so that using badges never discloses a private join code. The host signs the advertised game session ID, connection ID, client's hello nonce, rebind secret, and actual host endpoint, only if it independently knows that endpoint as its own (local interface or independently discovered public address). The client verifies the signature against its actual remote endpoint. Claiming a copied session ID cannot replicate the full badge key, and a welcome signed for another endpoint will not verify. Direct connections whose public endpoint the host cannot independently identify do not show badges; gameplay is unchanged.

A member offers a credential without sending it. A receiving client generates a random challenge; the holder signs a message containing the challenge, full host badge key, its session fingerprint, both peer IDs and current nickname. The viewer verifies it against the approved public list and periodically renews it. The badge is rendered as a separate graphical icon, not as user-controlled nickname text. No private key is transmitted or stored by the host, and the messages do not confer any game permission. An untrusted modified game can draw arbitrary local UI. A hostile host can also obstruct relaying. This is not an authenticated multiplayer transport or an account system: an active network impersonator capable of presenting the same endpoint identity (including overlapping private addresses in separate networks) and live-proxying a real connection may still relay proofs. A stolen credential remains valid until revoked.
