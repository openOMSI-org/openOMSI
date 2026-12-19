# Official player badge

The blue check beside a multiplayer name identifies a player who proved possession of an approved official-player credential. It is cosmetic: it does not grant administration, moderation, teleport, or game privileges. It uses existing peer-to-peer command relaying; the game clients displaying and presenting a badge must support it, but a compatible host can relay it unchanged.

## Installing a credential

1. Receive one individual `official-player.pk8` file privately from an authorized project maintainer. Never share this private key with anyone else.
2. Copy it into the settings directory used by openOMSI (normally `%USERPROFILE%\.openomsi` on Windows or `~/.openomsi` on Linux/macOS; the configured settings directory or `OMSI_USER_DIR` takes precedence).
3. Restart the game. In a multiplayer session, compatible peers verify the claim automatically; keep name tags enabled to see it.

## Enrollment and revocation

Maintain the approved numbered public Ed25519 keys in `crates/omsi-net/src/official_player_keys.txt`. Never commit a private key. Distribute each credential to only one member; keep the number-to-recipient assignment private. Remove a public key to revoke it in subsequent client releases. This list is built into the client: old versions will still trust removed keys until updated. A stolen key can be used by its holder until revoked; this is not account authentication.

A member offers a credential without sending it. A receiving client generates a random challenge; the holder signs a message containing the challenge, session, both peer IDs and current nickname. The viewer verifies it against the approved public list and periodically renews it. The badge is rendered as a separate graphical icon, not as user-controlled nickname text. No private key is transmitted or stored by the host, and the messages do not confer any game permission. An untrusted modified game can draw arbitrary local UI, and a hostile host can obstruct relaying; neither is evidence of official membership to an independent unmodified verifying client.
