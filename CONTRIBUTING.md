# Contributing to openOMSI

Thanks for helping! Please follow the [code of conduct](CODE_OF_CONDUCT.md). A few rules keep the
project healthy:

* **No original code or assets.** Never copy anything from an OMSI 2 installation into the
  repository - no textures, models, sounds, maps, scripts. Tests that need
  content read it from a local installation (`OMSI_ROOT`) and skip themselves without one.
* **Compatibility first.** A change must not break a stock map or a mod that worked. Run
  `cargo run --release -p omsi-check -- "/path/to/OMSI 2"` before and after larger changes.
* **No loss of performance.** A repeatable FPS loss is fixed before the merge, however small. How to
  measure: [docs/PERFORMANCE_TESTING.md](docs/PERFORMANCE_TESTING.md).
* **Outside data is not trusted.** Maps, mods and network messages can be broken or hostile. When you
  change a dependency, check it for known vulnerabilities (`cargo audit`).
* **One subject per pull request**, with a title that says what the player notices. Fixes and
  follow-ups of the same subject go into the same one.
* `cargo test --workspace` and `cargo build --release` must pass. The other checks CI runs are in
  [docs/REFACTOR_CHECKS.md](docs/REFACTOR_CHECKS.md#pull-request-checks).
* **Both launchers.** A change in `launcher/ui` is also made in the Swift launcher (`apple/`), or
  the pull request says why not.
* Code style: `rustfmt` defaults. No comments unless they are indispensable: one short line that
  says *why*, never what the code does.
* **Using an AI assistant?** It must follow [AGENTS.md](AGENTS.md), which most tools read by
  themselves. You are responsible for what you submit: read it and try it first.

## Pull requests

1. Work on a branch of your own (of your fork), never on `main`, and open a pull request
   against `main`. Unfinished work can be opened as a draft.
2. Fill in the template: what the player notices, how to test it, before/after screenshots
   if anything changes on screen (launcher or game), what could break.
3. The checks run on every push, and a Windows x64 test build is linked in a comment, so anyone
   can try the change before it is merged. Other systems are built when the change concerns them,
   or when a maintainer adds the label `ci:all-platforms`
   ([details](docs/VERSIONING.md#pull-request-test-builds)).
4. Wait for reviews and answer them. Maintainers review the code; players who try the test build
   may report problems too. Correct what is right in the same pull request, say what you changed,
   and give your reason when you disagree.
5. One maintainer other than the author approves it, and it is merged. Nothing is merged without
   that approval. Some parts need a second review: see [GOVERNANCE.md](GOVERNANCE.md).
6. Once merged, it is in the next **beta** a maintainer publishes, and players get it with the
   next stable release.

## Files and licences

* **New contributions are AGPL-3.0-only**, like the project license in `LICENSE`.
  Historical MIT notices are retained, and earlier MIT releases keep their terms. The few
  third-party files the game ships (the Inter fonts, the Material icons with their
  `LICENSE.txt`) keep their own licences; adding another - map data from OpenStreetMap
  (ODbL), CC-BY-SA pictures, other fonts or icon sets - needs the maintainers' agreement
  first. A format can be documented here and its real data published elsewhere (a release,
  a repository of its own, the mod itself).
* **No large files.** A file of a megabyte or more fails the PR checks. Screenshots and
  videos belong in the pull request's description, not in a commit; test data is small and
  made for the test.
* **No generated or downloaded content**: no builds, caches, converted textures or example
  maps.

## Translations

The interface texts are in [`crates/omsi-app/locales/app.yml`](crates/omsi-app/locales/app.yml),
the English reference, with the English text as the key. Each language has its own file beside
it, `app.<language>.yml` (`app.de.yml`, `app.pt-pt.yml`, ...), one line `"English": "translation"`
per text. A new text goes into app.yml and into every language's file; texts a language lacked
before may stay missing for now (`cargo test -p omsi-launcher-core --test translations -- --ignored`
lists them). `cargo test -p omsi-launcher-core --test translations` fails on a translation of a text
app.yml does not have. A pull request that changes the translations is checked automatically:

* a new text in app.yml must be translated in every `app.<language>.yml`;
* add or correct texts of your language; keep the placeholders (`%{packs}`, `{}`) of the key;
* do not remove a key or reword the English one - the code looks texts up by it;
* changing another contributor's existing translation is fine when it is a correction - say
  so in the description, the check lists every changed text for the reviewers.

## Issues

* **English only** - titles and text, so every contributor can read and search them. An
  issue in another language is closed automatically with a request to translate it, and
  opens again by itself once it is edited into English. Logs and game text can stay as
  they are.
* One problem or idea per issue, on the latest release. Questions go to the
  [Discord server](https://discord.gg/openomsi).
* New issues are sorted automatically: the form's "What is it about?" becomes an `area:`
  label and the issue gets a first milestone (a regression or a crash: v0.1.x), which the
  maintainers move when it fits better elsewhere. A crash report with the same panic as an
  open issue is closed as its duplicate - add what you were doing to that issue instead.
* **Security problems are not reported as issues**: see [SECURITY.md](SECURITY.md).

## Where things are

See the layout in the [README](README.md#repository-layout) and
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). File formats: [docs/FORMATS.md](docs/FORMATS.md).

## Releases

A maintainer publishes `main` as a **beta** (a GitHub pre-release) for testers; players only
get **stable** releases, which are betas the maintainers have tested and promoted, about once
a week. A published release is never
replaced: a fix is a new version. Maintainers bump `MAJOR.MINOR` in the `VERSION` file (in a
pull request), publish betas and promote them; everything else is automatic - see
[docs/VERSIONING.md](docs/VERSIONING.md).
