import ast
import contextlib
import datetime as dt
import importlib.util
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SOURCE = Path(__file__).with_name("openomsi_benchmark_final12.py")
spec = importlib.util.spec_from_file_location("runner", SOURCE)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


def args(*flags):
    with patch.object(sys, "argv", [str(SOURCE), *flags]):
        return runner.parse_args()


class RunnerTests(unittest.TestCase):
    def test_default_matrix_only_current_targets_and_shared_controls(self):
        options = args()
        cases = runner.plan_cases(options)
        self.assertEqual(len(cases), 4)
        self.assertEqual(len({c["id"] for c in cases}), 4)
        self.assertEqual({c["backend"] for c in cases}, {"vulkan", "dx12"})
        self.assertFalse(options.shots)
        self.assertEqual({c["build"] for c in cases}, set(runner.DEFAULT_BUILDS))
        self.assertEqual(sum(c["build"] == "pr4761" for c in cases), 2)
        self.assertTrue(all(c["mode"] == "vanilla_plus" for c in cases))

    def test_explicit_mode_and_legacy_group(self):
        cases = runner.plan_cases(args("--modes", "enhanced", "--builds", "main", "pr4730"))
        self.assertEqual(len(cases), 4)
        self.assertTrue(all(c["mode"] == "enhanced" for c in cases))
        cases = runner.plan_cases(args("--groups", "core", "--builds", "main", "pr447", "--modes", "vanilla", "vanilla_plus", "enhanced"))
        self.assertEqual(len(cases), 12)

    def test_reverse_order_on_even_repetitions(self):
        cases = runner.plan_cases(args("--builds", "main", "pr4728", "--repeat", "2", "--modes", "vanilla_plus"))
        for api in ("vulkan", "dx12"):
            first = [c["build"] for c in cases if c["backend"] == api and c["rep"] == 1]
            second = [c["build"] for c in cases if c["backend"] == api and c["rep"] == 2]
            self.assertEqual(second, first[::-1])

    def test_compares_each_candidate_with_both_controls(self):
        rows = [dict(group="review", backend="vulkan", mode="vanilla_plus", view="driver",
                     weather="clear", arm="default", status="ok", build=b)
                for b in ("main", "release", "pr4728")]
        self.assertEqual({(a, b) for a, b, *_ in runner.pairs(rows)},
                         {("main", "pr4728"), ("release", "pr4728")})

    def test_memory_uses_two_minutes_after_play(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "memory.jsonl"
            start = dt.datetime(2026, 1, 1, tzinfo=dt.timezone.utc)
            records = [dict(utc=(start + dt.timedelta(seconds=n)).isoformat(),
                            working_set_bytes=n * 2**20, private_bytes=2*n*2**20,
                            dedicated_bytes=3*n*2**20, gpu_status="ok") for n in (5, 119, 121, 135)]
            path.write_text("\n".join(json.dumps(r) for r in records).replace("\\n", "\n"))
            result = runner.sample_summary(path, (start+dt.timedelta(seconds=15)).isoformat(),
                                           (start+dt.timedelta(seconds=138)).isoformat())
            self.assertEqual(result["ram_ws_at_120s_mib"], 121)
            self.assertEqual(result["sample_120s_delay_s"], 1)
            self.assertEqual(result["ram_working_set_mean_mib"], 125)

    def test_late_or_missing_memory_is_not_invented(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)/"memory.jsonl"
            path.write_text(json.dumps(dict(utc="2026-01-01T00:02:15Z", working_set_bytes=1024)))
            result = runner.sample_summary(path, "2026-01-01T00:00:15+00:00", "2026-01-01T00:02:20+00:00")
            self.assertNotIn("ram_ws_at_120s_mib", result)
            self.assertEqual(runner.sample_summary(None, None, None), {})

    def test_current_main_does_not_silently_choose_an_ancestor(self):
        def api(path, **kwargs):
            if path == "/branches/main":
                return {"commit": {"sha": "a"*40}}
            if "/actions/runs?" in path:
                return {"workflow_runs": []}
            self.fail("Unexpected fallback lookup " + path)
        with patch.object(runner, "api_json", side_effect=api):
            with self.assertRaisesRegex(RuntimeError, "current main"):
                runner.resolve_main()

    def test_release_picks_game_zip_and_peels_tag(self):
        def api(path, **kwargs):
            if path == "/releases/latest":
                return dict(id=42, tag_name="v1.2.3", html_url="https://github.com/example",
                            assets=[dict(id=7, name="openOMSI-1.2.3-windows-x64.zip",
                                         size=12, digest="sha256:"+"a"*64,
                                         browser_download_url="https://github.com/game.zip",
                                         url="https://api.github.com/assets/7"),
                                    dict(name="openOMSI-1.2.3-server-windows-x64.zip")])
            if path == "/commits/v1.2.3":
                return {"sha": "b"*40}
            self.fail(path)
        with patch.object(runner, "api_json", side_effect=api):
            src = runner.resolve_release()
        self.assertEqual(src["head_sha"], "b"*40)
        self.assertEqual(src["kind"], "release")
        self.assertEqual(src["artifact_id"], 7)

    def test_plan_only_never_uses_network(self):
        with patch.object(sys, "argv", [str(SOURCE), "--plan-only"]),              patch.object(runner, "api_json", side_effect=AssertionError("network")),              contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(runner.main(), 0)

    def test_pending_build_resumes_without_repeating_completed_cases(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            scene = runner.SCENES["brigadeiro"]
            for name in (scene["map"], scene["bus"]):
                path = root/name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"fixture")
            exe = root/"fixture.exe"
            exe.write_bytes(b"unit-test fixture, never executed")
            cases = [runner.case("review", b, "vulkan", "vanilla_plus")
                     for b in ("main", "pr4728", "pr4758")]
            sources = {}
            for b in ("main", "pr4728", "pr4758"):
                sources[b] = dict(label=b, kind="main" if b=="main" else "pr",
                                  head_sha=(b.encode().hex()+"0"*40)[:40],
                                  run_url="https://example.invalid/test", run_id=1, artifact_id=1)
            pending = [True]
            resolved = []
            def resolve_pr(build, allow):
                resolved.append(build)
                if build == "pr4758" and pending[0]:
                    raise RuntimeError("Windows build pending")
                return sources[build]
            def acquire(src, cache):
                return exe, dict(source=src, exe_sha256=runner.sha256_file(exe), exe_relative=None)
            performed = []
            def run_case(case, n, total, options, session, state, *rest, **kw):
                performed.append(case["build"])
                state["cases"].setdefault(case["id"], {"attempts":[]})["attempts"].append({"status":"ok"})
                return {"status":"ok", "reasons":[]}
            flags = ["--root", str(root), "--out", str(root/"out"), "--cache", str(root/"cache"), "--no-prime"]
            with patch.object(runner, "IS_WIN", True),                  patch.object(runner, "plan_cases", return_value=cases),                  patch.object(runner, "resolve_main", return_value=sources["main"]) as main_lookup,                  patch.object(runner, "resolve_pr", side_effect=resolve_pr),                  patch.object(runner, "acquire_build", side_effect=acquire),                  patch.object(runner, "run_case", side_effect=run_case),                  patch.object(runner, "capture_hardware"), patch.object(runner, "keep_awake"),                  patch.object(runner, "write_report"), contextlib.redirect_stdout(io.StringIO()):
                with patch.object(sys, "argv", [str(SOURCE), *flags]):
                    self.assertEqual(runner.main(), 1)
                self.assertEqual(performed, ["main","pr4728"])
                session = next((root/"out").iterdir())
                self.assertIn("pr4758", runner.load_json(session/"unavailable-builds.json"))
                pending[0] = False
                performed.clear()
                resolved.clear()
                main_lookup.reset_mock()
                with patch.object(sys, "argv", [str(SOURCE), "--resume", str(session), "--cache", str(root/"cache")]):
                    self.assertEqual(runner.main(), 0)
                main_lookup.assert_not_called()
                self.assertEqual(resolved, ["pr4758"])
                self.assertEqual(performed, ["pr4758"])
                self.assertEqual(runner.load_json(session/"unavailable-builds.json"), {})

    def test_report_rebuilds_final10_memory_and_writes_coverage(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            run=root/"runs"/"test"
            run.mkdir(parents=True)
            case=runner.case("core","pr447","vulkan","vanilla_plus")
            meta=dict(id=case["id"], attempt=1, case=case, status="ok",
                      console={}, watch=dict(play_utc="2026-01-01T00:00:00+00:00",
                                             close_utc="2026-01-01T00:02:18+00:00"))
            runner.save_json(run/"run.json",meta)
            runner.save_json(run/"profile.json", {"summary":{"average_fps":40,"p99_ms":25,"measured_seconds":123}})
            (run/"memory.jsonl").write_text(json.dumps(dict(utc="2026-01-01T00:02:01Z",
                                                       working_set_bytes=1024*2**20)))
            runner.save_json(root/"session.json",dict(cases=[case["id"]], measure_s=120))
            with contextlib.redirect_stdout(io.StringIO()):
                runner.write_report(root)
            self.assertIn("RAM at +120 s MiB", (root/"pr-summary.md").read_text())
            data=runner.load_json(root/"results.json")
            self.assertEqual(data["runs"][0]["ram_ws_at_120s_mib"],1024)
            self.assertEqual(runner.load_json(root/"coverage.json")["valid"],1)

    def test_syntax_is_compatible_with_python38(self):
        ast.parse(SOURCE.read_text(), feature_version=(3, 8))

if __name__ == "__main__":
    unittest.main(verbosity=2)
