"""Profile AD283 or ATENU474 in the driver seat at Tai Po Market on NTE v2.

Run with --root PATH_TO_OMSI --exe PATH_TO_OPENOMSI --name LABEL.
Use a new label for each sample. Run binaries in A B B A order per backend.
Add --atenu for the 2022 Voith double wheelchair bus and --sweep to turn
the cab view from side to side. Compare sweeps separately from fixed views.
"""

import argparse
import json
import math
import os
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--exe", default=Path("target/release/openomsi.exe"), type=Path)
    parser.add_argument("--name", required=True)
    parser.add_argument("--backend", choices=("vulkan", "dx12"), default="vulkan")
    parser.add_argument("--seconds", default=100, type=int)
    parser.add_argument("--atenu", action="store_true", help="Use the 2022 Voith double wheelchair bus")
    parser.add_argument("--sweep", action="store_true", help="Look 50 degrees each way every 10 seconds")
    args = parser.parse_args()
    if args.sweep and args.seconds > 320:
        parser.error("Use --seconds 320 or less to fit the camera script in a Windows environment variable")
    if not args.name or not args.name.replace("-", "").replace("_", "").isalnum():
        parser.error("Use letters, digits, underscores and hyphens for the sample name")
    out = Path(__file__).resolve().parents[1] / "target" / "nte-bench"
    out.mkdir(parents=True, exist_ok=True)
    profile = out / (args.name + ".json")
    log = out / (args.name + ".log")
    if profile.exists() or log.exists():
        parser.error("This sample name is already in use")
    if args.atenu:
        bus = "Vehicles/ADL_E500MMC_KMB_ATENU/ATENU_2022 _double_wheelchair_V.bus"
        number = "ATENU474 TH 7115"
        hof = "New Territories East V2_GX7767_Hanover_8 Words_GPS"
    else:
        bus = "Vehicles/Dennis_Dragon 11M_KMB_AD281_360/Dennis_Dragon_AD281_AD360.bus"
        number = "AD283 HA 9203"
        hof = "New Territories East_GX7767_2018_Non GPS"
    command = [
        str(args.exe.resolve(strict=True)), "--root", str(args.root.resolve(strict=True)),
        "--no-menu", "--map", "maps/New Territories East v2/global.cfg",
        "--bus", bus, "--number", number, "--entry", "15", "--hof", hof,
        "--autostart", "--view", "driver", "--traffic", "30",
        "--passengers", "--schedule", "--date", "2018-06-05", "--time", "08:00",
        "--weather", "Weather/#CAVOK.owt", "--size", "1280x720",
        "--exit-after", str(args.seconds),
    ]
    # Keep disk caches warm between samples in a separate benchmark profile.
    folder = out / "user"
    folder.mkdir(exist_ok=True)
    (folder / "settings.cfg").write_text(
        "version=8\nmin_fps=0\ngraphics=vanilla_plus\nmsaa=2\nssao=1\nshadows=1\nshadow_size=2048\n"
        "mirror_refresh=full\nmirror_size=256\nvsync=0\nrender_scale=100\n",
        encoding="utf-8",
    )
    env = dict(
        os.environ, OMSI_USER_DIR=str(folder), OMSI_BACKEND=args.backend,
        OMSI_GRAPHICS="vanilla_plus", OMSI_SEED="1", OMSI_BACKGROUND="1",
        RUST_LOG="info", OMSI_NO_UPDATE="1", OMSI_MAX_FPS="1000",
        OMSI_FIXED_SCALE="1", OMSI_PROFILE="1", OMSI_INPUT="t=99999 key .",
        OMSI_PROFILE_JSON=str(profile),
    )
    if args.sweep:
        env["OMSI_INPUT"] = "; ".join(
            f"t={i / 5} look {int(50 * math.sin(i * math.pi / 25))},0"
            for i in range(args.seconds * 5)
        )
    with log.open("xb") as stream:
        subprocess.run(command, cwd=out, env=env, stdout=stream, stderr=subprocess.STDOUT,
                       check=True, timeout=args.seconds + 180)
    text = log.read_text(encoding="utf-8", errors="replace")
    if args.sweep:
        # The startup log echoes OMSI_INPUT even when no commands ran.
        turns = [line for line in text.splitlines() if "input script t=" in line]
        if not all(any(line.endswith(f": look {angle},0") for line in turns) for angle in (49, -49)):
            raise SystemExit(f"Could not verify camera movement in {log}")
    if "Tai Po - Tai Po Market Stn. (71A,71K,74K,275/S)" not in text or f"fleet number '{number}'" not in text:
        raise SystemExit(f"Could not verify the bus and spawn in {log}")
    data = json.loads(profile.read_text(encoding="utf-8"))
    if data["run"]["bus"] != bus:
        raise SystemExit(f"Unexpected vehicle in {profile}")
    if not data["adapter"].lower().endswith(f"({args.backend})"):
        raise SystemExit(f"Requested {args.backend}, got {data['adapter']} in {profile}")
    summary = data["summary"]
    if summary["frame_limit_reached"] or summary["measured_seconds"] < 40:
        raise SystemExit(f"Frame cap or short measurement in {profile}")
    print(data["adapter"], data["run"])
    print(f"{summary['average_fps']:.2f} FPS, p95 {summary['p95_ms']:.2f} ms, "
          f"p99 {summary['p99_ms']:.2f} ms over {summary['measured_seconds']:.1f} s")
    print(profile)


if __name__ == "__main__":
    main()
