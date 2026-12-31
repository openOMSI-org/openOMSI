"""One answer to "may this pull request be merged?", for .github/workflows/merge_gate.yml: the
commit status "Merge gate", from the checks in REQUIRED and from who the commits name as authors.

A pull request number as argument prints the answer without setting it.
"""
import json
import os
import re
import subprocess
import sys

CONTEXT = "Merge gate"
ALWAYS = ("files", "gitleaks")
# release.yml does not run for a change to these files alone (its paths-ignore)
CODE = ("linux-tests", "windows-tests", "windows (x64)")
NO_BUILD = re.compile(r"docs/|[^/]*\.md$|services/|\.github/ISSUE_TEMPLATE/")

TOOLS = r"Claude(?: Code)?|(?:OpenAI )?Codex(?: CLI)?|(?:GitHub )?Copilot|ChatGPT|Cursor(?: Agent)?|Gemini(?: CLI| Code Assist)?|Aider|Devin(?: AI)?|Windsurf"
# (by address or by a name no person has: people are called Claude and Jules too)
AI_IDENTITY = re.compile(
    r"@anthropic\.com|@openai\.com|@cursor\.com|@aider\.chat|@cognition\.ai"
    r"|\b(?:claude|copilot|codex|cursor|devin-ai-integration|google-labs-jules|gemini-code-assist|copilot-swe-agent)\[bot\]"
    r"|\b(?:Claude (?:Code|Opus|Sonnet|Haiku|Fable)|GitHub Copilot|ChatGPT|OpenAI Codex|Cursor Agent|Gemini CLI)\b", re.I)
CO_AUTHOR = re.compile(r"^\s*co-authored-by:(.*)$", re.I | re.M)
GENERATED = re.compile(rf"^\W*(?:generated|created|written|made) (?:with|by|using) \W*(?:{TOOLS})\W*(?:\(?https?://\S*)?\W*$", re.I | re.M)


def names_ai(text: str) -> bool:
    return bool(GENERATED.search(text)) or any(AI_IDENTITY.search(who) for who in CO_AUTHOR.findall(text))


def ai_mentions(body: str, commits: list[dict]) -> list[str]:
    """Where an AI tool is named as an author: "the description" or a short commit hash."""
    found = ["the description"] if names_ai(re.sub(r"<!--.*?-->", "", body, flags=re.S)) else []
    for c in commits:
        git = c["commit"]
        people = " ".join(f"{git[k]['name']} <{git[k]['email']}>" for k in ("author", "committer"))
        if AI_IDENTITY.search(people) or names_ai(git["message"]):
            found.append(c["sha"][:7])
    return found


def verdict(files: list[str], checks: list[dict], body: str, commits: list[dict]) -> tuple[str, str]:
    """The status and its text."""
    latest = {}
    for c in sorted(checks, key=lambda c: c["id"]):
        # a run cancelled by hand says nothing about the commit, so an earlier result still counts
        if c["conclusion"] != "cancelled" or c["name"] not in latest:
            latest[c["name"]] = c
    needs_build = any(not NO_BUILD.match(f) for f in files)
    required = ALWAYS + tuple(n for n in CODE if needs_build or n in latest)
    result = {n: latest[n]["conclusion"] if n in latest else None for n in required}

    if mentions := ai_mentions(body, commits):
        return "failure", f"AI tool named as author in {', '.join(mentions[:4])}: remove it (AGENTS.md)"
    if red := [n for n in required if result[n] in ("failure", "timed_out", "startup_failure")]:
        return "failure", f"Failed: {', '.join(red)}"
    if waiting := [n for n in required if result[n] != "success"]:
        return "pending", f"Waiting for: {', '.join(waiting)}"
    return "success", "The required checks pass" if needs_build else "The required checks pass (nothing to build)"


def gh(*args: str) -> str:
    return subprocess.run(["gh", "api", *args], check=True, stdout=subprocess.PIPE, text=True, encoding="utf-8").stdout


def pages(path: str) -> list:
    return json.loads(gh("--paginate", "--slurp", path))


def judge(pull: dict) -> tuple[str, str]:
    repo, sha = "repos/{owner}/{repo}", pull["head"]["sha"]
    files = [f for page in pages(f"{repo}/pulls/{pull['number']}/files?per_page=100") for f in page]
    # (a file moved out of docs/ counts under both names)
    names = [n for f in files for n in (f["filename"], f.get("previous_filename")) if n]
    commits = [c for page in pages(f"{repo}/pulls/{pull['number']}/commits?per_page=100") for c in page]
    checks = [c for page in pages(f"{repo}/commits/{sha}/check-runs?per_page=100&filter=all") for c in page["check_runs"]]
    return verdict(names, checks, pull["body"] or "", commits)


def main() -> None:
    if len(sys.argv) > 1:
        for number in sys.argv[1:]:
            print(f"#{number}:", *judge(json.loads(gh(f"repos/{{owner}}/{{repo}}/pulls/{number}"))))
        return
    branch, sha = os.environ["PR_BRANCH"], os.environ["PR_SHA"]
    pulls = json.loads(gh("-X", "GET", "repos/{owner}/{repo}/pulls", "-f", "state=open", "-f", f"head={branch}"))
    pull = next((p for p in pulls if p["head"]["sha"] == sha), None)
    if not pull:
        print("No open pull request has this commit at its head (closed, or pushed again since).")
        return
    state, text = judge(pull)
    print(f"#{pull['number']}: {state}: {text}")
    gh(f"repos/{{owner}}/{{repo}}/statuses/{sha}", "-f", f"state={state}", "-f", f"context={CONTEXT}", "-f", f"description={text[:140]}",
       "-f", f"target_url={pull['html_url']}/checks")


if __name__ == "__main__":
    main()
