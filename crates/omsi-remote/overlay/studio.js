import { ALERTS, BLOCKS, clean, FORMATS, LABELS, Overlay } from '/overlay.js';
import { demo, SAMPLES } from '/demo.js';
import { h, motion } from '/motion.js';

const $ = (i) => document.getElementById(i);
const root = $('overlay');
let texts = {};
let settings = null;
let format = innerWidth < 700 ? 'vertical' : 'landscape';
let tab = 'content';
let app = 'obs';
let shown = 'crash';
let scale = 1;
let overlay;
let still = () => {};

const tr = (t) => texts[t] || t;

// --- the preview ---

const BAR = [0.3458, 0.0185, 0.6536, 0.0889];
const PANELS = {
  landscape: [
    [664, 20, 591, 76, "The game's bar", 1], [20, 144, 480, 250, 'Chat'], [1505, 127, 395, 250, 'Next stops'],
    [20, 775, 357, 285, 'Navigator'],
  ],
  framed: [],
  vertical: [[0, 0, 1080, 170, 'Name and viewers'], [0, 1590, 1080, 330, 'Comments and gifts']],
};
const panels = () => PANELS[format].filter((p) => !p[5] || $('bar').checked);

function preview() {
  still();
  root.replaceChildren();
  const f = FORMATS[format];
  overlay = new Overlay(root, format);
  overlay.texts = texts;
  overlay.sample = SAMPLES;
  overlay.setSettings(settings);
  still = demo(overlay, () => ({ bar: $('bar').checked ? BAR : null, fps: null }));
  Object.assign($('view').style, { width: `${f.w}px`, height: `${f.h}px` });
  const [x, y, w, height] = f.game;
  Object.assign($('scene').style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${height}px` });
  $('bar').parentNode.hidden = format !== 'landscape';
  scenery();
  fit();
  guide();
}

function scenery() {
  $('panels').replaceChildren(...panels().map(([x, y, w, height, name]) => {
    const e = h('div', 'panel', tr(name));
    Object.assign(e.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${height}px` });
    return e;
  }));
}

function fit() {
  const f = FORMATS[format];
  const high = innerWidth < 1000 ? innerHeight * 0.42 : Math.max(420, innerHeight - 260);
  scale = Math.min(($('desk').clientWidth - 20) / f.w, high / f.h);
  Object.assign($('fit').style, { width: `${f.w * scale}px`, height: `${f.h * scale}px` });
  $('view').style.transform = `scale(${scale})`;
}

function crowded() {
  const over = Object.entries(overlay.zones).some(([k, z]) => {
    const seen = [...z.children].filter((e) => e.offsetWidth && !e.classList.contains('ghost'));
    const past = (side, size, room) => seen.some((e) => e[side] + e[size] > room + 2);
    if (format === 'framed') return past('offsetTop', 'offsetHeight', z.clientHeight) || past('offsetLeft', 'offsetWidth', z.clientWidth);
    return format === 'vertical' ? seen.some((e) => e.offsetTop < 0) : k === 'main' && past('offsetTop', 'offsetHeight', 190);
  });
  $('warn').textContent = over ? tr('Too much for the room there is: untick something or make it smaller.') : '';
}

// --- saving ---

let saving;
function change(quick) {
  motion.on = !quick;
  overlay.setSettings(settings);
  motion.on = true;
  crowded();
  clearTimeout(saving);
  saving = setTimeout(async () => {
    const ok = await post('/settings', settings);
    $('saved').textContent = ok ? tr('Saved') : tr('Not saved: is the game still running?');
    $('saved').classList.toggle('bad', !ok);
  }, 200);
}

const post = (path, body) => fetch(path, {
  method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body),
}).then((r) => r.ok, () => false);

// --- the settings ---

const check = (path, label, on, more) => {
  const i = h('input');
  Object.assign(i, { type: 'checkbox', checked: on });
  i.dataset.path = path;
  return h('label', '', i, h('span', '', label, ...(more ? [' ', h('em', '', more)] : [])));
};
const field = (path, value, or, label, max) => {
  const i = h('input');
  Object.assign(i, { type: 'text', value: value ?? or, maxLength: max });
  i.setAttribute('aria-label', label);
  i.dataset.path = path;
  return i;
};
const range = (path, label, value, min, max, unit) => {
  const [i, o] = [h('input'), h('output', '', `${value}${unit}`)];
  Object.assign(i, { type: 'range', min, max, value });
  Object.assign(i.dataset, { path, unit });
  return h('label', 'range', h('span', '', label), i, o);
};
const pick = (path, label, value) => {
  const i = h('input');
  Object.assign(i, { type: 'color', value });
  i.dataset.path = path;
  return h('label', 'range', h('span', '', label), i);
};
const button = (label, data) => {
  const b = h('button', 'small', label);
  b.type = 'button';
  Object.assign(b.dataset, data);
  return b;
};

