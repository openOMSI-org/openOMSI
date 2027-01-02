// The bus preview: drawn by the game's own renderer (the launcher's helper, `openomsi
// --launcher-service`), with the game's own showroom - the bus with its
// textures and every part, under the chosen time and weather.
//
// One request a picture (two at most in flight), and the drag and the wheel ride along with it, so a turn costs one
// round trip. Nothing is asked while nothing moves or the window is hidden; moving
// pictures are capped at 60 per second to leave room for the launcher's interface.

import { html, createContext, useContext, useEffect, useMemo, useRef, useState } from '../vendor/preact-htm.js';
import { call, on, onPhone } from './api.js';
import { t } from './i18n.js';
import { Icon } from './icons.js';
import { Spinner } from './ui.js';
import { frameSize, displayedPins } from './setvar-pins.js';
import { pinGroups } from './setvar-pins.js';

async function frame(args) {
  const buf = new Uint8Array(await call('preview_frame', args));
  const n = new DataView(buf.buffer, buf.byteOffset).getUint32(0, true);
  const head = JSON.parse(new TextDecoder().decode(buf.subarray(4, 4 + n)));
  const jpeg = buf.length > 4 + n ? new Blob([buf.subarray(4 + n)], { type: 'image/jpeg' }) : null;
  return { head, jpeg };
}

const VIEWS = [['outside', 'Outside view', 'bus'], ['passenger', 'Passenger view', 'users'], ['driver', "Driver's view", 'person']];

// The native showroom serves one camera. Suspend the small preview while
// the full-size editor owns it and restore the card when the dialog closes.
export const SetvarDialog = createContext(null);

export function BusPreview(props) {
  const dialog = useContext(SetvarDialog);
  if (dialog?.open && !props.expanded) return null;
  return html`<${PreviewSurface} ...${props} />`;
}

