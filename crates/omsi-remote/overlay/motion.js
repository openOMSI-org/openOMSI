// The overlay's movements. Only `transform` and `opacity` move, and what is moved is added to
// what still moves (`composite: 'add'`), so a change during a change stays one motion.

export const EASE = 'cubic-bezier(.22,.8,.2,1)';
export const motion = { on: true };

export function h(tag, cls, ...kids) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  e.append(...kids);
  return e;
}

export function swap(el, text, up = true) {
  if (el._text === text) return false;
  const first = el._text === undefined;
  el._text = text;
  const now = h('span', 'tx', text);
  for (const old of [...el.children].slice(0, -1)) old.remove();
  const old = el.lastElementChild;
  if (first || !old || !motion.on) {
    el.replaceChildren(now);
    return true;
  }
  const way = up ? 1 : -1;
  old.classList.add('out');
  el.append(now);
  old.animate(
    [{ transform: 'none', opacity: 1 }, { transform: `translateY(${-70 * way}%)`, opacity: 0 }],
    { duration: 260, easing: 'ease-in', fill: 'forwards' },
  ).onfinish = () => old.remove();
  now.animate(
    [{ transform: `translateY(${70 * way}%)`, opacity: 0 }, { transform: 'none', opacity: 1 }],
    { duration: 460, delay: 90, easing: EASE, fill: 'backwards' },
  );
  return true;
}

// a figure: only the digits that change turn
export function roll(el, text) {
  if (el._text === text) return false;
  const up = !(parseFloat(text.replace(',', '.')) < parseFloat((el._text || '').replace(',', '.')));
  const first = el._text === undefined;
  el._text = text;
  const chars = [...text];
  while (el.children.length < chars.length) el.prepend(h('span', 'sw'));
  while (el.children.length > chars.length) el.firstElementChild.remove();
  chars.forEach((c, i) => {
    const cell = el.children[i];
    if (first) cell._text = undefined;
    swap(cell, c, up);
  });
  return !first;
}

const seen = (e) => e.offsetWidth > 0;
const place = (e) => [e.offsetLeft, e.offsetTop, e.offsetWidth, e.offsetHeight];

export function fromRoot(e, root) {
  let [x, y] = [0, 0];
  for (let p = e; p && p !== root; p = p.offsetParent) {
    x += p.offsetLeft;
    y += p.offsetTop;
  }
  return [x, y, e.offsetWidth, e.offsetHeight];
}

function appear(e, delay) {
  e.animate(
    [{ opacity: 0, transform: 'translateY(14px)' }, { opacity: 1, transform: 'none' }],
    { duration: 520, delay, easing: EASE, fill: 'backwards' },
  );
}

function leave(e, [at, parent], was) {
  const ghost = e.cloneNode(true);
  const [parts, copies] = [e, ghost].map((x) => [...x.querySelectorAll('[data-f]')]);
  copies.forEach((c, i) => {
    c.hidden = !was.has(parts[i]);
    c.removeAttribute('data-f');
  });
  ghost.removeAttribute('data-f');
  ghost.hidden = false;
  ghost.classList.add('ghost');
  Object.assign(ghost.style, {
    position: 'absolute', margin: 0, left: `${at[0]}px`, top: `${at[1]}px`, width: `${at[2]}px`, height: `${at[3]}px`,
  });
  parent.append(ghost);
  ghost.animate(
    [{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'translateY(-10px)' }],
    { duration: 260, easing: 'ease-in', fill: 'forwards' },
  ).onfinish = () => ghost.remove();
}

// `change` alters the page at once; what moved, came or went then glides there. The parts are
// the blocks (`data-f="block"`, by their place on the canvas) and what is in them.
export function glide(root, change) {
  if (!motion.on) return change();
  const parts = [...root.querySelectorAll('[data-f]')];
  const measure = (e) => (e.dataset.f === 'block' ? fromRoot(e, root) : place(e));
  const was = new Map();
  for (const e of parts) {
    if (seen(e)) was.set(e, [measure(e), e.dataset.f === 'block' ? root : e.offsetParent]);
  }
  change();
  const came = new Set();
  let n = 0;
  for (const e of parts) {
    const [a, now] = [was.get(e), seen(e)];
    const inside = e.dataset.f === 'block' ? null : e.closest('[data-f="block"]');
    if (!now) {
      if (a && (!inside || seen(inside))) leave(e, a, was);
      continue;
    }
    if (!a) {
      if (!inside) came.add(e);
      if (!came.has(inside)) appear(e, inside ? 80 : 70 * n++);
      continue;
    }
    const [from, b] = [a[0], measure(e)];
    const [dx, dy] = [from[0] - b[0], from[1] - b[1]];
    if (Math.abs(dx) + Math.abs(dy) > 0.5) {
      e.animate(
        [{ transform: `translate(${dx}px,${dy}px)` }, { transform: 'translate(0,0)' }],
        { duration: 620, easing: EASE, composite: 'add' },
      );
    }
    const plate = e.querySelector(':scope > .plate');
    if (plate && (Math.abs(from[2] - b[2]) > 1 || Math.abs(from[3] - b[3]) > 1)) {
      plate.animate(
        [{ transform: `scale(${from[2] / b[2]},${from[3] / b[3]})` }, { transform: 'none' }],
        { duration: 620, easing: EASE },
      );
    }
  }
}
