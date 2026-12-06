#!/usr/bin/env python3
"""Isolate optimized FXC dirt control flow without changing production effects."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

repo = Path(__file__).resolve().parents[1]
output = (repo / "target/dx12-ab/dirt-probes").resolve()
output.mkdir(parents=True, exist_ok=True)
command = ["cargo", "test", "--locked", "--lib", "-p", "omsi-render",
           "fxc_dirt_control_flow_probe", "--", "--ignored", "--nocapture", "--test-threads=1"]
subprocess.run(command[:7] + ["--no-run"], cwd=repo, check=True)
results = []
for case in ["without-dirt", "without-parallax-rich", "without-film-rich", "without-snow-rich",
             "without-pbr-rich", "without-spec-rich", "inline-fragment-rich"]:
    env = dict(os.environ, FXC_DIRT_CASE=case, RUST_MIN_STACK=str(32 << 20))
    env.pop("OMSI_SHADER_HOT", None)
    print(f"FXC dirt control flow: {case}", flush=True)
    started = time.monotonic()
    timed_out = False
    log_path = output / f"{case}.log"
    with log_path.open("w", encoding="utf-8") as log:
        process = subprocess.Popen(command, cwd=repo, env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            code = process.wait(timeout=120)
        except subprocess.TimeoutExpired:
            timed_out = True
            subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            code = process.wait()
    result = dict(case=case, exit_code=code, timeout=timed_out,
                  seconds=round(time.monotonic() - started, 3))
    results.append(result)
    (output / "results.json").write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(json.dumps(result), flush=True)
    print(log_path.read_text(encoding="utf-8", errors="replace")[-2500:], flush=True)
# Broken-original and candidate rewrites are diagnostic. Both controls must compile;
# the production renderer's separate FXC pixel test remains a hard CI gate.
if any(r["exit_code"] != 0 for r in results if r["case"] in {"without-dirt"}):
    sys.exit("FXC dirt isolation controls failed")
