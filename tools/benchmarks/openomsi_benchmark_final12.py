#!/usr/bin/env python3
"""openOMSI benchmark runner for the consolidated upstream PR #4761 (Windows, Python 3.8+, standard library only).

Every measured run gets 120 seconds of play measured by the game's own profiler, after the map
has loaded and after the profiler's 15-second warm-up. The runner watches the game log for the
first frame of play and closes the window itself once that much has been measured, then checks
the profile's measured_seconds. --exit-after is only a safety stop.

Nothing here writes to the player's own openOMSI profile: each build and API gets its own
isolated HOME inside the session folder, started from a read-only copy of the player's settings.
"""

import argparse
import csv
import datetime as dt
import hashlib
import json
import math
import os
import re
import shutil
import signal
import stat
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

SCRIPT_VERSION = "final-12"
REPO = "openOMSI-org/openOMSI"
FORK = "isaacsa2/openOMSI"
API = "https://api.github.com/repos/"
# label -> (repository of the pull request, number). #4642 moved to the fork as #439; #440 and
# #441 are its Vulkan A/B builds (main's wgpu revision; main's unconditional shadow gathers).
# #444: main's classic fragment body; #445: no OPAQUE_SCENE specialization;
# #446: main's classic fragment and shared scene helpers (only #439's vertex stage left).
PRS = {"pr439": (FORK, 439), "pr440": (FORK, 440), "pr441": (FORK, 441),
       "pr444": (FORK, 444), "pr445": (FORK, 445), "pr446": (FORK, 446),
       # #439 rebuilt in layers: #447 audio, #448 memory/wgpu, #449 CPU render (no shader
       # change), #450 shaders and mode resources (tree identical to #439)
       "pr447": (FORK, 447), "pr448": (FORK, 448), "pr449": (FORK, 449), "pr450": (FORK, 450),
       # #451: #450 with main's leave_out_enhanced policy (diagnostic)
       "pr451": (FORK, 451),
       "pr452": (FORK, 452),
       "pr453": (FORK, 453),
       "pr4684": (REPO, 4684)}
FORK_BRANCHES = {"pr439": "integration/graphics-shader-audio-memory",
                 "pr440": "diag/vulkan-wgpu-main-pin",
                 "pr441": "diag/vulkan-shadow-gather-branch",
                 "pr444": "diag/vulkan-main-fragment-files",
                 "pr445": "diag/vulkan-no-opaque-scene",
                 "pr446": "diag/vulkan-main-fragment-and-helpers",
                 "pr447": "rebuild/1-audio-volume",
                 "pr448": "rebuild/2-memory-wgpu-dx12-cache",
                 "pr449": "rebuild/3-cpu-render",
                 "pr450": "rebuild/4-shaders-modes-dx12",
                 "pr451": "diag/vulkan-l4-main-enhanced-policy",
                 "pr452": "diag/vulkan-l4-main-fragment",
                 "pr453": "diag/vulkan-l4-main-vertex",
                 "pr4684": "fix/texture-recovery-complete"}
CURRENT_PRS = {
    "pr4761": (REPO, 4761),
    "pr4728": (REPO, 4728), "pr4729": (REPO, 4729),
    "pr4730": (REPO, 4730), "pr4731": (REPO, 4731),
    "pr4733": (REPO, 4733), "pr4740": (REPO, 4740),
    "pr4758": (REPO, 4758),
}
PRS.update(CURRENT_PRS)
FORK_BRANCHES.update({
    "pr4761": "integration/release-render-loading",
    "pr4728": "upstream/audio-volume", "pr4729": "upstream/memory-wgpu",
    "pr4730": "upstream/cpu-render", "pr4731": "upstream/shaders-modes-dx12",
    "pr4733": "upstream/mobile-camera-arrows", "pr4740": "upstream/dlss-vulkan-present",
    "pr4758": "feat/loading-screen-upstream",
})
BUILDS = ("main", "release", *CURRENT_PRS, "pr439", "pr440", "pr441", "pr444", "pr445", "pr446", "pr447", "pr448", "pr449", "pr450", "pr451", "pr452", "pr453", "pr4684")
DEFAULT_BUILDS = ("main", "pr4761")
# Each A/B build is also compared with the PR it was made from.
AB_BASE = {"pr440": "pr439", "pr441": "pr439", "pr444": "pr439", "pr445": "pr439", "pr446": "pr439",
           "pr448": "pr447", "pr449": "pr448", "pr450": "pr449", "pr451": "pr450", "pr452": "pr451", "pr453": "pr451"}
AB_BASE.update({"pr4729": "pr4728", "pr4730": "pr4729", "pr4731": "pr4730"})
BACKENDS = ("vulkan", "dx12", "gl")
DEFAULT_BACKENDS = ("vulkan", "dx12")
MODES = ("vanilla", "vanilla_plus", "enhanced")
DEFAULT_MODES = ("vanilla_plus",)
# Views of the core group: inside the cab (the driver's seat) and outside the bus (the orbit camera).
VIEWS = ("driver", "outside")
# The settings preset next to this script (the player's settings to benchmark with), used as the
# base settings when --base-settings is not given.
PRESET_FILE = "openomsi_benchmark_preset.cfg"
WARMUP_S = 15.0
MEASURE_S = 120.0
SMOKE_MEASURE_S = 20.0
CLOSE_GUARD_S = 3.0
GIB = 1024 ** 3

SCENES = {
    "brigadeiro": dict(map="maps/Brigadeiro V2/global.cfg",
                       bus="Vehicles/Caio_VipEx_SP_MobiPE/VipEx_SP_MobiPE.bus",
                       time="09:33", number="600@PCR-5016", hof="Brigadeiro V2", entry="5",
                       date="2017-05-30"),
    "salvador": dict(map="maps/Salvador Norte/global.cfg",
                     bus="Vehicles/Caio Apache Vip I MB OF1721 by Zane/Apache_VipOF1721_ZFS5.bus",
                     time="12:00", number="7 2563@DJB-5607", hof="Salvador Norte", entry="26",
                     date="2000-09-10"),
}

WEATHERS = {
    "clear": "custom:vis=20000;br=1.00;wd=90;ws=2.0;t=25.0;rh=60;p=1013;c=0.000;cb=2000;pt=0;pi=0;wet=0.00;snow=0;snowroad=0",
    "rain": "custom:vis=5000;br=0.70;wd=90;ws=6.0;t=18.0;rh=95;p=1005;c=0.900;cb=600;pt=1;pi=128;wet=1.00;snow=0;snowroad=0",
    "snow": "custom:vis=3000;br=0.80;wd=90;ws=4.0;t=-3.0;rh=90;p=1010;c=0.900;cb=800;pt=2;pi=128;wet=0.00;snow=1;snowroad=1",
}
WEATHER_PRECIP = {"clear": 0, "rain": 1, "snow": 2}

# Settings the benchmark sets; every other key comes from the player's own settings, unchanged
# and identical for every build.
FIXED_SETTINGS = {
    "resolution": "1280x720", "fullscreen": "0", "vsync": "0", "max_fps": "1000",
    "frame_generation": "off", "video_memory": "0",
    # (not 0: in a settings file older than version 8 that means the default, 30 fps)
    "min_fps": "1",
    "update_check": "0", "update_notify": "0", "update_auto": "0", "presence": "0",
    "discord_status": "0", "remote_cockpit": "0", "voice_enabled": "0",
    "time_sync": "0", "metar_sync": "0", "show_fps": "0", "perf_overlay": "off",
}
MIRRORS_OFF = {"mirror_refresh": "off", "mirror_size": "0", "mirror_shadows": "0",
               "mirror_particles": "0", "mirror_hud": "0", "mirror_hud_every_frame": "0"}
MIRRORS_ON = {"mirror_refresh": "full", "mirror_size": "256", "mirror_shadows": "0",
              "mirror_particles": "0", "mirror_hud": "0", "mirror_hud_every_frame": "0"}
FSR_BALANCED = {"upscaler": "fsr1", "fsr_quality": "balanced", "render_scale": "1.0"}
FSR_SCALE = {"balanced": 0.59, "performance": 0.5}

GROUPS = {
    "review": "consolidated PR #4761 vs main in selected modes; default is four cases across Vulkan and DX12",
    "core": "all selected builds, APIs, modes and views; legacy diagnostic builds remain available",
    "4642-shader": "#4642: Enhanced scene shader, optimized vs conservative branches",
    "4642-timers": "#4642: adaptive GPU timers on (default) vs off",
    "4642-mirrors": "mirrors ON: main, #4642 with mirror occlusion queries, #4642 without them",
    "4642-bound": "main vs #4642 in a CPU-limited and a GPU-limited scenario",
    "4642-weather": "main vs #4642, Enhanced, clear, rain and snow",
    "4684-vram": "main vs #4684, driver view, normal and constrained video memory",
    "4684-streaming": "main vs #4684, free camera flight out and back, normal video memory",
    "4684-recovery": "main vs #4684, flight out and back under constrained video memory, screenshots at the origin",
}

RETRY_STATUSES = {"load_timeout", "short_measurement", "script_timing", "missing_profile",
                  "empty_profile", "nonzero_exit", "killed", "window_not_foreground",
                  "launch_failed", "crashed"}
FATAL_STATUSES = {"adapter_mismatch", "build_mismatch", "exe_changed", "backend_mismatch"}


def stamp():
    return dt.datetime.now().astimezone().isoformat(timespec="seconds")


def utcnow():
    return dt.datetime.now(dt.timezone.utc)


def save_json(path, obj):
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(obj, indent=2, ensure_ascii=False, default=str), encoding="utf-8")
    os.replace(str(tmp), str(path))


