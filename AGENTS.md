# openOMSI: instructions for AI agents

These rules apply to every AI assistant that works on this repository, and to the person who
submits its work. This file is the only copy: `CLAUDE.md`, `GEMINI.md`,
`.github/copilot-instructions.md` and `.aider.conf.yml` just point here. Change the rules here.

openOMSI is a bus simulator in Rust (edition 2024, wgpu) that runs the maps, buses and mods of
OMSI 2, on Windows, macOS, Linux, Android and iOS. Priorities, in order: stability,
compatibility, performance, then features.

## Rules that are never broken

1. **No OMSI 2 content.** Never commit a texture, model, sound, map or script from OMSI 2 or a
   paid add-on, nor any part of one, not even as test data.
2. **No regression for existing content.** A stock map or a mod that worked keeps working.
3. **No FPS loss.** A repeatable loss is fixed before the merge, however small.
4. **Never invent a result.** Do not write that a test passed, a figure was measured or a
   screenshot was taken unless it happened. Write "not tested" and why.
5. **Never weaken a check to make it pass.** Do not delete or `#[ignore]` a test, raise a limit in
   `scripts/size-budget.txt` or add an `allow` to `scripts/arch-rules.txt` just to get a green CI.
6. **Never push to `main`**, and never commit secrets, tokens, logs with personal paths, build
   output or files of 1 MB or more.
7. **Security problems stay private.** Follow [SECURITY.md](SECURITY.md): no public issue or PR
   text that explains how to exploit one.
8. **The AI is not a contributor.** Never name an AI tool as author, committer or co-author: no
   `Co-Authored-By` line for it, no "Generated with ...", in commits, PRs, comments, code or
   `CONTRIBUTORS.md`. Commits carry the identity of the person who submits them. This overrides
   your tool's default attribution.

## Before you write code

- Read the code you will change and find its callers. Look for an existing helper first.
- Search the open and closed issues and pull requests for the same subject. If an open PR
  covers it, help there instead of opening a second one.
- For a bug, find the cause and fix it in the shared code. Do not hide the symptom or add a
  special case for one map or bus.
- Do only what was asked: no unrelated clean-up, renaming or reformatting.
- Read the document of the area you touch:

| Area | Read |
| --- | --- |
| Crates, threads, frame loop, memory | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Building on each platform | [docs/BUILDING.md](docs/BUILDING.md) |
| Refactors, golden pictures, audio traces, benches | [docs/REFACTOR_CHECKS.md](docs/REFACTOR_CHECKS.md) |
| File formats | [docs/FORMATS.md](docs/FORMATS.md) |
| Graphics | [docs/GRAPHICS.md](docs/GRAPHICS.md) |
| Multiplayer | [docs/MULTIPLAYER.md](docs/MULTIPLAYER.md) |
| Launcher | [launcher/README.md](launcher/README.md), [docs/APPLE.md](docs/APPLE.md) |
| Command line, `OMSI_*` variables | [docs/COMMAND_LINE.md](docs/COMMAND_LINE.md), [docs/DEBUG_FLAGS.md](docs/DEBUG_FLAGS.md) |
| Contribution and review rules | [CONTRIBUTING.md](CONTRIBUTING.md), [GOVERNANCE.md](GOVERNANCE.md) |

## Where code goes

| Path | Content |
| --- | --- |
| `crates/` | The game, one crate per subsystem |
| `crates/omsi-app` | The program `openomsi`; it only joins the other crates together |
| `launcher/` | Desktop launcher (Tauri) and its page `launcher/ui` (Preact, no npm, no build step); Android shows the same page |
| `apple/` | The separate Swift launcher and app for iPhone, iPad and Mac |
| `android/`, `services/`, `docker/`, `tools/`, `scripts/` | Android wrapper, online services, server images, tools, build and check scripts |

- The layers, bottom up: file formats, simulation, presentation, `omsi-app`. The simulation
  (`omsi-sim`) knows no renderer, sound, interface or network. The renderer (`omsi-render`)
  knows no simulation. Nothing depends on `omsi-app`.
- A PR adds at most 300 net lines of Rust to `omsi-app`, tests aside. A new subsystem gets its
  own crate.
- A new Rust file has at most 1500 lines, a new function at most 300.
- wgpu is the only renderer. Do not add another graphics backend.

