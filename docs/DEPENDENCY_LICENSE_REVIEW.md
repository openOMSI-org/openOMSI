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