def load_json(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return None


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def numeric(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def log(msg):
    print(f"[{dt.datetime.now().strftime('%H:%M:%S')}] {msg}", flush=True)


# --------------------------------------------------------------------------------------------
# GitHub: exact builds and their provenance

def api_json(path, repo=REPO, allow_404=False):
    headers = {"Accept": "application/vnd.github+json", "User-Agent": "openomsi-benchmark",
               "X-GitHub-Api-Version": "2022-11-28"}
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        headers["Authorization"] = "Bearer " + token
    url = API + repo + path
    last = None
    for attempt in range(4):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=45) as r:
                return json.load(r)
        except urllib.error.HTTPError as e:
            if e.code == 404 and allow_404:
                return None
            if e.code in (403, 429):
                raise RuntimeError("GitHub API rate limit or access refused. Wait, or set GH_TOKEN in this PowerShell session.") from None
            last = f"HTTP {e.code}"
            if e.code < 500:
                break
        except (OSError, ValueError) as e:
            last = str(e)
        time.sleep(2 ** attempt * 2)
    raise RuntimeError(f"GitHub API failed for {repo}{path}: {last}")


def windows_artifact(run, head, repo=REPO):
    """The unique, unexpired windows-x64 artifact of a Release run whose Windows x64 job passed."""
    if run.get("name") != "Release" or run.get("head_sha") != head:
        return None
    rid = run["id"]
    jobs = api_json(f"/actions/runs/{rid}/jobs?filter=latest&per_page=100", repo=repo).get("jobs", [])
    if not any(j.get("name", "").strip().lower() == "windows (x64)" and j.get("conclusion") == "success" for j in jobs):
        return None
    arts = [a for a in api_json(f"/actions/runs/{rid}/artifacts?per_page=100", repo=repo).get("artifacts", [])
            if a.get("name") == "windows-x64" and not a.get("expired")]
    if len(arts) != 1:
        return None
    a = arts[0]
    if (a.get("workflow_run") or {}).get("head_sha", head) != head:
        return None
    dg = a.get("digest") or ""
    return dict(run_id=rid, run_url=run.get("html_url"), event=run.get("event"),
                artifact_id=a["id"], size=a.get("size_in_bytes"),
                expected_zip_sha256=dg[7:] if dg.startswith("sha256:") else None,
                url=f"https://nightly.link/{repo}/actions/runs/{rid}/windows-x64.zip",
                api_url=f"https://api.github.com/repos/{repo}/actions/artifacts/{a['id']}/zip")


def resolve_main(allow_older=False):
    head = api_json("/branches/main")["commit"]["sha"]
    runs = api_json("/actions/runs?" + urllib.parse.urlencode({"head_sha": head, "event": "push", "per_page": 50})).get("workflow_runs", [])
    for run in sorted(runs, key=lambda r: (r.get("created_at", ""), r["id"]), reverse=True):
        art = windows_artifact(run, head)
        if art:
            return dict(label="main", kind="main", head_sha=head, exact_head=True, **art)
    if not allow_older:
        raise RuntimeError(f"No successful Windows x64 artifact for current main {head[:12]}. "
                           "Wait for CI, use --exe main=PATH, or explicitly select --allow-older-main.")
    # The newest main push build that is an ancestor of the current main head.
    for page in (1, 2, 3):
        runs = api_json("/actions/runs?" + urllib.parse.urlencode({"branch": "main", "event": "push", "per_page": 100, "page": page})).get("workflow_runs", [])
        for run in sorted(runs, key=lambda r: (r.get("created_at", ""), r["id"]), reverse=True):
            if run.get("name") != "Release" or run.get("head_branch") != "main":
                continue
            sha = run["head_sha"]
            cmp_ = api_json(f"/compare/{sha}...{head}")
            if cmp_.get("status") not in ("ahead", "identical") or cmp_.get("behind_by", 0):
                continue
            art = windows_artifact(run, sha)
            if art:
                return dict(label="main", kind="main", head_sha=sha, exact_head=(sha == head),
                            main_head_at_selection=head, commits_behind_main=cmp_.get("ahead_by"), **art)
        if len(runs) < 100:
            break
    raise RuntimeError("No unexpired Windows x64 artifact on main. Pass --exe main=<path to openomsi.exe>.")



def resolve_release(tag=None):
    endpoint = "/releases/tags/" + urllib.parse.quote(tag, safe="") if tag else "/releases/latest"
    release = api_json(endpoint)
    assets = [a for a in release.get("assets", [])
              if a["name"].lower().endswith("-windows-x64.zip")
              and not re.search(r"(?i)(server|dedicated|headless|launcher|symbols|source|sdk)", a["name"])]
    if len(assets) != 1:
        raise RuntimeError("The selected release has no unique desktop Windows x64 ZIP. "
                           "Pass --exe release=PATH.")
    asset = assets[0]
    head = api_json("/commits/" + urllib.parse.quote(release["tag_name"], safe=""))["sha"]
    digest = asset.get("digest") or ""
    return dict(label="release", kind="release", repo=REPO, head_sha=head, exact_head=True,
                tag=release["tag_name"], run_id="release-" + str(release["id"]),
                run_url=release["html_url"], artifact_id=asset["id"], size=asset["size"],
                url=asset["browser_download_url"], api_url=asset["url"],
                expected_zip_sha256=digest[7:] if digest.startswith("sha256:") else None)


def resolve_pr(label, allow_stale):
    repo, number = PRS[label]
    pr = api_json(f"/pulls/{number}", repo=repo)
    if pr.get("state") != "open":
        raise RuntimeError(f"PR {repo}#{number} is {pr.get('state')}. Pass --exe {label}=<path> to test a local build.")
    head = pr["head"]["sha"]
    head_repo = (pr["head"].get("repo") or {}).get("full_name")
    fork_tip = None
    try:
        fork_tip = api_json(f"/branches/{urllib.parse.quote(FORK_BRANCHES[label], safe='')}", repo=FORK)["commit"]["sha"]
    except RuntimeError as e:
        log(f"  warning: could not read the fork branch {FORK}:{FORK_BRANCHES[label]}: {e}")
    if fork_tip and fork_tip != head:
        msg = (f"PR #{number} head is {head[:12]} ({head_repo}:{pr['head']['ref']}) but {FORK}:{FORK_BRANCHES[label]} "
               f"is at {fork_tip[:12]}. The upstream PR does not carry the latest fork commits, so no CI build of them exists.")
        if not allow_stale:
            raise RuntimeError(msg + " Update the PR branch first, or pass --allow-stale-pr to benchmark the PR head as it is.")
        log("  warning: " + msg)
    runs = api_json("/actions/runs?" + urllib.parse.urlencode({"head_sha": head, "event": "pull_request", "per_page": 50}), repo=repo).get("workflow_runs", [])
    for run in sorted(runs, key=lambda r: (r.get("created_at", ""), r["id"]), reverse=True):
        art = windows_artifact(run, head, repo)
        if art:
            if api_json(f"/pulls/{number}", repo=repo)["head"]["sha"] != head:
                raise RuntimeError(f"PR #{number} head changed while resolving its build. Start again.")
            return dict(label=label, kind="pr", pr=number, repo=repo, head_sha=head, head_repo=head_repo,
                        head_ref=pr["head"]["ref"], base_sha=pr["base"]["sha"], fork_tip=fork_tip,
                        stale_vs_fork=bool(fork_tip and fork_tip != head), **art)
    raise RuntimeError(f"No finished Windows x64 build for PR #{number} at {head[:12]} yet (Release workflow). "
                       "Wait for CI, or pass --exe with a local build.")


def download(src, target):
    url = src["url"]
    headers = {"User-Agent": "openomsi-benchmark"}
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token and src.get("api_url"):
        url = src["api_url"]
        headers["Authorization"] = "Bearer " + token
        headers["Accept"] = "application/octet-stream"
    host = urllib.parse.urlparse(url).hostname
    if urllib.parse.urlparse(url).scheme != "https" or host not in ("nightly.link", "api.github.com", "github.com"):
        raise RuntimeError(f"Refusing download origin {url}")

    class StripAuth(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, req, fp, code, msg, hdrs, newurl):
            if urllib.parse.urlparse(newurl).scheme != "https":
                raise RuntimeError("Refused a non-HTTPS redirect")
            new = super().redirect_request(req, fp, code, msg, hdrs, newurl)
            if new is not None and urllib.parse.urlparse(newurl).hostname != urllib.parse.urlparse(req.full_url).hostname:
                new.remove_header("Authorization")
            return new

    part = target.with_name(target.name + ".part")
    if part.exists():
        part.unlink()
    opener = urllib.request.build_opener(StripAuth())
    with opener.open(urllib.request.Request(url, headers=headers), timeout=120) as r, open(part, "wb") as out:
        total = int(r.headers.get("Content-Length") or 0)
        if shutil.disk_usage(str(target.parent)).free < total + 5 * GIB:
            raise RuntimeError("Not enough free disk space for the build.")
        done = shown = 0
        while True:
            block = r.read(1 << 20)
            if not block:
                break
            out.write(block)
            done += len(block)
            if done - shown >= 64 << 20:
                log(f"  {done >> 20} MiB" + (f" of {total >> 20} MiB" if total else ""))
                shown = done
    if total and part.stat().st_size != total:
        raise RuntimeError("Incomplete download.")
    if not zipfile.is_zipfile(part):
        raise RuntimeError("The download is not a ZIP file.")
    digest = sha256_file(part)
    if src.get("expected_zip_sha256") and digest.lower() != src["expected_zip_sha256"].lower():
        part.unlink()
        raise RuntimeError("Downloaded ZIP does not match the SHA-256 GitHub published for the artifact.")
    os.replace(str(part), str(target))
    return digest


def extract_safe(archive, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive) as z:
        for i in z.infolist():
            name = i.filename.replace("\\", "/")
            parts = name.rstrip("/").split("/")
            bad = (not name or name.startswith("/") or stat.S_ISLNK(i.external_attr >> 16)
                   or any(p in ("", ".", "..") or ":" in p or p.rstrip(" .") != p
                          or re.fullmatch(r"(?i)(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\..*)?", p) for p in parts))
            if bad:
                raise RuntimeError(f"Unsafe ZIP entry {i.filename!r}")
        if shutil.disk_usage(str(dest.parent)).free < sum(i.file_size for i in z.infolist()) + 5 * GIB:
            raise RuntimeError("Not enough free disk space to extract the build.")
        dest.mkdir(parents=True)
        for i in z.infolist():
            target = dest.joinpath(*i.filename.replace("\\", "/").rstrip("/").split("/"))
            if i.is_dir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            with z.open(i) as s, open(target, "xb") as o:
                shutil.copyfileobj(s, o, 1 << 20)


def game_package(folder):
    """The desktop game ZIP inside a CI artifact (never the dedicated server's)."""
    zips = []
    for p in folder.rglob("*.zip"):
        n = p.name.lower()
        if re.search(r"(^|[-_.])(server|dedicated|headless|symbols|debug|source|sdk|setup|installer)([-_.]|$)", n):
            continue
        if "windows" in n and re.search(r"(^|[-_.])x64([-_.]|$)", n):
            zips.append(p)
    if len(zips) != 1:
        raise RuntimeError(f"Expected one desktop Windows x64 package in the artifact, found {[p.name for p in zips]}")
    return zips[0]


def acquire_build(src, cache):
    key = f"{src['label']}-{src['head_sha'][:12]}-{src['run_id']}-{src['artifact_id']}"
    folder = cache / key
    marker = folder / "provenance.json"
    prev = load_json(marker)
    if prev and prev.get("source", {}).get("artifact_id") == src["artifact_id"]:
        exe = folder / prev["exe_relative"]
        if exe.is_file() and sha256_file(exe) == prev["exe_sha256"]:
            log(f"  reusing verified {key}")
            return exe, prev
        log(f"  cached {key} failed verification: downloading again")
    if folder.exists():
        shutil.move(str(folder), str(folder.with_name(folder.name + ".bad-" + dt.datetime.now().strftime("%Y%m%d%H%M%S"))))
    folder.mkdir(parents=True)
    archive = folder / "windows-x64.zip"
    log(f"  downloading {src['label']} {src['head_sha'][:12]} (run {src['run_id']})")
    zip_sha = download(src, archive)
    outer = folder / "artifact"
    extract_safe(archive, outer)
    exes = [p for p in outer.rglob("openomsi.exe")]
    if exes:
        if len(exes) != 1:
            raise RuntimeError(f"Several openomsi.exe in the artifact: {exes}")
        exe = exes[0]
        package = None
    else:
        package = game_package(outer)
        game = folder / "game"
        extract_safe(package, game)
        found = [p for p in game.rglob("openomsi.exe")]
        if len(found) != 1:
            raise RuntimeError(f"Expected one openomsi.exe in {package.name}, found {len(found)}")
        exe = found[0]
    prov = dict(source=src, archive_sha256=zip_sha, package=package.name if package else None,
                exe_relative=str(exe.relative_to(folder)), exe_sha256=sha256_file(exe), downloaded_at=stamp())
    save_json(marker, prov)
    archive.unlink()
    return exe, prov


def local_build(label, path):
    p = Path(path).expanduser().resolve()
    if p.is_dir():
        found = list(p.rglob("openomsi.exe"))
        if len(found) != 1:
            raise RuntimeError(f"{label}: expected one openomsi.exe under {p}, found {len(found)}")
        p = found[0]
    if not p.is_file():
        raise RuntimeError(f"{label}: {p} does not exist")
    return p, dict(source=dict(label=label, kind="local", path=str(p)), exe_sha256=sha256_file(p),
                   exe_relative=None, note="local build: commit taken from the game log only")


def verify_reported_build(prov, build_text):
    """The build hash the game reports: the head itself, or (pull_request CI) the merge of the head."""
    src = prov["source"]
    short = (build_text or "").split(" ")[0]
    if not re.fullmatch(r"[0-9a-f]{7,40}", short or ""):
        return "unknown", f"no build hash in the game log ({build_text!r})"
    if src.get("kind") == "local":
        return "local", f"local build reports {short}"
    head = src["head_sha"]
    if head.startswith(short):
        return "head", f"reports the head {short}"
    if src.get("kind") == "pr":
        try:
            c = api_json(f"/commits/{short}", repo=src.get("repo", REPO), allow_404=True)
        except RuntimeError as e:
            return "unverified", f"reports {short}; GitHub could not be asked: {e}"
        if c and any(p.get("sha") == head for p in c.get("parents", [])):
            return "merge", f"reports {short}, the CI merge of head {head[:12]} into the base"
        return "mismatch", f"reports {short}, which is neither head {head[:12]} nor a merge of it"
    return "mismatch", f"reports {short}, expected {src['label']} {head[:12]}"


# --------------------------------------------------------------------------------------------
# Cases

def case(group, build, backend, mode, *, view="driver", weather="clear", arm="default",
         env=None, settings=None, traffic=None, schedule=True, passengers=True,
         route=None, expect=None, pressure=False, rep=1):
    cid = "__".join([group, build, backend, mode, view, weather, arm, f"r{rep}"])
    return dict(id=cid, group=group, build=build, backend=backend, mode=mode, view=view,
                weather=weather, arm=arm, env=env or {}, settings=settings or {},
                traffic=traffic, schedule=schedule, passengers=passengers, route=route,
                expect=expect or {}, pressure=pressure, rep=rep)


def plan_cases(args):
    out = []
    pressure_env = {"OMSI_VIDEO_MEMORY": str(args.pressure_video_mb),
                    "OMSI_TEXTURE_MEMORY": str(args.pressure_texture_mb)}
    for rep in range(1, args.repeat + 1):
        flip = rep % 2 == 0
        builds = [b for b in BUILDS if b in args.builds]
        order = list(reversed(builds)) if flip else builds
        for g in args.groups:
            if g in ("core", "review"):
                for be in args.backends:
                    for m in args.modes:
                        for v in args.views:
                            for b in order:
                                single_mode = "vanilla_plus" if "vanilla_plus" in args.modes else args.modes[0]
                                if g == "review" and b not in ("main", "release", "pr4731", "pr4761") and m != single_mode:
                                    continue
                                out.append(case(g, b, be, m, view=v, rep=rep))
            elif g == "4642-shader":
                for be in args.backends:
                    arms = ["optimized", "conservative"]
                    for arm in (reversed(arms) if flip else arms):
                        out.append(case(g, "pr439", be, "enhanced", arm=arm,
                                        env={"OMSI_SCENE_BRANCH_MODE": arm}, rep=rep))
            elif g == "4642-timers":
                for be in args.backends:
                    for m in args.ab_modes:
                        arms = [("adaptive_on", {}), ("adaptive_off", {"OMSI_NO_ADAPTIVE_GPU_TIMERS": "1"})]
                        for arm, env in (reversed(arms) if flip else arms):
                            out.append(case(g, "pr439", be, m, arm=arm, env=env, rep=rep))
            elif g == "4642-mirrors":
                for be in args.backends:
                    for m in args.ab_modes:
                        arms = [("main", "main", {}), ("pr439", "occlusion_on", {}),
                                ("pr439", "occlusion_off", {"OMSI_NO_MIRROR_OCCLUSION": "1"})]
                        for b, arm, env in (reversed(arms) if flip else arms):
                            out.append(case(g, b, be, m, arm=arm, env=env, settings=MIRRORS_ON,
                                            expect={"mirrors": "full"}, rep=rep))
            elif g == "4642-bound":
                for be in args.backends:
                    for scen in ("cpu_bound", "gpu_bound"):
                        for b in (["pr439", "main"] if flip else ["main", "pr439"]):
                            if scen == "cpu_bound":
                                out.append(case(g, b, be, "vanilla", arm=scen, traffic=80,
                                                settings={"upscaler": "fsr1", "fsr_quality": "performance", "render_scale": "1.0"},
                                                expect={"scale": FSR_SCALE["performance"], "fsr": True}, rep=rep))
                            else:
                                out.append(case(g, b, be, "enhanced", arm=scen, traffic=0, schedule=False,
                                                passengers=False,
                                                settings={"upscaler": "default", "fsr_quality": "balanced", "render_scale": "1.0"},
                                                expect={"scale": 1.0, "fsr": False}, rep=rep))
            elif g == "4642-weather":
                for be in args.backends:
                    for w in ("clear", "rain", "snow"):
                        for b in (["pr439", "main"] if flip else ["main", "pr439"]):
                            out.append(case(g, b, be, "enhanced", weather=w, arm=w, rep=rep))
            elif g == "4684-vram":
                for be in args.backends:
                    for arm, env, pr in (("normal_vram", {}, False), ("constrained_vram", pressure_env, True)):
                        for b in (["pr4684", "main"] if flip else ["main", "pr4684"]):
                            out.append(case(g, b, be, args.vram_mode, arm=arm, env=env, pressure=pr, rep=rep))
            elif g in ("4684-streaming", "4684-recovery"):
                pr = g == "4684-recovery"
                for be in args.backends:
                    for b in (["pr4684", "main"] if flip else ["main", "pr4684"]):
                        out.append(case(g, b, be, args.vram_mode, view="free",
                                        arm="constrained_flight" if pr else "normal_flight",
                                        env=pressure_env if pr else {}, pressure=pr,
                                        route="out_and_back", rep=rep))
    return out


def prime_key(c):
    """What decides the pipelines and textures an unmeasured run has to have made first."""
    s = c["settings"]
    return "|".join([c["build"], c["backend"], c["mode"], c["weather"], s.get("mirror_refresh", "off"),
                     s.get("upscaler", "fsr1"), c["env"].get("OMSI_SCENE_BRANCH_MODE", "")])


def home_key(c):
    return f"{c['build']}-{c['backend']}"


# --------------------------------------------------------------------------------------------
# Settings

def read_cfg(path):
    entries = []
    if path and Path(path).is_file():
        for line in Path(path).read_text(encoding="utf-8-sig", errors="replace").splitlines():
            if "=" in line and not line.lstrip().startswith("#"):
                k, v = line.split("=", 1)
                entries.append((k.strip(), v.strip()))
    return entries


def requested_settings(base, c, args):
    d = dict(base)
    d.update(FIXED_SETTINGS)
    d.update(MIRRORS_OFF)
    d.update(FSR_BALANCED)
    d.update({"graphics": c["mode"], "enhanced": "1" if c["mode"] == "enhanced" else "0",
              "graphics_api": c["backend"], "shadows": "1" if args.shadows == "on" else "0",
              "shadow_size": "256"})
    d.update(c["settings"])
    return d


def write_cfg(path, values):
    lines = ["# openOMSI benchmark settings: the player's settings with the benchmark's keys set"]
    lines += [f"{k}={v}" for k, v in values.items()]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


# --------------------------------------------------------------------------------------------
# Windows helpers

IS_WIN = os.name == "nt"
_USER32 = None


def user32():
    """user32 with its argument types declared (a 64-bit window handle must not go through a C int)."""
    global _USER32
    if _USER32 is None:
        import ctypes
        from ctypes import wintypes
        u = ctypes.WinDLL("user32", use_last_error=True)
        u.EnumWindowsProc = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        u.EnumWindows.argtypes = [u.EnumWindowsProc, wintypes.LPARAM]
        u.EnumWindows.restype = wintypes.BOOL
        u.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
        u.GetWindowThreadProcessId.restype = wintypes.DWORD
        u.IsWindowVisible.argtypes = [wintypes.HWND]
        u.IsWindowVisible.restype = wintypes.BOOL
        u.IsIconic.argtypes = [wintypes.HWND]
        u.IsIconic.restype = wintypes.BOOL
        u.GetForegroundWindow.argtypes = []
        u.GetForegroundWindow.restype = wintypes.HWND
        u.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        u.PostMessageW.restype = wintypes.BOOL
        _USER32 = u
    return _USER32


def window_pid(hwnd):
    import ctypes
    from ctypes import wintypes
    owner = wintypes.DWORD()
    user32().GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    return owner.value


def game_windows(pid):
    if not IS_WIN:
        return []
    u = user32()
    found = []

    def visit(hwnd, _):
        if hwnd and window_pid(hwnd) == pid and u.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True
    cb = u.EnumWindowsProc(visit)
    u.EnumWindows(cb, 0)
    return found


def request_close(proc):
    """WM_CLOSE to the game's own windows: the same way out as its close button (the profile is written)."""
    if IS_WIN:
        sent = False
        for h in game_windows(proc.pid):
            sent |= bool(user32().PostMessageW(h, 0x0010, 0, 0))
        return sent
    try:
        proc.send_signal(signal.SIGTERM)
        return True
    except OSError:
        return False


def window_state(pid):
    """(foreground, minimized) of the game's window, or (None, None) off Windows."""
    if not IS_WIN:
        return None, None
    fg = user32().GetForegroundWindow()
    wins = game_windows(pid)
    return bool(fg) and window_pid(fg) == pid, any(user32().IsIconic(h) for h in wins)


def keep_awake(on):
    if IS_WIN:
        import ctypes
        flags = 0x80000000 | (0x00000001 | 0x00000002 if on else 0)
        ctypes.windll.kernel32.SetThreadExecutionState(flags)


def running_games():
    if not IS_WIN:
        return []
    r = subprocess.run(["tasklist", "/FI", "IMAGENAME eq openomsi.exe", "/FO", "CSV", "/NH"],
                       capture_output=True, text=True)
    return [l for l in r.stdout.splitlines() if "openomsi.exe" in l.lower()]


SAMPLER = r'''param([int]$GamePid,[int]$Period,[string]$OutputFile)
$ErrorActionPreference='Stop'
while ($true) {
  $p=Get-Process -Id $GamePid -ErrorAction SilentlyContinue
  if (!$p) { break }
  $row=[ordered]@{utc=[DateTime]::UtcNow.ToString('o');working_set_bytes=$p.WorkingSet64;private_bytes=$p.PrivateMemorySize64;cpu_seconds=$p.CPU;dedicated_bytes=$null;shared_bytes=$null;gpu_status='unavailable';adapters=@()}
  try {
    $pattern='^pid_'+$GamePid+'_'
    $mem=@(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory | Where-Object {$_.Name -match $pattern})
    if ($mem.Count -gt 0) {
      $row.dedicated_bytes=($mem | Measure-Object DedicatedUsage -Sum).Sum
      $row.shared_bytes=($mem | Measure-Object SharedUsage -Sum).Sum
      $row.adapters=@(foreach ($m in $mem) { [pscustomobject]@{adapter=($m.Name -replace '^pid_\d+_', '');dedicated_bytes=$m.DedicatedUsage;shared_bytes=$m.SharedUsage} })
      $row.gpu_status='ok'
    } else { $row.gpu_status='no process GPU counters' }
  } catch { $row.gpu_status=$_.Exception.Message }
  ($row | ConvertTo-Json -Compress -Depth 5) | Add-Content -LiteralPath $OutputFile -Encoding UTF8
  Start-Sleep -Seconds $Period
}
'''


def capture_hardware(out):
    if not IS_WIN:
        save_json(out / "hardware.json", {"note": "not Windows"})
        return
    cmd = ("[pscustomobject]@{CPU=@(Get-CimInstance Win32_Processor | Select Name,NumberOfCores,NumberOfLogicalProcessors,MaxClockSpeed);"
           "GPU=@(Get-CimInstance Win32_VideoController | Select Name,DriverVersion,DriverDate,AdapterRAM,PNPDeviceID);"
           "RAM=(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory;"
           "OS=(Get-CimInstance Win32_OperatingSystem | Select Caption,Version,BuildNumber);"
           "Power=(powercfg /getactivescheme)} | ConvertTo-Json -Depth 5")
    try:
        r = subprocess.run(["powershell.exe", "-NoProfile", "-Command", cmd], capture_output=True, timeout=60)
        (out / "hardware.json").write_bytes(r.stdout)
    except (OSError, subprocess.TimeoutExpired) as e:
        save_json(out / "hardware.json", {"error": str(e)})


# --------------------------------------------------------------------------------------------
# Log parsing

RX = {
    "build": re.compile(r"openOMSI (\S+), build ([0-9a-f]{7,40}[^\r\n]*)"),
    "adapter": re.compile(r"graphics adapter: (.+?) \((\w+), (\w+), (\d+) MB of its own\)"),
    "renderer": re.compile(r"renderer: (.+?) \((\w+)\), (\S+), (\d+)x MSAA"),
    "seed": re.compile(r"script random seed (\d+)"),
    "budget_start": re.compile(r"texture budget: (\d+) MB, video memory: (\d+) MB"),
    "budget_pass": re.compile(r"texture budget: ([\d.]+) of ([\d.]+) MB in use; on the card ([\d.]+) of ([\d.]+) MB "
                              r"\(textures ([\d.]+), meshes ([\d.]+), the rest ([\d.]+)[^)]*\); (\d+) textures lost a level "
                              r"\((\d+) materials rebound\), (\d+) coming back"),
    "swapped": re.compile(r"textures: (\d+) compressed ones swapped in"),
    "count": re.compile(r"profile count (.+?): ([\d.]+) a frame"),
    "gmem": re.compile(r"profile graphics memory: (\d+) MB in (\d+) allocations, (\d+) MB reserved"),
    "weather": re.compile(r"weather custom: fog range ([\d.]+) m, precip \[([^\]]*)\]"),
    "map_ready": re.compile(r"map ready after ([\d.]+) s: (\d+) tiles"),
    "interval": re.compile(r"profile interval: ([\d.]+) fps over ([\d.]+) s"),
    "input": re.compile(r"input script t=([\d.]+): (.+)$"),
}
ERR = {
    "device_lost": re.compile(r"graphics device was lost|device is taken for lost", re.I),
    "out_of_memory": re.compile(r"out of memory|outofmemory|ran out of memory", re.I),
    "gpu_error": re.compile(r"\bGPU error\b|wgpu error|validation error", re.I),
    "safer_graphics": re.compile(r"safer graphics after a lost graphics device", re.I),
    "allocation_failed": re.compile(r"failed to allocate|allocation failed|could not allocate", re.I),
}


def message(line):
    i = line.find("] ")
    return line[i + 2:] if line.startswith("[") and i > 0 else line


def parse_console(text):
    d = dict(errors={k: 0 for k in ERR}, counts={}, budget_passes=0, textures_lost_level=0,
             textures_coming_back=0, compressed_swapped=0, input=[], warn_lines=0, error_lines=0)
    peak_card = None
    for raw in text.splitlines():
        if " WARN " in raw[:40]:
            d["warn_lines"] += 1
        if " ERROR " in raw[:40]:
            d["error_lines"] += 1
        m = message(raw)
        for k, rx in ERR.items():
            if rx.search(m):
                d["errors"][k] += 1
        if "build" not in d and RX["build"].search(m):
            g = RX["build"].search(m)
            d["version"], d["build"] = g.group(1).rstrip(","), g.group(2).strip()
        g = RX["adapter"].search(m)
        if g and "adapter" not in d:
            d.update(adapter=g.group(1), adapter_type=g.group(2), adapter_backend=g.group(3).lower(),
                     adapter_vram_mb=int(g.group(4)))
        g = RX["renderer"].search(m)
        if g and "renderer" not in d:
            d["renderer"] = m
            d["renderer_msaa"] = int(g.group(4))
        g = RX["seed"].search(m)
        if g:
            d["seed"] = int(g.group(1))
        g = RX["budget_start"].search(m)
        if g and "budget_texture_mb" not in d:
            d["budget_texture_mb"], d["budget_video_mb"] = int(g.group(1)), int(g.group(2))
        g = RX["budget_pass"].search(m)
        if g:
            d["budget_passes"] += 1
            d["textures_lost_level"] += int(g.group(8))
            d["textures_coming_back"] += int(g.group(10))
            card = float(g.group(3))
            if peak_card is None or card > peak_card[0]:
                peak_card = (card, float(g.group(5)), float(g.group(6)), float(g.group(7)), float(g.group(4)))
        g = RX["swapped"].search(m)
        if g:
            d["compressed_swapped"] += int(g.group(1))
        g = RX["count"].search(m)
        if g:
            d["counts"][g.group(1).strip()] = float(g.group(2))
        g = RX["gmem"].search(m)
        if g:
            d.update(alloc_mb=int(g.group(1)), alloc_count=int(g.group(2)), alloc_reserved_mb=int(g.group(3)))
        g = RX["weather"].search(m)
        if g:
            nums = [float(x) for x in re.findall(r"-?[\d.]+", g.group(2))]
            d["weather_precip"] = int(nums[0]) if nums else None
        g = RX["map_ready"].search(m)
        if g and "map_ready_s" not in d:
            d["map_ready_s"], d["tiles_at_ready"] = float(g.group(1)), int(g.group(2))
        g = RX["input"].search(m)
        if g:
            d["input"].append((float(g.group(1)), g.group(2).strip()))
        if "renderer: compiling the FSR 1 shaders" in m:
            d["fsr_compiled"] = True
        if "FSR 1 (the standard upscaler stays)" in m:
            d["fsr_refused"] = True
        if "conservative enhanced scene branches" in m:
            d["conservative_branches"] = True
        if m.startswith("settings from "):
            d["settings_line"] = m
    if peak_card:
        d.update(card_peak_mb=peak_card[0], card_textures_mb=peak_card[1], card_meshes_mb=peak_card[2],
                 card_rest_mb=peak_card[3], card_cap_mb=peak_card[4])
    return d


def first_play_line(text):
    """True once the log shows a frame of play: the map is ready and a second of frames was counted."""
    i = text.find("map ready after")
    if i < 0:
        return False
    for g in RX["interval"].finditer(text, i):
        if float(g.group(1)) > 0:
            return True
    return False


# --------------------------------------------------------------------------------------------
# One run

def flight_script(t_ready, run_dir):
    """OMSI_INPUT for the free-camera flight. Its times count from the process start, so it is
    placed from the map-ready time measured before, centred in the measured window."""
    a = round(t_ready + WARMUP_S + 13.5, 1)
    # (the script splits on spaces: an absolute path only when it has none)
    where = (lambda n: str(run_dir / n)) if not re.search(r"\s|;", str(run_dir)) else (lambda n: n)
    steps = [(a - 2, "shot " + where("shot_1_origin_before.png")), (a, "keydown W"), (a + 40, "keyup W"),
             (a + 42, "shot " + where("shot_2_far.png")), (a + 45, "keydown S"), (a + 85, "keyup S"),
             (a + 87, "shot " + where("shot_3_origin_back.png")), (a + 95, "shot " + where("shot_4_origin_back_8s.png"))]
    return "; ".join(f"t={t:.1f} {c}" for t, c in steps), steps


def shot_script(t_ready, run_dir, view):
    """OMSI_INPUT for a screenshot run: two pictures a few seconds after the map is ready. Its
    times count from the process start, so `t_ready` is the map-ready time of the measured run
    just before (same build, API and mode, warm caches)."""
    # (the loading screen stays up some seconds after "map ready" while the last tiles come in)
    a = round(t_ready + 9.0, 1)
    where = (lambda n: str(run_dir / n)) if not re.search(r"\s|;", str(run_dir)) else (lambda n: n)
    steps = [(a, "shot " + where(f"shot_{view}_1.png")), (a + 4.0, "shot " + where(f"shot_{view}_2.png"))]
    return "; ".join(f"t={t:.1f} {c}" for t, c in steps), steps


def game_env(c, args, home, profile_json, input_script, prime):
    env = {k: v for k, v in os.environ.items() if not (k.upper().startswith("OMSI_") or k.upper().startswith("WGPU_"))}
    env.update({"HOME": str(home), "RUST_LOG": "info", "OMSI_PROFILE": "1", "OMSI_SEED": str(args.seed),
                "OMSI_BACKEND": c["backend"], "OMSI_NO_UPDATE": "1", "OMSI_NO_PRESENCE": "1",
                "OMSI_NO_GUARD": "1", "OMSI_NO_PLUGINS": "1"})
    if not prime:
        env["OMSI_PROFILE_JSON"] = str(profile_json)
    if args.diagnostic:
        env["OMSI_GPU_TIMERS"] = "1"
    env.update(c["env"])
    if input_script:
        env["OMSI_INPUT"] = input_script
    return env


def game_argv(exe, c, args, exit_after):
    s = SCENES[args.scene]
    argv = [str(exe), "--root", str(args.root), "--no-menu", "--no-plugins", "--map", s["map"], "--bus", s["bus"],
            "--time", s["time"], "--number", s["number"], "--hof", s["hof"], "--entry", s["entry"],
            "--date", s["date"], "--traffic", str(c["traffic"] if c["traffic"] is not None else args.traffic),
            "--view", c["view"], "--weather", WEATHERS[c["weather"]], "--exit-after", f"{exit_after:.0f}"]
    if c["passengers"]:
        argv.append("--passengers")
    if c["schedule"] and (c["traffic"] is None or c["traffic"] > 0):
        argv.append("--schedule")
    return argv


def early_problem(text, args, backend):
    """A wrong adapter or API shows in the log before the map loads: stop there."""
    g = RX["adapter"].search(text)
    if not g:
        return None
    if not re.search(args.adapter_regex, g.group(1), re.I) or int(g.group(4)) < args.adapter_min_vram_mb:
        return ("adapter_mismatch", f"the game opened {g.group(1)} ({g.group(4)} MB)")
    if g.group(3).lower() != backend:
        return ("backend_mismatch", f"the game opened {g.group(3)} instead of {backend}")
    return None


def launch_and_watch(argv, env, cwd, console_path, args, close_after_play, backend, sampler_path=None):
    """Run the game until `close_after_play` seconds after its first frame of play, then close it."""
    res = dict(run_dir=str(cwd), launch_utc=utcnow().isoformat(), play_utc=None, close_utc=None, exit_utc=None,
               exit_code=None, closed_by="", not_foreground_s=0.0, minimized_s=0.0, status="exited")
    with open(console_path, "wb") as out:
        try:
            flags = subprocess.CREATE_NEW_PROCESS_GROUP if IS_WIN else 0
            proc = subprocess.Popen(argv, env=env, cwd=str(cwd), stdout=out, stderr=subprocess.STDOUT,
                                    creationflags=flags)
        except OSError as e:
            res.update(status="launch_failed", error=str(e))
            return res
        sampler = sampler_err = None
        if sampler_path and IS_WIN and args.sampler_period > 0:
            ps1 = cwd / "sampler.ps1"
            ps1.write_text(SAMPLER, encoding="utf-8")
            sampler_err = open(cwd / "sampler-errors.log", "wb")
            sampler = subprocess.Popen(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(ps1),
                                        "-GamePid", str(proc.pid), "-Period", str(args.sampler_period),
                                        "-OutputFile", str(sampler_path)],
                                       stdout=subprocess.DEVNULL, stderr=sampler_err)
        t0 = time.monotonic()
        play = close_sent = None
        last_check = t0
        try:
            while proc.poll() is None:
                time.sleep(0.5)
                now = time.monotonic()
                if play is None:
                    text = console_path.read_text(encoding="utf-8", errors="replace")
                    wrong = early_problem(text, args, backend)
                    if wrong:
                        res.update(status=wrong[0], error=wrong[1])
                        close_sent = now
                        request_close(proc)
                        break
                    if first_play_line(text):
                        play = now
                        res["play_utc"] = utcnow().isoformat()
                        res["load_wall_s"] = round(now - t0, 1)
                    elif now - t0 > args.load_timeout:
                        res["status"] = "load_timeout"
                        close_sent = now
                        request_close(proc)
                        break
                else:
                    if close_sent is None and IS_WIN and now - play > WARMUP_S:
                        fg, mini = window_state(proc.pid)
                        dt_ = now - last_check
                        if fg is False:
                            res["not_foreground_s"] += dt_
                        if mini:
                            res["minimized_s"] += dt_
                    if close_sent is None and now - play >= close_after_play:
                        close_sent = now
                        res["close_utc"] = utcnow().isoformat()
                        res["closed_by"] = "runner" if request_close(proc) else "runner_failed"
                last_check = now
                if close_sent is not None and now - close_sent > args.close_grace:
                    break
            if proc.poll() is None and close_sent is not None:
                try:
                    proc.wait(timeout=max(1.0, args.close_grace - (time.monotonic() - close_sent)))
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    if res["status"] == "exited":
                        res["status"] = "killed"
        except KeyboardInterrupt:
            request_close(proc)
            try:
                proc.wait(timeout=args.close_grace)
            except subprocess.TimeoutExpired:
                proc.kill()
            raise
        finally:
            if proc.poll() is None:
                proc.kill()
            res["exit_code"] = proc.returncode
            res["exit_utc"] = utcnow().isoformat()
            res["wall_s"] = round(time.monotonic() - t0, 1)
            if sampler and sampler.poll() is None:
                sampler.terminate()
            if sampler_err:
                sampler_err.close()
        if not res["closed_by"] and res["status"] == "exited":
            res["closed_by"] = "game" if play else "game_before_play"
    return res