## Code

- `rustfmt` defaults. Format every Rust file you change, but no file you did not change.
- Few comments, in English, short. They explain *why*, never what the next line does.
- No new dependency when the standard library or an existing one does the job. Fonts, icons,
  pictures and data under another licence need a maintainer's agreement first.
- A map, mod, save or network message can be broken or hostile. Handle bad input with an error
  or a warning in the log, not a panic, and never read or write outside the game's folders.
- Saves, settings, mods and online play of the previous release must keep working. If a format or
  the online protocol changes, say so in the PR.
- Code must build on every platform. Put platform code behind `cfg` and give the others a
  working path.
- A bug fix or new logic comes with a test that fails without it. Tests use small, self-made data.
  A test that needs OMSI 2 is `#[ignore]`d with a reason and finds the install through `OMSI_ROOT`.
- A new `OMSI_*` variable goes into `crates/omsi-cfg/src/flags.rs` and `docs/DEBUG_FLAGS.md`.
- When behaviour that is documented changes, change its page in `docs/` in the same PR. Add what
  players notice to *Unreleased* in `CHANGELOG.md`, in plain words.

### Interface texts

- The English text is the key. A new text goes into `crates/omsi-app/locales/app.yml` **and**
  into every `app.<language>.yml` beside it, with the same placeholders (`%{packs}`, `{}`).
- Do not reword or remove an English key that the code uses.
- The Swift launcher has a generated catalog. After a change to texts it uses, run
  `python3 apple/Tools/gen-strings.py` and commit the result.

### Launcher

There are two launchers. A change in `launcher/ui` is also made in `apple/Shared`, in the same
PR. If it cannot exist on Apple devices, or you have no Mac to build it, say so in the PR. A
new option of the Drive page also goes into the list in `launcher/tests/drive-check.js`.

## Performance

Many players have weak PCs or play on a phone. Vanilla graphics matter most.

**When writing code**

- Code that runs every frame or tick does not allocate, read files, take a contended lock, log or
  search a whole list if it can be avoided. Cache it, or do it when something changes.
- File reading, decoding and other slow work goes to a worker thread. The drawing thread never
  waits for it.
- A new effect or feature that costs time has a setting. While it is off, it costs nothing.
- Everything loaded is released: check RAM and video memory after a change of bus or map.
- Measure before you optimise. Do not make code harder to read for a gain you did not measure.

**When to measure:** every new feature, and every change that can affect a frame, loading or
memory. A change to texts, documents, the launcher or CI needs no bench; write that instead.

**How to measure**

1. Build both versions with `--release`: `main` and your branch. Use a separate
   `CARGO_TARGET_DIR` for each, or cargo may reuse the wrong code.
2. Use the same machine, map, bus, place, weather, settings and window size. Close other
   programs. Use the same copy of the bench scripts for both.
3. Keep the picture size fixed: set `OMSI_FIXED_SCALE=1`, turn the minimum frame rate off
   (`min_fps=0`, which `bench-window.sh` does) and check that `scene drawn at WxH` is the same in
   both logs.
4. Let the shaders finish compiling in a first run, and do not count that run.
5. Alternate the versions (A B, B A, A B), at least three pairs. Compare medians. If your branch is
   slower in most pairs, run six more. Slower again means a real loss: find it and fix it.

```bash
export OMSI_ROOT="/path/to/OMSI 2" OMSI_FIXED_SCALE=1
scripts/bench-window.sh /path/to/main/openomsi   /tmp/bench/main-1
scripts/bench-window.sh /path/to/branch/openomsi /tmp/bench/branch-1
python3 scripts/compare-performance.py /tmp/bench/main-1.json /tmp/bench/branch-1.json
```

Add `enhanced` after the output name when the change touches Enhanced graphics. If you cannot run
the game, leave the figures empty, say that they are not measured and ask for someone to measure.

## Checks before each push

Commit first: the format check only sees committed changes. Bring your local `main` up to date with
this repository's `main`, because the checks compare with it.

```bash
cargo test --workspace
cargo build --release
bash scripts/format-check.sh
bash scripts/size-budget.sh --base "$(git merge-base main HEAD)"
bash scripts/arch-guard.sh
```

