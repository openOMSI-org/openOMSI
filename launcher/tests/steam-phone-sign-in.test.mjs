import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

// ActiveSteamCard with the Steam status `st`: the texts and values it shows, the calls it makes.
async function card(st, onPhone = true) {
  const calls = [];
  const states = [];
  let at = 0;
  const context = vm.createContext({
    html: (strings, ...values) => ({ strings, values }),
    useState: (first) => {
      const i = at++;
      if (states.length <= i) states[i] = first;
      return [states[i], (v) => { states[i] = v; }];
    },
    useEffect: () => {},
    call: async (cmd, args) => { calls.push([cmd, args && { ...args }]); return st; },
    t: (text) => text,
    onPhone,
  });
  const source = await readFile(new URL('../ui/js/pages/steam.js', import.meta.url), 'utf8');
  const module = new vm.SourceTextModule(source + '\nexport { ActiveSteamCard, Guard };', { context });
  const names = new Map([...source.matchAll(/import\s*\{([^}]+)\}\s*from\s*['"]([^'"]+)['"]/g)].map((m) => [m[2], m[1].split(',').map((n) => n.trim())]));
  await module.link((from) => new vm.SyntheticModule(names.get(from), function () {
    for (const n of names.get(from)) this.setExport(n, context[n] ?? (n === 'language' ? () => 'en' : n));
  }, { context }));
  await module.evaluate();
  const { ActiveSteamCard, Guard } = module.namespace;
  const guard = !!st.guard;
  const render = () => {
    at = 0;
    if (!guard) states[0] = st;
    const text = [];
    const values = [];
    const visit = (n) => {
      if (Array.isArray(n)) return n.forEach(visit);
      if (typeof n === 'string') text.push(n);
      if (!n?.values) return values.push(n);
      text.push(...n.strings);
      n.values.forEach(visit);
    };
    visit(guard ? Guard({ st, setSt() {} }) : ActiveSteamCard());
    return { text: text.join('\n'), values };
  };
  return { calls, render, states };
}

const submit = (values, name) => values.find((v) => typeof v === 'function' && v.name === name)({ preventDefault() {} });

test('a phone signs in with a name and a password, and forgets the password', async () => {
  const c = await card({ login: 'idle', account: null });
  const { text, values } = c.render();
  assert.match(text, /Steam account name/);
  assert.match(text, /type="password"/);
  assert.match(text, /Scan a QR code from another phone instead/);
  const type = values.filter((v) => typeof v === 'function' && v.name === '');
  type[0]('driver');
  type[1]('secret');
  submit(c.render().values, 'signInHere');
  assert.deepEqual(c.calls[0], ['steam_login_password', { name: 'driver', password: 'secret' }]);
  assert.ok(!c.states.includes('secret'));
});

test('a computer keeps the QR code and asks for no password', async () => {
  const { text } = (await card({ login: 'idle', account: null }, false)).render();
  assert.match(text, /Sign in with a QR code/);
  assert.doesNotMatch(text, /type="password"/);
});

test('Steam Guard: approve in the app or type its code', async () => {
  const { text } = (await card({ login: 'waiting', guard: ['app', 'app_code'], wrong_code: true })).render();
  assert.match(text, /approve the sign-in/);
  assert.match(text, /Type the code from the Steam app/);
  assert.match(text, /This code is not right/);
});

test('Steam Guard: a code sent by e-mail', async () => {
  const c = await card({ login: 'waiting', guard: ['email_code'] });
  assert.match(c.render().text, /Steam sent you a code by e-mail/);
  c.states[0] = 'ab123';
  submit(c.render().values, 'send');
  assert.deepEqual(c.calls[0], ['steam_login_code', { code: 'ab123' }]);
});