def measure_start(watch):
    if not watch.get("play_utc"):
        return None
    return (dt.datetime.fromisoformat(watch["play_utc"]) + dt.timedelta(seconds=WARMUP_S)).isoformat()


def sample_summary(path, start_iso, end_iso):
    rows = []
    if path and path.exists():
        for line in path.read_text(encoding="utf-8-sig", errors="replace").splitlines():
            try:
                rows.append(json.loads(line.lstrip("\ufeff")))
            except ValueError:
                pass
    if not rows or not start_iso or not end_iso:
        return {}
    a = dt.datetime.fromisoformat(start_iso)
    b = dt.datetime.fromisoformat(end_iso)

    def when(r):
        try:
            return dt.datetime.fromisoformat(re.sub(r"(\.\d{6})\d+", r"\1", r["utc"]).replace("Z", "+00:00"))
        except (KeyError, ValueError):
            return None
    inside = [r for r in rows if when(r) and a <= when(r) <= b]
    out = {"samples": len(inside)}
    target = a + dt.timedelta(seconds=120.0 - WARMUP_S)
    after_two_minutes = [r for r in inside if when(r) >= target]
    if after_two_minutes:
        sample = min(after_two_minutes, key=when)
        delay = (when(sample) - target).total_seconds()
        if delay <= 10:
            out["sample_120s_utc"] = sample["utc"]
            out["sample_120s_delay_s"] = round(delay, 3)
            for key, name in (("working_set_bytes", "ram_ws"), ("private_bytes", "ram_private"),
                              ("dedicated_bytes", "vram_dedicated")):
                if numeric(sample.get(key)):
                    out[name + "_at_120s_mib"] = round(sample[key] / 2 ** 20, 1)

    def agg(key, name):
        vals = [r[key] / 2 ** 20 for r in inside if numeric(r.get(key))]
        if vals:
            out[name + "_mean_mib"] = round(statistics.mean(vals), 1)
            out[name + "_max_mib"] = round(max(vals), 1)
    agg("working_set_bytes", "ram_working_set")
    agg("private_bytes", "ram_private")
    agg("dedicated_bytes", "vram_dedicated")
    agg("shared_bytes", "vram_shared")
    statuses = sorted({str(r.get("gpu_status") or "unavailable") for r in inside if r.get("gpu_status") != "ok"})
    if statuses:
        out["gpu_counter_notes"] = statuses
    return out


