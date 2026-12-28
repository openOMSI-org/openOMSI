const DOT = 8, WIDTH = 115, ROWS = 16, TICK = 40;

// strings in the dots of a font, pictures of glyphs.js by [name], side by side:
// { glyphs: [[x, glyph]], w }
function draw(font, ...parts) {
  const glyphs = [];
  let x = 0;
  for (const part of parts) {
    if (x) x += 5;
    if (Array.isArray(part)) {
      glyphs.push([x, GLYPHS[part[0]]]);
      x += GLYPHS[part[0]][2];
      continue;
    }
    for (const c of part) {
      const g = GLYPHS[font][c] || GLYPHS[font][c.toUpperCase()];
      if (g) glyphs.push([x, g]);
      x += g ? g[2] + 1 : 3;
    }
    x -= 1;
  }
  return { glyphs, w: Math.max(x, 0) };
}

// a row of glyphs whose elements are used again for the next text, rather than made anew all day
class Row {
  constructor(el) {
    this.el = el;
    this.style = el.style;
    this.cells = [];
  }

  show(glyphs) {
    glyphs.forEach(([x, [gx, gy, w]], i) => {
      const cell = this.cells[i] || (this.cells[i] = this.el.appendChild(document.createElement('i')));
      cell.style.left = x * DOT + 'px';
      cell.style.width = w * DOT + 'px';
      cell.style.backgroundPosition = `-${gx * DOT}px -${gy * DOT}px`;
    });
    for (let i = glyphs.length; i < this.cells.length; i++) this.cells[i].style.width = '0px';
  }
}

const LOGO = draw('mid', ['logo']);
const SITE = draw('mid', 'openomsi.org');

// the biggest that fits: with the picture on both sides, without it, in small letters
const fit = (room, icon, text) =>
  [draw('big', [icon], text, [icon]), draw('mid', [icon], text, [icon]), draw('big', text)].find((d) => d.w <= room) || draw('mid', text);

// [how it comes in, what, ticks it stays]
const scenesFor = (room) => ({
  idle: [['tow', LOGO, 130], ['roll', draw('mid', 'Not in service'), 90], ['roll', LOGO, 110], ['roll', draw('big', 'TEST BUS'), 80]],
  logo: [['tow', LOGO, 250], ['roll', SITE, 80], ['roll', LOGO, 250]],
  empty: [['roll', draw('mid', 'Not in service'), 130], ['roll', LOGO, 110], ['roll', fit(room, 'smile', 'Sorry!'), 60]],
  training: [['roll', fit(room, 'learner', 'TRAINING'), 130], ['roll', LOGO, 80], ['run', draw('mid', ['learner'], 'Driver in training · please keep your distance')]],
  test: [['roll', fit(room, 'arrow', 'TEST BUS'), 110], ['roll', LOGO, 110], ['tow', draw('big', 'TEST'), 60]],
  hire: [['roll', fit(room, 'star', 'Private hire'), 150], ['roll', LOGO, 90]],
  broken: [['roll', fit(room, 'wrench', 'Out of order'), 150], ['run', draw('mid', 'Help is on its way · please take the next bus')]],
  free: [['roll', fit(room, 'heart', 'Free ride'), 120], ['roll', LOGO, 90], ['run', draw('mid', 'Free and open source, like openOMSI', ['heart'])]],
  winter: [['roll', fit(room, 'tree', 'Happy holidays'), 130], ['roll', fit(room, 'snow', 'openOMSI'), 90]],
  race: [['roll', fit(room, 'flag', 'GO! GO!'), 70], ['tow', LOGO, 110]],
});

// destinations that are no place, in the words of the depot files players have
const SPECIAL = [
  [/^openomsi$/i, 'logo'],
  [/not in service|service trip|sans voyageur|haut.?le.?pied|hors service|betriebsfahrt|dienstfahrt|leerfahrt|ein(setz|r[uü]ck)|nicht einsteigen|betriebshof/i, 'empty'],
  [/training$|driver training|fahrschule|formation/i, 'training'],
  [/^test|probefahrt|essai/i, 'test'],
  [/private|special trip|sonderfahrt|sp[eé]cial/i, 'hire'],
  [/out of order|defekt|en panne/i, 'broken'],
  [/free ride|gratuit/i, 'free'],
  [/holiday|christmas|weihnacht|no[eë]l|f[eê]tes/i, 'winter'],
  [/race/i, 'race'],
];

// places with a picture of their own
const PLACES = [
  [/airport|flughafen|a[eé]roport/i, 'plane'],
  [/belvedere|summit|gipfel|sommet/i, 'peak'],
  [/eastgate|bus station|busbahnhof|gare routi/i, 'bus'],
];
const find = (list, name) => (list.find(([words]) => words.test(name)) || [])[1];

