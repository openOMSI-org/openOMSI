# Security

## Reporting a vulnerability

Please do not open a public issue for a security problem. Report it privately through
GitHub instead: **[Report a vulnerability](https://github.com/openOMSI-org/openOMSI/security/advisories/new)**
(the *Security* tab of the repository). Only the maintainers see it.

Say what is affected, how to reproduce it, and what an attacker could do with it. A small
example (a file, a request, a log) helps a lot. The maintainers are volunteers: we aim to
answer within a week, keep you posted while it is fixed, and credit you in the advisory if
you want.

## Supported versions

Only the latest stable release. The game updates itself, so fixes are not backported to
older builds; a security fix is promoted from beta to stable as soon as it is checked,
without waiting for the weekly release.

## What counts

Examples of what we want to hear about:

* the **multiplayer and dedicated server**: a client that can crash or take over a server
  or another player's game, get past the admin password or the vehicle list, or read files
  from the host;
* **content files**: a map, vehicle, script or archive that makes the game read or write
  files outside the game's folders, or run code, just by being loaded;
* the **launcher's updates and downloads**: anything that could make it install something
  that is not an openOMSI release;
* a **plugin that breaks out of its sandbox**: one that reaches files, the network or programs
  beyond the permissions it declares, or gets full access without the player allowing it;
* the project's **online services** (`services/`, the multiplayer relay): reading or changing
  other players' data, or signing in as somebody else;
* the crash reporter or the logs sending or showing more than they say (passwords, tokens,
  personal paths beyond the user name).

Not a vulnerability: harm done by a plugin the player gave full access, or by an OMSI plugin's
DLL - these run with the player's rights by design, so allow only plugins you trust - and a content file that only makes the game
crash, which is a normal bug and goes into an [issue](https://github.com/openOMSI-org/openOMSI/issues/new/choose).