def same_setting(a, b):
    a, b = str(a).strip().lower(), str(b).strip().lower()
    alias = {"true": "1", "on": "1", "yes": "1", "false": "0", "off": "0", "no": "0"}
    if alias.get(a, a) == alias.get(b, b):
        return True
    try:
        return abs(float(a) - float(b)) < 1e-6
    except ValueError:
        return False


def validate(c, args, prov, profile, con, watch, req, eff, measure_s, exe_ok):
    reasons = []

    def bad(code, why):
        reasons.append((code, why))
    if watch["status"] != "exited":
        bad(watch["status"], f"runner: {watch['status']}")
    elif watch.get("closed_by") == "game_before_play":
        bad("crashed", f"the game ended before the first frame of play (exit code {watch.get('exit_code')})")
    if watch.get("exit_code") not in (0, None) and watch["status"] == "exited":
        bad("nonzero_exit", f"exit code {watch['exit_code']}")
    if not exe_ok:
        bad("exe_changed", "openomsi.exe changed during the run (an update?)")
    adapter = con.get("adapter") or ""
    if not re.search(args.adapter_regex, adapter, re.I) or (con.get("adapter_vram_mb") or 0) < args.adapter_min_vram_mb:
        bad("adapter_mismatch", f"adapter {adapter!r} with {con.get('adapter_vram_mb')} MB, expected /{args.adapter_regex}/ "
                                f"with at least {args.adapter_min_vram_mb} MB")
    if con.get("adapter_backend") and con["adapter_backend"] != c["backend"]:
        bad("backend_mismatch", f"backend {con['adapter_backend']} instead of {c['backend']}")
    if not profile:
        bad("missing_profile", "no profile JSON")
        return reasons
    s, r = profile.get("summary") or {}, profile.get("run") or {}
    if numeric(profile.get("warmup_seconds")) and abs(profile["warmup_seconds"] - WARMUP_S) > 0.01:
        bad("warmup_mismatch", f"profile warm-up {profile['warmup_seconds']} s, expected {WARMUP_S} s")
    if not all(numeric(s.get(k)) and s[k] > 0 for k in ("frames", "average_fps", "measured_seconds")):
        bad("empty_profile", "profile has no frames")
        return reasons
    ms = s["measured_seconds"]
    if ms < measure_s:
        bad("short_measurement", f"measured {ms:.1f} s, less than {measure_s:.0f} s")
    elif ms > measure_s + CLOSE_GUARD_S + 15:
        bad("overrun", f"measured {ms:.1f} s: closed late (by --exit-after?)")
    m = re.search(r"\((\w+)\)\s*$", str(profile.get("adapter", "")))
    if m and m.group(1).lower() != c["backend"]:
        bad("backend_mismatch", f"profile adapter {profile.get('adapter')}")
    if str(r.get("graphics")) != c["mode"]:
        bad("mode_mismatch", f"graphics {r.get('graphics')} instead of {c['mode']}")
    if list(r.get("window") or []) != [1280, 720]:
        bad("window_mismatch", f"window {r.get('window')}")
    exp_scale = c["expect"].get("scale", FSR_SCALE["balanced"])
    win, scene = r.get("window") or [0, 0], r.get("scene") or [0, 0]
    if not (len(win) == 2 and len(scene) == 2 and win[0] and win[1]
            and all(abs(scene[i] / win[i] - exp_scale) <= 0.02 for i in range(2))):
        bad("render_scale_mismatch", f"scene {scene} in window {win}, expected scale {exp_scale}")
    want_shadows = args.shadows == "on"
    if bool(r.get("shadows")) != want_shadows or (want_shadows and r.get("shadow_size") != 256):
        bad("shadow_mismatch", f"shadows {r.get('shadows')} size {r.get('shadow_size')}")
    want_mirrors = c["expect"].get("mirrors", "off")
    if str(r.get("mirrors")) != want_mirrors:
        bad("mirror_mismatch", f"mirrors {r.get('mirrors')} instead of {want_mirrors}")
    if r.get("vsync") not in (False, 0) or str(r.get("max_fps")) != "1000":
        bad("fps_cap_mismatch", f"vsync {r.get('vsync')} max_fps {r.get('max_fps')}")
    if c["expect"].get("fsr", True):
        if not con.get("fsr_compiled") or con.get("fsr_refused"):
            bad("fsr_unverified", "no 'compiling the FSR 1 shaders' line, or FSR 1 was refused")
    if con.get("weather_precip") != WEATHER_PRECIP[c["weather"]]:
        bad("weather_unverified", f"log precipitation {con.get('weather_precip')} for {c['weather']}")
    if con.get("seed") != args.seed:
        bad("seed_unverified", f"log seed {con.get('seed')}")
    if con["errors"]["safer_graphics"]:
        bad("graphics_fallback", "the game lowered its graphics after a lost device")
    if con["errors"]["device_lost"]:
        bad("device_lost", f"{con['errors']['device_lost']} device-lost lines")
    if c["pressure"]:
        if con.get("budget_texture_mb") != args.pressure_texture_mb or con.get("budget_video_mb") != args.pressure_video_mb:
            bad("pressure_unverified", f"startup budget {con.get('budget_texture_mb')} MB textures, "
                                       f"{con.get('budget_video_mb')} MB video; asked {args.pressure_texture_mb}/{args.pressure_video_mb}")
    if c["env"].get("OMSI_SCENE_BRANCH_MODE") == "conservative" and not con.get("conservative_branches"):
        bad("ab_flag_unverified", "conservative branches asked but not reported by the renderer")
    if c["env"].get("OMSI_SCENE_BRANCH_MODE") == "optimized" and con.get("conservative_branches"):
        bad("ab_flag_unverified", "optimized asked but the renderer reports conservative branches")
    if watch.get("not_foreground_s", 0) > 2 or watch.get("minimized_s", 0) > 0:
        bad("window_not_foreground", f"window not in front {watch['not_foreground_s']:.0f} s, minimized {watch['minimized_s']:.0f} s")
    for k in ("graphics", "graphics_api", "shadow_size", "mirror_refresh", "upscaler", "fsr_quality", "resolution", "max_fps", "vsync"):
        if eff and k in req and eff.get(k) is not None and not same_setting(eff[k], req[k]):
            bad("settings_changed", f"{k}: asked {req[k]}, the game saved {eff.get(k)}")
    if c["route"]:
        ready = con.get("map_ready_s")
        times = [t for t, _ in con["input"]]
        if not ready or len(times) < 8:
            bad("script_timing", f"input script incomplete: {len(times)} of 8 steps ran")
        elif times[0] < ready + WARMUP_S + 2 or times[-1] > ready + WARMUP_S + measure_s - 2:
            bad("script_timing", f"flight from t={times[0]:.0f} to t={times[-1]:.0f} s is not inside the measured window "
                                 f"(map ready at {ready:.0f} s)")
        missing = [n for n in ("shot_1_origin_before.png", "shot_3_origin_back.png")
                   if not (Path(watch["run_dir"]) / n).exists()]
        if missing:
            bad("shots_missing", "screenshots not written: " + ", ".join(missing))
    return reasons


