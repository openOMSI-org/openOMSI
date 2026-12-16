// openOMSI V2's backdrop: a community photo from the same catalog as the game's loading screen
// (openOMSI-org/GameImages, branch `catalog`), dimmed behind the pages. Only with the V2 look;
// offline, or with a catalog it cannot read, the page keeps its plain background.

import { html, useState, useEffect } from '../vendor/preact-htm.js';
import { t } from './i18n.js';

const CATALOG = 'https://raw.githubusercontent.com/openOMSI-org/GameImages/catalog';

let catalog = null;

/** The usable photos of the catalog's manifest: `{ sha256, author }`, as the game reads it. */
export function photoList(manifest) {
  if (!manifest || manifest.version !== 1 || !Array.isArray(manifest.photos)) return [];
  const seen = new Set();
  return manifest.photos
    .filter((p) => p && typeof p.name === 'string' && /^[0-9a-f]{64}$/.test(p.sha256 || '') && !/[\u0000-\u001f/\\]/.test(p.name) && p.size > 0 && p.size <= 1_000_000)
    .filter((p) => !seen.has(p.sha256) && seen.add(p.sha256))
    .map((p) => ({ sha256: p.sha256, author: photoAuthor(p.name) }));
}

/** The author is the file's name without its extension or a final `_1` (as on the loading screen). */
export function photoAuthor(name) {
  const stem = name.replace(/\.[^.]*$/, '').trim();
  return stem.replace(/_1$/, '').trimEnd();
}

function loadCatalog() {
  catalog ||= fetch(`${CATALOG}/manifest.json`, { cache: 'no-cache' })
    .then((r) => (r.ok ? r.json() : null))
    .then(photoList)
    .catch(() => []);
  return catalog;
}

const skinNow = () => document.documentElement.dataset.skin === 'v2';

function useV2() {
  const [on, setOn] = useState(skinNow);
  useEffect(() => {
    const watch = new MutationObserver(() => setOn(skinNow()));
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-skin'] });
    return () => watch.disconnect();
  }, []);
  return on;
}

export function Backdrop() {
  const on = useV2();
  const [photo, setPhoto] = useState(null);
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!on || photo) return;
    let live = true;
    loadCatalog().then((list) => {
      if (live && list.length) setPhoto(list[Math.floor(Math.random() * list.length)]);
    });
    return () => (live = false);
  }, [on]);
  if (!on || !photo) return null;
  return html`<div class=${'backdrop' + (shown ? ' shown' : '')} aria-hidden="true">
    <img src=${`${CATALOG}/photos/${photo.sha256}.webp`} alt="" onLoad=${() => setShown(true)} onError=${() => setPhoto(null)} />
  </div>
  ${shown && photo.author && html`<span class="backdrop-credit">${t('Community photo by: "{author}"', { author: photo.author })}</span>`}`;
}
