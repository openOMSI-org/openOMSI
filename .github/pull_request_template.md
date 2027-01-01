## What changes for the player?
<!-- Describe what players will notice. One or two sentences are enough. -->

## How to test
<!-- What testers should do with the test build (linked in a comment below once it is built): the map, the bus, the steps, and what should happen. -->

## Screenshots
<!-- Required when something changes on screen, in the launcher or in the game: before and after, same place and same settings. Drag the images here; do not commit them. Write "No visible change" otherwise. -->

## What does this change, and why?
<!-- Briefly explain the approach and the reason for it. Point out anything reviewers should look at first. -->

## What could break?
<!-- What else uses the code you changed, and what you could not test yourself (a platform, VR, online play, a map, a mod). "Nothing that I know of" is a fine answer for a small fix. -->

## Performance
<!-- What is needed depends on the change (docs/PERFORMANCE_TESTING.md has every step):
- Launcher, texts, documents, CI: write "No feature added, nothing here runs in a frame".
- A fix that can affect a frame: "No feature added", and one line before and after with FPS, p99 and the frames over 50, 100 and 250 ms.
- A new feature, or a change to rendering, loading or memory: the table. Do not type it, `python3 scripts/bench-matrix.py <folder> branch=- release=- 0.2.30=- --scenarios natural --pr-table` prints it.
- Something that loads or keeps data: also the memory at 2, 5 and 10 minutes.
You cannot measure? Write "not measured" and ask for it. Never estimate. A repeatable FPS loss is fixed before the merge. -->

| | This branch | Current release (0.x.y) | 0.2.30 |
|---|---|---|---|
| Average FPS | | | |
| Slowest 1 % of frames (p99, ms) | | | |
| Slowest 0.1 % of frames (p99.9, ms) | | | |
| Frames over 50 / 100 / 250 ms | | | |
| Highest RAM (MB) | | | |
| Highest video memory (MB) | | | |
| RAM, change from 15 s to the end (MB) | | | |
| Video memory, change from 15 s to the end (MB) | | | |
| First start, empty cache (s) | | | |
| Later starts (s) | | | |
| New tile ready after, median / worst (s) | | | |
| Flight: frames over 50 / 100 / 250 ms | | | |

Machine, map and settings:

## Checklist
<!-- Tick what applies; strike through (~~like this~~) what does not apply to this change. -->
- [ ] `cargo test --workspace` and `cargo build --release` pass
- [ ] The pull request is about a single subject, and I have read all of it myself
- [ ] Before/after screenshots are in the description if anything changes on screen
- [ ] A new feature has its performance table filled in (this branch, the current release, 0.2.30)
- [ ] New or changed interface texts are in `crates/omsi-app/locales/app.yml` and in every `app.<language>.yml`
- [ ] A change in `launcher/ui` is also in the Swift launcher (`apple/`), or the description says why not
- [ ] Files, mods and network data are checked before use, and changed dependencies have no known vulnerability (`cargo audit`)
- [ ] Online play, saves, settings and mods made for the previous release still work, or the description says what changes
- [ ] No original OMSI 2 content and no file of a megabyte or more in the commits