def run_case(c, n, total, args, session, state, builds, base_cfg, calib, prime=False):
    prov = builds[c["build"]]
    exe = Path(prov["exe_path"])
    kind = "prime" if prime else "run"
    attempts = state["cases"].setdefault(c["id"], {"attempts": []})["attempts"] if not prime else []
    idx = len(attempts) + 1
    run_dir = session / ("primes" if prime else "runs") / (f"{n:03d}_{c['id']}" + ("" if prime else f"__a{idx}"))
    if run_dir.exists():
        shutil.rmtree(run_dir)
    run_dir.mkdir(parents=True)
    home = session / "homes" / home_key(c)
    req = requested_settings(base_cfg, c, args)
    write_cfg(home / ".openomsi" / "settings.cfg", req)
    write_cfg(run_dir / "settings-requested.cfg", req)
    measure_s = SMOKE_MEASURE_S if args.smoke else MEASURE_S
    script = steps = None
    if c["route"] and not prime:
        t_ready = calib.get(prime_key(c))
        if t_ready is None:
            t_ready = args.assume_load
        script, steps = flight_script(t_ready, run_dir)
    close_after = (args.prime_seconds if prime else WARMUP_S + measure_s + CLOSE_GUARD_S)
    exit_after = args.load_timeout + WARMUP_S + measure_s + CLOSE_GUARD_S + 90
    argv = game_argv(exe, c, args, exit_after)
    env = game_env(c, args, home, run_dir / "profile.json", script, prime)
    shown_env = {k: v for k, v in env.items() if k.startswith("OMSI_") or k in ("HOME", "RUST_LOG")}
    meta = dict(id=c["id"], kind=kind, attempt=idx, case=c, argv=argv, env=shown_env, exe=str(exe),
                start=stamp(), flight_steps=steps)
    (run_dir / "command.txt").write_text(subprocess.list2cmdline(argv), encoding="utf-8")
    exe_before = sha256_file(exe)
    if exe_before != prov["exe_sha256"]:
        raise RuntimeError(f"{exe} no longer matches its recorded SHA-256. Stopping.")
    log(f"{'PRIME' if prime else 'RUN  '} {n}/{total} {c['id']}" + (f" (attempt {idx})" if not prime else ""))
    others = running_games()
    if others:
        raise RuntimeError("Another openomsi.exe is running. Close it first: " + "; ".join(others))
    watch = launch_and_watch(argv, env, run_dir, run_dir / "console.log", args, close_after, c["backend"],
                             None if prime else run_dir / "memory.jsonl")
    exe_ok = sha256_file(exe) == exe_before
    text = (run_dir / "console.log").read_text(encoding="utf-8", errors="replace")
    con = parse_console(text)
    if con.get("map_ready_s"):
        calib[prime_key(c)] = con["map_ready_s"]
    eff_path = home / ".openomsi" / "settings.cfg"
    if eff_path.exists():
        shutil.copy2(str(eff_path), str(run_dir / "settings-effective.cfg"))
    eff = dict(read_cfg(eff_path))
    meta.update(watch=watch, end=stamp(), console=dict((k, v) for k, v in con.items() if k != "input"),
                input_steps=con["input"])
    if prime:
        meta["status"] = "prime_ok" if watch["status"] == "exited" and con.get("map_ready_s") else "prime_" + watch["status"]
        save_json(run_dir / "run.json", meta)
        if watch["status"] in FATAL_STATUSES:
            raise RuntimeError(f"Stopping: {watch['status']}: {watch.get('error')}")
        log(f"      {meta['status']}, map ready after {con.get('map_ready_s')} s")
        return meta
    profile = load_json(run_dir / "profile.json")
    if "build_check" not in prov and con.get("build"):
        prov["build_check"], prov["build_check_note"] = verify_reported_build(prov, con.get("build"))
        prov["reported_build"] = con.get("build")
        prov["reported_version"] = con.get("version")
        save_json(session / "builds.json", builds)
    reasons = validate(c, args, prov, profile, con, watch, req, eff, measure_s, exe_ok)
    if prov.get("build_check") == "mismatch":
        reasons.insert(0, ("build_mismatch", prov.get("build_check_note")))
    if con.get("build") and prov.get("reported_build") and con["build"] != prov["reported_build"]:
        reasons.insert(0, ("build_mismatch", f"this run reports {con['build']}, earlier runs {prov['reported_build']}"))
    status = reasons[0][0] if reasons else "ok"
    if args.smoke and status == "ok":
        status = "smoke"
    shots = sorted(p.name for p in run_dir.glob("shot_*.png"))
    meta.update(status=status, reasons=[f"{a}: {b}" for a, b in reasons], shots=shots,
                exe_sha256=exe_before,
                samples=sample_summary(run_dir / "memory.jsonl", measure_start(watch), watch.get("close_utc") or watch.get("exit_utc")))
    if profile:
        meta["profile_summary"] = {k: v for k, v in (profile.get("summary") or {}).items() if not isinstance(v, (dict, list))}
        meta["profile_run"] = profile.get("run")
        meta["profile_identity"] = {k: profile.get(k) for k in ("version", "build", "adapter", "warmup_seconds")}
    save_json(run_dir / "run.json", meta)
    attempts.append(dict(dir=str(run_dir.relative_to(session)), status=status, reasons=meta["reasons"]))
    msg = f"      {status}"
    if profile and numeric((profile.get("summary") or {}).get("average_fps")):
        ps = profile["summary"]
        msg += f": {ps['average_fps']:.2f} fps, p99 {ps.get('p99_ms', 0):.1f} ms, measured {ps['measured_seconds']:.1f} s"
    if reasons:
        msg += " | " + "; ".join(f"{a}: {b}" for a, b in reasons[:3])
    log(msg)
    return meta


def shot_run(c, meta, args, builds, base_cfg, session):
    """A short unmeasured run right after a valid measured one, only for the screenshots, so a
    picture never lands inside the measured window: the map-ready time of the measured run
    places the two pictures. The PNGs are copied into the measured run's folder."""
    ready = (meta.get("console") or {}).get("map_ready_s")
    run_dir = Path(meta["watch"]["run_dir"])
    if not ready:
        return
    prov = builds[c["build"]]
    shot_dir = run_dir / "screenshot_run"
    shot_dir.mkdir(exist_ok=True)
    home = session / "homes" / home_key(c)
    req = requested_settings(base_cfg, c, args)
    write_cfg(home / ".openomsi" / "settings.cfg", req)
    script, steps = shot_script(ready, shot_dir, c["view"])
    close_after = steps[-1][0] - ready + 4.0
    argv = game_argv(Path(prov["exe_path"]), c, args, args.load_timeout + close_after + 60)
    env = game_env(c, args, home, shot_dir / "profile.json", script, True)
    if running_games():
        return
    log("      screenshots ...")
    launch_and_watch(argv, env, shot_dir, shot_dir / "console.log", args, close_after, c["backend"])
    shots = sorted(p.name for p in shot_dir.glob("shot_*.png"))
    for n in shots:
        shutil.copy2(str(shot_dir / n), str(run_dir / n))
    meta["shots"] = shots
    if not shots:
        meta["shots_note"] = "the screenshot run wrote no picture"
    save_json(run_dir / "run.json", meta)
    log(f"      {len(shots)} screenshot(s)")


# --------------------------------------------------------------------------------------------
# Results

TOP_STAGES = ("render", "present", "player", "traffic", "humans", "scripted", "streaming", "mirrors", "hud", "lights+rain")
COUNT_KEYS = ("main draws", "opaque draws", "blended draws", "main batches", "shadow batches", "prepass batches",
              "ktris main", "ktris shadow near", "ktris shadow close", "ktris shadow far", "visible instances",
              "main pipeline switches", "main material binds")