const PANES = {
  content() {
    const twice = (k, i) => format === 'landscape' && $('bar').checked && settings.dedup && (k === 'trip' || i === 'passengers');
    const groups = settings.order.map((k, n) => {
      const [name, items] = BLOCKS[k];
      const head = h('div', 'head', h('h3', '', tr(name)));
      if (n) head.append(button(tr('Move up'), { up: k }));
      return h('div', 'group', head, ...Object.entries(items).map(([i, label]) => {
        const row = h('div', 'item', check(`on.${i}`, tr(label), settings.on[i], twice(k, i) && tr('already in the bar')));
        if (i in LABELS) row.append(field(`text.${i}`, settings.text[i], tr(LABELS[i]), tr(label), 60));
        return row;
      }), ...(k === 'online' ? [h('p', 'hint', tr('The join code shows only when you host a multiplayer game in streamer mode. In the game: Options → Interface → Streamer mode.'))] : []));
    });
    const logo = format === 'vertical'
      ? h('p', 'hint', tr('The openOMSI logo always shows in the vertical format. It can be moved like the other blocks.'))
      : check('logo', tr('openOMSI logo'), settings.logo);
    const dedup = format === 'landscape' ? [check('dedup', tr("Leave out what the game's bar already shows"), settings.dedup)] : [];
    return [...dedup, ...groups, h('div', 'group', logo)];
  },
  alerts() {
    const groups = Object.entries(ALERTS).map(([k, [name, title, detail, values]]) => {
      const a = settings.alerts[k];
      return h('div', 'group',
        h('div', 'head', check(`alerts.${k}.on`, tr(name), a.on), button(tr('Show'), { fire: k })),
        field(`alerts.${k}.title`, a.title, tr(title), tr(name), 80),
        field(`alerts.${k}.detail`, a.detail, tr(detail), tr(name), 80),
        h('div', 'chips', tr('The game fills in:'), ...values.map((v) => button(`{${v}}`, { put: v, of: k }))));
    });
    return [...groups, h('div', 'group',
      range('seconds', tr('Seconds on the screen'), settings.seconds, 2, 10, ' s'),
      check('sign', tr('Add openomsi.org'), settings.sign))];
  },
  style() {
    const s = settings.style;
    const frame = format === 'framed' ? [pick('style.frame', tr('Frame colour'), s.frame)] : [];
    return [
      h('div', 'group', pick('style.accent', tr('Main colour'), s.accent), pick('style.panel', tr('Panels'), s.panel), pick('style.text', tr('Text'), s.text), ...frame),
      h('div', 'group', range('style.size', tr('Size'), s.size, 70, 150, ' %'), range('style.opacity', tr('Panel opacity'), s.opacity, 0, 100, ' %'), range('style.radius', tr('Round corners'), s.radius, 0, 38, ' px')),
    ];
  },
};

function pane() {
  $('pane').replaceChildren(...PANES[tab]());
  waiting();
}

// on the alerts' tab the last one stays, faintly, to be dragged
function waiting() {
  const on = tab === 'alerts' && settings.alerts[shown].on;
  if (on && !overlay.busy) overlay.write(shown, SAMPLES[shown]);
  overlay.alertBox.classList.toggle('shown', on);
}

$('pane').addEventListener('input', (e) => {
  const x = e.target;
  const path = x.dataset.path.split('.');
  const last = path.pop();
  path.reduce((o, k) => o[k], settings)[last] = x.type === 'checkbox' ? x.checked : x.type === 'range' ? +x.value : x.value;
  if (x.type === 'range') x.nextElementSibling.textContent = `${x.value}${x.dataset.unit}`;
  if (path[0] === 'alerts') [, shown] = path;
  change(x.type === 'range' || x.type === 'color');
  waiting();
  if (last === 'dedup') pane();
});

