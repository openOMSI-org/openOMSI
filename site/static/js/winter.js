// Winter layer: snow and icicles on the edge of the top bar, falling snow and a holiday greeting shown once per
// visitor. Both can be switched off in the appearance menu of the top bar: "Christmas theme" takes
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

  // ---- snow on the edge of the top bar, with icicles hanging from it. Drawn as SVG from a fixed
  // seed, so the same width always gives the same picture; redrawn when the width changes.
  const topbar = document.querySelector(".topbar");
  const SVGNS = "http://www.w3.org/2000/svg";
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
      let seed = 20261224;
      const rnd = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 4294967296; };
      const k = W < 720 ? 0.7 : 1;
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
      let cap = `M0 -1 L0 ${pts[0][1].toFixed(1)}`;
      for (let i = 1; i < pts.length; i++) {
        const [x0, y0] = pts[i - 1], [x1, y1] = pts[i], m = (x1 - x0) / 2;
        cap += ` C${(x0 + m).toFixed(1)} ${y0.toFixed(1)} ${(x1 - m).toFixed(1)} ${y1.toFixed(1)} ${x1.toFixed(1)} ${y1.toFixed(1)}`;
      }
      cap += ` L${pts[pts.length - 1][0].toFixed(1)} -1 Z`;
      // icicles: in small uneven groups, mostly short, now and then a long one
      let ice = "";
      for (let x = 10 + rnd() * 30; x < W - 6; ) {
        const n = 1 + Math.floor(rnd() * 4);
        for (let j = 0; j < n && x < W - 6; j++) {
          const len = (4 + rnd() ** 2.2 * 20) * k, w = (2.6 + rnd() * 3.2) * k, top = depth(x) - 0.8, h = w / 2;
          const bend = (rnd() - 0.5) * 1.2;
          ice += `M${(x - h).toFixed(1)} ${top.toFixed(1)}`
            + `C${(x - h * 0.9).toFixed(1)} ${(top + len * 0.45).toFixed(1)} ${(x + bend - 0.5).toFixed(1)} ${(top + len * 0.8).toFixed(1)} ${(x + bend).toFixed(1)} ${(top + len).toFixed(1)}`
            + `C${(x + bend + 0.5).toFixed(1)} ${(top + len * 0.8).toFixed(1)} ${(x + h * 0.9).toFixed(1)} ${(top + len * 0.45).toFixed(1)} ${(x + h).toFixed(1)} ${top.toFixed(1)}Z`;
          x += w + 1.5 + rnd() * 7;
        }
        x += 40 + rnd() * 170;
      }
      const H = 32;
      const svg = document.createElementNS(SVGNS, "svg");
      svg.setAttribute("width", W);
      svg.setAttribute("height", H);
      svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
      svg.innerHTML = `<defs><linearGradient id="ice-grad" x1="0" y1="0" x2="0" y2="1"><stop class="i1" offset="0"/><stop class="i2" offset="1"/></linearGradient></defs>`
        + `<path class="ice" d="${ice}"/><path class="cap" d="${cap}"/>`;
      g.replaceChildren(svg);
    };
    draw();
    addEventListener("resize", draw, { passive: true });
    document.addEventListener("season", () => { drawn = 0; requestAnimationFrame(draw); });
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
  d.innerHTML = `  <div class="greet-body">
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
