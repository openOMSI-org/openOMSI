import { EASE, fromRoot, glide, h, motion, roll, swap } from '/motion.js';

export const FORMATS = {
  landscape: { name: 'Landscape format', w: 1920, h: 1080, game: [0, 0, 1920, 1080], alert: [20, 410] },
  framed: { name: 'Framed landscape', w: 1920, h: 1080, game: [20, 116, 1456, 819], alert: [1496, 951] },
  vertical: { name: 'Vertical (TikTok)', w: 1080, h: 1920, game: [0, 724, 1080, 608], alert: [40, 1356] },
};

export const BLOCKS = {
  trip: ['Trip', { line: 'Line number', stop: 'Next stop', distance: 'Distance to the stop', terminus: 'Destination', delay: 'Delay', progress: 'Progress along the line' }],
  figures: ['Service figures', { passengers: 'Passengers', ontime: 'Stops on time', crashes: 'Accidents', driving: 'Driving score', braking: 'Hard braking', tickets: 'Tickets sold', driven: 'Distance driven' }],
  online: ['Multiplayer', { players: 'Players online', code: 'Join code' }],
  bus: ['Bus and map', { bus: 'Bus', map: 'Map' }],
  note: ['Your message', { note: 'Your text' }],
};

// the texts beside the figures, which the streamer can rewrite
export const LABELS = {
  terminus: 'Towards', passengers: 'passengers', ontime: 'on time', crashes: 'accidents', driving: 'driving',
  braking: 'hard braking', tickets: 'tickets', driven: 'distance', players: 'drivers online', code: 'Join me:', note: 'Follow me!',
};
const ONE = { passengers: 'passenger', crashes: 'accident', tickets: 'ticket', players: 'driver online' };

export const ALERTS = {
  crash: ['Accident', 'Crash!', '{force} at {speed}', ['force', 'speed']],
  brake: ['Hard braking', 'Hard braking', '{passengers} passengers will remember it', ['passengers', 'speed']],
  ontime: ['Stop on time', 'Right on time', '{stop}', ['stop']],
  player: ['New player', 'A driver joins', '{players} online', ['players']],
  done: ['End of the trip', 'Trip finished: {score}', '{grade}', ['score', 'grade']],
};

export const DEFAULTS = {
  dedup: true, logo: true, order: ['trip', 'online', 'figures', 'bus', 'note'],
  pos: { landscape: {}, framed: {}, vertical: {} },
  on: { line: true, stop: true, distance: true, terminus: true, delay: true, progress: true, passengers: true, ontime: true, crashes: true, driving: true, players: true, code: true },
  text: {},
  alerts: Object.fromEntries(Object.keys(ALERTS).map((k) => [k, { on: true }])),
  seconds: 4, sign: false,
  style: { accent: '#f78034', panel: '#0c0d0f', text: '#ffffff', frame: '#050505', opacity: 76, size: 100, radius: 14 },
};

