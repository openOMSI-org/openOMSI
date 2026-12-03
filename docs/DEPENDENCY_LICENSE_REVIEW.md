# Dependency license review

Snapshot: [2da6454](https://github.com/openOMSI-org/openOMSI/tree/2da6454c9bca88f39f389439f3c08343142bb419).

Status: preliminary inventory; not release clearance.

| Lockfile | Package entries | Registry entries | Git entries |
| --- | ---: | ---: | ---: |
| Cargo.lock | 776 | 690 | 22 |
| launcher/src-tauri/Cargo.lock | 628 | 596 | 7 |
| site/package-lock.json | 8 | Not classified | Not classified |

The site lockfile records five MIT, one BSD-2-Clause, one BSD-3-Clause and one Python-2.0 package. These are metadata declarations, not verification of the complete license texts.

Rust lockfiles do not contain sufficient license metadata. Resolve each exact locked package and Git revision, collect license expressions and original notices, review target-specific feature graphs and identify what is actually shipped. Review Git dependencies (gpu-allocator, mX family, naga, oop-format, wgpu family and Tauri family) at their pinned revisions. Do not infer license from a repository name.

## Release gates

- Verify all dependency license expressions and applicable exceptions against AGPL-3.0-only.
- Review vendored assets and source separately, including OpenOMS provenance.
- Preserve full applicable notices; an index alone is insufficient.
- Check AMD/NVIDIA SDK allowlists against actual packaging and resolve discrepancies in existing documentation.
- Inspect Windows archives/installers, Linux archives, Apple bundles, Android APKs, launcher and dedicated server/container artifacts for required notices and corresponding-source delivery.
- Verify AGPL section 13 where applicable.
- Add automated artifact checks after the packaging paths and required notice set are verified.

No complete dependency compatibility determination or artifact inspection has been performed yet.

## Static packaging findings

The release workflow previously copied LICENSE to desktop ZIPs and server ZIPs, but did not stage the central notice index. Android assets and the macOS app bundle lacked explicit project notice staging; the Docker runtime image lacked even the project LICENSE. This change stages known notices verbatim in desktop distributions, Android assets and the macOS bundle, and stages LICENSE and the consolidated NOTICE.md in the Docker image. The staging script now produces only LICENSE and a consolidated NOTICE.md containing the known source notices and contributor credits; identical texts are included once with source references. Original source notices remain unchanged. Source-relative links refer to the repository.

Steam redistributables are present in assets/steam_redist and require separate redistribution and license review. Windows CRT, WebView2, Android libc++ and other native runtime terms also require verification. No final artifact has been inspected yet.

## Resolved metadata evidence

The [inventory run](https://github.com/openOMSI-org/openOMSI/actions/runs/47010126753) at cf18877 succeeded. It resolved 775 game packages and 628 launcher packages; each had two packages without a declared license expression: omsi-net 0.1.0 (local workspace crate, missing license inheritance) and unrar-rs 0.16.9 (declares a LICENSE file instead). The former is corrected by inheriting the workspace license; the latter requires inspection of its exact license and native code terms. Metadata includes MPL-2.0, Unicode-3.0, CDLA-Permissive-2.0 and optional LGPL alternatives, among other expressions. This is not a determination of compatibility or a complete notice collection. Android build succeeded at cf18877, but the final APK contents have not been inspected. The consolidated bundle requires fresh CI validation.


## Steam and RAR review — December 3, 2026

- Steam presence: `steamworks 0.13.1` / `steamworks-sys 0.13.0`, initialized with OMSI 2 App ID 252530 in both app implementations. Desktop build scripts distribute Valve redistributables. No binary modification was identified; original hashes and the applicable SDK agreement have not been verified. The SDK access agreement grants conditional, nontransferable redistribution rights. Confirm authorization of the current distributor and use of the third-party App ID; AGPL compatibility remains unresolved.
- Steam content download: [PR #4497](https://github.com/openOMSI-org/openOMSI/pull/4497) introduced a separate native Rust client, `omsi-steam`, with QR authentication, account entitlement queries and Valve CDN downloads. It does not depend on Steamworks or SteamCMD. Steam Subscriber Agreement section 2.G restricts protocol emulation without written consent, subject to applicable exceptions. Account ownership alone is not authorization for a third-party client. Obtain written clarification or suspend this integration in public builds; retain legitimate local installation import. Review token storage and account safety separately.
- UnRAR: `unrar-rs 0.16.9` is used in launcher-core install.rs and install/source.rs for opening and extracting RAR archives. No RAR creation or compression implementation was identified; ZIP creation uses a separate crate. The exact upstream license file and its additional restrictions require review against AGPL before release. Consider a compatible replacement if unresolved.
- NVIDIA: retain existing opt-in direct vendor download and original terms; no new compatibility claim.
- These are release-review findings, not a grant of rights or a legal determination. The alternative Steam content client is temporarily blocked at its connection entry point in this PR. Existing local imports and Steam Presence are separate. UI messaging and release artifact validation remain required before integration.

Official references:
- https://store.steampowered.com/subscriber_agreement/
- https://partner.steamgames.com/documentation/sdk_access_agreement/
- https://partner.steamgames.com/doc/sdk/uploading/distributing_opensource
