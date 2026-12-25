"""Labels pull requests by what they are and what their description still lacks, for
.github/workflows/pr_labels.yml: `labels_for` has the rules, LABELS says what each one means.

A `type: ...` label that is already there stays, so a maintainer's correction is kept.
Without PR_BRANCH and PR_SHA every open pull request is labelled; `--dry-run` only prints.
"""
import json
import os
import re
import subprocess
import sys
from urllib.parse import quote

LABELS = {
    "type: fix": ("d73a4a", "Something that was wrong works again"),
    "type: feature": ("a2eeef", "Something new for players or modders"),
    "type: performance": ("5319e7", "Faster, smoother or less memory"),
    "type: docs": ("0075ca", "Documentation only"),
    "type: CI": ("bfd4f2", "Checks, builds and releases"),
    "type: maintenance": ("cccccc", "Tools, tests and clean-up, nothing a player notices"),
    "screenshots: included": ("0e8a16", "The description shows pictures or a video"),
    "screenshots: missing": ("e99695", "No picture, and the description does not say that nothing changes on screen"),
    "performance table: included": ("0e8a16", "The description has measured figures in a table"),
    "performance table: missing": ("e99695", "A feature or performance change without figures or a reason for having none"),
    "description: incomplete": ("e99695", "A section of the pull request template is missing or empty"),
}
KINDS = {
    "fix": "fix", "bugfix": "fix", "hotfix": "fix", "revert": "fix",
    "feat": "feature", "feature": "feature",
    "perf": "performance", "performance": "performance",
    "docs": "docs", "doc": "docs", "ci": "CI",
    "chore": "maintenance", "refactor": "maintenance", "test": "maintenance", "tests": "maintenance", "tools": "maintenance", "build": "maintenance",
}
NEEDED = ("What changes for the player?", "How to test", "What does this change, and why?", "What could break?")
NOTHING = re.compile(r"\W*(no|none|nothing|n/a|not applicable|not needed)\b", re.I)
LATER = re.compile(r"\b((to|they|it) follows?|yet|pending|to ?do(?! with)|tbd|coming soon)\b", re.I)
UNMEASURED = re.compile(r"\bnot (yet )?measured\b", re.I)
PICTURE = re.compile(r"!\[[^\]]*\]\(|<(img|video)\b|github\.com/user-attachments/assets/|\.(png|jpe?g|gif|webp|mp4|mov|webm)\b", re.I)


def sections(body: str) -> dict[str, str]:
    body = re.sub(r"<!--.*?-->", "", body.replace("\r\n", "\n"), flags=re.S)
    parts = re.split(r"^##[ \t]+(.+?)[ \t]*$", body, flags=re.M)
    return {heading.strip().lower(): text.strip() for heading, text in zip(parts[1::2], parts[2::2])}


def has_figures(text: str) -> bool:
    """A table with a number in a cell beside its row's name (the template's own is empty)."""
    rows = [line.strip().strip("|").split("|") for line in text.splitlines() if line.strip().startswith("|")]
    ruler = next((i for i, cells in enumerate(rows) if all(re.fullmatch(r"\s*:?-+:?\s*", c) for c in cells)), None)
    return ruler is not None and any(re.search(r"\d", c) for cells in rows[ruler + 1:] for c in cells[1:])


def is_reason(text: str) -> bool:
    """Says why there is nothing to show; "No screenshots yet, they follow" does not."""
    first = re.split(r"\.\s|\n", text, maxsplit=1)[0]
    return bool(NOTHING.match(text)) and not LATER.search(first)


def kind(title: str, branch: str, files: list[str], performance: str) -> str | None:
    if files and all(f.startswith("docs/") or f.endswith(".md") for f in files):
        return "docs"
    if files and all(f.startswith(".github/") for f in files):
        return "CI"
    prefix = re.match(r"(\w+)(\([^)]*\))?!?:", title)
    for word in (prefix and prefix[1], branch.split("/")[0] if "/" in branch else None, title.split(" ")[0]):
        if word and word.lower() in KINDS:
            return KINDS[word.lower()]
    if re.match(r"(no feature|a fix\b)", performance, re.I):
        return "fix"
    return "feature" if has_figures(performance) else None


def labels_for(title: str, body: str, branch: str, files: list[str], current: set[str]) -> set[str]:
    """The labels of LABELS that the pull request should have."""
    if "dependencies" in current:
        return set()
    text = sections(body or "")
    performance, pictures = text.get("performance", ""), text.get("screenshots", "")
    types = {label for label in current if label.startswith("type: ")}
    if not types and (found := kind(title, branch, files, performance)):
        types = {f"type: {found}"}
    out = set(types)

    if PICTURE.search(pictures):
        out.add("screenshots: included")
    elif not is_reason(pictures):
        out.add("screenshots: missing")

    if has_figures(performance):
        out.add("performance table: included")
    elif types & {"type: feature", "type: performance"}:
        reason = "\n".join(line for line in performance.splitlines() if not line.strip().startswith("|") and not line.startswith("Machine, map and settings:"))
        if not reason.strip() or ((LATER.search(reason) or UNMEASURED.search(reason)) and not is_reason(reason)):
            out.add("performance table: missing")

    if any(not text.get(heading.lower()) for heading in NEEDED):
        out.add("description: incomplete")
    return out


def gh(*args: str) -> str:
    return subprocess.run(["gh", *args], check=True, stdout=subprocess.PIPE, text=True, encoding="utf-8").stdout


def main() -> None:
    dry = "--dry-run" in sys.argv
    branch, sha = os.environ.get("PR_BRANCH"), os.environ.get("PR_SHA")
    query = ["-f", "state=open", "-F", "per_page=100"] + (["-f", f"head={branch}"] if branch else [])
    pulls = json.loads(gh("api", "-X", "GET", "--paginate", "--slurp", "repos/{owner}/{repo}/pulls", *query))
    pulls = [p for page in pulls for p in page if not sha or p["head"]["sha"] == sha]
    if not pulls:
        print("No open pull request has this commit at its head (closed, or pushed again since).")
        return
    existing = {l["name"] for page in json.loads(gh("api", "--paginate", "--slurp", "repos/{owner}/{repo}/labels?per_page=100")) for l in page}
    for p in pulls:
        number, current = p["number"], {l["name"] for l in p["labels"]}
        files = gh("api", "--paginate", f"repos/{{owner}}/{{repo}}/pulls/{number}/files?per_page=100", "--jq", ".[].filename").splitlines()
        want = labels_for(p["title"], p["body"] or "", p["head"]["ref"], files, current)
        add, remove = sorted(want - current), sorted((current & LABELS.keys()) - want)
        print(f"#{number}: +{add} -{remove}")
        if dry:
            continue
        for label in add:
            if label not in existing:
                colour, meaning = LABELS[label]
                gh("api", "repos/{owner}/{repo}/labels", "-f", f"name={label}", "-f", f"color={colour}", "-f", f"description={meaning}")
                existing.add(label)
        if add:
            gh("api", f"repos/{{owner}}/{{repo}}/issues/{number}/labels", *(arg for label in add for arg in ("-f", f"labels[]={label}")))
        for label in remove:
            gh("api", "-X", "DELETE", f"repos/{{owner}}/{{repo}}/issues/{number}/labels/{quote(label)}")


if __name__ == "__main__":
    main()