$('pane').addEventListener('click', (e) => {
  const d = e.target.closest('button')?.dataset;
  if (!d) return;
  if (d.fire) {
    shown = d.fire;
    // (through the game, so that it shows in the streaming program too)
    post('/alert', { kind: d.fire });
  }
  if (d.put) {
    const i = $('pane').querySelector(`[data-path="alerts.${d.of}.detail"]`);
    i.setRangeText(`{${d.put}}`, i.selectionStart, i.selectionEnd, 'end');
    i.focus();
    i.dispatchEvent(new Event('input', { bubbles: true }));
  }
  if (d.up) {
    const at = settings.order.indexOf(d.up);
    settings.order.splice(at - 1, 0, ...settings.order.splice(at, 1));
    change();
    pane();
  }
});

// --- dragging, with magnets ---

let drag;
const NEAR = 10;

function snap(v, size, max, across, acrossSize, others, axis) {
  let [best, to, line] = [NEAR / scale, v, null];
  const pull = (p, l) => {
    const d = Math.abs(p - v);
    if (d < best && p >= 0 && p + size <= max) [best, to, line] = [d, p, l];
  };
  pull(20, 20);
  pull(max - 20 - size, max - 20);
  pull((max - size) / 2, max / 2);
  for (const [r, block] of others) {
    const [s, e, o] = [r[axis], r[axis] + r[axis + 2], r[1 - axis]];
    const near = across < o + r[3 - axis] + 30 && across + acrossSize > o - 30;
    if (near) {
      pull(e + 12, e + 6);
      pull(s - 12 - size, s - 6);
    }
    if (block || near) {
      pull(s, s);
      pull(e - size, e);
    }
  }
  return [to, line];
}

function guides(x, y) {
  for (const [id, side, at] of [['gx', 'left', x], ['gy', 'top', y]]) {
    $(id).style.display = at == null ? 'none' : 'block';
    if (at != null) $(id).style[side] = `${at}px`;
  }
}

root.addEventListener('pointerdown', (e) => {
  const b = e.target.closest('.b:not(.ghost), .alert.on, .alert.shown');
  if (!b) return;
  const k = b.dataset.k || 'alert';
  drag = { k, x: e.clientX, y: e.clientY, box: overlay.box(k) };
  root.setPointerCapture(e.pointerId);
});
root.addEventListener('pointermove', (e) => {
  if (!drag) return;
  const pos = settings.pos[format];
  const [dx, dy] = [(e.clientX - drag.x) / scale, (e.clientY - drag.y) / scale];
  if (!drag.others) {
    if (Math.hypot(dx, dy) * scale < 5) return;
    const wide = format !== 'landscape';
    const blocks = Object.keys(overlay.blocks).filter((k) => !overlay.blocks[k].hidden);
    const boxes = Object.fromEntries(blocks.map((k) => [k, overlay.box(k)]));
    // the neighbours stay where they are when one leaves the row
    if (drag.k !== 'alert') for (const k of blocks) pos[k] = [boxes[k][0], boxes[k][1], wide ? boxes[k][2] : 0];
    drag.others = [
      ...blocks.filter((k) => k !== drag.k).map((k) => [boxes[k], true]),
      ...panels().map((p) => [p, false]),
      ...(format === 'vertical' ? [[FORMATS.vertical.game, false]] : []),
    ];
  }
  const f = FORMATS[format];
  const [l, t, w, height] = drag.box;
  let x = Math.max(0, Math.min(l + dx, f.w - w));
  let y = Math.max(0, Math.min(t + dy, f.h - height));
  let [gx, gy] = [null, null];
  if (!e.altKey) {
    [x, gx] = snap(x, w, f.w, y, height, drag.others, 0);
    [y, gy] = snap(y, height, f.h, x, w, drag.others, 1);
  }
  pos[drag.k] = [Math.round(x), Math.round(y), format !== 'landscape' && drag.k !== 'alert' ? w : 0];
  change(true);
  guides(gx, gy);
});
for (const end of ['pointerup', 'pointercancel']) {
  root.addEventListener(end, () => {
    drag = null;
    guides(null, null);
  });
}

$('back').onclick = () => {
  settings.pos[format] = {};
  change();
};
$('reset').onclick = () => {
  settings = clean({});
  change();
  pane();
};

// --- the guide ---

