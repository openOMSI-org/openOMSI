// Everything the static pages gain from a script: theme buttons, the docs menu on small screens,
// search (/ or Ctrl+K), copy buttons, filters for long tables, the "on this page" marker.
(() => {
  const root = document.documentElement;
  const base = document.body.dataset.base || "/";
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];
  const esc = (t) => String(t).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  // ---- a change of look spreads over the page as a circle from the switch that made it (the
  // way Telegram does it). Browsers without view transitions, or a visitor who asked for less
  // motion, get the new look at once.
  let shift = null; // the change of look that runs now: only it may end the .theming state
  // while the circle spreads, the browser sends every click to <html> (the page is a picture then):
  // such a click is not a click outside a menu, and must not close it
  const inShift = (e) => e.target === root && root.classList.contains("theming");
  const reveal = (from, change) => {
    if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches || document.hidden) { change(); return; }
    const r = (from.closest("label") || from).getBoundingClientRect();
    const x = r.left + r.width / 2, y = r.top + r.height / 2;
    const far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
    root.classList.add("theming");
    const t = document.startViewTransition(change);
    shift = t;
    t.ready.then(() => root.animate(
      { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${far}px at ${x}px ${y}px)`] },
      { duration: 520, easing: "cubic-bezier(.2, .85, .25, 1)", pseudoElement: "::view-transition-new(root)" },
    ), () => {});
    const tidy = () => { if (shift === t) root.classList.remove("theming"); };
    t.finished.then(tidy, tidy);
  };

  // ---- on a phone (and a touch screen up to a small tablet, as in site.css) the menus are sheets
  // that slide up from the bottom. Dragged down far or fast enough, a sheet closes; let go early and
  // it slides back. A drag never counts as a tap on what it started on.
  const phone = matchMedia("(max-width: 640px), (pointer: coarse) and (max-width: 960px)");
  const swipe = (sheet, close) => {
    let id = null, y0 = 0, t0 = 0, dy = 0, dragged = false;
    sheet.addEventListener("pointerdown", (e) => {
      dragged = false;
      if (!phone.matches || !e.isPrimary || e.button || (sheet.scrollTop > 0 && !e.target.closest(".sheet-grip"))) return;
      id = e.pointerId; y0 = e.clientY; t0 = e.timeStamp; dy = 0;
    });
    sheet.addEventListener("pointermove", (e) => {
      if (e.pointerId !== id) return;
      dy = Math.max(0, e.clientY - y0);
      if (!dragged && dy > 6) {
        dragged = true;
        try { sheet.setPointerCapture(id); } catch {}
        sheet.style.transition = "none";
      }
      if (dragged) sheet.style.transform = `translateY(${dy}px)`;
    });
    const end = (e) => {
      if (e.pointerId !== id) return;
      id = null;
      if (!dragged) return;
      // back to the stylesheet: from where the finger left it, the sheet slides home or away
      sheet.style.transition = "";
      sheet.style.transform = "";
      const fast = dy / Math.max(1, e.timeStamp - t0) > 0.6;
      if (e.type === "pointerup" && (dy > Math.min(120, sheet.offsetHeight / 3) || (fast && dy > 24))) close();
    };
    sheet.addEventListener("pointerup", end);
    sheet.addEventListener("pointercancel", end);
    sheet.addEventListener("click", (e) => { if (dragged) { dragged = false; e.preventDefault(); e.stopPropagation(); } }, true);
    // a sheet taller than the screen (a phone held sideways) scrolls under a finger; then only its
    // grip drags it
    const fit = () => { sheet.style.touchAction = sheet.scrollHeight > sheet.clientHeight ? "pan-y" : ""; };
    new MutationObserver(fit).observe(sheet, { attributes: true, attributeFilter: ["class"] });
    addEventListener("resize", fit);
  };

  // ---- night mode: on by default whatever the system says; the switch in the settings turns it off
  const night = $("[data-night-toggle]");
  if (night) {
    night.checked = root.dataset.theme !== "light";
    night.addEventListener("change", () => reveal(night, () => {
      root.dataset.theme = night.checked ? "dark" : "light";
      try { if (night.checked) localStorage.removeItem("theme"); else localStorage.setItem("theme", "light"); } catch {}
      document.dispatchEvent(new CustomEvent("theme"));
    }));
  }

  // ---- the Download button (and on a phone the Download tab) opens its menu; a click anywhere else,
  // a link in it or Escape closes it
  const dlBtns = $$("[data-dl-open]"), dlPop = $("#dl-pop");
  if (dlBtns.length && dlPop) {
    let opener = dlBtns[0];
    const isOpen = () => dlPop.classList.contains("open");
    const setOpen = (open) => {
      dlPop.classList.toggle("open", open);
      dlBtns.forEach((b) => b.setAttribute("aria-expanded", String(open)));
    };
    dlBtns.forEach((b) => b.addEventListener("click", (e) => {
      if (e.ctrlKey || e.metaKey || e.shiftKey || e.altKey || e.button) return; // a new tab or window: the download page, as before
      e.preventDefault();
      opener = b;
      setOpen(!isOpen());
    }));
    // in the capture phase, so a button that stops its click (the appearance menu) still closes this one
    document.addEventListener("click", (e) => { if (isOpen() && !inShift(e) && !dlBtns.some((b) => b.contains(e.target)) && !dlPop.contains(e.target)) setOpen(false); }, true);
    dlPop.addEventListener("click", (e) => { if (e.target.closest("a")) setOpen(false); });
    addEventListener("keydown", (e) => { if (e.key === "Escape" && isOpen()) { setOpen(false); opener.focus(); } });
    swipe(dlPop, () => setOpen(false));
  }

  // ---- the appearance menu in the top bar: theme, and the seasonal look with its snow
  const apBtn = $("[data-appearance-open]"), apPop = $("#appearance");
  if (apBtn && apPop) {
    const isOpen = () => apPop.classList.contains("open");
    const setOpen = (open) => {
      apPop.classList.toggle("open", open);
      apBtn.setAttribute("aria-expanded", String(open));
    };
    apBtn.addEventListener("click", (e) => { e.stopPropagation(); setOpen(!isOpen()); });
    document.addEventListener("click", (e) => { if (isOpen() && !inShift(e) && !apPop.contains(e.target)) setOpen(false); });
    addEventListener("keydown", (e) => { if (e.key === "Escape" && isOpen()) { setOpen(false); apBtn.focus(); } });
    swipe(apPop, () => setOpen(false));
    const season = $("[data-season-toggle]", apPop);
    const end = Date.parse(root.dataset.seasonEnd || "");
    if (season && end && Date.now() >= end) {
      // the season is over: its switches leave the menu
      $$(".ap-sep, .ap-season", apPop).forEach((el) => { el.hidden = true; });
    } else if (season) {
      // "available for another N days and N hours", fresh every time the tip is shown
      const left = $("[data-season-left]", apPop);
      const until = new Date(end).toLocaleDateString("en-US", { month: "long", day: "numeric", timeZone: "UTC" });
      const count = () => {
        const ms = end - Date.now();
        if (!left || !(ms > 0)) return;
        const tm = Math.ceil(ms / 6e4), d = Math.floor(tm / 1440), h = Math.floor((tm % 1440) / 60), m = tm % 60;
        const p = (n, w) => `${n} ${w}${n === 1 ? "" : "s"}`;
        const rest = d ? (h ? `${p(d, "day")} and ${p(h, "hour")}` : p(d, "day")) : h ? (m ? `${p(h, "hour")} and ${p(m, "minute")}` : p(h, "hour")) : p(m, "minute");
        left.textContent = `Here until ${until}. Available for another ${rest}.`;
      };
      count();
      $$(".ap-help", apPop).forEach((el) => { el.addEventListener("pointerenter", count); el.addEventListener("focusin", count); });
      const name = season.dataset.seasonName;
      season.checked = root.dataset.season === name;
      season.addEventListener("change", () => reveal(season, () => {
        if (season.checked) root.dataset.season = name; else delete root.dataset.season;
        try { localStorage.setItem("season-v2", season.checked ? "on" : "off"); } catch {}
        document.dispatchEvent(new CustomEvent("season", { detail: season.checked }));
      }));

      // "Snow" only means something with the Christmas theme: its row folds away when the theme goes
      // and unfolds when it comes back. A change halfway through goes on from where the row is.
      const snowRow = $("[data-snow-toggle]", apPop)?.closest(".ap-switch");
      if (snowRow) {
        snowRow.hidden = !season.checked;
        const less = matchMedia("(prefers-reduced-motion: reduce)");
        const box = (cs) => ({ height: cs.height, paddingTop: cs.paddingTop, paddingBottom: cs.paddingBottom, opacity: cs.opacity });
        const flat = { height: "0px", paddingTop: "0px", paddingBottom: "0px", opacity: "0" };
        let fold = null;
        const done = () => { fold = null; snowRow.style.overflow = ""; };
        document.addEventListener("season", (e) => {
          const show = !!e.detail && !season.closest(".ap-season").hidden;
          const from = snowRow.hidden ? flat : box(getComputedStyle(snowRow));
          fold?.cancel();
          done();
          snowRow.hidden = false;
          const to = show ? box(getComputedStyle(snowRow)) : flat;
          if (!isOpen() || less.matches || document.hidden || from.height === to.height) { snowRow.hidden = !show; return; }
          snowRow.style.overflow = "hidden";
          const mine = fold = snowRow.animate([from, to], show
            ? { duration: 320, easing: "cubic-bezier(.2, .85, .25, 1)" }
            : { duration: 220, easing: "cubic-bezier(.4, 0, .9, .6)", fill: "forwards" });
          // the end also comes on a timer, for a tab that went to the background halfway
          const end = () => {
            if (fold !== mine) return;
            if (!show) { snowRow.hidden = true; mine.cancel(); }
            done();
          };
          mine.finished.then(end, () => {});
          setTimeout(end, (show ? 320 : 220) + 60);
        });
      }
    }
  }

  // ---- the browser bar takes the page's colour, with or without the seasonal look
  const barColour = () => $$('meta[name="theme-color"][data-base]').forEach((m) => {
    const light = root.dataset.theme === "light";
    m.content = "season" in root.dataset
      ? (light ? m.dataset.seasonColorLight : m.dataset.seasonColor)
      : (light ? m.dataset.baseLight : m.dataset.base);
  });
  barColour();
  document.addEventListener("season", barColour);
  document.addEventListener("theme", barColour);

  // ---- the seasonal look ends at SEASON_END (UTC) on the dot, also on a page that is already open.
  // Timers can be late (sleep, a tab in the background), so the time is checked again whenever the
  // page comes back, and the last wait is never longer than a minute.
  const seasonEnd = Date.parse(root.dataset.seasonEnd || "");
  if (seasonEnd && Date.now() < seasonEnd) {
    let timer = 0, over = false;
    const expire = () => {
      if (over) return;
      over = true;
      clearTimeout(timer);
      const was = "season" in root.dataset;
      delete root.dataset.season;
      $$(".ap-sep, .ap-season").forEach((el) => { el.hidden = true; });
      if (was) document.dispatchEvent(new CustomEvent("season", { detail: false }));
    };
    const check = () => {
      clearTimeout(timer);
      const ms = seasonEnd - Date.now();
      if (ms <= 0) expire(); else timer = setTimeout(check, Math.min(ms, 6e4));
    };
    check();
    document.addEventListener("visibilitychange", () => { if (!document.hidden) check(); });
    addEventListener("focus", check);
    addEventListener("pageshow", check);
  }

  // ---- More in the tab bar: the sections without a tab of their own, as a sheet. It only exists
  // with the tab bar, so it closes when the window grows past a phone.
  const moreBtn = $("[data-more-open]"), more = $("#more-sheet");
  if (moreBtn && more) {
    const isOpen = () => more.classList.contains("open");
    const setOpen = (open) => {
      more.classList.toggle("open", open);
      moreBtn.setAttribute("aria-expanded", String(open));
    };
    moreBtn.addEventListener("click", () => setOpen(!isOpen()));
    document.addEventListener("click", (e) => { if (isOpen() && !inShift(e) && !moreBtn.contains(e.target) && !more.contains(e.target)) setOpen(false); }, true);
    more.addEventListener("click", (e) => { if (e.target.closest("a")) setOpen(false); });
    addEventListener("keydown", (e) => { if (e.key === "Escape" && isOpen()) { setOpen(false); moreBtn.focus(); } });
    phone.addEventListener("change", () => { if (!phone.matches) setOpen(false); });
    swipe(more, () => setOpen(false));
  }

  // ---- docs menu on a narrow screen
  const toggle = $("[data-nav-toggle]");
  if (toggle) {
    const setNav = (open) => {
      document.body.classList.toggle("nav-open", open);
      toggle.setAttribute("aria-expanded", String(open));
      if (open) $("#docs-nav [aria-current=page]")?.scrollIntoView({ block: "center" });
    };
    toggle.addEventListener("click", () => setNav(!document.body.classList.contains("nav-open")));
    $$("[data-nav-close]").forEach((b) => b.addEventListener("click", () => setNav(false)));
    addEventListener("keydown", (e) => { if (e.key === "Escape") setNav(false); });
  }

  // ---- docs menu: filter the pages by title
  const navFilter = $("[data-nav-filter]");
  if (navFilter) {
    const groups = $$("#docs-nav .nav-group");
    const wasOpen = groups.map((g) => g.open);
    const none = $("#docs-nav .nav-none");
    navFilter.addEventListener("input", () => {
      const q = navFilter.value.trim().toLowerCase();
      let any = false;
      groups.forEach((g, i) => {
        let hits = 0;
        for (const li of $$(":scope > ul > li", g)) {
          const hit = !q || li.textContent.toLowerCase().includes(q) || $("summary", g).textContent.toLowerCase().includes(q);
          li.hidden = !hit;
          if (hit) hits++;
        }
        g.hidden = q && !hits;
        g.getAnimations().forEach((a) => a.cancel()); // (a group rolling up or down stops where the filter puts it)
        g.open = q ? hits > 0 : wasOpen[i];
        if (hits) any = true;
      });
      if (none) none.hidden = any;
    });
    navFilter.addEventListener("keydown", (e) => {
      if (e.key === "Enter") { const a = $("#docs-nav .nav-group:not([hidden]) li:not([hidden]) a"); if (a) location.href = a.href; }
      if (e.key === "Escape" && navFilter.value) { e.stopPropagation(); navFilter.value = ""; navFilter.dispatchEvent(new Event("input")); }
    });
  }

  // ---- every <details> unrolls from its summary and rolls back up into it, with the curves of the
  // menus. The height is animated, so what follows moves along; while it rolls up the element is
  // still open and carries .shut, which turns its arrow back at once.
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const done = (d) => { d.classList.remove("shut"); d.style.overflow = ""; };
  document.addEventListener("click", (e) => {
    const sum = e.target.closest("summary");
    const d = sum?.parentElement;
    if (!d || d.tagName !== "DETAILS" || sum !== d.querySelector(":scope > summary")) return;
    if (e.defaultPrevented || e.target.closest("a") || still.matches) return;
    e.preventDefault();
    const shutting = d.classList.contains("shut");
    const from = d.offsetHeight;
    d.getAnimations().forEach((a) => a.cancel());
    d.style.overflow = "hidden";
    const closing = d.open && !shutting;
    let to;
    if (closing) {
      const cs = getComputedStyle(d);
      to = sum.offsetHeight + parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom) + parseFloat(cs.borderTopWidth) + parseFloat(cs.borderBottomWidth);
      d.classList.add("shut");
    } else {
      d.classList.remove("shut");
      d.open = true;
      to = d.offsetHeight;
    }
    const anim = d.animate([{ height: `${from}px` }, { height: `${to}px` }], closing
      ? { duration: 200, easing: "cubic-bezier(.4, 0, .9, .6)" }
      : { duration: 320, easing: "cubic-bezier(.2, .85, .25, 1)" });
    // only the latest run of an element tidies up: a click in the middle cancels the one before
    d.rolling = anim;
    anim.finished.then(
      () => { if (d.rolling !== anim) return; if (closing) d.open = false; done(d); },
      () => { if (d.rolling === anim) done(d); },
    );
  });

  // ---- copy buttons on code
  $$("figure.code").forEach((fig) => {
    const code = $("pre", fig);
    const b = document.createElement("button");
    b.type = "button"; b.className = "copy"; b.textContent = "Copy"; b.setAttribute("aria-label", "Copy the code");
    b.addEventListener("click", async () => {
      try { await navigator.clipboard.writeText(code.innerText.replace(/\n$/, "")); b.textContent = "Copied"; b.classList.add("done"); }
      catch {
        b.textContent = "Press Ctrl+C";
        const r = document.createRange(); r.selectNodeContents(code);
        const s = getSelection(); s.removeAllRanges(); s.addRange(r);
      }
      setTimeout(() => { b.textContent = "Copy"; b.classList.remove("done"); }, 1600);
    });
    fig.appendChild(b);
  });

  // ---- filter for long tables
  $$(".table-wrap[data-filter]").forEach((wrap) => {
    const rows = $$("tbody tr", wrap);
    const bar = document.createElement("div");
    bar.className = "table-filter";
    bar.innerHTML = `<input type="search" placeholder="Filter these ${rows.length} rows" aria-label="Filter the table"><span aria-live="polite"></span>`;
    wrap.before(bar);
    const input = $("input", bar), count = $("span", bar);
    input.addEventListener("input", () => {
      const q = input.value.trim().toLowerCase();
      let n = 0;
      for (const r of rows) { const hit = !q || r.textContent.toLowerCase().includes(q); r.classList.toggle("filtered", !hit); if (hit) n++; }
      count.textContent = q ? `${n} of ${rows.length}` : "";
    });
  });

  // ---- "on this page": mark the section in view
  const toc = $$(".docs-toc a");
  if (toc.length && "IntersectionObserver" in window) {
    const byId = new Map(toc.map((a) => [decodeURIComponent(a.hash.slice(1)), a]));
    const heads = [...byId.keys()].map((id) => document.getElementById(id)).filter(Boolean);
    let current = null;
    const mark = (a) => {
      if (!a || a === current) return;
      if (current) current.classList.remove("on");
      current = a; a.classList.add("on");
      a.scrollIntoView({ block: "nearest" });
    };
    const io = new IntersectionObserver((entries) => {
      const seen = entries.filter((e) => e.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
      if (seen) mark(byId.get(seen.target.id));
    }, { rootMargin: "-72px 0px -70% 0px" });
    heads.forEach((h) => io.observe(h));
  }

  // ---- search
  const dlg = $("#search");
  if (!dlg || typeof dlg.showModal !== "function") return;
  const input = $("#search-input"), box = $("#search-results");
  let index = null, loading = null, sel = 0, shown = [];
  $$("[data-search-open]").forEach((b) => b.addEventListener("click", open));
  // closing plays the roll-up first; Escape, the close button and a click outside all come here
  let closeTimer = 0;
  const finish = () => { clearTimeout(closeTimer); dlg.removeEventListener("animationend", onEnd); dlg.classList.remove("closing"); if (dlg.open) dlg.close(); };
  const onEnd = (e) => { if (e.target === dlg && !e.pseudoElement) finish(); };
  const shut = () => {
    if (!dlg.open || dlg.classList.contains("closing")) return;
    if (still.matches) { dlg.close(); return; }
    dlg.classList.add("closing");
    dlg.addEventListener("animationend", onEnd);
    closeTimer = setTimeout(finish, 400); // in case animationend never comes (hidden tab)
  };
  dlg.addEventListener("cancel", (e) => { e.preventDefault(); shut(); });
  $(".search-close", dlg).addEventListener("click", (e) => { e.preventDefault(); shut(); });
  dlg.addEventListener("click", (e) => { if (e.target === dlg) shut(); });
  document.addEventListener("keydown", (e) => {
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName) || e.target.isContentEditable;
    if ((e.key === "/" && !typing && !e.metaKey && !e.ctrlKey) || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k")) { e.preventDefault(); open(); }
  });
  const SUGGEST = `<div class="sr-group">Popular pages</div>${[
    ["Getting started", "docs/getting-started/", "Install openOMSI and drive your first bus"],
    ["Driving", "docs/driving/", "Keys, cameras, doors, tickets"],
    ["Mods", "docs/mods/", "Install mods and archives"],
    ["Playing together", "docs/multiplayer/", "Host or join a session"],
    ["Troubleshooting", "docs/troubleshooting/", "Slow frames, crashes, logs"],
  ].map(([t, h, d]) => `<a class="sr" href="${base}${h}"><b>${t}</b><p>${d}</p></a>`).join("")}`;
  function load() {
    if (!loading) {
      loading = fetch(`${base}assets/search-index.json`).then((r) => r.json()).then((rows) => {
        index = rows.map(([url, doc, page, head, text]) => ({ url, doc, page, head, text, lt: text.toLowerCase(), lh: `${head} ${page} ${doc}`.toLowerCase(), lhead: head.toLowerCase() }));
      });
    }
    return loading;
  }
  function open() {
    if (dlg.classList.contains("closing")) finish();
    if (dlg.open) { input.focus(); return; }
    dlg.showModal(); input.select(); draw([]); load().then(run);
  }
  function run() {
    const terms = input.value.toLowerCase().split(/\s+/).filter(Boolean);
    if (!index || !terms.length) { shown = []; draw(shown, terms); return; }
    const out = [];
    for (const r of index) {
      let score = 0, ok = true;
      for (const t of terms) {
        let s = 0;
        const h = r.lh.indexOf(t);
        if (h >= 0) s += (h === 0 || /[^a-z0-9]/.test(r.lh[h - 1])) ? 14 : 8;
        if (r.lhead.includes(t)) s += 6;
        if (r.lt.includes(t)) s += 2;
        if (!s) { ok = false; break; }
        score += s;
      }
      if (ok) out.push([score, r]);
    }
    out.sort((a, b) => b[0] - a[0]);
    // not more than three hits from one page
    const per = new Map(); shown = [];
    for (const [, r] of out) {
      const k = r.url.split("#")[0], n = per.get(k) || 0;
      if (n < 3) { shown.push(r); per.set(k, n + 1); }
      if (shown.length >= 30) break;
    }
    sel = 0; draw(shown, terms);
  }
  const hl = (text, terms) => {
    let s = esc(text);
    for (const t of terms) s = s.replace(new RegExp(esc(t).replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi"), (m) => `<mark>${m}</mark>`);
    return s;
  };
  function snippet(r, terms) {
    const i = terms.map((t) => r.lt.indexOf(t)).filter((n) => n >= 0).sort((a, b) => a - b)[0];
    if (i === undefined) return r.text.slice(0, 130);
    const from = Math.max(0, i - 50);
    return (from ? "…" : "") + r.text.slice(from, from + 150) + "…";
  }
  function draw(list, terms = []) {
    if (!input.value.trim()) { box.innerHTML = SUGGEST; shown = []; return; }
    if (!list.length) { box.innerHTML = `<div class="sr-empty">${index ? "No results." : "Loading the index…"}</div>`; return; }
    box.innerHTML = list.map((r, i) => `<a class="sr" role="option" href="${base}${r.url.replace(/^\//, "")}" aria-selected="${i === sel}"><b>${hl(r.head || r.page || r.doc, terms)}</b><small>${esc([r.doc, r.page && r.head ? r.page : ""].filter(Boolean).join(" › "))}</small><p>${hl(snippet(r, terms), terms)}</p></a>`).join("");
  }
  function move(d) {
    if (!shown.length) return;
    sel = (sel + d + shown.length) % shown.length;
    $$(".sr", box).forEach((a, i) => { a.setAttribute("aria-selected", String(i === sel)); if (i === sel) a.scrollIntoView({ block: "nearest" }); });
  }
  input.addEventListener("input", run);
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); move(1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); move(-1); }
    else if (e.key === "Enter" && shown[sel]) { e.preventDefault(); location.href = `${base}${shown[sel].url.replace(/^\//, "")}`; }
  });
})();
