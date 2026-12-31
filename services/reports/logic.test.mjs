import test from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { MAX_PER_GROUP_DAY, Reports, checked, titleOf } from "./logic.js";

const report = (patch) => ({
  v: 1, version: "0.3.67", build: "abc1234 2026-12-27", os: "windows", arch: "x86_64", os_version: "Windows 10.0.26100",
  end: "crash", exit: "0xc0000005", phase: "driving", minutes: 12,
  message: "called `Option::unwrap()` on a `None` value", file: "crates/omsi-sim/src/bus.rs", line: 12,
  stack: ["omsi_sim::bus::Bus::step", "<omsi_app::App as winit::Handler>::event"],
  gpu: "AMD Radeon RX 7900 XT", driver: "AMD 26.11.1", backend: "Vulkan", ram_gb: 32, vram_gb: 20, preset: "enhanced", map: "Grundorf", bus: "MAN_SD200",
  ...patch,
});

const sql = () => {
  const db = new DatabaseSync(":memory:");
  return {
    exec(text, ...values) {
      const s = db.prepare(text);
      if (/^\s*SELECT/.test(text)) {
        const rows = s.all(...values);
        return { toArray: () => rows };
      }
      s.run(...values);
    },
  };
};

test("a report has the known fields and nothing else", () => {
  assert.ok(checked(report()));
  assert.ok(checked(report({ message: null, file: null, line: null, stack: [], gpu: null, map: null })));
  assert.equal(checked(report({ name: "Ana" })), null);
  const { map, ...less } = report();
  assert.equal(checked(less), null);
  for (const bad of [null, [], "x", 5]) assert.equal(checked(bad), null);
});

test("no path, address or markup gets through", () => {
  for (const patch of [
    { map: "C:\\Users\\ana" }, { map: "/home/ana" }, { bus: "ana@example.org" }, { gpu: "<script>" },
    { file: "crates/../../etc/passwd.rs" }, { file: "/home/ana/x.rs" }, { stack: ["/home/ana/x"] }, { message: "player 'Ana'" },
    { exit: "ana" }, { exit: ["signal 9"] }, { line: 1.5 }, { gpu: "x".repeat(97) }, { stack: Array(25).fill("a") }, { map: "a\nb" },
  ]) assert.equal(checked(report(patch)), null, JSON.stringify(patch));
});

test("the same fault is one group in every version", () => {
  assert.equal(titleOf(report()), titleOf(report({ version: "0.3.68", line: 99, os: "linux" })));
  assert.notEqual(titleOf(report()), titleOf(report({ file: "crates/omsi-sim/src/car.rs" })));
  assert.equal(titleOf(report({ end: "vanished", file: null })), "vanished (0xc0000005): called `Option::unwrap()` on a `None` value while driving, windows, AMD");
  const native = report({ message: "access violation", file: null, line: null, stack: ["nvwgf2umx.dll+0x1f2a", "openomsi.exe+0x10"] });
  assert.ok(checked(native));
  assert.equal(titleOf(native), "crash (0xc0000005): access violation in nvwgf2umx.dll while driving, windows, AMD");
  assert.equal(titleOf({ ...native, stack: ["unknown", ...native.stack] }), titleOf(native));
});

test("reports are counted, held to the limit and forgotten before they are thirty days old", () => {
  const reports = new Reports(sql());
  const now = Date.parse("2026-12-27T12:00:00Z");
  for (let i = 0; i < MAX_PER_GROUP_DAY; i++) assert.ok(reports.add(report(), now));
  assert.equal(reports.add(report(), now), false);
  assert.ok(reports.add(report({ file: "crates/omsi-sim/src/car.rs", version: "0.3.66" }), now));
  const { faults, counts } = reports.groups();
  const of = (file) => counts.filter(([i]) => faults[i].file.endsWith(file)).map(([, ...c]) => c);
  assert.deepEqual(of("bus.rs"), [["2026-12-27", "0.3.67", "windows", MAX_PER_GROUP_DAY]]);
  assert.deepEqual(of("car.rs"), [["2026-12-27", "0.3.66", "windows", 1]]);
  assert.equal(reports.group(titleOf(report()))[0].day, "2026-12-27");
  reports.forget(now + 28 * 86_400_000);
  assert.equal(reports.groups().faults.length, 2);
  reports.forget(now + 29 * 86_400_000);
  assert.deepEqual(reports.groups(), { faults: [], counts: [] });
});
