from pr_labels import labels_for

BODY = """## What changes for the player?
A.
## How to test
B.
## Screenshots
{shots}
## What does this change, and why?
C.
## What could break?
D.
## Performance
{perf}
## Checklist
"""
EMPTY_TABLE = "| | This branch | 0.2.30 |\n|---|---|---|\n| Slowest 1 % of frames (p99, ms) | | |\n\nMachine, map and settings:"
FULL_TABLE = "| | This branch | 0.2.30 |\n|---|---|---|\n| Average FPS | 61 | 58.2 |"


def check(want, title="Something", branch="patch-1", files=("crates/a.rs",), shots="No visible change", perf="No feature added.", body=None, current=()):
    got = labels_for(title, BODY.format(shots=shots, perf=perf) if body is None else body, branch, list(files), set(current))
    assert got == set(want), f"{title} / {branch}: {sorted(got)}, expected {sorted(want)}"


check({"type: fix"})
check({"type: fix"}, title="fix(sound): horn")
check({"type: feature", "performance table: missing"}, branch="feat/x", perf=EMPTY_TABLE)
check({"type: feature", "performance table: missing"}, branch="feat/x", perf="Not measured yet.")
check({"type: feature"}, branch="feat/x", perf="Nothing runs while driving. The menu was not measured.")
check({"type: feature", "performance table: included", "screenshots: included"}, perf=FULL_TABLE, shots="![a](https://x/y.png)")
check({"type: feature", "screenshots: missing"}, branch="feat/x", shots="To follow.")
check({"type: feature", "screenshots: missing"}, branch="feat/x", shots="No screenshots yet, they follow.")
check({"type: feature", "performance table: missing"}, branch="feat/x", perf="No figures yet, to follow.")
check({"type: feature"}, branch="feat/x", shots="Nothing to do with the screen.", perf="No table: nothing here runs per frame, so it was not measured.")
check({"type: feature", "performance table: missing"}, branch="feat/x", perf="Frame times: not measured.")
check({"type: docs"}, files=("docs/A.md", "README.md"))
check({"type: CI"}, files=(".github/workflows/release.yml",))
check({"type: maintenance"}, title="fix: x", current={"type: maintenance", "ci:all-platforms"})
check({"screenshots: missing", "description: incomplete"}, body="")
check(set(), title="Bump x", body="", current={"dependencies"})
print("pr_labels: ok")
