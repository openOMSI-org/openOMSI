// What Cloudflare's runtime gives a Worker, stood in for so that `node --test` can load worker.js.
import { registerHooks } from "node:module";
import { DatabaseSync } from "node:sqlite";

const STAND_INS = {
  "cloudflare:workers": "export class DurableObject { constructor(ctx, env) { Object.assign(this, { ctx, env }); } }",
  "cloudflare:sockets": "export const connect = () => { throw new Error('no sockets here'); };",
  "./rules.wasm": "export default null;",
};
registerHooks({
  resolve: (name, context, next) => (STAND_INS[name] ? { url: "data:text/javascript," + encodeURIComponent(STAND_INS[name]), shortCircuit: true } : next(name, context)),
});

export function objectState() {
  const db = new DatabaseSync(":memory:"), kept = new Map();
  let alarm = null;
  const exec = (text, ...values) => {
    const s = db.prepare(text);
    if (!/^\s*SELECT/.test(text)) return void s.run(...values);
    const rows = s.all(...values).map((r) => ({ ...r }));
    return { toArray: () => rows };
  };
  const storage = {
    sql: { exec },
    getAlarm: async () => alarm,
    setAlarm: async (at) => { alarm = at; },
    get: async (k) => structuredClone(kept.get(k)),
    put: async (k, v) => { kept.set(k, structuredClone(v)); },
    delete: async (k) => { kept.delete(k); },
    list: async ({ prefix }) => new Map([...kept].filter(([k]) => k.startsWith(prefix))),
  };
  return { storage, blockConcurrencyWhile: (f) => f() };
}

/** The binding whose every name leads to `object`. */
export const bound = (object) => ({ idFromName: () => 0, get: () => object });