const ICONS = { idle: 'smile', logo: 'heart', empty: 'smile', training: 'learner', test: 'arrow', hire: 'star', broken: 'wrench', free: 'heart', winter: 'tree', race: 'star' };

const trip = (room, destination) => {
  const big = draw('big', destination);
  const text = big.w <= room ? big : draw('mid', destination);
  const icon = find(PLACES, destination);
  const pictured = icon && [draw('big', [icon], destination), draw('mid', [icon], destination)].find((d) => d.w < room - 2);
  const goal = ['roll', pictured || text, 150];
  if (icon === 'plane') return [['tow', { ...text, by: icon }, 110], goal, ['roll', LOGO, 80]];
  return [goal, ['roll', LOGO, 80], goal, ['roll', LOGO, 80], ['run', draw('mid', 'Free and open source · openomsi.org')]];
};
const badge = (icon) => [['roll', draw('mid', ['mini']), 160], ['roll', draw('mid', [icon]), 50]];

// a window of the display with texts coming and going in it
class Strip {
  constructor(id) {
    this.clip = document.getElementById(id);
    this.clip.innerHTML = '<div class="strip"></div><div class="strip"></div>';
    [this.shown, this.next] = [new Row(this.clip.children[0]), new Row(this.clip.children[1])];
    this.wait = 0;
  }

  // between the dots `x` and `end`
  start(x, end, scenes) {
    this.room = end - x;
    this.clip.style.left = x * DOT + 'px';
    this.clip.style.width = this.room * DOT + 'px';
    this.shown.show([]);
    this.next.show([]);
    this.wait = 0;
    this.scene = scenes && this.play(scenes(this.room));
  }

  // every yield is a pause in ticks
  *play(scenes) {
    for (;;)
      for (const [how, what, pause] of scenes) {
        yield* this[what.w > this.room ? 'run' : how](what);
        yield pause || 1;
      }
  }

  middle(w) {
    return Math.max((this.room - w) >> 1, 0);
  }

  // up from below, pushing the old text out
  *roll({ glyphs, w }) {
    this.next.show(glyphs);
    this.next.style.left = this.middle(w) * DOT + 'px';
    for (let y = ROWS; y >= 0; y -= 2) {
      this.next.style.top = y * DOT + 'px';
      this.shown.style.top = (y - ROWS) * DOT + 'px';
      yield 1;
    }
    this.swap();
  }

  // a running text
  *run({ glyphs, w }) {
    this.place(glyphs);
    for (let x = this.room; x >= -w; x--) {
      this.next.style.left = x * DOT + 'px';
      yield 1;
    }
    this.swap();
  }

  // a little bus, or `by`, drives through and leaves the text behind it
  *tow({ glyphs, w, by = 'bus' }) {
    const bus = GLYPHS[by], to = this.middle(w), gap = 6;
    this.place([...glyphs, [w + gap, bus]]);
    for (let x = -w - gap - bus[2]; x < to; x += 1) {
      this.next.style.left = x * DOT + 'px';
      yield 1;
    }
    this.next.style.left = to * DOT + 'px';
    const driver = this.next.cells[glyphs.length];
    for (let x = w + gap; to + x <= this.room; x++) {
      driver.style.left = x * DOT + 'px';
      yield 1;
    }
    this.swap();
  }

  place(glyphs) {
    this.shown.show([]);
    this.next.show(glyphs);
    this.next.style.top = '0px';
  }

  swap() {
    [this.shown, this.next] = [this.next, this.shown];
    this.next.show([]);
  }

  tick() {
    if (this.scene && --this.wait <= 0) this.wait = this.scene.next().value;
  }
}

// the front in one piece; the side has a window for the line and one for the text, and the
// rear shows the side's window for the line
const LINE_END = 28, SIDE_TEXT = 30;
const front = new Strip('front'), side = new Strip('side'), rear = new Strip('rear');
const strips = [front, side, rear];
const lineRow = new Row(document.getElementById('line'));
let now;

omsi.update = ({ vehicle }) => {
  const line = String(vehicle.route.line || '').trim();
  const destination = String(vehicle.route.destination || '').replace(/\s+/g, ' ').trim();
  const on = vehicle.electrics.on !== false;
  const key = [line, destination, on].join('|');
  if (key === now) return;
  now = key;
  const special = destination ? find(SPECIAL, destination) : 'idle';
  const number = draw('line', on && !special ? line : '');
  const text = on && ((room) => (special ? scenesFor(room)[special] : trip(room, destination)));
  lineRow.show(number.glyphs);
  front.start(number.w ? number.w + 5 : 0, WIDTH, text);
  side.start(SIDE_TEXT, WIDTH, text);
  side.wait = 60;
  const still = number.w && [['roll', number, 1e9]];
  rear.start(0, LINE_END, on && (() => still || badge(ICONS[special] || find(PLACES, destination) || 'heart')));
};
setInterval(() => strips.forEach((s) => s.tick()), TICK);
