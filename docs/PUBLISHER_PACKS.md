# Publisher packs

Publisher packs are an optional way to ship content with a signed record of who published it,
exact dependencies between maps and packs, and, if wanted, encrypted assets. This page is for
publishers who sell or distribute content, and for players who install such packs.

Ordinary maps and mods keep their normal formats and need none of this. Publisher packs need no
online service, unless a publisher chooses to make a licence withdrawable.

## How it works

1. The publisher creates an Ed25519 key pair and keeps the private key.
2. The publisher builds a pack: a `.oopp` folder with a signed manifest (`manifest.json` and
   `manifest.sig`) and, for a protected pack, encrypted assets.
3. The player adds the publisher's public key to `Publishers.json` in the content folder,
   obtained through a channel they trust.
4. The player installs the pack under `Packs` in the content folder.
5. A map that uses the pack lists it in its `dependencies.json`. A [vehicle](#vehicles) needs no
   such list.
6. For a protected pack, the player also installs an entitlement from the publisher.

A trusted signature identifies the configured signer. It does not prove that the signer owns the
content. Importing a pack never adds the key it carries to `Publishers.json`: the player adds keys
themselves.

## Files

| File | Where | What it is |
|---|---|---|
| `Publishers.json` | Content folder | The publishers' public keys the player trusts |
| `Packs/<name>.oopp/` | Content folder | An installed pack |
| `Packs/<name>.licence.json` | Content folder | The entitlement of the pack beside it |
| `manifest.json`, `manifest.sig` | In the pack | The signed hash list |
| `dependencies.json` | Beside a map's `global.cfg` | The packs the map needs |
| `PackIndex/` | Content folder | Verified manifest snapshots kept by tools (see [Details](#details)) |

## Map dependencies

A map declares the packs it needs, and which of its files come from them, in
`dependencies.json` beside `global.cfg`:

```json
{
  "format_version": 1,
  "dependencies": [
    {"publisher_id": "example", "pack_id": "scenery", "version": "1.0.0"}
  ],
  "assets": [
    {
      "path": "Sceneryobjects/MyMap/sign.sco",
      "dependency": {"publisher_id": "example", "pack_id": "scenery", "version": "1.0.0"},
      "asset_id": "sign"
    }
  ]
}
```

- Versions are exact requirements.
- A missing, wrong-version, untrusted or changed pack is a loading error.
- A map sees a pack's maps, objects and splines only when it declares the pack in
  `dependencies.json`. A pack never replaces a file of the game or of a mod, and never supplies a
  file that an unrelated map is missing. Vehicles are the one thing found without a declaration.
- Map references are editable map data, not signed publisher instructions. Their paths are
  limited to normal game data paths and never make code trusted.
- A rights declaration in an editor export does not create a key or make a signature valid.

## Vehicles

A pack can hold player and AI buses: `Vehicles/<folder>/...` with a `.bus` or `.ovh` directly in
the folder.

**Installing one (player)**

1. Add the publisher's key to `Publishers.json` in the content folder.
2. Put the pack in `Packs` in the content folder: `Packs/<name>.oopp`.
3. For an encrypted pack, put the entitlement beside it as `Packs/<name>.licence.json` (the same
   `<name>`).
4. Restart the game and the launcher. The bus is in the bus list like any other.

The game stores the licence in the key store the first time it starts; a licence that does not
open the pack leaves the bus out, with a warning in the log, and the game starts as usual. The
licence file holds the pack's key, so it is as confidential as before; once the bus appears, it
can be deleted until a new licence is needed.

**What the game reads from it**

- Only `Vehicles/<folder>/` for the folders that hold a vehicle, searched after every other
  content folder.
- A folder in which another content folder, mod or the OMSI 2 installation already has a
  `.bus`, `.ovh` or `.zug` is left to that one, with a warning. A pack never patches or completes
  another author's bus.
- Your own plain files in a folder of the same name (`.hof` depot files, `.cti` repaints) work
  with the pack's bus.
- Pack `dependencies` are not loaded for vehicles: a vehicle pack has to be complete, or use
  files of the game and of ordinary mods.
- At start the manifest signature and the licence are checked. Each file is authenticated when it
  is read; a missing or changed file fails to load and is never used.

**What is never written out** from an encrypted pack: `--export-glb` and the launcher's 3D
preview refuse the bus, `--pack-map` leaves its files out and lists them (install the pack on the
server as well), and multiplayer never sends them. Another player sees your bus when they have
the pack installed. A saved situation keeps none of the bus's display pictures, the driver's
timetable is not drawn on the pack's paper, the timetable editor and the depot file sharing copy
nothing out, and the texture and terrain dump flags write nothing.

**Making one (publisher)**

```sh
omsi-pack keygen signing.pk8 Publishers.json my-name          # once
# content/Vehicles/My Bus/... laid out as in the game
omsi-pack build content my-bus.oopp signing.pk8 my-name my-bus 1.0.0 --encrypt pack-key.bin
omsi-pack issue my-bus.oopp signing.pk8 pack-key.bin <expires-unix> my-bus.licence.json
```

Buyers get `my-bus.oopp`, `my-bus.licence.json` and your public `Publishers.json` entry. Keep
`signing.pk8` and `pack-key.bin`. The `omsi-pack` tool is built from the repository
(`cargo build --release -p omsi-pack`); it is not part of the releases, and buyers do not need it.

## The manifest

`manifest.json` is canonical UTF-8 JSON. `manifest.sig` is the Ed25519 signature over its exact
bytes, so whitespace, field order and every value matter. The manifest names the publisher, the
pack and its version, the author, the licence, whether redistribution is allowed, the exact
dependencies, and each asset:

| Field | Meaning |
|---|---|
| `id` | Stable identity assigned by the publisher |
| `path` | Game path of the playable file |
| `source_sha256` | SHA-256 of the original source bytes, before conversion |
| `output_sha256` | SHA-256 of the converted playable bytes |
| `size` | Output length in bytes |
| `chunks` | Protected chunk locations, lengths and ciphertext hashes |

- Websites can compare these hashes without a content key. No website, Workshop or bot
  integration is included.
- Hashes are of exact bytes. They survive renaming, but any change to geometry, a texture or a
  file gives a different hash.
- The game rejects unsupported versions, non-canonical JSON, unknown fields, untrusted keys,
  unsafe or case-colliding paths, duplicates, bad hashes and oversized data before using a pack.

## Protected packs

A protected pack encrypts its assets:

- Each pack (and each new version) has a new random AES-256-GCM content key.
- Assets are split into authenticated chunks of at most 64 KiB, with random nonces and checked
  chunk order.
- Every asset is authenticated and checked against its signed hash before it is decoded.
- Assets are read from memory. The editor and the texture cache do not write sealed content to
  disk.

| Limit | Value |
|---|---|
| One encrypted asset | 64 MiB |
| Assets per pack | 4096 |
| Dependencies per pack | 256 |
| Packs in one `Packs` folder | 128 |
| Asset bytes per pack | 1 GiB |
| Signed manifest | 16 MiB |

A map has no limit of its own on the number of files: a large map splits them over several packs.
An object, its models and its textures have to be in the same pack.

### Entitlements

To play a protected pack, the player needs an **entitlement**: a file signed by the publisher for
one exact manifest, with an expiry date. It contains the pack's key.

- Deliver entitlements confidentially. Anyone who copies one can unlock the same pack.
- The game stores it in the macOS Keychain or in Windows user-scoped DPAPI storage, with no
  plaintext fallback. It checks signature, expiry and manifest whenever the pack opens. An expired
  or invalid entitlement fails closed.
- Encrypted packs therefore play only on **Windows and macOS**. Linux, Android and iOS have no key
  store yet and load unencrypted packs only.
- Any program of the user can read the Keychain item, so the signed game, its launcher and their
  updates read it without a prompt. macOS still asks for unsigned builds and builds signed without
  a team (local and CI builds).
- A new version or a changed manifest needs a new entitlement.
- Copying the application settings does not back up keys. If the key store cannot be restored,
  get a new entitlement from the publisher.

### One pack per sale

A publisher can build a separate protected pack for each sale. Its manifest then carries an
opaque `licence_id`, and only an entitlement with the same ID unlocks it.

- A leaked pack or entitlement shows which sale it came from.
- Packs and entitlements of different buyers are not interchangeable.
- The ID holds no personal data. Only the publisher's own records link it to a buyer.
- The ID is 1-128 ASCII letters, digits, dots, underscores or hyphens, for example 32 random
  hexadecimal characters.
- Shared packs have no `licence_id`. Their manifests and entitlements are unchanged.

### Withdrawing a licence

A licence can be made withdrawable, so that one buyer's copy stops working. The entitlement then
names the https address of a signed list of withdrawn licences, the public half of the key that
signs it, and this licence's ID in it. The list has **its own key**: a server must hold it, and
if it is stolen it can only sign lists, never packs. The ID is independent of the pack's
`licence_id`, so one shared pack can be sold to everyone, each buyer with an own entitlement.

[tools/revocation-worker](../tools/revocation-worker/README.md) is a ready server for Cloudflare's
free plan. It signs a fresh list for each request, so there is nothing to upload or renew.

```sh
omsi-pack revocation-key list-key.jwk    # once: prints the public key
omsi-pack issue shared.oopp signing.pk8 pack-key.bin <expires-unix> entitlement.json \
  --revocation-url https://example.workers.dev/ --revocation-key <hex> --revocation-id <id>
```

What a player sees:

- While the list the game last saw is in date (3 days with the Worker) and does not name the
  licence, the pack opens at once. The game fetches the next list in the background, so a
  withdrawal counts from the time the pack is opened after that.
- With no such list, or one that names the licence, the game asks the server first and waits at
  most 4 seconds. So a restored licence works again, too.
- A server that cannot be reached, an error or a wrong answer never replaces the kept list.
  Without a connection the pack plays until that list expires, then stays locked until the game
  reaches the server.
- An older list than the kept one is ignored, as is one dated more than 10 minutes ahead of the
  computer's clock. A clock that is more than 10 minutes slow therefore cannot accept a list.
- The server sees the player's IP address when the game fetches the list.
- A list holds up to 48 KiB, over 350 IDs of 128 characters or over 1000 of 32. Drop IDs whose
  entitlements have expired.
- A withdrawable entitlement needs a game build with this feature; older builds reject it.
  Entitlements without it are unchanged and contact nobody.

Withdrawing stops the official game from opening the pack. It does not take back files someone
has already extracted, stop a modified game, or stop a clock turned back to before the list
expired.

### What protection cannot do

- The game does not contact any purchase service. The publisher decides who gets an entitlement.
- An entitlement without a revocation address cannot be withdrawn.
- Offline play cannot enforce immediate revocation, or stop a user from turning the system clock
  back.
- A running game holds the decrypted data in memory and on the GPU. Paging or a modified program
  can expose it.

Protected packs reduce accidental redistribution through the official tools. They do not stop
extraction by someone who controls the computer.

## The omsi-pack tool

Publishers and players use the `omsi-pack` command-line tool from the openOMSI repository:

| Command | What it does |
|---|---|
| `omsi-pack keygen <signing.pk8> <Publishers.json> <publisher-id>` | Creates a signing key and a trust file with its public key. Refuses to overwrite existing files. |
| `omsi-pack issue <pack.oopp> <signing.pk8> <pack-key.bin> <expires-unix> <entitlement.json> [--licence-id <id>] [--revocation-url <url> --revocation-key <hex> --revocation-id <id>]` | Issues an entitlement. A per-sale pack needs `--licence-id`, matching the manifest. |
| `omsi-pack build <folder> <out.oopp> <signing.pk8> <publisher-id> <pack-id> <version> [--encrypt <pack-key.bin>] [--licence-id <id>] [--author <name>]` | Packs a folder with `Vehicles` or `Sceneryobjects` in it. `--encrypt` creates the pack key and refuses to overwrite one. Skips dot files, `Thumbs.db` and `desktop.ini`; at most 64 MiB a file, 4096 files, 1 GiB. |
| `omsi-pack revocation-key <list-key.jwk>` | Creates the key that signs a list of withdrawn licences and prints its public half. Refuses to overwrite. |
| `omsi-pack unlock <pack.oopp> <entitlement.json> <Publishers.json>` | Verifies an entitlement and stores it in the system key store |
| `omsi-pack inspect <pack.oopp> <Publishers.json>` | Verifies a pack and shows its contents |

Only public keys belong in a player's `Publishers.json`. Signing keys stay with the publisher.

The byte-level pack format is described in `crates/omsi-pack/README.md` in the repository.

## Details

- Recognising which files of a map came from a pack (provenance) is a library feature for later
  tools. The game, the launcher and the editor do not use it yet: nothing writes `PackIndex` while
  playing, and exporting a map does not warn about publisher content.
- A tool that uses it keeps verified manifest snapshots in `PackIndex`. Each snapshot is checked
  against the current `Publishers.json` when used, so removing a key also removes recognition of
  that publisher's files.
- Installed revisions are read first. History past 1024 snapshots or 64 MiB of manifests
  is skipped with a warning. An installed revision that does not fit still fails closed. A
  snapshot left half-written by an interrupted write is ignored.
- An interrupted pack build can leave a `.omsi-pack-stage-<random>.tmp` folder beside the pack.
  It is never accepted as a pack and can be deleted.
- The map layer cache is not written for a map with `dependencies.json`, nor for a map whose
  layers were made while files of an encrypted pack were read. Other maps keep their cache, also
  with encrypted packs installed.
- Multiplayer session stores are sealed at rest but hold no publisher-protected content.
