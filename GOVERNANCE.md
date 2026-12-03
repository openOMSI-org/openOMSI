# Governance

How openOMSI is run: who maintains it, how a change gets in, and how releases reach
players. Changes to these rules are made like any other change, by a pull request.

## People

The official GitHub organization is [openOMSI-org](https://github.com/openOMSI-org).
Following the leadership transition on 1 December 2026, the organization is
administered by [@isaacsa2](https://github.com/isaacsa2).

| Role | Who | What they do |
| --- | --- | --- |
| Organization owner | [@isaacsa2](https://github.com/isaacsa2) | organization and repository administration, access control, security policies and overall project governance |
| Lead developers | [@isaacsa2](https://github.com/isaacsa2), [@thibautgnt](https://github.com/thibautgnt) | coordinate technical decisions, review changes, plan releases and oversee the development roadmap |
| Maintainers | contributors with granted write access | review pull requests, triage issues and carry out authorized release duties |
| Contributors | anyone | issues, pull requests, translations, testing betas |

Administrative and maintainer privileges are granted explicitly through GitHub.
A former role, contributor status or mention in a document does not itself grant
access. Access should follow the principle of least privilege.

The original openOMSI codebase was created by usonskyyyy. This historical credit
and the attribution of other contributors remain unchanged by the leadership transition.

## Institutional representation

Official project statements and administrative decisions are made by the organization
owner or explicitly authorized representatives within their assigned roles. Former
administrative roles do not confer ongoing authority to speak for the current
administration. This policy does not restrict anyone's lawful exercise of their
individual intellectual property rights or imply a transfer of those rights.

Legal and licensing concerns may be directed to the current administration through
the official organization. Preserve relevant notices and records, and seek appropriate
review before making claims on behalf of third-party rights holders.

## Development priorities

Stability first. Compatibility always. Performance by design. Features when ready.

The current roadmap prioritizes bug fixes, memory and frame-time stability,
compatibility with low-memory GPUs, and stabilization of the established wgpu
renderer before major gameplay expansion. The experimental mX renderer is planned
for removal in the next update to reduce duplicated maintenance and validation
work. Historical attribution and applicable license notices remain preserved. Architecture and OMSI compatibility improvements,
traffic and passenger simulation, and the dedicated-server track follow the
published roadmap and their technical dependencies. Multiplayer security and
dedicated-server work may proceed in parallel with stabilization.

Roadmap dates are planning estimates, not release commitments. Technical approval
and the decision to schedule a merge are separate: a sound contribution can be
approved while its integration waits for the appropriate development phase.

## How a change gets in

1. Every change, a maintainer's included, goes through a pull request: nobody pushes to `main`
   directly.
2. Each pull request gets test builds for Windows, macOS, Linux and Android (linked in a
   comment), so it can be tried before it is merged.
3. It is merged when its checks are green and **one maintainer other than the author** has
   approved it, with every review conversation resolved. A red check is fixed before merging,
   even where GitHub would allow the merge. Confirmed infrastructure failures and failures
   inherited from `main` do not, by themselves, justify a technical Request Changes review.
   A branch that is behind `main` is not, by itself, a code defect. Required checks and
   integration conflicts must still be addressed before merging.
   [`.github/CODEOWNERS`](.github/CODEOWNERS) defines automatic review requests; actual
   reviewer authority depends on current repository access.
4. For a change to one of these, the author also asks a **second** maintainer to look at it
   when one is available: the release and update workflows (`.github/workflows/`,
   `scripts/release-notes.sh`, the updater), the online protocol, the formats of saves and
   settings, and anything security related.
5. `main` must always be good enough to ship. Work that is not finished stays in a draft pull
   request, or comes in switched off behind a setting. High-impact changes also require
   appropriate runtime or regression validation; green CI alone is not sufficient.

## Releases

A maintainer publishes `main` as a beta by hand (**Actions → Release → Run workflow**), and
players get stable releases only (see [docs/VERSIONING.md](docs/VERSIONING.md)). A maintainer
promotes a beta, about once a week, when:

* it has been on the Beta channel for a few days, or testers have tried it on the platforms
  it changes (Windows, macOS, Linux, Android);
* no regression found in it is still open;
* `CHANGELOG.md` has its section, and says so when online play needs the new version on
  every computer;
* it is promoted from `main` (**Actions → Promote a beta → Run workflow**).

A fix for a security problem or a crash that many players hit is promoted as soon as it is
checked, without waiting for the week. A stable release that turns out broken is listed in
[`release/health.json`](release/health.json), and the fix is released as a new version: a
published release is never replaced.

## Security

Security problems are reported privately, never as issues: see [SECURITY.md](SECURITY.md).
The pull request that fixes one is looked at by a second maintainer when one is available, and
the fix is promoted to stable without waiting for the week.

## Decisions and disagreements

Most decisions are made in the pull request or the issue itself. When maintainers disagree,
the discussion moves to the team's Discord channel. Lead developers coordinate technical
decisions; the organization owner is responsible for administrative and governance decisions.
A decision that changes how the project is run is written down here.

## Becoming a maintainer

A contributor who has had several pull requests merged and reviews others' work can be
proposed by a maintainer. The lead developers agree, and the organization owner or an explicitly authorized
administrator grants the appropriate access.