def na(v, fmt="{:.2f}"):
    if v is None or (isinstance(v, float) and not math.isfinite(v)):
        return "N/A"
    if isinstance(v, (int, float)) and not isinstance(v, bool):
        return fmt.format(v)
    return str(v)


def collect(session):
    rows = []
    builds = load_json(session / "builds.json") or {}
    for rj in sorted((session / "runs").glob("*/run.json")):
        meta = load_json(rj)
        if not meta:
            continue
        prof = load_json(rj.parent / "profile.json") or {}
        s = prof.get("summary") or {}
        c = meta["case"]
        con = meta.get("console", {})
        smp = meta.get("samples", {})
        # Rebuild these fields from raw samples when reporting an older final-10 session.
        watch = meta.get("watch", {})
        if "ram_ws_at_120s_mib" not in smp:
            smp.update(sample_summary(rj.parent / "memory.jsonl", measure_start(watch),
                                     watch.get("close_utc") or watch.get("exit_utc")))
        stages = s.get("stage_average_ms") or {}
        row = dict(id=meta["id"], attempt=meta.get("attempt"), dir=rj.parent.name, status=meta.get("status"),
                   reasons=" | ".join(meta.get("reasons", [])), group=c["group"], build=c["build"], backend=c["backend"],
                   mode=c["mode"], view=c["view"], weather=c["weather"], arm=c["arm"], rep=c["rep"],
                   commit=(builds.get(c["build"], {}).get("source", {}) or {}).get("head_sha"),
                   reported_build=con.get("build"), exe_sha256=meta.get("exe_sha256"),
                   adapter=con.get("adapter"), adapter_backend=con.get("adapter_backend"), adapter_vram_mb=con.get("adapter_vram_mb"),
                   map_ready_s=con.get("map_ready_s"), measured_s=s.get("measured_seconds"), frames=s.get("frames"),
                   fps=s.get("average_fps"), p50_ms=s.get("p50_ms"), p95_ms=s.get("p95_ms"), p99_ms=s.get("p99_ms"),
                   worst_ms=s.get("worst_frame_ms"), over_50ms=s.get("frames_over_50_ms"), over_100ms=s.get("frames_over_100_ms"),
                   jitter_ms=(s.get("evenness") or {}).get("jitter_ms"),
                   cpu_ms_per_frame=s.get("cpu_ms_per_frame"), main_thread_cpu_ms=s.get("main_thread_cpu_ms_per_frame"),
                   cores_busy=s.get("cores_busy"))
        for k in TOP_STAGES:
            row["stage_" + k.replace("+", "_") + "_ms"] = stages.get(k)
        gp = s.get("gpu_pass_ms") or {}
        row["gpu_pass_total_ms"] = sum(v for v in gp.values() if numeric(v)) if gp else None
        for k in COUNT_KEYS:
            row["count_" + k.replace(" ", "_")] = (con.get("counts") or {}).get(k)
        row.update(ram_ws_at_120s_mib=smp.get("ram_ws_at_120s_mib"),
                   ram_private_at_120s_mib=smp.get("ram_private_at_120s_mib"),
                   vram_dedicated_at_120s_mib=smp.get("vram_dedicated_at_120s_mib"),
                   sample_120s_delay_s=smp.get("sample_120s_delay_s"),
                   ram_ws_mean_mib=smp.get("ram_working_set_mean_mib"), ram_ws_max_mib=smp.get("ram_working_set_max_mib"),
                   ram_private_max_mib=smp.get("ram_private_max_mib"),
                   vram_dedicated_mean_mib=smp.get("vram_dedicated_mean_mib"), vram_dedicated_max_mib=smp.get("vram_dedicated_max_mib"),
                   vram_shared_max_mib=smp.get("vram_shared_max_mib"),
                   game_card_peak_mb=con.get("card_peak_mb"), game_card_textures_mb=con.get("card_textures_mb"),
                   game_card_meshes_mb=con.get("card_meshes_mb"), game_alloc_mb=con.get("alloc_mb"),
                   budget_texture_mb=con.get("budget_texture_mb"), budget_video_mb=con.get("budget_video_mb"),
                   budget_passes=con.get("budget_passes"), textures_lost_level=con.get("textures_lost_level"),
                   textures_coming_back=con.get("textures_coming_back"), compressed_swapped=con.get("compressed_swapped"),
                   device_lost=(con.get("errors") or {}).get("device_lost"), out_of_memory=(con.get("errors") or {}).get("out_of_memory"),
                   gpu_errors=(con.get("errors") or {}).get("gpu_error"), alloc_failed=(con.get("errors") or {}).get("allocation_failed"),
                   shots=" ".join(meta.get("shots", [])))
        rows.append(row)
    return rows


def final_rows(rows):
    """The last attempt of each case."""
    last = {}
    for r in rows:
        if r["id"] not in last or r["attempt"] > last[r["id"]]["attempt"]:
            last[r["id"]] = r
    return list(last.values())


def compare_key(r):
    return (r["group"], r["backend"], r["mode"], r["view"], r["weather"])


def pairs(rows):
    """(baseline label, candidate label, key, baseline rows, candidate rows) for each comparison."""
    ok = [r for r in rows if r["status"] == "ok"]
    out = []
    by = {}
    for r in ok:
        by.setdefault(compare_key(r), []).append(r)
    for key, rs in sorted(by.items()):
        group = key[0]
        if group in ("core", "review", "4642-weather", "4642-bound", "4684-vram", "4684-streaming", "4684-recovery"):
            arms = sorted({r["arm"] for r in rs})
            for arm in arms:
                for baseline in ("main", "release"):
                    base = [r for r in rs if r["build"] == baseline and r["arm"] == arm]
                    for cand in BUILDS:
                        if cand in ("main", "release"):
                            continue
                        cr = [r for r in rs if r["build"] == cand and r["arm"] == arm]
                        if base and cr:
                            out.append((baseline, cand, key + (arm,), base, cr))
                for cand, ref in AB_BASE.items():
                    ref_rows = [r for r in rs if r["build"] == ref and r["arm"] == arm]
                    cr = [r for r in rs if r["build"] == cand and r["arm"] == arm]
                    if ref_rows and cr:
                        out.append((ref, cand, key + (arm,), ref_rows, cr))
            if group == "4684-vram":
                for b in ("main", "pr4684"):
                    a_ = [r for r in rs if r["build"] == b and r["arm"] == "normal_vram"]
                    c_ = [r for r in rs if r["build"] == b and r["arm"] == "constrained_vram"]
                    if a_ and c_:
                        out.append((f"{b} normal", f"{b} constrained", key + (b,), a_, c_))
        elif group in ("4642-shader", "4642-timers", "4642-mirrors"):
            arm_pairs = {"4642-shader": [("optimized", "conservative")],
                         "4642-timers": [("adaptive_on", "adaptive_off")],
                         "4642-mirrors": [("main", "occlusion_on"), ("main", "occlusion_off"),
                                          ("occlusion_on", "occlusion_off")]}[group]
            for ref, arm in arm_pairs:
                base = [r for r in rs if r["arm"] == ref]
                cr = [r for r in rs if r["arm"] == arm]
                if base and cr:
                    out.append((ref, arm, key + (arm,), base, cr))
    return out


def mean(rs, k):
    v = [r[k] for r in rs if numeric(r.get(k))]
    return statistics.mean(v) if v else None


def pct(a, b):
    return (b - a) / a * 100 if numeric(a) and numeric(b) and a else None