function PreviewSurface({ look, class: cls = '', variables, editor, expanded, studio }) {
  const dialog = useContext(SetvarDialog);
  const [size, setSize] = useState([0, 0]);
  const [pins, setPins] = useState([]);
  const settings = useMemo(() => (variables || []).filter((v) => !v.onboard_computer), [variables]);
  const host = useRef();
  const canvas = useRef();
  const [state, setState] = useState('loading');
  const [leftOut, setLeftOut] = useState(false);
  // what the loop sends next: the drag and zoom gathered since the last picture
  const r = useRef({ alive: true, force: true, dx: 0, dy: 0, zoom: 1, view: null, dragging: false, easing: false, more: false, wake: null });
  const [views, setViews] = useState('outside|');

  const wake = (force) => {
    const st = r.current;
    if (force) st.force = true;
    const w = st.wake;
    st.wake = null;
    w?.();
  };

  useEffect(() => {
    // Defer the heavy GPU helper until the preview is actually mounted.
    // Browsing maps, add-ons or settings must not reserve its renderer upfront.
    call('preview_warm').catch(() => {});
    const st = r.current;
    st.alive = true;
    if (expanded) st.view = 'studio-home';
    let lastFrame = 0;
    const paced = () => new Promise((res) => {
      const step = (t) => (t - lastFrame >= 1000 / 60 - 2 ? res() : requestAnimationFrame(step));
      if (performance.now() - lastFrame >= 1000 / 60) res();
      else requestAnimationFrame(step);
    });
    // Pictures come back in order: one is being drawn (decoded) while the game already makes
    // the next, two at most in flight (asked one at a time, a phone's frame was the game's
    // drawing, the JPEG, the trip through the web view and the decoding added up: 20 a second).
    let inflight = 0;
    let seq = 0;
    let shown = 0;
    let slotWake = null;
    let misses = 0;
    const settle = async (args, mine) => {
      let more = false;
      let wait = 0;
      try {
        const { head, jpeg } = await frame(args);
        if (!st.alive) return;
        if (!head.busy) misses = 0;
        if (jpeg && canvas.current && mine > shown) {
          const bmp = await createImageBitmap(jpeg);
          try {
            const c = canvas.current;
            if (c && st.alive && mine > shown) {
              if (c.width !== bmp.width || c.height !== bmp.height) Object.assign(c, { width: bmp.width, height: bmp.height });
              c.getContext('2d').drawImage(bmp, 0, 0);
              if (args.pins && args.pins === st.pins) setPins(head.pins || []);
              shown = mine;
            }
          } finally {
            bmp.close();
          }
        }
        if (!st.alive) return;
        setViews(`${head.view || 'outside'}|${(head.views || []).join(',')}`);
        setLeftOut(!!head.left_out);
        setState(head.failed || head.ok === false ? 'failed' : head.picture ? (head.busy ? 'switching' : 'ok') : 'loading');
        st.easing = !!head.moving;
        more = head.ok !== false && !head.failed && (head.busy || head.moving || !head.picture);
        if (head.busy && !jpeg && !st.dragging) wait = 50;
        // (the sharp picture after the soft ones of a turn, once the last of them is in)
        if (!more && args.soft && !st.dragging && mine === seq) st.force = true;
      } catch {
        // (a helper that ended is started again by the next question)
        more = st.alive && ++misses < 4;
        wait = 1000 * misses;
        if (!more) setState('failed');
      } finally {
        if (wait) await new Promise((res) => setTimeout(res, wait));
        inflight--;
        st.more = more;
        const slot = slotWake;
        slotWake = null;
        slot?.();
        if (more || st.force) wake();
      }
    };
    (async () => {
      while (st.alive) {
        if (document.hidden) {
          await new Promise((res) => (st.wake = res));
          continue;
        }
        if (inflight >= 2) {
          await new Promise((res) => (slotWake = res));
          continue;
        }
        await paced();
        if (!st.alive) break;
        lastFrame = performance.now();
        const el = host.current;
        // (a turning bus is drawn smaller on a phone, as lightly packed: the picture at rest
        // after it is the sharp one; a smaller picture stretched over the view is blurred, so
        // not by much)
        const soft = st.dragging || st.easing;
        const k = Math.min(window.devicePixelRatio || 1, onPhone && soft ? 1.25 : 2);
        const { w, h } = frameSize(el?.clientWidth || 640, el?.clientHeight || 360, k);
        const args = { w, h, force: st.force, dx: st.dx, dy: st.dy, zoom: st.zoom, quality: soft ? 70 : 90, view: st.view };
        if (st.pins) args.pins = st.pins;
        if (st.night) args.night = true;
        st.view = null;
        st.dx = st.dy = 0;
        st.zoom = 1;
        st.force = false;
        inflight++;
        settle({ ...args, soft }, ++seq);
        if (st.more || st.force || st.view || st.dx !== 0 || st.dy !== 0 || st.zoom !== 1 || st.dragging) await new Promise((res) => requestAnimationFrame(res));
        else await new Promise((res) => (st.wake = res));
      }
    })();
    const ro = new ResizeObserver(() => {
      const el = host.current;
      if (!el) return;
      setSize([el.clientWidth, el.clientHeight]);
      if (el.clientWidth) wake(true);
    });
    ro.observe(host.current);
    const off = on('games-ended', () => wake(true));
    const visible = () => { if (!document.hidden) wake(true); };
    document.addEventListener('visibilitychange', visible);
    return () => {
      st.alive = false;
      wake();
      ro.disconnect();
      off();
      document.removeEventListener('visibilitychange', visible);
    };
  }, []);

  // another bus, paint, time or weather
  const key = JSON.stringify(look);
  useEffect(() => {
    if (!look?.bus) return;
    let cancelled = false;
    let retry;
    const request = (again) => call('preview_look', look).then(() => {
      if (!cancelled) wake(true);
    }).catch(() => {
      if (cancelled) return;
      // The helper can restart during map loading. Replay the current look once.
      if (again) retry = setTimeout(() => request(false), 650);
      else setState('failed');
    });
    request(true);
    return () => { cancelled = true; clearTimeout(retry); };
  }, [key]);

  const last = useRef(null);
  const [now, can] = views.split('|');
  const editable = editor && settings.length > 0 && now === 'outside' && size[1] >= 265;
  const names = studio?.dots ? JSON.stringify(settings.map(v => v.name)) : null;
  useEffect(() => {
    if (!studio) return;
    const st = r.current;
    st.night = studio.night;
    wake(true);
    if (!studio.spin || now !== 'outside') return;
    const timer = setInterval(() => {
      if (!document.hidden && !st.dragging) { st.dx += 1.6; wake(); }
    }, 50);
    return () => clearInterval(timer);
  }, [studio?.night, studio?.spin, now]);
  useEffect(() => {
    const st = r.current;
    if (!names && !st.pins) return;
    st.pins = names && JSON.parse(names);
    setPins([]);
    if (st.pins) wake(true);
  }, [names, look.bus]);
  const available = can ? can.split(',') : [];
  const groups = studio?.dots && state === 'ok'
    ? pinGroups(displayedPins(pins, ...size, canvas.current?.width, canvas.current?.height), ...size) : [];
  const pick = (view) => {
    r.current.view = view;
    wake(true);
  };
  // The native renderer advertises interior cameras with its first frame.
  useEffect(() => {
    const id = studio?.camera?.id;
    if (!id) return;
    if (id.startsWith('studio-') || available.includes(id)) pick(id);
    else if (id === 'passenger' && available.includes('driver')) studio.onView('driver');
  }, [studio?.camera, can]);
  return html`<div class=${'viewer ' + cls} ref=${host}
      onPointerDown=${(e) => {
        studio?.stop();
        last.current = { x: e.clientX, y: e.clientY };
        r.current.dragging = true;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove=${(e) => {
        const p = last.current;
        if (!p) return;
        r.current.dx += e.clientX - p.x;
        r.current.dy += e.clientY - p.y;
        studio?.stop();
        last.current = { x: e.clientX, y: e.clientY };
        wake();
      }}
      onPointerUp=${() => {
        last.current = null;
        r.current.dragging = false;
        wake(true);
      }}
      onWheel=${(e) => {
        e.preventDefault();
        r.current.zoom *= e.deltaY > 0 ? 1.08 : 1 / 1.08;
        wake();
      }}>
    <canvas ref=${canvas} style=${{ visibility: state === 'failed' || state === 'loading' ? 'hidden' : 'visible' }}></canvas>
    ${state === 'loading' && html`<div class="state"><${Spinner} /> ${t('Preparing the preview…')}</div>`}
    ${state === 'switching' && html`<div class="state corner"><${Spinner} /></div>`}
    ${state === 'failed' && html`<div class="state"><${Icon} name="bus" size=${28} /> <span>${t(leftOut ? 'The graphics driver stopped the preview. Another Graphics API in Settings tries it again.' : 'No preview of this bus')}</span></div>`}
    ${state === 'ok' && !studio && html`<div class="hint">${t('Drag to turn, scroll to zoom')}</div>`}
    ${editable && dialog && html`<div class="sv-layer"><button class="sv-toggle" type="button"
      onPointerDown=${e => e.stopPropagation()} onClick=${dialog.show}>◉ Setvars</button></div>`}
    ${studio && html`<div class="sv-layer" onPointerDown=${e => e.stopPropagation()}>
      ${groups.map(({x,y,names}) => {
        const label = names.map(n => studio.entries.get(n)?.label || n).join(' · ');
        return html`<button key=${names[0]} type="button" class=${'sv-pin' + (names.some(n => Object.hasOwn(look.setvars || {},n)) ? ' changed' : '')}
          style=${{left:x*100+'%',top:y*100+'%'}} aria-label=${label} title=${label}
          aria-pressed=${names.includes(studio.name)} onClick=${() => studio.pick(names)}>${names.length > 1 ? names.length : ''}</button>`;
      })}
    </div>`}
    ${studio && studio.tools(studio.onView, now, available)}
    ${!studio && state !== 'failed' && available.length > 1 && html`<div class="preview-views" onPointerDown=${(e) => e.stopPropagation()} onWheel=${(e) => e.stopPropagation()}>
      ${VIEWS.map(([id, label, icon]) => html`<button type="button" class=${id === now ? 'on' : ''} aria-pressed=${id === now} disabled=${!available.includes(id)} title=${t(label)} onClick=${() => pick(id)}>
        <${Icon} name=${icon} size=${16} /><span>${t(label)}</span>
      </button>`)}
    </div>`}
  </div>`;
}
