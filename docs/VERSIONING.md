# Versioning and releases

What openOMSI's version numbers mean, which release channel you get, and how maintainers cut a
release. Players need the first two sections; the rest is for maintainers.

## Version numbers

A version is `MAJOR.MINOR.PATCH`, for example `1.2.17`.

| Part | Where it comes from |
| --- | --- |
| `MAJOR` | First number in the `VERSION` file, changed by hand |
| `MINOR` | Second number in `VERSION`, changed by hand |
| `PATCH` | Counted automatically: one more than the last release tagged `v<MAJOR.MINOR>.*`, or `0` if there is none |

- Releases normally have no gaps. After `1.2.16` the next release is `1.2.17`, however many commits lie between. Patch `67` is reserved and skipped: `1.2.66` is followed by `1.2.68`.
- A commit that already has a release keeps its version.
- `PATCH` restarts at `0` when `VERSION` changes: after `1.1.23`, the first release with `VERSION` set to `1.2` is `1.2.0`.
- A build of a commit without a release shows the number the next release will get.
- A pull request's test build shows `<version>-pr<number>`, for example `0.1.1313-pr1192`.

You see the version in the launcher's side bar, in `game.log`, in crash reports and with
`openomsi --version`.

## Release channels

| Channel | What it is | Who gets it |
| --- | --- | --- |
| **Stable** (default) | A beta that maintainers tested and promoted | Everyone else. The updater, the start guard, the website's Download page, `releases/latest` and the README badge only see stable releases. |
| **Beta** | A build of `main` started by a maintainer, published as a GitHub pre-release | Testers |

To switch channel:

1. Open the launcher's **Settings → General → Updates**.
2. Set **Update channel** to **Beta (for testers)** or **Stable**.

The launcher looks for an update again at once.

- On Beta, the updater offers the newest release (beta or stable) that has a file for your
  computer and is not marked as broken. **Choose a version…** also lists betas, marked *Beta*.
- Back on Stable, an installed beta stays until a newer stable release comes out, or until you
  pick an older one in **Choose a version…**.
- If your installed version is marked as broken, the updater can offer the current stable
  release even when it is older, back to 0.3.60, the first signed one. With automatic updates on,
  it installs when the game is closed.

The website has a separate Betas download page. When no beta is newer than stable, it links
back to the stable download instead of offering an older build.

## Cutting a release

### Start a new MAJOR.MINOR

Change the one line in `VERSION` in a pull request, like any other change:

```bash
git switch -c version-1.2 && echo 1.2 > VERSION
git commit -am "Version 1.2" && git push -u origin version-1.2
```

`scripts/version.sh` prints the version of the checked-out commit. The build
(`crates/omsi-platform/build.rs`) uses the same rule; CI passes the result in `OPENOMSI_VERSION`.

### Check the traffic