def write_report(session):
    rows = collect(session)
    if not rows:
        log("No runs to report yet.")
        return None
    final = final_rows(rows)
    sess = load_json(session / "session.json") or {}
    builds = load_json(session / "builds.json") or {}
    cols = list(rows[0].keys())
    with open(session / "results.csv", "w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=cols)
        w.writeheader()
        w.writerows(rows)
    comps = []
    for a, b, key, ar, br in pairs(final):
        comps.append(dict(baseline=a, candidate=b, group=key[0], backend=key[1], mode=key[2], view=key[3],
                          weather=key[4], arm=key[5], n_base=len(ar), n_cand=len(br),
                          fps_base=mean(ar, "fps"), fps_cand=mean(br, "fps"), fps_delta_pct=pct(mean(ar, "fps"), mean(br, "fps")),
                          p99_base=mean(ar, "p99_ms"), p99_cand=mean(br, "p99_ms"), p99_delta_ms=(mean(br, "p99_ms") - mean(ar, "p99_ms")) if numeric(mean(ar, "p99_ms")) and numeric(mean(br, "p99_ms")) else None,
                          ram_120s_base_mib=mean(ar, "ram_ws_at_120s_mib"),
                          ram_120s_cand_mib=mean(br, "ram_ws_at_120s_mib"),
                          vram_peak_base_mib=mean(ar, "vram_dedicated_max_mib"),
                          vram_peak_cand_mib=mean(br, "vram_dedicated_max_mib"),
                          worst_base=mean(ar, "worst_ms"), worst_cand=mean(br, "worst_ms"),
                          fps_values_base=[r["fps"] for r in ar], fps_values_cand=[r["fps"] for r in br]))
    save_json(session / "results.json", dict(script=SCRIPT_VERSION, session=sess, builds=builds, runs=rows,
                                             final_runs=[r["id"] for r in final], comparisons=comps))
    L = ["# openOMSI benchmark: upstream PRs against main and release", "",
         f"Script {SCRIPT_VERSION}. Generated {stamp()}. Raw numbers only: no conclusion is drawn here.", "",
         "## Method", "",
         f"- Measured window: {sess.get('measure_s')} s of play per run, counted by the game's profiler after the map "
         f"loaded and after its {WARMUP_S:.0f} s warm-up; the runner closes the window itself and rejects a run whose "
         "profile measured less.",
         f"- Scene: {sess.get('scene')} ({json.dumps(SCENES.get(sess.get('scene'), {}))}), seed {sess.get('seed')}, traffic "
         f"{sess.get('traffic')}, 1280x720 window, FSR 1 Balanced (scene at 59 %), shadows {sess.get('shadows')} at 256, "
         "mirrors off unless the group says otherwise, V-sync off, no frame limit.",
         f"- Other settings: the player's own settings file, copied once at the start (SHA-256 `{sess.get('base_settings_sha256')}`), "
         "identical for every build; each build and API has its own isolated HOME.",
         f"- Application caches: {'primed by an unmeasured run of the same build, API, mode and weather before its first measured run' if sess.get('prime') else 'not primed'}. OS and driver caches are kept.",
         f"- Video memory pressure (where a group says constrained): OMSI_VIDEO_MEMORY={sess.get('pressure_video_mb')} MB, "
         f"OMSI_TEXTURE_MEMORY={sess.get('pressure_texture_mb')} MB, identical on main and the PR.",
         "- Flight groups: free camera at 30 m/s straight ahead for 40 s, then back for 40 s to the start, screenshots at "
         "the start before and after; the steps are checked against the log to lie inside the measured window.",
         "- RAM at +120 s: first process working-set sample at or after 120 seconds after the first frame of play "
         "(maximum 10 s sampling delay, recorded in CSV). Mean and peak memory use the profiler measurement window.",
         "- RAM and VRAM use Windows per-process counters. The game's own texture and mesh figures are separate.",
         "- Draw calls, batches and triangles: the game's profile counters, per frame over the whole play session "
         "including the warm-up.",
         "- Only runs with status ok enter the comparisons. N/A: not available or not measured.", "",
         "## Builds", "", "| Build | Source | Commit | Reported build | Check | Executable SHA-256 |", "|---|---|---|---|---|---|"]
    for label, p in builds.items():
        src = p.get("source", {})
        where = (f"PR {src.get('repo', REPO)}#{src.get('pr')} run {src.get('run_id')}" if src.get("kind") == "pr"
                 else f"main run {src.get('run_id')}" if src.get("kind") == "main"
                 else f"release {src.get('tag')}" if src.get("kind") == "release" else f"local {src.get('path')}")
        L.append(f"| {label} | {where} | `{(src.get('head_sha') or 'N/A')[:12]}` | {p.get('reported_build', 'N/A')} | "
                 f"{p.get('build_check', 'N/A')}: {p.get('build_check_note', '')} | `{p.get('exe_sha256')}` |")
    L += ["", "## Comparisons", "", "| Group | API | Mode | View | Weather/arm | Baseline -> candidate | FPS | Δ FPS | P99 ms | Worst ms | n |",
          "|---|---|---|---|---|---|---:|---:|---:|---:|---:|"]
    for cm in comps:
        L.append(f"| {cm['group']} | {cm['backend']} | {cm['mode']} | {cm['view']} | {cm['weather']}/{cm['arm']} | "
                 f"{cm['baseline']} -> {cm['candidate']} | {na(cm['fps_base'])} -> {na(cm['fps_cand'])} | "
                 f"{na(cm['fps_delta_pct'], '{:+.1f}%')} | {na(cm['p99_base'], '{:.1f}')} -> {na(cm['p99_cand'], '{:.1f}')} | "
                 f"{na(cm['worst_base'], '{:.0f}')} -> {na(cm['worst_cand'], '{:.0f}')} | {cm['n_base']}/{cm['n_cand']} |")
    if not comps:
        L.append("| N/A | | | | | no valid pair yet | | | | | |")
    L += ["", "## Runs (last attempt of each case)", "",
          "| Case | Status | Measured s | FPS | P50 | P95 | P99 | Worst | >50 ms | RAM WS mean/max MiB | VRAM ded. mean/max MiB | Game tex/mesh MB | Draws | Batches | ktris | CPU ms/frame | Main thread ms | Render ms | Present ms | Lost/back/swapped | Device lost/OOM |",
          "|---|---|---:|---:|---:|---:|---:|---:|---:|---|---|---|---:|---:|---:|---:|---:|---:|---:|---|---|"]
    for r in sorted(final, key=lambda r: r["dir"]):
        L.append(f"| {r['id']} | {r['status']} | {na(r['measured_s'], '{:.1f}')} | {na(r['fps'])} | {na(r['p50_ms'], '{:.1f}')} | "
                 f"{na(r['p95_ms'], '{:.1f}')} | {na(r['p99_ms'], '{:.1f}')} | {na(r['worst_ms'], '{:.0f}')} | {na(r['over_50ms'], '{:.0f}')} | "
                 f"{na(r['ram_ws_mean_mib'], '{:.0f}')}/{na(r['ram_ws_max_mib'], '{:.0f}')} | "
                 f"{na(r['vram_dedicated_mean_mib'], '{:.0f}')}/{na(r['vram_dedicated_max_mib'], '{:.0f}')} | "
                 f"{na(r['game_card_textures_mb'], '{:.0f}')}/{na(r['game_card_meshes_mb'], '{:.0f}')} | "
                 f"{na(r['count_main_draws'], '{:.0f}')} | {na(r['count_main_batches'], '{:.0f}')} | {na(r['count_ktris_main'], '{:.0f}')} | "
                 f"{na(r['cpu_ms_per_frame'])} | {na(r['main_thread_cpu_ms'])} | {na(r['stage_render_ms'])} | {na(r['stage_present_ms'])} | "
                 f"{na(r['textures_lost_level'], '{:.0f}')}/{na(r['textures_coming_back'], '{:.0f}')}/{na(r['compressed_swapped'], '{:.0f}')} | "
                 f"{na(r['device_lost'], '{:.0f}')}/{na(r['out_of_memory'], '{:.0f}')} |")
    bad = [r for r in rows if r["status"] != "ok"]
    L += ["", "## Rejected attempts", ""]
    L += [f"- `{r['dir']}`: {r['status']}: {r['reasons'] or 'see run.json'}" for r in bad] or ["- none"]
    L += ["", "## Not measured", "",
          "- Restore retries of #4684 are not written to the log by the game: N/A. Restores coming back, levels lost and "
          "compressed uploads come from the texture budget lines.",
          "- Tile streaming totals are logged only when the game stops itself (--exit-after); the runner closes it, so "
          "they are N/A. Streaming cost per frame is the profile's `streaming` stage.",
          "- GPU pass times need OMSI_GPU_TIMERS, which these performance runs do not set (see --diagnostic).",
          "- One run per case unless --repeat was given: noisy or regressing cases need repeating before conclusions."]
    L += ["", "## Screenshots", "",
          "Two pictures per core case from a short unmeasured run right after the measured one, main next to the PR.", ""]
    shot_rows = shot_table(final, session)
    L += shot_rows or ["- none"]
    (session / "report.md").write_text("\n".join(L) + "\n", encoding="utf-8")
    write_pr_summary(session, sess, builds, comps, final, shot_rows)
    return rows


def shot_table(final, session):
    """Markdown rows: one per (group, API, mode, view, weather, arm), a picture of each build."""
    by = {}
    for r in final:
        if not r.get("shots"):
            continue
        key = (r["group"], r["backend"], r["mode"], r["view"], r["weather"], r["arm"])
        by.setdefault(key, {})[r["build"]] = r
    if not by:
        return []
    labels = [b for b in BUILDS if any(b in v for v in by.values())]
    out = ["| Case | " + " | ".join(labels) + " |", "|---|" + "---|" * len(labels)]
    for key, rs in sorted(by.items()):
        cells = []
        for b in labels:
            r = rs.get(b)
            first = r["shots"].split()[-1] if r else None
            cells.append(f"![{b}](runs/{r['dir']}/{first})" if first else "N/A")
        out.append(f"| {' / '.join(key)} | " + " | ".join(cells) + " |")
    return out


def write_pr_summary(session, sess, builds, comps, final, shot_rows):
    """pr-summary.md: what goes into the pull request (the comparisons, the failures, the pictures)."""
    ok = [r for r in final if r["status"] == "ok"]
    L = [f"### Benchmark ({sess.get('scene')}, {sess.get('measure_s')} s measured per run, script {SCRIPT_VERSION})", ""]
    adapters = sorted({r["adapter"] for r in final if r.get("adapter")})
    L.append(f"GPU: {', '.join(adapters) or 'N/A'}. Builds: " + ", ".join(
        f"{k} `{((v.get('source') or {}).get('head_sha') or 'local')[:9]}`" for k, v in builds.items()) + ".")
    L += ["", "| API | Mode | View | Weather/arm | Baseline -> candidate | FPS | Δ FPS | P99 ms | RAM at +120 s MiB | VRAM max MiB |",
          "|---|---|---|---|---|---:|---:|---:|---:|---:|"]
    vram = {}
    for r in ok:
        vram.setdefault((r["group"], r["backend"], r["mode"], r["view"], r["weather"], r["arm"], r["build"]), []).append(r)
    for cm in comps:
        vb = mean(vram.get((cm["group"], cm["backend"], cm["mode"], cm["view"], cm["weather"], cm["arm"], cm["baseline"]), []), "vram_dedicated_max_mib")
        vc = mean(vram.get((cm["group"], cm["backend"], cm["mode"], cm["view"], cm["weather"], cm["arm"], cm["candidate"]), []), "vram_dedicated_max_mib")
        rb = mean(vram.get((cm["group"], cm["backend"], cm["mode"], cm["view"], cm["weather"], cm["arm"], cm["baseline"]), []), "ram_ws_at_120s_mib")
        rc = mean(vram.get((cm["group"], cm["backend"], cm["mode"], cm["view"], cm["weather"], cm["arm"], cm["candidate"]), []), "ram_ws_at_120s_mib")
        L.append(f"| {cm['backend']} | {cm['mode']} | {cm['view']} | {cm['weather']}/{cm['arm']} | "
                 f"{cm['baseline']} -> {cm['candidate']} | {na(cm['fps_base'])} -> {na(cm['fps_cand'])} | "
                 f"{na(cm['fps_delta_pct'], '{:+.1f}%')} | {na(cm['p99_base'], '{:.1f}')} -> {na(cm['p99_cand'], '{:.1f}')} | "
                 f"{na(rb, '{:.1f}')} -> {na(rc, '{:.1f}')} | {na(vb, '{:.0f}')} -> {na(vc, '{:.0f}')} |")
    if not comps:
        L.append("| N/A | | | | no valid pair | | | | | |")
    bad = [r for r in final if r["status"] != "ok"]
    L += ["", f"Valid runs: {len(ok)} of {len(final)}."]
    if bad:
        L += ["", "Runs not counted:"] + [f"- `{r['id']}`: {r['status']} {r['reasons']}" for r in bad]
    if shot_rows:
        L += ["", "<details><summary>Screenshots</summary>", ""] + shot_rows + ["", "</details>"]
    unavailable = load_json(session / "unavailable-builds.json") or {}
    if unavailable:
        L += ["", "Builds awaiting a usable Windows artifact:"]
        L += [f"- {label}: {reason}" for label, reason in unavailable.items()]
    planned = set(sess.get("cases", []))
    missing = sorted(planned - {r["id"] for r in final})
    if missing:
        L += ["", f"Planned cases without a result: {len(missing)}. See coverage.json."]
    save_json(session / "coverage.json", dict(planned=len(planned), completed=len(final),
              valid=len(ok), missing_cases=missing, unavailable_builds=unavailable,
              missing_memory_120s=[r["id"] for r in ok if r.get("ram_ws_at_120s_mib") is None]))
    L += ["", "Main/release names identify the builds selected when the session started; exact SHAs are in builds.json."]
    if "pr4733" in builds or "pr4761" in builds:
        L += ["Desktop runs do not validate Android touch performance."]
    if "pr4740" in builds or "pr4761" in builds:
        L += ["Standard-upscaling runs do not validate the Vulkan DLSS path, which requires supported RTX hardware."]
    L += ["Raw data: report.md, results.csv and results.json in the session ZIP."]
    (session / "pr-summary.md").write_text("\n".join(L) + "\n", encoding="utf-8")


def redact(text):
    home = str(Path.home())
    user = os.environ.get("USERNAME") or Path.home().name
    text = re.sub(re.escape(home), "%USERPROFILE%", text, flags=re.I)
    text = re.sub(re.escape(home.replace("\\", "\\\\")), "%USERPROFILE%", text, flags=re.I)
    if user and len(user) > 2:
        text = re.sub(r"(?i)(\\Users\\)" + re.escape(user) + r"\b", r"\1<user>", text)
    return text


def write_zip(session, redact_paths):
    out = session / f"{session.name}.zip"
    skip_dirs = {"homes", "primes"}
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for p in sorted(session.rglob("*")):
            rel = p.relative_to(session)
            if p == out or not p.is_file() or rel.parts[0] in skip_dirs or p.suffix in (".tmp", ".part", ".ps1"):
                continue
            if redact_paths and p.suffix.lower() in (".log", ".json", ".jsonl", ".txt", ".md", ".csv", ".cfg"):
                z.writestr(str(rel).replace("\\", "/"), redact(p.read_text(encoding="utf-8", errors="replace")))
            else:
                z.write(p, str(rel).replace("\\", "/"))
    return out


# --------------------------------------------------------------------------------------------
# Main

def parse_args():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--root", type=Path, help="OMSI 2 folder (required to run)")
    p.add_argument("--groups", nargs="+", choices=list(GROUPS), default=["review"],
                   help="test groups to run: " + "; ".join(f"{k}: {v}" for k, v in GROUPS.items()))
    p.add_argument("--builds", nargs="+", choices=BUILDS, default=list(DEFAULT_BUILDS),
                   help="builds for review/core (default: main and consolidated upstream PR #4761)")
    p.add_argument("--backends", nargs="+", choices=BACKENDS, default=list(DEFAULT_BACKENDS),
                   help="graphics APIs (gl: OpenGL, only when asked)")
    p.add_argument("--modes", nargs="+", choices=MODES, default=list(DEFAULT_MODES), help="default: Vanilla+; pass all three modes for the full 12-case comparison")
    p.add_argument("--views", nargs="+", choices=VIEWS, default=["driver"],
                   help="views for review/core: driver (default) and/or outside")
    p.add_argument("--shots", action="store_true", help="also capture screenshots in separate unmeasured runs")
    p.add_argument("--no-shots", dest="shots", action="store_false",
                   help="skip screenshot runs (default)")
    p.add_argument("--ab-modes", nargs="+", choices=MODES, default=["enhanced"], help="modes of the #4642 timer and mirror A/B")
    p.add_argument("--vram-mode", choices=MODES, default="vanilla_plus", help="mode of the #4684 groups")
    p.add_argument("--scene", choices=list(SCENES), default="brigadeiro")
    p.add_argument("--seed", type=int, default=42)
    p.add_argument("--traffic", type=int, default=30)
    p.add_argument("--shadows", choices=("on", "off"), default="on", help="shadows at 256 on (default) or off")
    p.add_argument("--repeat", type=int, default=1, help="runs per case; even repetitions run in reverse build order")
    p.add_argument("--pressure-video-mb", type=int, default=900)
    p.add_argument("--pressure-texture-mb", type=int, default=300)
    p.add_argument("--exe", action="append", default=[], metavar="BUILD=PATH",
                   help="use a local openomsi.exe (or its folder) instead of downloading, e.g. --exe main=D:\\builds\\main")
    p.add_argument("--plan-only", action="store_true", help="print the case list without network requests or launching")
    p.add_argument("--strict-builds", action="store_true", help="stop instead of deferring a build with unavailable CI")
    p.add_argument("--allow-older-main", action="store_true", help="explicitly allow a successful ancestor build of main")
    p.add_argument("--release-tag", help="select a published release tag instead of GitHub's latest release")
    p.add_argument("--allow-stale-pr", action="store_true",
                   help="benchmark a PR head even if the fork branch has newer commits")
    p.add_argument("--cache", type=Path, default=Path.home() / "Downloads" / "openOMSI-benchmark-builds")
    p.add_argument("--out", type=Path, default=Path.home() / "Downloads" / "openOMSI-benchmarks")
    p.add_argument("--base-settings", type=Path, default=None,
                   help=f"the settings to benchmark with, read only (default: {PRESET_FILE} next to this script, "
                        "else %%USERPROFILE%%\\.openomsi\\settings.cfg)")
    p.add_argument("--resume", type=Path, help="continue an interrupted session folder")
    p.add_argument("--retry-invalid", action="store_true", help="with --resume: run every case without an ok result again")
    p.add_argument("--max-attempts", type=int, default=2)
    p.add_argument("--dry-run", action="store_true", help="check builds, paths and settings and print the plan; start nothing")
    p.add_argument("--download-only", action="store_true")
    p.add_argument("--report-only", type=Path, help="rebuild report, CSV, JSON and ZIP of a session folder")
    p.add_argument("--no-prime", dest="prime", action="store_false", help="skip the unmeasured cache-priming runs")
    p.add_argument("--prime-seconds", type=float, default=30.0)
    p.add_argument("--assume-load", type=float, default=90.0, help="map-ready time (s) assumed for a flight with no priming run")
    p.add_argument("--load-timeout", type=float, default=600.0)
    p.add_argument("--close-grace", type=float, default=90.0)
    p.add_argument("--sampler-period", type=int, default=5, help="seconds between RAM/VRAM samples (0: off)")
    p.add_argument("--adapter-regex", default=r"Radeon R7 (200 Series|240)")
    p.add_argument("--adapter-min-vram-mb", type=int, default=3500)
    p.add_argument("--diagnostic", action="store_true", help="also set OMSI_GPU_TIMERS=1 (GPU pass times; perturbs timing)")
    p.add_argument("--smoke", action="store_true", help=f"{SMOKE_MEASURE_S:.0f} s runs to test the setup; never counted as results")
    p.add_argument("--no-redact", dest="redact", action="store_false", help="keep user paths in the ZIP")
    args = p.parse_args()
    if args.base_settings is None:
        preset = Path(__file__).resolve().parent / PRESET_FILE
        args.base_settings = preset if preset.is_file() else Path.home() / ".openomsi" / "settings.cfg"
    return args


STORED = ("groups", "builds", "backends", "modes", "views", "shots", "ab_modes", "vram_mode", "scene", "seed", "traffic", "shadows",
          "repeat", "pressure_video_mb", "pressure_texture_mb", "prime", "prime_seconds", "smoke", "diagnostic",
          "adapter_regex", "adapter_min_vram_mb", "release_tag", "allow_older_main", "root")


def interrupt(*_):
    raise KeyboardInterrupt


def main():
    args = parse_args()
    signal.signal(signal.SIGINT, interrupt)
    signal.signal(signal.SIGTERM, interrupt)
    if hasattr(signal, "SIGBREAK"):
        signal.signal(signal.SIGBREAK, interrupt)
    if args.report_only:
        session = args.report_only.resolve()
        write_report(session)
        z = write_zip(session, args.redact)
        log(f"Report: {session / 'report.md'}\nZIP: {z}")
        return 0
    if args.resume:
        session = args.resume.resolve()
        sess = load_json(session / "session.json")
        if not sess:
            raise SystemExit(f"{session} has no session.json")
        for k in STORED:
            if k in sess:
                setattr(args, k, Path(sess[k]) if k == "root" else sess[k])
        if sess.get("base_settings_sha256") != sha256_file(session / "base-settings.cfg"):
            raise SystemExit("base-settings.cfg in the session folder was changed; refusing to resume.")
    if args.repeat < 1 or args.max_attempts < 1:
        raise SystemExit("--repeat and --max-attempts must be at least 1")
    needed = set()
    cases = plan_cases(args)
    for c in cases:
        needed.add(c["build"])
    if not cases:
        raise SystemExit("Nothing to run with these groups and builds.")
    if args.plan_only:
        log(f"Script {SCRIPT_VERSION}: {len(cases)} cases, {len({prime_key(c) for c in cases}) if args.prime else 0} priming runs.")
        for c in cases:
            print(c["id"])
        return 0
    if not IS_WIN and not (args.dry_run or args.download_only):
        raise SystemExit("Measured runs require Windows. Use --plan-only or --dry-run to check the setup.")
    problems = []
    if not args.root and not args.dry_run and not args.download_only:
        problems.append("--root is required")
    if args.root:
        s = SCENES[args.scene]
        for rel in (s["map"], s["bus"]):
            if not (Path(args.root) / rel).is_file():
                problems.append(f"missing {Path(args.root) / rel}")
    if args.base_settings and not args.resume and not args.base_settings.is_file():
        log(f"note: {args.base_settings} not found; the game's defaults are the base settings")
    overrides = {}
    for item in args.exe:
        if "=" not in item:
            raise SystemExit(f"--exe expects BUILD=PATH, got {item!r}")
        k, v = item.split("=", 1)
        if k not in BUILDS:
            raise SystemExit(f"--exe: unknown build {k!r}")
        overrides[k] = v
    est_run = (args.assume_load + WARMUP_S + (SMOKE_MEASURE_S if args.smoke else MEASURE_S) + 25) / 60
    est_prime = (args.assume_load + args.prime_seconds + 20) / 60 if args.prime else 0
    n_primes = len({prime_key(c) for c in cases}) if args.prime else 0
    log(f"{len(cases)} measured runs, {n_primes} priming runs; about {len(cases) * est_run + n_primes * est_prime:.0f} min "
        f"if the map loads in {args.assume_load:.0f} s")
    for c in cases:
        print("   ", c["id"], ("[" + " ".join(f"{k}={v}" for k, v in c["env"].items()) + "]") if c["env"] else "")
    # Resume keeps the exact executable identities already measured in this session.
    previous = (load_json(session / "builds.json") or {}) if args.resume else {}
    resolved, unavailable = {}, {}
    for b in sorted(needed, key=BUILDS.index):
        if b in overrides:
            resolved[b] = ("local", overrides[b])
            continue
        if b in previous:
            resolved[b] = ("saved", previous[b])
            log(f"  {b}: pinned to interrupted session ({previous[b]['exe_sha256'][:12]})")
            continue
        log(f"Resolving {b} ...")
        try:
            if b == "main":
                src = resolve_main(args.allow_older_main)
            elif b == "release":
                src = resolve_release(args.release_tag)
            else:
                src = resolve_pr(b, args.allow_stale_pr)
            log(f"  {b}: commit {src['head_sha'][:12]}, source {src['run_url']}")
            resolved[b] = ("ci", src)
        except RuntimeError as error:
            if args.strict_builds:
                raise
            unavailable[b] = str(error)
            log(f"  PENDING {b}: {error}")
    if not resolved:
        raise RuntimeError("No build could be resolved. No game was started.")
    if args.dry_run:
        log(f"Base settings: {args.base_settings}" + ("" if Path(args.base_settings).is_file() else " (not found: game defaults)"))
        base = read_cfg(args.base_settings)
        c0 = cases[0]
        req = requested_settings(base, c0, args)
        log("Settings the benchmark sets (first case): " + ", ".join(
            f"{k}={req[k]}" for k in ("graphics", "graphics_api", "resolution", "upscaler", "fsr_quality", "render_scale",
                                      "shadows", "shadow_size", "mirror_refresh", "vsync", "max_fps")))
        keep = {k: v for k, v in base if k in ("msaa", "anisotropy", "ssao", "texture_compression", "sim_thread", "detail_textures",
                                               "view_distance", "max_obj_dist", "min_obj_size", "rain_quality", "puddles")}
        log("From the player's settings, unchanged: " + (", ".join(f"{k}={v}" for k, v in keep.items()) or "none (game defaults)"))
        for p_ in problems:
            log("PROBLEM: " + p_)
        log("Dry run: nothing was downloaded or started.")
        return 1 if problems or unavailable else 0
    if problems and not args.download_only:
        raise SystemExit("Cannot start: " + "; ".join(problems))
    args.cache.mkdir(parents=True, exist_ok=True)
    builds = {}
    for b, (kind, v) in resolved.items():
        try:
            if kind == "saved":
                prov = v
                exe = Path(prov["exe_path"])
                if not exe.is_file() or sha256_file(exe) != prov["exe_sha256"]:
                    if prov["source"].get("kind") == "local":
                        raise RuntimeError(f"{b}: saved local executable is missing or changed. Restore it or use --exe.")
                    exe, restored = acquire_build(prov["source"], args.cache)
                    if restored["exe_sha256"] != prov["exe_sha256"]:
                        raise RuntimeError(f"{b}: downloaded executable differs from the saved session")
            else:
                exe, prov = local_build(b, v) if kind == "local" else acquire_build(v, args.cache)
        except (RuntimeError, OSError, zipfile.BadZipFile) as error:
            if args.strict_builds or kind == "saved":
                raise
            unavailable[b] = str(error)
            log(f"  PENDING {b}: {error}")
            continue
        prov["exe_path"] = str(exe)
        builds[b] = prov
        log(f"  {b}: {exe} sha256 {prov['exe_sha256'][:16]}")
    if args.download_only:
        save_json(args.cache / "selection-final12.json", dict(builds=builds, unavailable=unavailable))
        return 1 if unavailable else 0
    if not builds:
        raise RuntimeError("No usable executable was downloaded. No game was started.")
    if not args.resume:
        name = dt.datetime.now().strftime("%Y%m%d_%H%M%S") + ("_smoke" if args.smoke else "_final")
        session = (args.out / name).resolve()
        session.mkdir(parents=True)
        base_src = args.base_settings if args.base_settings and args.base_settings.is_file() else None
        if base_src:
            shutil.copy2(str(base_src), str(session / "base-settings.cfg"))
        else:
            (session / "base-settings.cfg").write_text("", encoding="utf-8")
        sess = {k: (str(getattr(args, k)) if k == "root" else getattr(args, k)) for k in STORED}
        sess.update(created=stamp(), script=SCRIPT_VERSION, python=sys.version, platform=sys.platform,
                    measure_s=SMOKE_MEASURE_S if args.smoke else MEASURE_S, warmup_s=WARMUP_S,
                    base_settings_source=str(base_src) if base_src else None,
                    base_settings_sha256=sha256_file(session / "base-settings.cfg"),
                    cases=[c["id"] for c in cases])
        save_json(session / "session.json", sess)
        capture_hardware(session)
    else:
        old = load_json(session / "builds.json") or {}
        for b, prov in builds.items():
            if b in old and old[b].get("exe_sha256") != prov["exe_sha256"]:
                raise SystemExit(f"{b} resolves to a different executable than the interrupted session used "
                                 f"({old[b].get('exe_sha256', '')[:12]} vs {prov['exe_sha256'][:12]}): start a new session.")
            for k in ("build_check", "build_check_note", "reported_build", "reported_version"):
                if k in old.get(b, {}):
                    prov[k] = old[b][k]
    save_json(session / "builds.json", builds)
    save_json(session / "unavailable-builds.json", unavailable)
    base_cfg = read_cfg(session / "base-settings.cfg")
    state = load_json(session / "state.json") or {"cases": {}, "calibration": {}, "primed": []}
    calib = state["calibration"]
    log(f"Session: {session}")
    keep_awake(True)
    try:
        for n, c in enumerate(cases, 1):
            if c["build"] not in builds:
                continue
            entry = state["cases"].get(c["id"], {"attempts": []})
            statuses = [a["status"] for a in entry["attempts"]]
            if "ok" in statuses or ("smoke" in statuses and args.smoke):
                continue
            if statuses and not args.retry_invalid and len(statuses) >= args.max_attempts:
                continue
            if args.retry_invalid:
                entry.setdefault("retry_from", len(statuses))
            pk = prime_key(c)
            if args.prime and pk not in state["primed"]:
                pm = run_case(c, n, len(cases), args, session, state, builds, base_cfg, calib, prime=True)
                if pm["status"] == "prime_ok":
                    state["primed"].append(pk)
                save_json(session / "state.json", state)
            tries = 0
            while True:
                meta = run_case(c, n, len(cases), args, session, state, builds, base_cfg, calib)
                tries += 1
                save_json(session / "state.json", state)
                save_json(session / "builds.json", builds)
                if meta["status"] in FATAL_STATUSES:
                    raise RuntimeError(f"Stopping: {meta['status']}: {'; '.join(meta['reasons'])}")
                if meta["status"] in ("ok", "smoke") or meta["status"] not in RETRY_STATUSES or tries >= args.max_attempts:
                    if args.shots and meta["status"] in ("ok", "smoke") and c["group"] in ("core", "review") and not c["route"]:
                        shot_run(c, meta, args, builds, base_cfg, session)
                    break
                log("      retrying")
    except KeyboardInterrupt:
        log("Interrupted. Resume with: --resume \"%s\"" % session)
        save_json(session / "state.json", state)
        write_report(session)
        return 130
    except RuntimeError:
        save_json(session / "state.json", state)
        write_report(session)
        log("Stopped. After fixing the cause, continue with: --resume \"%s\"" % session)
        raise
    finally:
        keep_awake(False)
    write_report(session)
    z = write_zip(session, args.redact)
    if unavailable:
        log("Pending builds were skipped. Their exact errors are in unavailable-builds.json; "
            "resume the same session once their Windows builds are ready.")
    log(f"Done. Report: {session / 'report.md'}")
    log(f"For the pull request: {session / 'pr-summary.md'}")
    log(f"ZIP for review: {z}")
    accepted = {"smoke"} if args.smoke else {"ok"}
    incomplete = [c["id"] for c in cases if not any(
        attempt["status"] in accepted for attempt in state["cases"].get(c["id"], {}).get("attempts", []))]
    if incomplete:
        log(f"Partial session: {len(incomplete)} cases are pending or invalid. The ZIP includes their status.")
    return 1 if unavailable or incomplete else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except RuntimeError as e:
        log(f"ERROR: {e}")
        sys.exit(2)
