// The crashes, most frequent first; with a number of that list, everything known about one.
//
//   READ_TOKEN=... node read.mjs [--version 0.3.67] [number]

const args = process.argv.slice(2);
const at = args.indexOf("--version");
const version = at < 0 ? "" : args.splice(at, 2)[1];
const base = process.env.REPORTS_URL ?? "https://reports.openomsi.org";

async function get(path, query = {}) {
  const r = await fetch(`${base}${path}?${new URLSearchParams(query)}`, { headers: { Authorization: `Bearer ${process.env.READ_TOKEN}` } });
  if (!r.ok) throw new Error(`${path}: ${r.status}`);
  return r.json();
}

const { faults, counts } = await get("/v1/groups");
const groups = faults.map(({ title }) => ({ title, reports: 0, days: [], versions: new Set(), systems: new Set() }));
for (const [i, day, v, system, n] of counts) {
  if (version && v !== version) continue;
  groups[i].reports += n;
  groups[i].days.push(day);
  groups[i].versions.add(v);
  groups[i].systems.add(system);
}
const list = groups.filter((g) => g.reports).sort((a, b) => b.reports - a.reports);
if (!args[0]) {
  list.forEach((g, i) => console.log(`${String(i + 1).padStart(3)}  ${String(g.reports).padStart(5)}  ${g.days.at(-1)}..${g.days[0]}  ${g.title}\n${" ".repeat(12)}${[...g.versions].join(",")}  ${[...g.systems].join(",")}`));
} else {
  const { title } = list[Number(args[0]) - 1];
  const reports = (await get("/v1/group", { title })).filter((r) => !version || r.version === version);
  console.log(`${title}\n${reports.length} reports (the newest 200 at most)`);
  const count = (name, of) => {
    const n = new Map();
    for (const r of reports) if (of(r) != null) n.set(of(r), (n.get(of(r)) ?? 0) + 1);
    const top = [...n].sort((a, b) => b[1] - a[1]).slice(0, 8);
    if (top.length) console.log(`\n${name}\n${top.map(([v, c]) => `${String(c).padStart(5)}  ${v}`).join("\n")}`);
  };
  count("version and line", (r) => `${r.version}${r.line ? `:${r.line}` : ""}`);
  count("exit", (r) => r.exit);
  count("system", (r) => `${r.os} ${r.os_version ?? ""}`);
  count("graphics", (r) => r.gpu && `${r.gpu}, ${r.driver ?? "?"}, ${r.backend ?? "?"}`);
  count("memory", (r) => r.ram_gb && `${r.ram_gb} GB, card ${r.vram_gb ?? "?"} GB`);
  count("phase", (r) => r.phase);
  count("map", (r) => r.map);
  count("bus", (r) => r.bus);
  count("stack", (r) => (r.stack.length ? r.stack.join("\n       ") : null));
}
