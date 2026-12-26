# Native Steam download suspension

> **Status (2026-12-13):** downloads are enabled again on `main` (`CONTENT_DOWNLOADS_ENABLED = true` in `crates/omsi-steam/src/lib.rs`, commit `27a2540e8`); see *Proposed reactivation* below. The rest of this page describes the suspension as it was.

Merge order: **#4586 (attribution) → this PR → #4589 (mX removal)**. Each PR targets main and is intended for its own squash merge.

Native QR sign-in, saved-token sessions, entitlement queries and content downloads are temporarily disabled pending Valve authorization. The Setup page shows the reason before offering authentication; stale launchers and direct API/CLI calls are also blocked before network connections or job creation. The native client code stays available for future reactivation.

Players can continue to install OMSI 2 with the official Steam client and select the resulting local installation in Setup. Local folder import, library discovery and Steamworks presence are unchanged; this hold concerns the alternative native content client.

The availability constant in `crates/omsi-steam/src/lib.rs` is deliberately not a user preference or environment override. After the required authorization, change it in a reviewed PR, replace the suspension regression with enabled-flow checks, and validate QR sign-in, saved sessions, entitlements, cancellation and resumable downloads before reactivation. No authorization has been assumed here.

## Proposed reactivation (2026-12-11)

The project maintainer requested reactivation following informal community consultation. This is not written authorization from Valve or a legal determination. The existing account authentication and entitlement checks remain mandatory; do not add support for modified Steam libraries, ownership spoofing or unauthorized content. The source-level availability switch remains in place so maintainers can suspend the client again if requested by Valve or if a security issue is identified. Official Steam installation and local import remain available independently.

Before release, validate QR approval, saved-session handling, owned versus unowned depots, cancellation, resumable downloads, and error handling on supported platforms. Do not log credentials, QR secrets or session tokens. Review applicable Valve terms and respond promptly to any Valve request. No live-account or download test is implied by this change.
