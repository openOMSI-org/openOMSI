# Dependency license review

Snapshot: [2da6454](https://github.com/openOMSI-org/openOMSI/tree/2da6454c9bca88f39f389439f3c08343142bb419).

Status: preliminary inventory; not release clearance.

| Lockfile | Package entries | Registry entries | Git entries |
| --- | ---: | ---: | ---: |
| Cargo.lock | 776 | 690 | 22 |
| launcher/src-tauri/Cargo.lock | 628 | 596 | 7 |
| site/package-lock.json | 8 | Not classified | Not classified |

The site lockfile records five MIT, one BSD-2-Clause, one BSD-3-Clause and one Python-2.0 package. These are metadata declarations, not verification of the complete license texts.

Rust lockfiles do not contain sufficient license metadata. Resolve each exact locked package and Git revision, collect license expressions and original notices, review target-specific feature graphs and identify what is actually shipped. Review Git dependencies (gpu-allocator, naga, oop-format, wgpu family and Tauri family) at their pinned revisions. Do not infer license from a repository name.

## Release gates

- Verify all dependency license expressions and applicable exceptions against AGPL-3.0-only.
- Review vendored assets and source separately, including openOMSI provenance.
- Preserve full applicable notices; an index alone is insufficient.
- Check AMD/NVIDIA SDK allowlists against actual packaging and resolve discrepancies in existing documentation.
- Inspect Windows archives/installers, Linux archives, Apple bundles, Android APKs, launcher and dedicated server/container artifacts for required notices and corresponding-source delivery.
- Verify AGPL section 13 where applicable.
- Add automated artifact checks after the packaging paths and required notice set are verified.

No complete dependency compatibility determination or artifact inspection has been performed yet.

## Static packaging findings

The release workflow previously copied LICENSE to desktop ZIPs and server ZIPs, but did not stage the central notice index. Android assets and the macOS app bundle lacked explicit project notice staging; the Docker runtime image lacked even the project LICENSE. This change stages known notices verbatim in desktop distributions, Android assets and the macOS bundle, and stages LICENSE and the consolidated NOTICE.md in the Docker image. The staging script now produces only LICENSE and a consolidated NOTICE.md containing the known source notices and contributor credits from CONTRIBUTORS.md; identical texts are included once with source references. Original source notices remain unchanged. Source-relative links refer to the repository. The Docker build copies the complete /out directory to /opt/openomsi, including both files. Removed mX-only components are excluded; the retained wgpu FSR1 notice remains mandatory.

Windows CRT, WebView2, Android libc++ and other native runtime terms also require verification. No final artifact has been inspected yet.

## Resolved metadata evidence

The [inventory run](https://github.com/openOMSI-org/openOMSI/actions/runs/47010126753) at cf18877 succeeded. It resolved 775 game packages and 628 launcher packages; each had two packages without a declared license expression: omsi-net 0.1.0 (local workspace crate, missing license inheritance) and unrar-rs 0.16.9 (declares a LICENSE file instead). The former is corrected by inheriting the workspace license; the latter requires inspection of its exact license and native code terms. Metadata includes MPL-2.0, Unicode-3.0, CDLA-Permissive-2.0 and optional LGPL alternatives, among other expressions. This is not a determination of compatibility or a complete notice collection. Android build succeeded at cf18877, but the final APK contents have not been inspected. The consolidated bundle requires fresh CI validation.


## Remaining dependency review

`unrar-rs 0.16.9` is used by the launcher to read and extract RAR archives. Its license file and native-code terms still require review; the inventory records this as an unresolved dependency check.

Steam authorization and behavior changes are handled in a separate pull request. This attribution change does not suspend authentication, downloads or presence. mX-only components and removed integrations are outside this notice bundle. The institutional-representation policy is also outside this PR; GOVERNANCE.md remains unchanged.

The inventory reports declared metadata and uploads it for review. An `UNDECLARED` expression is a review finding, not an automatic failure: packages may supply a separate `license_file`. It does not certify compatibility or replace the complete third-party license collection required for a release.