const clamp = (v, a, b, or) => (Number.isFinite(v) ? Math.min(b, Math.max(a, v)) : or);
const colour = (v, or) => (/^#[0-9a-f]{6}$/i.test(v) ? v : or);
const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const own = (o, k) => (o && Object.prototype.hasOwnProperty.call(o, k) ? o[k] : undefined);

// the settings as saved, whatever is in the file: what is missing or odd is the default's
export function clean(s) {
  const d = JSON.parse(JSON.stringify(DEFAULTS));
  const flag = (v, or) => (typeof v === 'boolean' ? v : or);
  const out = { ...d, dedup: flag(s.dedup, d.dedup), logo: flag(s.logo, d.logo), sign: flag(s.sign, d.sign), seconds: clamp(s.seconds, 2, 10, d.seconds) };
  if (Array.isArray(s.order)) {
    const known = s.order.filter((k, i) => own(BLOCKS, k) && s.order.indexOf(k) === i);
    out.order = [...known, ...d.order.filter((k) => !known.includes(k))];
  }
  for (const f in FORMATS) {
    for (const k of [...d.order, 'logo', 'stops', 'alert']) {
      const p = own(own(s.pos, f), k);
      if (Array.isArray(p) && p.length === 3 && p.every(Number.isFinite)) out.pos[f][k] = p;
    }
  }
  for (const b in BLOCKS) for (const i in BLOCKS[b][1]) out.on[i] = flag(own(s.on, i), !!d.on[i]);
  for (const i in LABELS) if (typeof own(s.text, i) === 'string') out.text[i] = s.text[i].slice(0, 60);
  for (const k in ALERTS) {
    const a = own(s.alerts, k) || {};
    out.alerts[k] = { on: flag(a.on, true) };
    for (const t of ['title', 'detail']) if (typeof a[t] === 'string') out.alerts[k][t] = a[t].slice(0, 80);
  }
  const st = s.style || {};
  for (const k of ['accent', 'panel', 'text', 'frame']) out.style[k] = colour(st[k], d.style[k]);
  out.style.opacity = clamp(st.opacity, 0, 100, d.style.opacity);
  out.style.size = clamp(st.size, 70, 150, d.style.size);
  out.style.radius = clamp(st.radius, 0, 38, d.style.radius);
  return out;
}

const part = (cls, ...kids) => {
  const e = h('div', cls, ...kids);
  e.dataset.f = 'part';
  return e;
};
const minutes = (s) => {
  const a = Math.abs(s);
  return `${s < 0 ? '−' : '+'}${Math.floor(a / 60)}:${String(a % 60).padStart(2, '0')}`;
};
const SEEN = 5;

export class Overlay {
  constructor(root, format) {
    this.root = root;
    this.format = format;
    this.texts = {};
    this.settings = clean({});
    this.trip = null;
    this.state = null;
    this.leg = { of: '', metres: 0 };
    this.queue = [];
    this.build();
    this.restyle();
    this.arrange();
    this.fill();
  }

  tr(t) {
    return this.texts[t] || t;
  }

  label(i, value) {
    return this.settings.text[i] ?? this.tr((value === '1' && ONE[i]) || LABELS[i]);
  }

  // --- the elements, made once: only what is in them changes ---

  build() {
    const { w, h: height, game } = FORMATS[this.format];
    this.root.className = `ov ${this.format}`;
    Object.assign(this.root.style, { width: `${w}px`, height: `${height}px` });
    this.items = {};
    this.blocks = {};
    const block = (k, ...kids) => {
      const e = h('div', `b b-${k}`, h('div', 'plate'), ...kids);
      e.dataset.f = 'block';
      e.dataset.k = k;
      this.blocks[k] = e;
    };
    const item = (i, e) => (this.items[i] = e);
    const text = (i, cls = '') => item(i, part(`sw ${cls}`));

    const line = item('line', part('line sw'));
    const dots = h('div', 'dots');
    const track = item('track', part('track', h('div', 'rail'), h('div', 'rail done'), dots, h('i', 'here')));
    block('trip',
      h('div', 'r', h('div', 'l', line, text('stop', 'strong')), text('distance', 'strong plain')),
      h('div', 'r', text('terminus'), text('delay', 'delay plain')),
      track);
    block('figures', h('div', 'st', ...Object.keys(BLOCKS.figures[1]).map((i) => {
      const e = item(i, part('fig', h('b', 'roll'), h('span', 'sw')));
      return e;
    })));
    block('online',
      h('div', 'r', item('players', part('l count', h('b', 'roll'), h('span', 'sw')))),
      h('div', 'r', item('code', part('l code', h('span', 'sw'), h('b', 'sw')))));
    block('bus', h('div', 'r', text('bus', 'strong')), h('div', 'r', text('map')));
    block('note', h('div', 'r', text('note', 'strong')));
    block('stops', h('div', 'strip', h('div', 'belt'), h('i', 'here')));
    const logo = h('img');
    logo.src = '/logo.svg';
    logo.alt = 'openOMSI';
    logo.draggable = false;
    block('logo', logo);

    this.zones = Object.fromEntries(['main', 'gap', 'top', 'side', 'bottom'].map((z) => [z, h('div', `flow ${z}`)]));
    this.alertBox = h('div', 'alert', h('i', 'dot'), h('div', '', h('div', 'title'), h('small')));
    if (this.format === 'framed') {
      const hole = h('div', 'hole');
      put(hole, game);
      this.root.append(hole);
    }
    this.root.append(...Object.values(this.zones), this.alertBox);
  }

  // --- what the game and the settings say ---

  setTexts(t) {
    this.texts = t || {};
    glide(this.root, () => this.fill());
  }

  setSettings(s) {
    this.settings = clean(s || {});
    this.restyle();
    glide(this.root, () => {
      this.fill();
      this.arrange();
    });
  }

  setTrip(t) {
    this.trip = t;
    this.belt = null;
    glide(this.root, () => this.fill());
  }

  setState(s) {
    const before = this.state;
    this.state = s;
    glide(this.root, () => {
      this.fill(before);
      this.arrange();
    });
  }

  bar() {
    const { w, h: height } = FORMATS.landscape;
    const px = (r) => r && [r[0] * w, r[1] * height, r[2] * w, r[3] * height];
    const [bar, fps] = [px(this.state?.bar), px(this.state?.fps)];
    if (this.format !== 'landscape' || !bar || bar[1] > 120) return null;
    return { bar, right: fps && fps[1] < 120 && fps[0] > bar[2] ? fps[0] - 12 : w - 20, detailed: this.state.detailed };
  }

  // --- the figures ---

  fill(before) {
    const [s, on] = [this.settings, this.settings.on];
    const [g, bar] = [this.state, this.bar()];
    const live = !!g?.bus;
    const run = live && this.trip ? g.run : null;
    const twice = bar && s.dedup;
    const show = (i, there) => {
      this.items[i].hidden = !(on[i] && there);
      return !this.items[i].hidden;
    };
    const trip = run && !twice;
    const stops = this.trip?.stops || [];
    const next = run ? Math.min(run.next, stops.length - 1) : 0;
    if (show('line', trip && this.trip.line)) swap(this.items.line, this.trip.line);
    if (show('stop', trip && stops.length)) swap(this.items.stop, stops[next][0]);
    if (show('distance', trip && run.distance && !run.at)) plain(this.items.distance, run.distance);
    if (show('terminus', trip && this.trip.terminus)) swap(this.items.terminus, `${this.label('terminus')} ${this.trip.terminus}`.trim());
    if (show('delay', trip)) {
      plain(this.items.delay, minutes(run.delay));
      this.items.delay.dataset.late = run.delay > 180 ? 'late' : run.delay < -120 ? 'early' : '';
    }
    this.items.track.hidden = !(on.progress && trip && stops.length > 1 && this.format === 'vertical');

    const figure = (i, there, value) => {
      if (!show(i, live && there)) return;
      const [number, label] = this.items[i].children;
      const turned = roll(number, value);
      swap(label, this.label(i, value));
      if (turned && i === 'crashes' && before && g.crashes > before.crashes && motion.on) {
        number.animate([{ color: s.style.accent }, {}], { duration: 2400, easing: 'ease-in' });
      }
    };
    figure('passengers', !(twice && bar.detailed), String(g?.passengers));
    figure('ontime', g?.served > 0 || this.trip, `${g?.ontime}/${g?.served}`);
    figure('crashes', true, String(g?.crashes));
    figure('driving', true, `${g?.driving} %`);
    figure('braking', true, String(g?.braking));
    figure('tickets', true, String(g?.tickets));
    figure('driven', true, g?.driven || '');
    figure('players', g?.players != null, String(g?.players));
    if (show('code', live && g.code)) {
      const [label, code] = this.items.code.children;
      swap(label, this.label('code'));
      swap(code, g.code);
    }
    if (show('bus', live)) swap(this.items.bus, g.bus);
    if (show('map', live && g.map)) swap(this.items.map, g.map);
    if (show('note', live && this.label('note'))) swap(this.items.note, this.label('note'));

    for (const [k, [, items]] of Object.entries(BLOCKS)) {
      this.blocks[k].hidden = !Object.keys(items).some((i) => this.items[i] && !this.items[i].hidden);
    }
    this.blocks.logo.hidden = !(s.logo || this.format === 'vertical');
    this.blocks.stops.hidden = !(this.format === 'framed' && on.progress && run && stops.length > 1);
    this.move(run, next);
  }

  // The way to the next stop, 0 to 1: the farthest it was since the last one is its length.
  way(run, next) {
    const of = `${this.trip.key}/${next}`;
    if (this.leg.of !== of) this.leg = { of, metres: 0 };
    if (run.at) return 1;
    if (run.metres == null) return 0;
    this.leg.metres = Math.max(this.leg.metres, run.metres);
    return this.leg.metres > 0 ? 1 - run.metres / this.leg.metres : 0;
  }

  move(run, next) {
    if (!run || !this.trip) return;
    const stops = this.trip.stops;
    if (stops.length < 2) return;
    const [belt, dots] = [this.blocks.stops.querySelector('.belt'), this.items.track.querySelector('.dots')];
    const fresh = this.belt !== this.trip.key;
    if (fresh) {
      this.belt = this.trip.key;
      belt.replaceChildren(...stops.map(([name, time]) => h('div', 'halt', h('i'), h('b', '', name), h('span', '', time))));
      dots.replaceChildren(...(stops.length > 16 ? [] : stops.map(() => h('i'))));
      [...dots.children].forEach((d, i) => { d.style.left = `${(i / (stops.length - 1)) * 100}%`; });
    }
    const way = this.way(run, next);
    const passed = this.at !== undefined && this.at !== next && !fresh;
    if (passed) this.passing = performance.now() + 1100;
    this.at = next;
    const speed = fresh || !motion.on ? 'none' : performance.now() < (this.passing || 0) ? `transform 1.1s ${EASE}` : 'transform .5s linear';
    const slide = (e, to) => {
      e.style.transition = speed;
      e.style.transform = to;
    };
    // the next stop waits half a cell away and comes to the bus as it drives
    slide(belt, `translateX(${((-(next - 0.5 * (1 - way)) * 100) / SEEN).toFixed(3)}%)`);
    const whole = Math.min(1, Math.max(0, next - 1 + way) / (stops.length - 1));
    const [, done, , here] = this.items.track.children;
    slide(done, `scaleX(${whole.toFixed(4)})`);
    slide(here, `translateX(${(whole * 100).toFixed(2)}%)`);
    for (const list of [belt.children, dots.children]) {
      [...list].forEach((e, i) => {
        e.classList.toggle('past', i < next);
        e.classList.toggle('next', i === next);
      });
    }
    this.root.classList.toggle('atstop', !!run.at);
  }

  // --- where the blocks are ---

  arrange() {
    const s = this.settings;
    const pos = s.pos[this.format];
    const bar = this.bar();
    const free = (k) => !pos[k];
    const z = Object.fromEntries(Object.keys(this.zones).map((k) => [k, []]));
    let beside = false;
    if (this.format === 'framed') {
      put(this.zones.top, [20, 20, 1456, 80]);
      put(this.zones.side, [1496, 20, 404, 915]);
      put(this.zones.bottom, [20, 951, 1456, 109]);
      z.top.push('logo', 'trip');
      z.side.push(...['figures', ...s.order.filter((k) => k !== 'figures' && k !== 'trip')]);
      z.bottom.push('stops');
    } else if (this.format === 'vertical') {
      put(this.zones.main, [40, 190, 1000, 512]);
      z.main.push('logo', ...s.order);
    } else {
      beside = !!bar && bar.bar[0] >= 460;
      put(this.zones.main, [20, bar && !beside ? bar.bar[3] + 12 : 20, beside ? bar.bar[0] - 32 : 1880]);
      z.main.push(...s.order);
      const room = bar ? bar.right - bar.bar[2] - 12 : 0;
      const gap = beside && room >= 1.9 * s.style.size;
      if (gap) put(this.zones.gap, [bar.bar[2] + 12, 20, room]);
      z[gap ? 'gap' : 'main'].push('logo');
    }
    this.root.classList.toggle('beside', beside);
    for (const [k, list] of Object.entries(z)) {
      const want = list.filter(free).map((b) => this.blocks[b]);
      const zone = this.zones[k];
      if (want.length !== zone.children.length || want.some((e, i) => zone.children[i] !== e)) zone.replaceChildren(...want);
      for (const e of want) Object.assign(e.style, { position: '', left: '', top: '', width: '' });
    }
    for (const [k, e] of Object.entries(this.blocks)) {
      if (free(k)) continue;
      if (e.parentNode !== this.root) this.root.insertBefore(e, this.alertBox);
      const [x, y, w] = pos[k];
      Object.assign(e.style, { position: 'absolute', left: `${x}px`, top: `${y}px`, width: w ? `${w}px` : '' });
    }
    put(this.alertBox, pos.alert || FORMATS[this.format].alert);
  }

  restyle() {
    const st = this.settings.style;
    const solid = this.format !== 'landscape';
    const lift = this.format === 'framed' ? 0.07 : 0.04;
    const panel = rgb(st.panel).map((c) => (solid ? Math.round(c + (255 - c) * lift) : c));
    const vars = {
      '--accent': st.accent, '--text': st.text, '--frame': st.frame, '--u': `${st.size / 100}px`,
      '--panel': `rgba(${panel},${solid ? 1 : st.opacity / 100})`,
      '--alert': `rgba(${panel},${solid ? 1 : 0.9})`,
      '--radius': `${st.radius * (this.format === 'vertical' ? 1.7 : 1)}px`,
    };
    for (const [k, v] of Object.entries(vars)) this.root.style.setProperty(k, v);
  }

  box(k) {
    return fromRoot(k === 'alert' ? this.alertBox : this.blocks[k], this.root);
  }

  // --- the alerts, one after the other ---

  alert(kind, values) {
    const a = own(this.settings.alerts, kind);
    if (!a?.on) return;
    if (this.queue.length >= 3) this.queue.shift();
    this.queue.push([kind, values || this.sample?.[kind] || {}]);
    if (!this.busy) this.nextAlert();
  }

  write(kind, values) {
    const [a, d] = [this.settings.alerts[kind], ALERTS[kind]];
    const say = (own1, or) => (own1 ?? this.tr(or)).replace(/\{(\w+)\}/g, (_, n) => own(values, n) ?? '');
    const [title, detail] = this.alertBox.lastElementChild.children;
    title.textContent = say(a.title, d[1]);
    detail.textContent = [say(a.detail, d[2]), this.settings.sign && 'openomsi.org'].filter(Boolean).join(' · ');
    detail.hidden = !detail.textContent;
  }

  async nextAlert() {
    this.busy = true;
    while (this.queue.length) {
      const [kind, values] = this.queue.shift();
      this.write(kind, values);
      const box = this.alertBox;
      const [dot, words] = box.children;
      box.classList.add('on');
      const from = (e, x, delay, ms) => e.animate(
        [{ opacity: 0, transform: `translateX(${x}px)` }, { opacity: 1, transform: 'none' }],
        { duration: ms, delay, easing: EASE, fill: 'backwards' },
      );
      from(box, -48, 0, 560);
      [...words.children].forEach((e, i) => from(e, -26, 90 + 80 * i, 560));
      dot.animate(
        [{ transform: 'scale(0)' }, { transform: 'scale(1.35)', offset: 0.6 }, { transform: 'none' }],
        { duration: 620, delay: 160, easing: 'ease-out', fill: 'backwards' },
      );
      await new Promise((r) => setTimeout(r, this.settings.seconds * 1000));
      const out = box.animate(
        [{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'translateX(-32px)' }],
        { duration: 320, easing: 'ease-in' },
      );
      await out.finished.catch(() => {});
      box.classList.remove('on');
      await new Promise((r) => setTimeout(r, 160));
    }
    this.busy = false;
  }
}

function put(e, [x, y, w, height]) {
  const px = (v) => (v ? `${v}px` : '');
  Object.assign(e.style, { left: `${x}px`, top: `${y}px`, width: px(w), height: px(height) });
}

// (it changes all the time: turning its digits would only distract)
function plain(el, text) {
  if (el._text !== text) el.replaceChildren(h('span', 'tx', text));
  el._text = text;
}