const APPS = {
  obs: ['OBS Studio', () => [
    tr('Drag the orange button into the OBS window. That is all.'),
    tr('It does not work? Under Sources, click +, then Browser.'),
    tr('Paste the address, set the width to {w} and the height to {h}, then click OK.'),
    tr('In the list, keep this source above the game.'),
  ]],
  streamlabs: ['Streamlabs Desktop', () => [
    tr('Under Sources, click + and choose Browser Source.'),
    tr('Paste the address, set the width to {w} and the height to {h}, then click OK.'),
    tr('In the list, keep this source above the game.'),
  ]],
  tiktok: ['TikTok LIVE Studio', () => [
    tr('Click Add source, choose Link and paste the address.'),
    tr('Set the size to {w} × {h}.'),
    tr('Nothing shows? Add the overlay in OBS and use its virtual camera in TikTok LIVE Studio.'),
  ]],
};

function guide() {
  const { w, h: height } = FORMATS[format];
  const steps = APPS[app][1]();
  if (format === 'framed') steps.push(tr('Make the picture of the game smaller, so that it fills the hole of the frame.'));
  if (format === 'vertical') steps.push(tr('Make the picture of the game smaller and put it right below the figures.'));
  $('steps').replaceChildren(...steps.map((s) => h('li', '', s.replace('{w}', w).replace('{h}', height))));
  $('address').textContent = `http://127.0.0.1:${location.port}/${format}`;
  $('size').textContent = `${w} × ${height}`;
  $('drag').href = `/${format}?layer-name=openOMSI&layer-width=${w}&layer-height=${height}`;
}

$('drag').onclick = (e) => e.preventDefault();
$('copy').onclick = async () => {
  const ok = await navigator.clipboard.writeText($('address').textContent).then(() => true, () => false);
  if (!ok) return getSelection().selectAllChildren($('address'));
  $('copy').textContent = tr('Copied');
  setTimeout(() => { $('copy').textContent = tr('Copy'); }, 1500);
};

function choices(id, names, current, choose) {
  $(id).replaceChildren(...Object.entries(names).map(([k, name]) => {
    const b = h('button', '', name);
    b.type = 'button';
    b.setAttribute('aria-pressed', k === current());
    b.onclick = () => {
      choose(k);
      for (const o of $(id).children) o.setAttribute('aria-pressed', o === b);
    };
    return b;
  }));
}

function words() {
  for (const e of document.querySelectorAll('[data-t]')) e.textContent = tr(e.dataset.t);
  document.title = `${tr('Stream overlay')} · openOMSI`;
  choices('formats', Object.fromEntries(Object.entries(FORMATS).map(([k, f]) => [k, tr(f.name)])), () => format, (k) => {
    format = k;
    preview();
    pane();
    crowded();
  });
  choices('tabs', { content: tr('Content'), alerts: tr('Alerts'), style: tr('Style') }, () => tab, (k) => {
    tab = k;
    pane();
  });
  choices('apps', Object.fromEntries(Object.entries(APPS).map(([k, a]) => [k, a[0]])), () => app, (k) => {
    app = k;
    guide();
  });
}

function linked(n) {
  $('linked').className = n ? 'on' : '';
  $('linked').textContent = n ? tr('Overlay connected: it works.') : tr('Waiting for your streaming program…');
}

$('bar').checked = true;
$('bar').onchange = () => {
  scenery();
  pane();
};
$('alone').onchange = () => $('view').classList.toggle('alone', $('alone').checked);
new ResizeObserver(fit).observe($('desk'));
addEventListener('resize', fit);

let count = 0;
function begin() {
  if (!settings) return;
  words();
  preview();
  pane();
  linked(count);
  document.fonts.ready.then(crowded);
}

const events = new EventSource('/events');
const on = (name, f) => events.addEventListener(name, (e) => f(JSON.parse(e.data)));
on('texts', (t) => {
  if (JSON.stringify(t.texts) === JSON.stringify(texts)) return;
  ({ texts } = t);
  document.documentElement.lang = t.lang;
  begin();
});
on('settings', (s) => {
  // (later ones are this page's own)
  if (settings) return;
  settings = clean(s);
  begin();
});
on('linked', (n) => linked((count = n)));
on('alert', (a) => {
  if (a.test && a.kind in ALERTS) overlay.alert(a.kind);
});
events.onerror = () => linked(0);
