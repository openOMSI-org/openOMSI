// The background photos of openOMSI V2 (the look behind the pages, the photo of the V2 Drive
// layout). They come from the launcher (`backdrop_photo`) by the loading screen's rules and
// from its cache: the player's own LoadingBackgrounds, else the community catalog (checked
// against its size and SHA-256, three kept for an offline start), else the bundled photos;
// each once, then the last one stays.

import { html, useState, useEffect } from '../vendor/preact-htm.js';
import { t } from './i18n.js';
import { call } from './api.js';

/** How long a photo is shown, and its fade (the loading screen fades in 750 ms too). */
export const DISPLAY_MS = 20000;
export const FADE_MS = 750;

/** `backdrop_photo`'s answer: a line of JSON (`type`, `credit`), then the photo's bytes. */
export function readPhoto(buffer) {
  const bytes = new Uint8Array(buffer);
  const end = bytes.indexOf(10);
  if (end < 0) return null;
  let head;
  try {
    head = JSON.parse(new TextDecoder().decode(bytes.subarray(0, end)));
  } catch {
    return null;
  }
  if (!/^image\/(png|jpeg|webp)$/.test(head?.type || '')) return null;
  return { blob: new Blob([bytes.subarray(end + 1)], { type: head.type }), credit: typeof head.credit === 'string' ? head.credit : null };
}

const watchers = new Set();
let shown = null; // { url, credit }
let users = 0;
let exhausted = false;
let busy = false;
let timer = 0;
let resting = false;
let shownAt = 0;

/** While the launcher rests (a game runs), no photo is read or changed. */
export function restPhotos(on) {
  resting = !!on;
}

const tell = () => watchers.forEach((w) => w(shown));

async function advance() {
  clearTimeout(timer);
  if (!users || exhausted || busy) return;
  if (document.hidden || resting) {
    timer = setTimeout(advance, 2000);
    return;
  }
  busy = true;
  try {
    // (a photo the web view cannot show is skipped, as the loading screen skips what it cannot decode)
    for (let tries = 0; tries < 8; tries++) {
      const photo = readPhoto(await call('backdrop_photo'));
      if (!photo) continue;
      const url = URL.createObjectURL(photo.blob);
      const img = new Image();
      img.src = url;
      try {
        await img.decode();
      } catch {
        URL.revokeObjectURL(url);
        continue;
      }
      const old = shown;
      shown = { url, credit: photo.credit };
      shownAt = Date.now();
      tell();
      if (old) setTimeout(() => URL.revokeObjectURL(old.url), FADE_MS * 2);
      break;
    }
  } catch {
    exhausted = true; // no more photos (or none at all): the last one stays
  } finally {
    busy = false;
  }
  clearTimeout(timer);
  if (users && !exhausted) timer = setTimeout(advance, DISPLAY_MS);
}

/** The photo shown now, while `on`; the first user starts the photos, the last stops them. */
export function usePhoto(on) {
  const [photo, setPhoto] = useState(shown);
  useEffect(() => {
    if (!on) return;
    watchers.add(setPhoto);
    setPhoto(shown);
    // (back on a page with the photo: the one shown stays its time, as across a page change)
    if (users++ === 0) shown ? (timer = setTimeout(advance, Math.max(0, DISPLAY_MS - (Date.now() - shownAt)))) : advance();
    return () => {
      watchers.delete(setPhoto);
      if (--users === 0) clearTimeout(timer), (timer = 0);
    };
  }, [on]);
  return on ? photo : null;
}

/** The photo with a fade from the one before. */
export function PhotoLayer({ photo, class: cls = '' }) {
  const [layers, setLayers] = useState(photo ? [photo] : []);
  useEffect(() => {
    if (!photo) return setLayers([]);
    setLayers((l) => (l[l.length - 1]?.url === photo.url ? l : [...l.slice(-1), photo]));
    const id = setTimeout(() => setLayers((l) => l.slice(-1)), FADE_MS + 50);
    return () => clearTimeout(id);
  }, [photo?.url]);
  return html`<div class=${'photo-layer ' + cls} aria-hidden="true">
    ${layers.map((p) => html`<img key=${p.url} src=${p.url} alt="" />`)}
  </div>`;
}

export const PhotoCredit = ({ photo, class: cls = '' }) =>
  photo?.credit ? html`<span class=${'photo-credit ' + cls}>${t('Community photo by: "{author}"', { author: photo.credit })}</span>` : null;

/** The chosen map's own picture, else the photo of the moment. A map's is small (370 x 280 in OMSI 2), so sharp at its size over a blurred one. */
export function HeroPhoto({ src, credit }) {
  const [failed, setFailed] = useState('');
  const own = src && src !== failed;
  const photo = usePhoto(!own);
  if (!own) return html`<${PhotoLayer} photo=${photo} /><${PhotoCredit} class=${credit} photo=${photo} />`;
  return html`<div key=${src} class="photo-layer map-cover" aria-hidden="true">
    <img class="blurred" src=${src} alt="" />
    <img class="cover" src=${src} alt="" onError=${() => setFailed(src)} />
  </div>`;
}

const skinNow = () => document.documentElement.dataset.skin === 'v2';

export function useV2() {
  const [on, setOn] = useState(skinNow);
  useEffect(() => {
    const watch = new MutationObserver(() => setOn(skinNow()));
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-skin'] });
    return () => watch.disconnect();
  }, []);
  return on;
}

/** The photo behind the pages of the V2 look (not on the V2 Drive layout: its own photo is there). */
export function Backdrop({ hidden }) {
  const photo = usePhoto(useV2() && !hidden);
  if (!photo) return null;
  return html`<${PhotoLayer} class="backdrop" photo=${photo} /><${PhotoCredit} class="backdrop-credit" photo=${photo} />`;
}