Before a beta that changes the AI traffic, compare it with the last release on a computer with
OMSI 2 (CI cannot: the maps are OMSI 2's):

```bash
python3 scripts/traffic-gate.py --base <last release's openomsi> --new <this build's openomsi> \
    --root "/path/to/OMSI 2" --out <new folder>
```

It drives both builds through Berlin-Spandau and Grundorf with the same seeds
(`scripts/traffic-compare.py`) and ends with status 1 when cars stand longer, wait for each other
in circles, brake hard, give up, drive into each other, run red lights or cover less road, by more
than 10 % and by more than chance. Do not publish on a failure without knowing why. Runs already in
`--out` are used again, so give every build a new folder.

### Publish a beta

A push to `main` runs the tests and builds Windows x64. When the last build of every platform is
six hours old or more, or failed, the push builds them all. A schedule does the same for a last
push that nothing followed, but GitHub starts it hours late. None of them publishes anything. A
push waits for the build of the one before it, and only the newest waiting push is built.

1. Open **Actions → Release → Run workflow** on GitHub and run it from `main`
   (or `gh workflow run release.yml --ref main`).
2. The workflow (`.github/workflows/release.yml`) works out the version with `scripts/version.sh`.
3. It builds Windows x64 and ARM64, macOS (Apple silicon and Intel), Linux x64 and ARM64 and
   Android, and packs the dedicated server from the Linux and Windows builds.
   When a build of `main` already made this version of that commit, its files are published
   instead (waiting for that build if it still runs), and nothing is built twice. Commits since
   then that only change `CHANGELOG.md` or the documentation do not matter
   (`scripts/release/find-build.sh`).
4. It puts the files into a draft release, which only maintainers see, and waits.
5. Try the files of the draft (the run's summary links to it). Its notes can be edited there too.
6. In the run, press **Review deployments**, tick `publish-release`, then:
   - **Approve and deploy**: the draft becomes the pre-release `v<version>`, tagged on that commit.
   - **Reject**: nothing is published and the number stays free. The next release replaces the draft.

One of the reviewers of the `publish-release` environment has to approve (**Settings →
Environments**). Without an answer the run ends after 30 days, unpublished. Another release
started meanwhile waits for that answer.

The release carries:

| Files | Platforms |
| --- | --- |
| `openOMSI-<version>-<os>-<arch>.zip` | `windows-x64`, `windows-arm64`, `macos-arm64`, `macos-x64`, `linux-x64`, `linux-arm64` |
| `openOMSI-<version>-windows-<arch>-setup.exe` | Windows installers (x64, ARM64), built with NSIS |
| `openOMSI-<version>-windows-<arch>-innosetup.exe` | Optional Windows installers (x64, ARM64), built with Inno Setup |
| `openOMSI-<version>-macos-<arch>.dmg` | macOS disk images (arm64, x64) |
| `openOMSI-<version>-android-arm64.apk`, `openOMSI-android.apk` | Android |
| `openOMSI-<version>-server-<os>-<arch>.zip` | Dedicated server: `linux-x64`, `linux-arm64`, `windows-x64`, `windows-arm64` |
| `openOMSI-<version>-manifest.json`, `openOMSI-<version>-manifest.json.sig` | The signed manifest (see [Signed updates](#signed-updates)) |
| `SHA256SUMS` | SHA-256 of every file above |

The release notes come from this version's section of `CHANGELOG.md` (`scripts/release-notes.sh`).

The `-setup.exe` is the default Windows installer. The `-innosetup.exe` files are only built when
the workflow's **innosetup** input is selected; both install the same files in the same per-user
folder, so only one of them should be used on a computer.

The workflow has an **only** input (`windows`, `macos`, `linux` or `android`) to release a beta
of one platform, for a fix only that platform needs. Such a beta never gets the other
platforms' files, so it cannot be promoted.

For an Android correction between full versions, choose **only: android** and fill in
**Android-only hotfix summary** (`android_hotfix_notes`). The first hotfix after 0.3.60
appears on GitHub as **openOMSI 0.3.60a (Android)**. Its tag and app version use
`0.3.60.1` so existing Beta updaters can order it between 0.3.60 and 0.3.61. Further
hotfixes increment the fourth number. The next full release is still 0.3.61. The hotfix
uses the release APK signing key and the usual signed update manifest.

### Promote a beta to stable

When a beta has been tested and nothing blocks it (about once a week, sooner for an urgent fix):

1. Open **Actions → Promote a beta → Run workflow** from `main`.
2. Enter the beta's version, for example `0.2.55`.

The beta becomes the stable release as it is: same tag, same files, same SHA-256. Nothing is
built again. Its notes are rewritten to list every change since the previous stable release.

Only a beta that meets all of these can be promoted:

- published from `main`;
- newer than the current stable release;
- has the files of every platform;
- not listed in `release/health.json`.

The workflow (`.github/workflows/promote.yml`) reads `release/health.json` and `CHANGELOG.md`
as they are on `main` at that moment, whatever branch it is started from.

### A published release never changes

- The release job refuses a version that already exists, whose tag names another commit, or
  whose commit is older than the last release.
- It never moves a tag or replaces a file. Tags are never deleted: the next version is counted from them.
- A mistake is fixed with a new commit, and so a new version.
- The repository's *immutable releases* setting makes GitHub enforce this too.

To check a download by hand:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

The launcher's updater checks each download against the release's signed manifest (below);
the SHA-256 GitHub's API lists for the file must agree with it.

### Signed updates

Every release carries `openOMSI-<version>-manifest.json`: each file's size and SHA-256, and for
each archive the SHA-256 of every file in it (`scripts/release/make-manifest.py`). The release
job signs it with Ed25519 (`openOMSI-<version>-manifest.json.sig`, 64 bytes in hex) using the
secret `OPENOMSI_UPDATE_SIGNING_KEY` of the environment `signing`, a PEM private key, and checks the signature
against the public key built into the programs (`UPDATE_KEY` in
`crates/omsi-platform/src/updater/signed.rs`). Without the secret, or with a key that does not
match, the release job stops before anything is published.

The updater installs a release from 0.3.60 on (the first signed one) only when:

1. the manifest is there and its signature holds against the built-in key;
2. it names that version and this platform's file, with the size and SHA-256 GitHub lists;
3. the downloaded file matches it;
4. every file unpacked from it is listed with its SHA-256, and every listed file is there.

Then the files are swapped in as before (the old ones set aside, put back on any failure, the
new program's self-test first). This holds when the GitHub API cannot be reached too: the
manifest is then fetched from github.com by its name. It holds as well when going back to an
older stable release (when the installed one is listed as broken). One made before 0.3.60 has no
manifest: it is never offered, only installed when the player picks it in **Choose a version…**,
and needs GitHub's SHA-256. The dedicated server's `update` checks the manifest the same way.

To make a new key pair (replacing the key means a release with the new public key first,
signed with the old one):

```bash
openssl genpkey -algorithm ed25519 -out update-signing-key.pem
openssl pkey -in update-signing-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64
```

The second command prints the public key for `UPDATE_KEY`; the PEM file's text goes into the
secret `OPENOMSI_UPDATE_SIGNING_KEY` of the environment `signing` (Settings, Environments). Keep the
private key out of the repository.

Before any update replaces the program, the new one must pass `openomsi --self-test` (it
starts, prints its version and exits). A release that cannot even load on a computer is
refused there and never offered again.

## Pull request test builds

Pull requests run the tests on Linux and Windows and build Windows x64, without publishing.

- macOS (Apple silicon), Linux x64 and Android are built too when the pull request changes the
  dependencies, the build scripts or code of one system (`target_os`, `cfg(windows)`...).
- The label `ci:all-platforms` builds all seven platforms: add it, then push or choose
  **Re-run all jobs** on the *Release* run.
- Every push to `main` runs the tests and builds Windows x64; the first one after six hours,
  or after a build of all seven that failed, builds all seven.

- `.github/workflows/pr_builds.yml` comments on the pull request with a download link per
  platform through [nightly.link](https://nightly.link) (no GitHub account needed), and
  updates the comment on every push. The files are kept for 14 days.
- The version is `<version>-pr<number>`. The updater never offers a release to a test build,
  so it stays until you delete it.
- The Android build is a separate app, *openOMSI PR #N* (`org.openomsi.game.pr`). It installs
  beside the release and shares its `openOMSI` folder.

Build output never goes into the repository (`target/` and `dist/` are ignored).

## Handling a broken release

The start guard (see [Architecture](ARCHITECTURE.md)) heals a release that crashes or hangs
at start on its own: it installs a newer release, or puts the previous version back.

For a release that starts but is broken otherwise (saves, physics, a crash a minute in):

1. List it in `release/health.json` on `main`:

   ```json
   { "bad": ["0.2.31"], "message": "0.2.31 loses the timetable after a stop" }
   ```

2. Push the fix and promote its beta as soon as it is checked, so players without a working
   previous build can update.
3. Take the version off the list once nobody runs it any more.

What players see:

- Every start of a listed version notes it.
- On the next start, the guard tries the updater's candidate, then the locally kept previous
  version if there is one, and tells the player why.
- The guard installs the replacement even when automatic updates are off. A download of an
  older stable build needs the archive's SHA-256 from the GitHub API and passes the same
  self-test as a normal update.
- The list is read from GitHub with a short timeout.

See [Troubleshooting](TROUBLESHOOTING.md) for what players can do themselves.

## The website

The website (https://openomsi.org/) lives in its own repository, [openOMSI-Website](https://github.com/openOMSI-org/openOMSI-Website).
It is built from the Markdown files in `docs/` here. `.github/workflows/website.yml` asks it to
rebuild when `docs/` or the logos change on `main`, and on every release event.

- A documentation change is one edit in `docs/`. The build splits long documents into
  chapters, makes the menu, the search index and the links, and fails on a broken link.
- The Download page offers the latest stable release. Betas have their own page with the same
  platform cards and install steps.
- The release history has separate Stable and Betas lists. Auxiliary asset packs appear in neither.
