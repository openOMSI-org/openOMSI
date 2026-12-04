# Native Steam download suspension

Merge order: **#4586 (attribution) → this PR → #4589 (mX removal)**. Each PR targets main and is intended for its own squash merge.

Native QR sign-in, saved-token sessions, entitlement queries and content downloads are temporarily disabled pending Valve authorization. The Setup page shows the reason before offering authentication; stale launchers and direct API/CLI calls are also blocked before network connections or job creation. The native client code stays available for future reactivation.

Players can continue to install OMSI 2 with the official Steam client and select the resulting local installation in Setup. Local folder import, library discovery and Steamworks presence are unchanged; this hold concerns the alternative native content client.

The availability constant in `crates/omsi-steam/src/lib.rs` is deliberately not a user preference or environment override. After the required authorization, change it in a reviewed PR, replace the suspension regression with enabled-flow checks, and validate QR sign-in, saved sessions, entitlements, cancellation and resumable downloads before reactivation. No authorization has been assumed here.