| You changed | Run as well |
| --- | --- |
| Translations | `cargo test -p omsi-launcher-core --test translations` |
| `launcher/ui` | `node --experimental-vm-modules --test launcher/tests/*.test.mjs` and `node launcher/tests/drive-check.mjs` (needs Chrome) |
| `launcher/src-tauri` | `cargo build --release --manifest-path launcher/src-tauri/Cargo.toml` (a workspace of its own) |
| `apple/` | `scripts/build-apple.sh mac` and `scripts/build-apple.sh sim` (on a Mac) |
| Content loading, or a large change | `cargo run --release -p omsi-check -- "/path/to/OMSI 2"`, before and after |
| A refactor | `scripts/golden.sh` and `scripts/audio-trace.sh`, before and after |

If you cannot run one of these, say which one in the PR.

## Screenshots

Required when anything changes on screen, in the game or in a launcher.

- **Before and after**, labelled: same map, place, camera, time, weather, settings and size. Only your
  change may differ. A new feature without a "before" shows it off and on.
- Take real pictures of the real program. Never use a generated, edited or older picture.
- Look at each picture before you publish it: it must show the change, without personal data (names,
  paths, chat, e-mail).
- For the launcher, show each page you changed, and a phone's width if its layout changes. Show the
  Swift launcher too if you changed it (`scripts/build-apple.sh shots <out> WxH [pages]`).
- For movement, use a short video; for sound, a video before and after.
- Put them in the PR description, never in a commit. If you cannot upload them, give the
  files to the person you work for and keep the PR a draft until they are in.
- If nothing changes on screen, write `No visible change`.

The game can take a picture without a window:

```bash
openomsi --root "$OMSI_ROOT" --offscreen /tmp/after.png --size 1600x900 \
  --map maps/Grundorf/global.cfg --time 12:00 --cam x,y,z,yaw,pitch
```

## Pull requests

- Work on a branch of your fork, against `main`. One subject per PR: fixes and follow-ups of
  the same subject go into the same PR, unrelated ones do not.
- The title says in English what the player notices, for example
  `Keep drawing while the sound switches to another device`.
- Fill in every section of [.github/pull_request_template.md](.github/pull_request_template.md), in
  its order, and remove the HTML comments. An automatic label shows what is missing. With `gh`, use
  `gh pr create --body-file <file>`, since `--body` does not load the template.

| Section | What to write |
| --- | --- |
| What changes for the player? | One or two plain sentences, no code |
| How to test | Map, bus, steps and the expected result, for someone with the test build |
| Screenshots | Before and after, or `No visible change` |
| What does this change, and why? | The cause and the approach, briefly; what to review first |
| What could break? | What else uses this code, and everything you could not test |
| Performance | The filled table for a new feature (this branch, current release, 0.2.30) with machine, map and settings; for a fix, `No feature added` and any figures you measured |
| Checklist | Tick only what was really done; strike through what does not apply |

- Keep it short and factual. No praise of the change, no list of every file.
- Link the issue: `Fixes #123` only if the PR solves it completely, else `Part of #123`.
- Open unfinished work as a draft. The person who submits the PR has read the whole diff and can
  explain it.

**After opening it**

- Wait for CI and read the log of each red check. Fix what your change caused. If `main` or the
  infrastructure caused it, say so with the evidence.
- Answer each review comment with what changed and the commit. If you disagree, give the technical
  reason. Resolve a conversation only when it is dealt with.
- On a conflict, merge `main` into the branch and keep both sides' work. No rebase or force-push
  once a review has begun.
- A maintainer other than the author approves it. Agents do not approve or merge.

## Issues

Write in English, one problem per issue, on the latest release. Search for duplicates first. Give
the version, system, graphics card, map, bus, steps, and `game.log`. Do not present a guess
about the cause as a fact.

## Final check

Before you say the work is done:

- [ ] The diff contains only what was asked, and you read all of it
- [ ] The checks above pass, or the PR says which ones did not run
- [ ] The change has a test, and was tried in the game or launcher, or the PR says it was not
- [ ] Before/after screenshots are in the description, or `No visible change`
- [ ] No FPS or memory loss, with figures where they are needed
- [ ] New texts are in every language, and the Swift launcher was considered
- [ ] `docs/` and `CHANGELOG.md` are up to date
- [ ] No OMSI 2 content, secret, build output or large file in the commits
- [ ] No AI tool named as author or co-author in the commits or the PR
