// The launcher's IBIS panel looks up the codes of the trip under way (#5724): a line group's
// name ("OLG und Subs Schule") is not a line number, so the panel must ask for the trip's own
// line ("452"), not the line the driver picked.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

/** `data.js` with its imports stubbed, and the `ibis` calls it makes recorded. */
async function load() {
  const source = await readFile(new URL('../ui/js/data.js', import.meta.url), 'utf8');
  const calls = [];
  const S = {
    hof: 'Lahnau V4.hof',
    choice: { bus: 'Vehicles/Test.bus', hof: '', hof_manual: false, line: 'OLG und Subs Schule', free: false, map: 'Lahnau V4', date: '1989-05-30' },
  };
  const services = {
    call: async (name, args) => {
      calls.push({ name, args });
      return { hof: 'Lahnau V4.hof', line_code: '452', routes: [], trip_route: null };
    },
    on: () => {},
    onPhone: false,
    inTauri: false,
    S,
    set: (patch) => Object.assign(S, patch),
    toast: () => {},
    remembered: () => null,
    remember: () => {},
    setLanguage: async () => {},
    t: (text) => text,
    hhmm: (x) => String(x),
  };
  const context = vm.createContext({ console });
  const module = new vm.SourceTextModule(source, { context });
  const imports = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((n) => n.trim())]));
  await module.link((specifier) => new vm.SyntheticModule(imports.get(specifier), function () {
    for (const name of imports.get(specifier)) this.setExport(name, services[name] ?? (() => null));
  }, { context }));
  await module.evaluate();
  return { loadIbis: module.namespace.loadIbis, calls };
}

test('the IBIS panel asks for the trip line, not the picked line group', async () => {
  const { loadIbis, calls } = await load();
  const trip = {
    line: '452',
    terminus: 'Dexhof_Buchau',
    stops: [{ name: 'Maibach Kirche' }, { name: 'Dexhof' }],
  };
  await loadIbis(trip);
  const ask = calls.find((c) => c.name === 'ibis');
  assert.ok(ask, 'the IBIS codes are asked for');
  assert.equal(ask.args.line, '452');
});
