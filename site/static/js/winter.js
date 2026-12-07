// Christmas layer: snow and a string of lights on the edge of the top bar, baubles over the home page,
// fir trees on the footer, falling snow and a holiday greeting shown once per visitor. Both can be switched off in the appearance menu of the top bar: "Christmas theme" takes
// html[data-season] away (theme.js does that before the first paint when it was off last time),
// "Snow" only stops the snow. site.js sends a "season" event when the first one changes.
(() => {
  const root = document.documentElement;
  let festive = root.dataset.season === "winter";
  const base = document.body.dataset.base || "/";
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const store = {
    get: (k) => { try { return localStorage.getItem(k); } catch { return null; } },
    set: (k, v) => { try { localStorage.setItem(k, v); } catch {} },
  };

  // ---- small drawing helpers. Everything is drawn from a fixed seed, so the same width always
  // gives the same picture; redrawn when the width changes.
  const SVGNS = "http://www.w3.org/2000/svg";
  const seeded = (seed) => () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 4294967296; };
  const n1 = (v) => v.toFixed(1);
  // a holly leaf along +x: three spikes a side and a pointed tip
  const leafPath = (L, W) => {
    const hw = (x) => (W / 2) * Math.sin(Math.PI * Math.min(x / L, 0.999)) ** 0.7;
    const xs = [0.3, 0.55, 0.78].map((f) => f * L);
    const side = (sgn, order) => {
      let d = "", px = order[0];
      for (let i = 1; i < order.length; i++) {
        const x = order[i], mid = (px + x) / 2, tip = x === 0 || x === L ? 0 : hw(x) * 1.12;
        d += ` Q${n1(mid)} ${n1(sgn * hw(mid) * 0.62)} ${n1(x)} ${n1(sgn * tip)}`;
        px = x;
      }
      return d;
    };
    return `M0 0${side(-1, [0, ...xs, L])}${side(1, [L, ...xs.slice().reverse(), 0])}Z`;
  };
  // a sprig: two or three leaves and three berries, at (x, y), scale s, turned by rot degrees
  const holly = (x, y, s, rot = 0, three = false) => {
    const L = 17, W = 8.5, lp = leafPath(L, W), rib = `M1 0 Q${L / 2} -0.5 ${L - 2} 0`;
    const leaf = (a, cls, sc = 1) => `<g transform="rotate(${a}) scale(${sc})"><path class="${cls}" d="${lp}"/><path class="rib" d="${rib}"/></g>`;
    return `<g transform="translate(${n1(x)} ${n1(y)}) rotate(${n1(rot)}) scale(${s})">`
      + (three ? leaf(92, "leaf-b", 0.8) : "")
      + leaf(158, "leaf") + leaf(22, "leaf-b")
      + `<circle class="berry" cx="-2.4" cy="1.6" r="2.6"/><circle class="berry" cx="2.4" cy="1.9" r="2.6"/><circle class="berry" cx="0" cy="-1.6" r="2.6"/>`
      + `<circle class="berry-hi" cx="-3.1" cy="0.9" r=".7"/><circle class="berry-hi" cx="1.7" cy="1.2" r=".7"/><circle class="berry-hi" cx="-0.7" cy="-2.3" r=".7"/></g>`;
  };

  // ---- snow on the edge of the top bar, with a string of lights hanging from it in swags and a
  // sprig of holly at every hook
  const topbar = document.querySelector(".topbar");
  const LIGHT = {
    r: ["#ffb2a6", "#f2343c", "#9a0d1a", "#ff4a42"],
    g: ["#c4ffd9", "#33d671", "#0c7536", "#3cf088"],
    y: ["#fff4c2", "#ffc53f", "#bb780a", "#ffcb4d"],
  };
  if (topbar) {
    const g = document.createElement("div");
    g.className = "frost";
    g.setAttribute("aria-hidden", "true");
    topbar.append(g);
    let drawn = 0;
    const draw = () => {
      const W = g.clientWidth;
      if (!W || W === drawn) return;
      drawn = W;
      const rnd = seeded(20261224);
      const k = W < 720 ? 0.72 : 1;
      // the lower edge of the snow: a few broad, uneven lumps
      const pts = [];
      for (let x = 0; x < W + 120; x += 60 + rnd() * 90) pts.push([x, (2.5 + rnd() * 4) * k]);
      const depth = (x) => {
        for (let i = 1; i < pts.length; i++) if (pts[i][0] >= x) {
          const [x0, y0] = pts[i - 1], [x1, y1] = pts[i], t = (x - x0) / (x1 - x0);
          return y0 + (y1 - y0) * (1 - Math.cos(t * Math.PI)) / 2;
        }
        return pts[pts.length - 1][1];
      };
      let cap = `M0 -1 L0 ${n1(pts[0][1])}`;
      for (let i = 1; i < pts.length; i++) {
        const [x0, y0] = pts[i - 1], [x1, y1] = pts[i], m = (x1 - x0) / 2;
        cap += ` C${n1(x0 + m)} ${n1(y0)} ${n1(x1 - m)} ${n1(y1)} ${n1(x1)} ${n1(y1)}`;
      }
      cap += ` L${n1(pts[pts.length - 1][0])} -1 Z`;
      // hooks along the edge, a swag of wire between each two, bulbs along every swag
      const hooks = [];
      for (let x = -40 + rnd() * 30; x < W + 200; x += (170 + rnd() * 60) * (k < 1 ? 0.8 : 1)) hooks.push([x, depth(Math.max(0, x)) - 1]);
      let wire = "", bulbs = "", sprigs = "", n = 0;
      const order = ["r", "g", "y", "r", "y", "g"];
      for (let i = 1; i < hooks.length; i++) {
        const [x0, y0] = hooks[i - 1], [x1, y1] = hooks[i];
        const cx = (x0 + x1) / 2, cy = Math.max(y0, y1) + (30 + rnd() * 8) * k; // control point: sag about half that
        wire += `M${n1(x0)} ${n1(y0)} Q${n1(cx)} ${n1(cy)} ${n1(x1)} ${n1(y1)}`;
        const count = Math.max(2, Math.round((x1 - x0) / (36 * k)));
        for (let j = 0; j < count; j++) {
          const t = (j + 0.5) / count, u = 1 - t;
          const bx = u * u * x0 + 2 * u * t * cx + t * t * x1, by = u * u * y0 + 2 * u * t * cy + t * t * y1;
          if (bx < -10 || bx > W + 10) { n++; continue; }
          const slope = Math.atan2(2 * u * (cy - y0) + 2 * t * (y1 - cy), 2 * u * (cx - x0) + 2 * t * (x1 - cx)) * 180 / Math.PI;
          const c = order[n++ % order.length], tilt = slope * 0.6 + (rnd() - 0.5) * 22;
          bulbs += `<g style="--d:${n1(2.2 + rnd() * 2.6)}s;--t:-${n1(rnd() * 5)}s" transform="translate(${n1(bx)} ${n1(by)}) rotate(${n1(tilt)}) scale(${k})">`
            + `<circle class="halo" cx="0" cy="10" r="12" fill="url(#lh-${c})"/>`
            + `<rect class="sock" x="-2" y="-0.6" width="4" height="4.4" rx="1"/>`
            + `<path class="bulb" fill="url(#lb-${c})" d="M0 3.4C3 3.4 4.4 6 4.4 8.7 4.4 11.7 1.7 14.3 0 16.6-1.7 14.3-4.4 11.7-4.4 8.7-4.4 6-3 3.4 0 3.4Z"/>`
            + `<ellipse class="shine" cx="-1.6" cy="7.6" rx=".9" ry="2.1" transform="rotate(14 -1.6 7.6)"/></g>`;
        }
      }
      for (const [x, y] of hooks) if (x > -20 && x < W + 20) sprigs += holly(x, y + 2 * k, 0.95 * k, (rnd() - 0.5) * 16, rnd() > 0.5);
      let defs = "";
      for (const [c, [hi, mid, lo, halo]] of Object.entries(LIGHT)) {
        defs += `<radialGradient id="lb-${c}" cx=".38" cy=".3" r=".8"><stop offset="0" stop-color="${hi}"/><stop offset=".45" stop-color="${mid}"/><stop offset="1" stop-color="${lo}"/></radialGradient>`
          + `<radialGradient id="lh-${c}"><stop offset="0" stop-color="${halo}" stop-opacity=".7"/><stop offset=".4" stop-color="${halo}" stop-opacity=".25"/><stop offset="1" stop-color="${halo}" stop-opacity="0"/></radialGradient>`;
      }
      const H = g.clientHeight || 56;
      const svg = document.createElementNS(SVGNS, "svg");
      svg.setAttribute("width", W);
      svg.setAttribute("height", H);
      svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs>${defs}</defs><path class="wire" d="${wire}"/>${bulbs}<path class="cap" d="${cap}"/>${sprigs}`;
      g.replaceChildren(svg);
    };
    draw();
    addEventListener("resize", draw, { passive: true });
    document.addEventListener("season", () => { drawn = 0; requestAnimationFrame(draw); });
  }

  // ---- glass baubles hanging into the hero of the home page, on long strings from the top bar
  const hero = document.querySelector(".hero2");
  if (hero) {
    const BALL = {
      r: ["#ff8a7c", "#d21f2c", "#4f0510", "#f3c65e"],
      g: ["#7fe3a5", "#1c8048", "#05250f", "#f3c65e"],
      y: ["#fff1b8", "#e3aa3b", "#5e3c06", "#c8202c"],
    };
    // x: from the right edge of the box to the string; len: string length; r: radius
    const SET = [
      { x: 92, len: 244, r: 58, c: "r", pat: "band" },
      { x: 214, len: 140, r: 40, c: "g", pat: "flake" },
      { x: 168, len: 400, r: 30, c: "y", pat: "stripes" },
      { x: 318, len: 318, r: 36, c: "g", pat: "dots", far: true },
      { x: 418, len: 128, r: 27, c: "r", pat: "stripes", far: true },
    ];
    const box = document.createElement("div");
    box.className = "baubles";
    box.setAttribute("aria-hidden", "true");
    const rnd = seeded(1231);
    SET.forEach((b, i) => {
      const [hi, mid, lo, deco] = BALL[b.c], r = b.r, w = r * 2 + 12, cx = w / 2, cy = b.len + r * 0.3 + r + 2, id = `bb${i}`;
      const clip = `clip-path="url(#${id}c)"`;
      let pat = "";
      if (b.pat === "band") {
        const e = r * 0.2, t = r * 0.16;
        pat = `<g ${clip}><path fill="${deco}" d="M${cx - r - 1} ${cy - t} A${r + 1} ${e} 0 0 0 ${cx + r + 1} ${cy - t} L${cx + r + 1} ${cy + t} A${r + 1} ${e} 0 0 1 ${cx - r - 1} ${cy + t}Z" transform="translate(0 ${-e})"/>`
          + [-0.62, -0.31, 0, 0.31, 0.62].map((f) => `<circle cx="${n1(cx + f * r)}" cy="${n1(cy - e + Math.sqrt(1 - f * f) * e * 0.9)}" r="${n1(r * 0.055 * (1 - Math.abs(f) * 0.4))}" fill="${mid}"/>`).join("")
          + `<path fill="none" stroke="${deco}" stroke-width="${n1(r * 0.035)}" opacity=".8" d="M${cx - r} ${cy + r * 0.42} A${r} ${e} 0 0 0 ${cx + r} ${cy + r * 0.42}"/>`
          + `<path fill="none" stroke="${deco}" stroke-width="${n1(r * 0.035)}" opacity=".8" d="M${cx - r} ${cy - r * 0.5} A${r} ${e} 0 0 0 ${cx + r} ${cy - r * 0.5}"/></g>`;
      } else if (b.pat === "stripes") {
        pat = `<g ${clip} fill="none" stroke="${deco}" stroke-width="${n1(r * 0.1)}" opacity=".75">`
          + [0.28, 0.62, 0.92].map((f) => `<ellipse cx="${cx}" cy="${cy}" rx="${n1(r * f)}" ry="${r + 2}"/>`).join("") + `</g>`;
      } else if (b.pat === "dots") {
        let d = "";
        for (let j = 0; j < 22; j++) {
          const a = rnd() * Math.PI * 2, q = Math.sqrt(rnd()) * r * 0.92;
          d += `<circle cx="${n1(cx + Math.cos(a) * q)}" cy="${n1(cy + Math.sin(a) * q)}" r="${n1(r * (0.03 + rnd() * 0.04) * (1 - q / r * 0.5))}"/>`;
        }
        pat = `<g ${clip} fill="#fff" opacity=".85">${d}</g>`;
      } else if (b.pat === "flake") {
        const L = r * 0.52;
        let d = "";
        for (let a = 0; a < 6; a++) {
          const rad = a * Math.PI / 3, ux = Math.cos(rad), uy = Math.sin(rad), vx = -uy, vy = ux;
          d += `M${n1(cx)} ${n1(cy)}L${n1(cx + ux * L)} ${n1(cy + uy * L)}`;
          for (const f of [0.45, 0.72]) {
            const px = cx + ux * L * f, py = cy + uy * L * f, s = L * (0.95 - f) * 0.7;
            d += `M${n1(px + (vx - ux) * s)} ${n1(py + (vy - uy) * s)}L${n1(px)} ${n1(py)}L${n1(px - (vx + ux) * s)} ${n1(py - (vy + uy) * s)}`;
          }
        }
        pat = `<path d="${d}" fill="none" stroke="#fff" stroke-width="${n1(r * 0.05)}" stroke-linecap="round" opacity=".85"/>`;
      }
      const capW = r * 0.5, capH = r * 0.26 + 4, capY = cy - r - capH + r * 0.1;
      const el = document.createElement("div");
      el.className = "bauble" + (b.far ? " far" : "");
      el.style.cssText = `right:${b.x - w / 2}px;--d:${n1(5 + rnd() * 3)}s;--t:-${n1(rnd() * 6)}s`;
      el.innerHTML = `<svg width="${w}" height="${n1(cy + r + 4)}" viewBox="0 0 ${w} ${n1(cy + r + 4)}">`
        + `<defs><radialGradient id="${id}b" cx=".36" cy=".3" r=".85"><stop offset="0" stop-color="${hi}"/><stop offset=".42" stop-color="${mid}"/><stop offset="1" stop-color="${lo}"/></radialGradient>`
        + `<radialGradient id="${id}s" cx=".36" cy=".3" r=".85"><stop offset=".5" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".5"/></radialGradient>`
        + `<linearGradient id="${id}k" x1="0" x2="1"><stop offset="0" stop-color="#8a6416"/><stop offset=".35" stop-color="#fbe3a0"/><stop offset=".6" stop-color="#d4a23e"/><stop offset="1" stop-color="#6e4c0e"/></linearGradient>`
        + `<clipPath id="${id}c"><circle cx="${cx}" cy="${cy}" r="${r}"/></clipPath></defs>`
        + `<line class="str" x1="${cx}" y1="0" x2="${cx}" y2="${n1(capY - 5)}"/>`
        + `<circle cx="${cx}" cy="${n1(capY - 3)}" r="3.2" fill="none" stroke="#c9a04a" stroke-width="1.4"/>`
        + `<g class="ball"><circle cx="${cx}" cy="${cy}" r="${r}" fill="url(#${id}b)"/>${pat}<circle cx="${cx}" cy="${cy}" r="${r}" fill="url(#${id}s)"/>`
        + `<ellipse cx="${n1(cx - r * 0.38)}" cy="${n1(cy - r * 0.42)}" rx="${n1(r * 0.24)}" ry="${n1(r * 0.12)}" fill="#fff" opacity=".5" transform="rotate(-38 ${n1(cx - r * 0.38)} ${n1(cy - r * 0.42)})"/>`
        + `<circle cx="${n1(cx - r * 0.5)}" cy="${n1(cy - r * 0.26)}" r="${n1(r * 0.05)}" fill="#fff" opacity=".7"/>`
        + `<path d="M${n1(cx + r * 0.62)} ${n1(cy + r * 0.55)} A${r * 0.9} ${r * 0.9} 0 0 1 ${n1(cx - r * 0.2)} ${n1(cy + r * 0.86)}" fill="none" stroke="#fff" stroke-width="${n1(r * 0.04)}" stroke-linecap="round" opacity=".22"/></g>`
        + `<rect x="${n1(cx - capW / 2)}" y="${n1(capY)}" width="${n1(capW)}" height="${n1(capH)}" rx="2" fill="url(#${id}k)"/>`
        + `<path d="M${n1(cx - capW / 2)} ${n1(capY + capH)}h${n1(capW)}" stroke="#5d400b" stroke-width="1" opacity=".5"/></svg>`;
      box.append(el);
    });
    hero.append(box);
  }

  // ---- a little forest standing in the snow on top of the footer; the tallest tree is lit
  const footer = document.querySelector(".footer");
  if (footer) {
    const f = document.createElement("div");
    f.className = "firs";
    f.setAttribute("aria-hidden", "true");
    footer.prepend(f);
    const tree = (x, h, cls, rnd, lit) => {
      const base = 130, tiers = h > 70 ? 4 : 3, wMax = h * 0.34;
      let d = "", snow = "", lamps = "";
      for (let i = 0; i < tiers; i++) {
        const top = base - h + i * h * 0.2, bot = Math.min(top + h * (0.36 + i * 0.05), base - 3), wi = wMax * (0.45 + i * 0.55 / (tiers - 1));
        const sag = 3 + i;
        d += `M${n1(x)} ${n1(top)}L${n1(x + wi)} ${n1(bot)}Q${n1(x)} ${n1(bot - sag)} ${n1(x - wi)} ${n1(bot)}Z`;
        snow += `M${n1(x + wi)} ${n1(bot)}Q${n1(x)} ${n1(bot - sag)} ${n1(x - wi)} ${n1(bot)}Q${n1(x)} ${n1(bot - sag - 3.2)} ${n1(x + wi)} ${n1(bot)}Z`;
        if (lit) for (let j = 0; j < 3 + i; j++) {
          const t = (j + 0.5) / (3 + i), lx = x - wi * 0.85 + t * wi * 1.7, ly = bot - sag * 0.9 - 2 - Math.sin(t * Math.PI) * 1.5;
          const c = ["#ff4a42", "#ffcb4d", "#3cf088"][(i + j) % 3];
          lamps += `<circle class="lamp" style="--d:${n1(1.8 + rnd() * 2.4)}s;--t:-${n1(rnd() * 4)}s" cx="${n1(lx)}" cy="${n1(ly)}" r="1.9" fill="${c}"/>`;
        }
      }
      const tip = base - h;
      snow += `M${n1(x)} ${n1(tip - 0.5)}L${n1(x + 4.2)} ${n1(tip + 6.5)}Q${n1(x)} ${n1(tip + 5)} ${n1(x - 4.2)} ${n1(tip + 6.5)}Z`;
      const star = lit ? `<path class="star" d="${Array.from({ length: 10 }, (_, k) => {
        const a = -Math.PI / 2 + k * Math.PI / 5, q = k % 2 ? 2.6 : 6.2;
        return `${k ? "L" : "M"}${n1(x + Math.cos(a) * q)} ${n1(tip - 4 + Math.sin(a) * q)}`;
      }).join("")}Z"/>` : "";
      return `<rect class="trunk" x="${n1(x - 2.5)}" y="${n1(base - 8)}" width="5" height="10"/><path class="${cls}" d="${d}"/><path class="snow-t" d="${snow}"/>${lamps}${star}`;
    };
    let fw = 0;
    const plant = () => {
      const W = f.clientWidth;
      if (!W || W === fw) return;
      fw = W;
      const rnd = seeded(31122026);
      const k = W < 720 ? 0.7 : 1;
      const groups = W < 720
        ? [[0.06, [44, 62, 38]], [0.74, [52, 76, 46]]]
        : [[0.04, [60, 86, 50]], [0.17, [38]], [0.76, [40, 58]], [0.85, [112, 72, 90, 52]]];
      let back = "", front = "";
      for (const [at, hs] of groups) {
        let x = at * W;
        hs.forEach((h, i) => {
          const hh = h * k * (0.92 + rnd() * 0.16), lit = h === 112 || h === 76;
          const s = tree(x, hh, i % 2 ? "t1" : "t2", rnd, lit);
          if (i % 2) back += s; else front += s;
          x += (18 + rnd() * 16) * k + hh * 0.18;
        });
      }
      f.innerHTML = `<svg width="${W}" height="130" viewBox="0 0 ${W} 130">${back}${front}</svg>`;
    };
    plant();
    addEventListener("resize", plant, { passive: true });
  }

  // ---- falling snow: soft flakes in three depths, a slow common wind, never takes a click
  const canvas = document.createElement("canvas");
  canvas.className = "snow";
  canvas.setAttribute("aria-hidden", "true");
  const ctx = canvas.getContext("2d"); // null where the browser gives no 2D canvas: then no snow
  let flakes = [], w = 0, h = 0, dpr = 1, raf = 0, last = 0, clock = 0, sprite = null;
  let wanted = store.get("snow") !== "off";
  let on = wanted && !still.matches;

  // --flake is a light-dark() pair: the canvas's own colour resolves it
  canvas.style.color = "var(--flake)";
  // one soft round flake, drawn once and scaled for every flake
  const paint = () => {
    const c = getComputedStyle(canvas).color || "rgb(255,255,255)";
    const s = document.createElement("canvas");
    s.width = s.height = 64;
    const x = s.getContext("2d");
    if (!x) { sprite = null; return; }
    const gr = x.createRadialGradient(32, 32, 0, 32, 32, 32);
    gr.addColorStop(0, c);
    gr.addColorStop(0.45, c);
    gr.addColorStop(1, c.replace(/rgba?\(([^,]+),([^,]+),([^,)]+)(,[^)]*)?\)/, "rgba($1,$2,$3,0)"));
    x.fillStyle = gr;
    x.fillRect(0, 0, 64, 64);
    sprite = s;
  };
  const make = (top) => {
    const z = Math.random() ** 1.6; // most flakes far away, few close
    return {
      z, x: Math.random() * w, y: top ? -10 - Math.random() * 40 : Math.random() * h,
      r: 1.2 + z * 3.2, v: 14 + z * 46, o: 0.35 + z * 0.6,
      p: Math.random() * Math.PI * 2, f: 0.4 + Math.random() * 0.6, a: 4 + z * 10,
    };
  };
  const size = () => {
    dpr = Math.min(devicePixelRatio || 1, 2);
    w = innerWidth; h = innerHeight;
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const want = Math.min(110, Math.round((w * h) / 16000));
    while (flakes.length < want) flakes.push(make(false));
    flakes.length = want;
    flakes.sort((a, b) => a.z - b.z);
    paint();
  };
  const frame = (t) => {
    const dt = Math.min(0.05, (t - (last || t)) / 1000);
    last = t; clock += dt;
    const wind = 6 + Math.sin(clock * 0.07) * 10 + Math.sin(clock * 0.23) * 4;
    ctx.clearRect(0, 0, w, h);
    for (const f of flakes) {
      f.y += f.v * dt;
      f.x += wind * (0.4 + f.z) * dt;
      f.p += f.f * dt;
      if (f.y - f.r > h) Object.assign(f, make(true));
      if (f.x > w + 20) f.x -= w + 40; else if (f.x < -20) f.x += w + 40;
      const x = f.x + Math.sin(f.p) * f.a, s = f.r * 2;
      if (!sprite) continue;
      ctx.globalAlpha = f.o;
      ctx.drawImage(sprite, x - f.r, f.y - f.r, s, s);
    }
    ctx.globalAlpha = 1;
    raf = requestAnimationFrame(frame);
  };
  const start = () => {
    if (!ctx || raf || !on || !festive || still.matches || document.hidden) return;
    if (!canvas.isConnected) document.body.append(canvas);
    size(); last = 0; raf = requestAnimationFrame(frame);
  };
  const stop = () => { cancelAnimationFrame(raf); raf = 0; };
  addEventListener("resize", () => { if (raf) size(); }, { passive: true });
  document.addEventListener("visibilitychange", () => (document.hidden ? stop() : start()));
  // the theme can change at any time: repaint the flake in the new colour
  new MutationObserver(() => { if (raf) requestAnimationFrame(paint); })
    .observe(root, { attributes: true, attributeFilter: ["data-theme"] });

  // the "Snow" switch in the appearance menu
  const sw = document.querySelector("[data-snow-toggle]");
  const off = () => { stop(); if (ctx) ctx.clearRect(0, 0, w, h); canvas.remove(); };
  const sync = () => {
    on = wanted && !still.matches;
    if (sw) { sw.checked = on; sw.disabled = !ctx || !festive || still.matches; }
    if (on && festive) start(); else off();
  };
  if (sw) {
    sw.addEventListener("change", () => {
      wanted = sw.checked;
      store.set("snow", wanted ? "on" : "off");
      sync();
    });
  }
  // "reduce motion" can be switched on or off while the page is open
  still.addEventListener("change", sync);
  document.addEventListener("season", (e) => { festive = e.detail; sync(); });
  sync();

  // ---- the greeting: once per visitor, and never once the season is over
  const KEY = "greet-ny-2027-b"; // a new key shows the greeting once more to everyone who closed it
  const end = Date.parse(root.dataset.seasonEnd || "");
  const over = () => !end || Date.now() >= end;
  if (!festive || store.get(KEY) || over()) return;
  const d = document.createElement("dialog");
  d.className = "greet";
  d.setAttribute("aria-labelledby", "greet-title");
  d.innerHTML = `<div class="greet-band" aria-hidden="true"><svg width="120" height="80" viewBox="-60 -40 120 80">${holly(0, 8, 2.6, -8, true)}</svg></div>
  <div class="greet-body">
    <p class="greet-kicker">Season's greetings</p>
    <h2 id="greet-title">Happy holidays and a happy New Year!</h2>
    <p>Thanks for driving with us this year. Your bug reports, test runs and mods are a big part of how openOMSI got this far.</p>
    <p>Have a calm holiday, and see you on the road in 2027!</p>
    <p class="greet-sign">The openOMSI team</p>
    <div class="greet-actions"><button class="btn primary" type="button" data-close>Thanks, you too!</button><a class="btn" href="${base}download/">Get the latest version</a></div>
  </div>`;
  // it fades out the way it faded in; Escape, the button, a click outside and the end of the season
  let shutTimer = 0;
  const gone = () => { clearTimeout(shutTimer); d.removeEventListener("animationend", onEnd); d.classList.remove("closing"); if (d.open) d.close(); };
  const onEnd = (e) => { if (e.target === d && !e.pseudoElement) gone(); };
  const shut = () => {
    if (!d.open || d.classList.contains("closing")) return;
    if (still.matches) { d.close(); return; }
    d.classList.add("closing");
    d.addEventListener("animationend", onEnd);
    shutTimer = setTimeout(gone, 300); // in case animationend never comes (hidden tab)
  };
  const close = () => { store.set(KEY, "1"); shut(); };
  d.querySelector("[data-close]").addEventListener("click", close);
  d.addEventListener("cancel", (e) => { e.preventDefault(); close(); });
  d.addEventListener("click", (e) => { if (e.target === d) close(); });
  document.body.append(d);
  setTimeout(() => { if (festive && !over() && !d.open) d.showModal(); }, 600);
  // the season ends (or is switched off) while the greeting is open: it goes away without a trace
  document.addEventListener("season", (e) => { if (!e.detail && d.open) shut(); });
})();
