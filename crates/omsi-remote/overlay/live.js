import { FORMATS, Overlay } from '/overlay.js';
import { SAMPLES } from '/demo.js';

const format = location.pathname.slice(1) in FORMATS ? location.pathname.slice(1) : 'landscape';
const overlay = new Overlay(document.getElementById('overlay'), format);

function fit() {
  const { w, h } = FORMATS[format];
  overlay.root.style.transform = `scale(${Math.min(innerWidth / w, innerHeight / h)})`;
}
addEventListener('resize', fit);
fit();

const events = new EventSource('/events?overlay');
const on = (name, f) => events.addEventListener(name, (e) => f(JSON.parse(e.data)));
let gone;
on('texts', (t) => overlay.setTexts(t.texts));
on('settings', (s) => overlay.setSettings(s));
on('trip', (t) => overlay.setTrip(t));
on('state', (s) => overlay.setState(s));
on('alert', (a) => overlay.alert(a.kind, a.test ? SAMPLES[a.kind] : a.values));
events.onopen = () => clearTimeout(gone);
// the game closed: its last figures do not stay on the stream
events.onerror = () => {
  clearTimeout(gone);
  gone = setTimeout(() => overlay.setState(null), 3000);
};
