// The live parts of the home, download, release and issue pages.
//
// These pages are written complete when the site is built (src/releases.mjs): the latest version,
// the download buttons, the release notes and the issue list are in the HTML, and the visitor's
// system is picked by the style sheet (theme.js sets html[data-os]). Nothing here blanks or waits:
// it only asks GitHub in the background whether something is newer than the build, and redraws the
// part that changed when it is. GitHub limits visitors to 60 requests an hour and sometimes answers
// with an error page; then the page simply stays as it was built.
(() => {
  const REPO = "openOMSI-org/openOMSI";
  const PRESENCE = "https://presence.openomsi.org";
  const base = document.body.dataset.base || "/";
  const { PLATFORMS, SERVERS, OS_ICONS = {} } = window.OMSI;
  const DL_ICON = `<svg class="dl-ico" viewBox="0 0 512 512" width="16" height="16" aria-hidden="true" fill="currentColor"><path d="M210.731,386.603c24.986,25.002,65.508,25.015,90.51,0.029c0.01-0.01,0.019-0.019,0.029-0.029l68.501-68.501 c7.902-8.739,7.223-22.230-1.516-30.132c-8.137-7.357-20.527-7.344-28.649,0.03l-62.421,62.443l0.149-329.109 C277.333,9.551,267.782,0,256,0l0,0c-11.782,0-21.333,9.551-21.333,21.333l-0.192,328.704L172.395,288 c-8.336-8.330-21.846-8.325-30.176,0.011c-8.330,8.336-8.325,21.846,0.011,30.176L210.731,386.603z"/><path d="M490.667,341.333L490.667,341.333c-11.782,0-21.333,9.551-21.333,21.333V448c0,11.782-9.551,21.333-21.333,21.333H64 c-11.782,0-21.333-9.551-21.333-21.333v-85.333c0-11.782-9.551-21.333-21.333-21.333l0,0C9.551,341.333,0,350.885,0,362.667V448 c0,35.346,28.654,64,64,64h384c35.346,0,64-28.654,64-64v-85.333C512,350.885,502.449,341.333,490.667,341.333z"/></svg>`;
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];
  const esc = (t) => String(t ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const mb = (n) => (n < 1048576 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1048576).toFixed(0)} MB`);
  const date = (s) => new Date(s).toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });
  const units = [[31536000, "year"], [2592000, "month"], [86400, "day"], [3600, "hour"], [60, "minute"]];
  const ago = (d) => {
    const s = (Date.now() - new Date(d)) / 1000;
    for (const [n, u] of units) if (s >= n) { const k = Math.floor(s / n); return `${k} ${u}${k > 1 ? "s" : ""} ago`; }
    return "just now";
  };
  const newer = (a, b) => {
    const x = a.replace(/^v/, "").split(".").map(Number), y = b.replace(/^v/, "").split(".").map(Number);
    for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
    return false;
  };

  // ---- motion, with the curves of the menus (site.css); none for a visitor who asked for less
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const OPEN = "cubic-bezier(.2, .85, .25, 1)", SHUT = "cubic-bezier(.4, 0, .9, .6)";
  const stop = (el) => el.getAnimations().forEach((a) => a.cancel());
  // what appears on the page rises into place, one after another
  const rise = (els) => {
    if (still.matches) return;
    els.forEach((el, i) => el.animate([{ opacity: 0, transform: "translateY(10px)" }, { opacity: 1, transform: "none" }],
      { duration: 320, delay: Math.min(i, 8) * 35, easing: OPEN, fill: "backwards" }));
  };

  // ---- our own copy of GitHub's data (only for what the page does not hold)
  const own = async (path) => {
    const r = await fetch(`${base}assets/data/${path}`);
    if (!r.ok) throw new Error(String(r.status));
    return r.json();
  };
  const built = () => document.querySelector("main")?.dataset.latest || "";

  // ---- GitHub itself, for what is newer than the build (one small request, answered or not)
  async function live(path, html = true) {
    const key = `gh:${html ? "h:" : ""}${path}`;
    try { const c = JSON.parse(sessionStorage.getItem(key) || "null"); if (c && Date.now() - c.t < 300000) return c.v; } catch {}
    const r = await fetch(`https://api.github.com/repos/${REPO}/${path}`, { headers: { Accept: html ? "application/vnd.github.html+json" : "application/vnd.github+json" } });
    if (!r.ok) throw Object.assign(new Error(`GitHub answered ${r.status}.`), { status: r.status });
    const v = await r.json();
    try { sessionStorage.setItem(key, JSON.stringify({ t: Date.now(), v })); } catch {}
    return v;
  }
  // the latest stable release when GitHub knows a newer one than the page was built with, else null
  async function fresher() {
    try {
      const rel = await live("releases/latest");
      if (!rel.tag_name || !built() || !newer(rel.tag_name, built())) return null;
      return { ...rel, assets: (rel.assets || []).map((a) => ({ name: a.name, size: a.size, browser_download_url: a.browser_download_url })) };
    } catch { return null; }
  }
  const asset = (rel, p) => {
    const v = rel.tag_name.replace(/^v/, "");
    const find = (n) => (rel.assets || []).find((a) => a.name === n);
    const zip = find(`openOMSI-${v}-${p.key}.${p.ext || "zip"}`);
    const setup = p.setup && find(`openOMSI-${v}-${p.key}${p.setup}`);
    return { main: setup || zip, zip: setup && zip ? zip : null };
  };

  // ---- home
  async function home() {
    playing();
    const rel = await fresher();
    if (!rel) return;
    const v = rel.tag_name.replace(/^v/, "");
    $("#home-version").textContent = `Latest release ${v}`;
    $("#get-version").textContent = `Version ${v}, ${date(rel.published_at)}`;
    const buttons = [`<a class="btn primary wide hero-dl" data-for="any" href="${base}download/">Download ${esc(v)}</a>`];
    const others = [];
    for (const p of PLATFORMS) {
      const a = asset(rel, p).main;
      if (!a) continue;
      buttons.push(`<a class="btn primary wide hero-dl" data-for="${esc(p.os)}" href="${esc(a.browser_download_url)}" title="${esc(a.name)}">${OS_ICONS[p.name] || ""}Download for ${esc(p.name)} (${esc(p.arch)})</a>`);
      others.push(`<li data-os="${esc(p.os)}"><a href="${esc(a.browser_download_url)}">${OS_ICONS[p.name] || ""}${esc(p.name)} ${esc(p.arch)}</a><span class="num">${mb(a.size)}</span></li>`);
    }
    $("#hero-download").innerHTML = buttons.join("");
    $("#get-others").innerHTML = others.join("");
    if (rel.body_html) { const n = $("#home-notes"); n.innerHTML = rel.body_html; for (const a of $$("a[href]", n)) a.rel = "noopener"; }
  }
  // the players counter: the last number seen shows at once, the server's answer replaces it
  async function playing() {
    const el = $("#home-players");
    if (!el) return;
    // nobody counted (or a counter that hears no games, as right after it moved): say nothing
    // rather than "0 playing now"
    const show = (p) => {
      stop(el);
      if (!(p.players > 0)) {
        if (el.hidden || still.matches) { el.hidden = true; return; }
        el.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(10px)" }], { duration: 200, easing: SHUT })
          .finished.then(() => { el.hidden = true; }, () => {});
        return;
      }
      el.textContent = `${p.players} playing now`;
      el.title = Object.entries(p.systems || {}).map(([os, n]) => `${os}: ${n}`).join(", ");
      if (el.hidden) { el.hidden = false; rise([el]); }
    };
    try { const c = JSON.parse(localStorage.getItem("players") || "null"); if (c && Date.now() - c.t < 86400000) show(c.p); } catch {}
    try {
      const r = await fetch(`${PRESENCE}/players`);
      const p = r.ok ? await r.json() : null;
      if (p && typeof p.players === "number") {
        show(p);
        try { localStorage.setItem("players", JSON.stringify({ t: Date.now(), p })); } catch {}
      }
    } catch { /* the counter is out of reach: the last number (or nothing) stays */ }
  }

  // ---- download: only a stable release newer than the build changes anything
  async function download(beta) {
    if (beta) return;
    const rel = await fresher();
    if (!rel) return;
    const v = rel.tag_name.replace(/^v/, "");
    $("#dl-version").innerHTML = `Stable <b>${esc(v)}</b> · ${date(rel.published_at)} · <a href="${base}releases/">release notes</a>`;
    if (rel.html_url) $("#dl-github").href = rel.html_url;
    // the same table as src/releases.mjs downloadTable
    const rows = (list, ids = "") => {
      const cols = [];
      for (const p of list) {
        let c = cols.find((x) => x.name === p.name);
        if (!c) cols.push(c = { name: p.name, items: [] });
        c.items.push(p);
      }
      const n = Math.max(...cols.map((c) => c.items.length));
      const cell = (p, span = 1) => {
        if (!p) return `<div class="dl-cell empty"></div>`;
        const a = asset(rel, p);
        const ext = a.main ? a.main.name.match(/\.[a-z0-9]+$/)[0] : "";
        return `<div class="dl-cell${span > 1 ? ` span${span}` : ""}" data-os="${esc(p.os || "")}"><p class="dl-arch">${esc(p.arch)}<span class="yours">Your system</span></p>
          <p class="dl-note">${esc(p.note)}</p>
          <div class="dl-actions">${a.main ? `<a class="btn dl-main" href="${esc(a.main.browser_download_url)}" download>${DL_ICON}Download ${esc(ext)}<span class="dl-size">${mb(a.main.size)}</span></a>` : `<span class="muted">Not in this release</span>`}${a.zip ? `<a class="btn dl-alt" href="${esc(a.zip.browser_download_url)}" download>Portable .zip<span class="dl-size">${mb(a.zip.size)}</span></a>` : ""}</div></div>`;
      };
      return `<div class="dl-table dl-c${cols.length} dl-r${n}">${cols.map((c) => `<div class="dl-col"${ids ? ` id="${ids}-${c.name.toLowerCase()}"` : ""}><div class="dl-head">${OS_ICONS[c.name] || ""}<span>${esc(c.name)}</span></div>${c.items.map((p, k) => cell(p, k === c.items.length - 1 ? n - k : 1)).join("")}</div>`).join("")}</div>`;
    };
    $("#dl-games").innerHTML = rows(PLATFORMS, "get");
    $("#dl-servers").innerHTML = rows(SERVERS);
  }

  // ---- releases: the newest are in the page; older ones are shown on request, their notes read
  // from our own small file when one is opened
  function releases() {
    const box = $("#rel-list");
    const more = $("#rel-more");
    const rows = $$("details.rel", box);
    if (more) more.onclick = () => { box.classList.add("all"); more.remove(); rise($$(".rel-old:not([hidden])", box)); };
    // the same markup as src/releases.mjs releaseFiles
    const FILE_ICON = `<svg class="asset-ico" viewBox="0 0 512 512" width="13" height="13" aria-hidden="true" fill="currentColor"><path d="M320,170.667h139.52c-7.448-19.736-19.019-37.656-33.941-52.565l-74.325-74.368c-14.927-14.905-32.852-26.468-52.587-33.92v139.52C298.667,161.115,308.218,170.667,320,170.667z"/><path d="M468.821,213.333H320c-35.346,0-64-28.654-64-64V0.512C252.565,0.277,249.131,0,245.653,0h-96.32C90.452,0.071,42.737,47.786,42.667,106.667v298.667C42.737,464.214,90.452,511.93,149.333,512h213.333c58.881-0.07,106.596-47.786,106.667-106.667V223.68C469.333,220.203,469.056,216.768,468.821,213.333z"/></svg>`;
    const files = (list) => !list || !list.length ? "" : `<p class="rel-files-h">Files <span>${list.length}</span></p><div class="assets">${list.map((a) => `<a class="asset" href="${esc(a.browser_download_url)}">${FILE_ICON}<span>${esc(a.name)}</span><small>${mb(a.size)}</small></a>`).join("")}</div>`;
    // long notes are cut to a screen with a button for the rest
    const clamp = (d) => {
      const body = $("[data-body]", d);
      if (!body || body.dataset.clamp || body.scrollHeight < 760) return;
      body.dataset.clamp = "1";
      body.classList.add("clamped");
      const b = document.createElement("button");
      b.type = "button"; b.className = "btn rel-expand"; b.textContent = "Show all notes";
      // the notes unroll to their full length and roll back up to a screen, the fade at the foot with them
      let cut = true;
      b.onclick = () => {
        cut = !cut;
        b.textContent = cut ? "Show all notes" : "Show less";
        if (cut) d.scrollIntoView({ block: "start" });
        const from = { maxHeight: `${body.offsetHeight}px`, "--fade": getComputedStyle(body).getPropertyValue("--fade").trim() || "70%" };
        stop(body);
        body.classList.add("clamped");
        if (still.matches) { body.classList.toggle("clamped", cut); return; }
        const to = cut ? { maxHeight: "640px", "--fade": "70%" } : { maxHeight: `${body.scrollHeight}px`, "--fade": "100%" };
        const a = body.animate([from, to], { duration: cut ? 200 : 320, easing: cut ? SHUT : OPEN });
        // (a cancelled run, cut short by the next click, leaves the class to that one)
        if (!cut) a.finished.then(() => body.classList.remove("clamped"), () => {});
      };
      body.after(b);
    };
    for (const d of rows) {
      const fill = async () => {
        if (d.dataset.done) { clamp(d); return; }
        d.dataset.done = "1";
        try {
          const r = await own(`releases/${d.dataset.tag}.json`);
          $("[data-body]", d).innerHTML = r.body_html || `<p class="muted">No notes.</p>`;
          $("[data-assets]", d).innerHTML = files(r.assets);
          for (const a of $$(".gh a[href]", d)) a.rel = "noopener";
          clamp(d);
        } catch { $("[data-body]", d).innerHTML = `<p class="muted">The notes could not be loaded. <a href="https://github.com/${REPO}/releases/tag/${esc(d.dataset.tag)}">Open them on GitHub</a>.</p>`; }
      };
      if (d.open) fill();
      d.addEventListener("toggle", () => d.open && fill());
    }
    // find a version: typing shows the older releases too and hides what does not match
    const tools = $(".rel-tools", box), find = $("[data-rel-find]", box), count = $("[data-rel-count]", box), none = $(".rel-none", box);
    if (tools && find) {
      const total = count.textContent;
      find.addEventListener("input", () => {
        const q = find.value.trim().toLowerCase().replace(/^v/, "");
        box.classList.toggle("finding", !!q);
        let n = 0;
        for (const d of rows) { const hit = !q || d.dataset.find.includes(q); d.hidden = !hit; if (hit) n++; }
        count.textContent = q ? `${n} of ${rows.length}` : total;
        none.hidden = n > 0;
      });
      find.addEventListener("keydown", (e) => { if (e.key === "Escape" && find.value) { e.stopPropagation(); find.value = ""; find.dispatchEvent(new Event("input")); } });
    }
  }

  // ---- issues: every row is in the page; the tabs and the search hide rows
  const UI = window.OMSI.UI || {};
  const paint = (scope) => $$(".label[data-c]", scope).forEach((el) => el.style.setProperty("--lc", `#${el.dataset.c}`));
  const labels = (ls) => (ls || []).map((l) => `<span class="label"${/^[0-9a-f]{6}$/i.test(l.color) ? ` data-c="${esc(l.color)}"` : ""}>${esc(l.name)}</span>`).join(" ");
  const plural = (n, word) => `${n} ${word}${n === 1 ? "" : "s"}`;
  // (the same as issueState and issueRow in src/releases.mjs, for issues newer than the build)
  const issueState = (i) => (i.state === "open" ? { kind: "open", text: "Open" }
    : i.state_reason === "not_planned" ? { kind: "dropped", text: "Closed as not planned" }
    : i.state_reason === "duplicate" ? { kind: "dropped", text: "Closed as a duplicate" }
    : { kind: "closed", text: "Closed" });
  const issueRow = (i) => {
    const st = issueState(i);
    const ls = labels(i.labels);
    const q = [i.title, `#${i.number}`, ...(i.labels || []).map((l) => l.name)].join(" ").toLowerCase();
    const n = i.comments || 0;
    return `<a class="issue-row" data-state="${esc(i.state)}" data-q="${esc(q)}" data-updated="${esc(i.updated_at)}" href="${base}issues/?n=${i.number}"><span class="st ${st.kind}" title="${st.text}">${UI[st.kind] || ""}<span class="vh">${st.text}: </span></span>
      <span class="issue-main"><span class="issue-title">${esc(i.title)}</span>${ls ? ` <span class="issue-labels">${ls}</span>` : ""}<span class="issue-meta">#${i.number} opened by ${esc(i.user?.login)} · updated ${date(i.updated_at)}</span></span>
      <span class="issue-count">${n ? `${UI.comment || ""}${n}<span class="vh"> comment${n > 1 ? "s" : ""}</span>` : ""}</span></a>`;
  };

  function issues() {
    const root = $("#issues-root");
    const n = new URLSearchParams(location.search).get("n");
    if (n && /^\d+$/.test(n)) return issue(root, n);
    const box = $("#issue-list"), list = $(".issue-list", box), bar = $(".issue-bar", root);
    if (!list) return; // the build could not read the list: the page says so and links GitHub
    const empty = $("#issue-empty"), input = $("#iq"), tabs = $$(".tabs button", bar);
    let state = "open";
    const apply = () => {
      const q = input.value.trim().toLowerCase().replace(/^#/, "");
      const count = { open: 0, closed: 0 };
      let shown = 0;
      for (const row of $$(".issue-row", list)) {
        const hit = !q || row.dataset.q.includes(q);
        if (hit) count[row.dataset.state === "open" ? "open" : "closed"]++;
        row.hidden = !(hit && (state === "all" || row.dataset.state === state));
        if (!row.hidden) shown++;
      }
      count.all = count.open + count.closed;
      for (const b of tabs) $(".tab-n", b).textContent = count[b.dataset.s];
      empty.textContent = q ? "No issues match the search." : state === "all" ? "There are no issues yet." : `There are no ${state} issues.`;
      empty.hidden = shown > 0;
    };
    const parts = [list, empty];
    let turn = 0;
    const swap = () => {
      if (still.matches) { apply(); return; }
      const id = ++turn;
      const out = parts.map((el) => {
        const o = getComputedStyle(el).opacity;
        stop(el);
        return el.animate([{ opacity: o }, { opacity: 0 }], { duration: 110, easing: SHUT, fill: "forwards" });
      });
      out[0].finished.then(() => {
        if (id !== turn) return; // another tab was picked meanwhile
        apply();
        parts.forEach((el, i) => {
          out[i].cancel();
          el.animate([{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }], { duration: 280, easing: OPEN });
        });
      }, () => {});
    };
    for (const b of tabs) {
      b.addEventListener("click", () => {
        if (b.dataset.s === state) return;
        state = b.dataset.s;
        for (const x of tabs) { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); }
        swap();
      });
    }
    input.addEventListener("input", apply);
    input.addEventListener("keydown", (e) => { if (e.key === "Escape" && input.value) { e.stopPropagation(); input.value = ""; apply(); } });
    paint(list);
    apply();
    box.dataset.ready = "";
    // GitHub's current list, quietly: rows that changed are drawn again, new ones added
    (async () => {
      const fresh = [];
      try {
        for (const s of ["open", "closed"]) fresh.push(...(await live(`issues?state=${s}&per_page=100&sort=updated`, false)).filter((i) => !i.pull_request));
      } catch { return; } // GitHub did not answer: the built list stays
      const rows = new Map($$(".issue-row", list).map((r) => [r.getAttribute("href"), r]));
      let changed = false;
      for (const i of fresh) {
        const row = rows.get(`${base}issues/?n=${i.number}`);
        if (row && row.dataset.updated === i.updated_at && row.dataset.state === i.state) continue;
        changed = true;
        row?.remove();
        list.insertAdjacentHTML("beforeend", issueRow(i));
      }
      if (!changed) return;
      $$(".issue-row", list).sort((a, b) => b.dataset.updated.localeCompare(a.dataset.updated)).forEach((r) => list.appendChild(r));
      paint(list);
      apply();
    })();
  }

  // ---- one issue: its discussion comes from our copy (assets/data/issues/N.json, written at build);
  // GitHub is asked only whether it changed since, and for an issue the copy does not hold
  const avatar = (url) => {
    try { const a = new URL(url); if (a.protocol !== "https:") return ""; a.searchParams.set("s", "80"); return a.href; } catch { return ""; }
  };
  const when = (d) => `<time datetime="${esc(d)}" title="${esc(date(d))}">${ago(d)}</time>`;
  const post = (c, author, opening) => {
    const img = avatar(c.user?.avatar_url);
    const who = c.user?.login || "ghost";
    return `<article class="comment"><header class="comment-head">${img ? `<img class="av" src="${esc(img)}" alt="" width="32" height="32" loading="lazy" decoding="async">` : `<span class="av"></span>`}<b>${esc(who)}</b>${!opening && who === author ? `<span class="who" title="Opened this issue">Author</span>` : ""}<span class="comment-when">${opening ? "opened this issue" : "commented"} ${when(c.created_at)}</span></header>
      <div class="gh">${c.body_html || `<p class="muted">${opening ? "No description provided." : "No text."}</p>`}</div></article>`;
  };
  const fromLive = (i, comments) => ({
    number: i.number, title: i.title, state: i.state, state_reason: i.state_reason, html_url: i.html_url, user: i.user,
    created_at: i.created_at, updated_at: i.updated_at, labels: i.labels, body_html: i.body_html,
    comments: comments.map((c) => ({ user: c.user, created_at: c.created_at, html_url: c.html_url, body_html: c.body_html })),
  });
  const back = `<p class="issue-back"><a class="back" href="${base}issues/">${UI.back || ""}All issues</a></p>`;
  function drawIssue(root, d) {
    const st = issueState(d);
    const author = d.user?.login || "ghost";
    document.title = `#${d.number} ${d.title} · openOMSI`;
    root.innerHTML = `${back}
      <header class="issue-head">
        <h1 class="issue-h">${esc(d.title)} <span class="issue-num">#${d.number}</span></h1>
        <div class="issue-sub"><span class="pill ${st.kind}">${UI[st.kind] || ""}${st.text}</span><span class="muted"><b>${esc(author)}</b> opened this issue ${when(d.created_at)} · ${plural(d.comments.length, "comment")}</span></div>
        ${d.labels?.length ? `<p class="issue-tags">${labels(d.labels)}</p>` : ""}
      </header>
      <div class="thread">${post(d, author, true)}${d.comments.map((c) => post(c, author, false)).join("")}</div>
      <div class="issue-foot"><a class="btn primary" href="${esc(d.html_url)}">${UI.external || ""}Reply on GitHub</a><span class="muted">You need a GitHub account to reply.</span></div>`;
    paint(root);
    for (const a of $$(".gh a[href]", root)) a.rel = "noopener";
  }
  async function issue(root, n) {
    document.querySelector("main").dataset.view = "issue";
    const row = $(`.issue-row[href$="?n=${n}"]`, root);
    const title = row ? $(".issue-title", row).textContent : "Issue";
    root.innerHTML = `${back}<header class="issue-head"><h1 class="issue-h">${esc(title)} <span class="issue-num">#${esc(n)}</span></h1></header><p class="muted" id="issue-wait">Loading…</p>`;
    let copy = null;
    const enter = () => rise($$(".issue-sub, .issue-tags, .comment, .issue-foot", root));
    try { copy = await own(`issues/${n}.json`); drawIssue(root, copy); enter(); } catch { /* not in the copy: GitHub below */ }
    try {
      const i = await live(`issues/${n}`);
      if (copy && i.updated_at === copy.updated_at) return;
      drawIssue(root, fromLive(i, i.comments ? await live(`issues/${n}/comments?per_page=100`) : []));
      if (!copy) enter();
    } catch (e) {
      if (copy) return; // the copy is on the page; GitHub could only have had something newer
      $("#issue-wait").outerHTML = e.status === 404
        ? `<div class="issue-note"><p>Issue #${esc(n)} doesn't exist. It may have been deleted or moved to another repository.</p></div>`
        : `<div class="issue-note"><p>This issue isn't on the site yet, and GitHub isn't responding right now. Try again in a few minutes or open it on GitHub.</p>
          <p><a class="btn primary" href="https://github.com/${REPO}/issues/${esc(n)}">${UI.external || ""}Open on GitHub</a></p></div>`;
      rise($$(".issue-note", root));
    }
  }

  // ---- servers: the verified servers (src/config.mjs VERIFIED_SERVERS) are already on the page;
  // their online and member counts come from each one's Discord invite, asked again every minute.
  function servers() {
    const box = $("#srv-list"), empty = $("#srv-empty"), input = $("#sq");
    const total = $("#st-online"), totalBox = $("#st-online-box");
    if (!box || !input) return;
    const cards = $$(".srv", box);
    // cards outside the list (the openOMSI Discord, the radio partner): their own counts and
    // icons, but not in the total or the busiest-first order, which are the servers'
    const extras = $$(".srv[data-invite]").filter((el) => !box.contains(el));

    // a changed number rolls over: the old one leaves upwards, the new one comes up from below
    const roll = (el, text, delay = 0) => {
      if (el.__t === text) return;
      el.__t = text;
      const now = document.createElement("span");
      now.textContent = text;
      if (still.matches) { el.replaceChildren(now); return; }
      for (const was of el.children) {
        if (was.__gone) continue;
        was.__gone = true;
        was.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(-0.7em)" }], { duration: 200, delay, easing: SHUT, fill: "forwards" })
          .finished.then(() => was.remove(), () => was.remove());
      }
      el.append(now);
      now.animate([{ opacity: 0, transform: "translateY(0.7em)" }, { opacity: 1, transform: "none" }], { duration: 340, delay: delay + 70, easing: OPEN, fill: "backwards" });
    };

    // ---- the search and the language filter: the cards that go fade out, then the list closes up
    // around them and the ones that come back fade in where they belong
    const langs = $$(".srv-lang"), items = [...cards, empty];
    let lang = "", turn = 0;
    const apply = () => {
      const q = input.value.trim().toLowerCase();
      const want = new Set(cards.filter((el) => (!q || el.dataset.q.includes(q)) && (!lang || el.dataset.langs.split(" ").includes(lang))));
      if (!want.size) want.add(empty);
      const my = ++turn;
      // a fade from the last change goes on from wherever it got to: back in, or on out
      for (const el of items) {
        if (!el.__fade) continue;
        const from = +getComputedStyle(el).opacity;
        el.__fade.cancel();
        el.__fade = null;
        if (want.has(el)) el.animate([{ opacity: from }, { opacity: 1 }], { duration: 240, easing: OPEN });
        else el.__from = from;
      }
      const going = items.filter((el) => !el.hidden && !want.has(el));
      const settle = () => {
        if (my !== turn) return;
        const was = new Map(cards.filter((el) => !el.hidden).map((el) => [el, el.getBoundingClientRect().top]));
        const h = box.offsetHeight;
        const came = items.filter((el) => el.hidden && want.has(el));
        box.__size?.cancel();
        for (const el of items) {
          el.hidden = !want.has(el);
          el.__fade?.cancel(); el.__move?.cancel();
          el.__fade = el.__move = el.__from = null;
        }
        if (still.matches) return;
        const nh = box.offsetHeight;
        if (nh !== h) box.__size = box.animate([{ height: h + "px" }, { height: nh + "px" }], { duration: 380, easing: OPEN });
        for (const [el, top] of was) {
          const d = el.hidden ? 0 : top - el.getBoundingClientRect().top;
          if (d) el.__move = el.animate([{ transform: "translateY(" + d + "px)" }, { transform: "none" }], { duration: 380, easing: OPEN });
        }
        for (const el of came) el.animate([{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }], { duration: 320, easing: OPEN });
      };
      if (still.matches || !going.length) { settle(); return; }
      for (const el of going) {
        el.__fade = el.animate([{ opacity: el.__from ?? 1 }, { opacity: 0 }], { duration: 160, easing: SHUT, fill: "forwards" });
        el.__from = null;
      }
      Promise.all(going.map((el) => el.__fade.finished)).then(settle, () => {});
    };
    input.addEventListener("input", apply);
    input.addEventListener("keydown", (e) => { if (e.key === "Escape" && input.value) { e.stopPropagation(); input.value = ""; apply(); } });
    for (const b of langs) {
      b.addEventListener("click", () => {
        if (b.dataset.lang === lang) return;
        lang = b.dataset.lang;
        for (const x of langs) { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); }
        apply();
      });
    }

    // the tip under a Verified badge stays inside the list: it moves sideways near an edge
    for (const vf of $$(".srv-vf", box)) {
      const fit = () => {
        const tip = $(".srv-tip", vf);
        tip.style.removeProperty("--tip-x");
        const r = tip.getBoundingClientRect(), b = box.getBoundingClientRect(), pad = 12;
        const dx = Math.min(0, b.right - pad - r.right) || Math.max(0, b.left + pad - r.left);
        if (dx) tip.style.setProperty("--tip-x", dx + "px");
      };
      vf.addEventListener("pointerenter", fit);
      vf.addEventListener("focus", fit);
    }

    // ---- the counts come from each server's Discord invite
    const count = (v) => (Number.isFinite(v) && v >= 0 ? Math.floor(v) : null);
    const ask = async (el) => {
      const r = await fetch("https://discord.com/api/v10/invites/" + encodeURIComponent(el.dataset.invite) + "?with_counts=true", { cache: "no-store" });
      if (!r.ok) throw new Error(String(r.status));
      const j = await r.json();
      return { online: count(j.approximate_presence_count), members: count(j.approximate_member_count), guild: String(j.guild?.id || ""), icon: String(j.guild?.icon || "") };
    };
    const show = (el, x, i) => {
      if (x.online === null || x.members === null) return;
      el.__online = x.online;
      roll($('[data-n="online"]', el), x.online.toLocaleString("en"), i * 50);
      roll($('[data-n="members"]', el), x.members.toLocaleString("en"), i * 50);
      $(".srv-count", el).classList.add("in");
      // the server's own icon, once it has loaded; the letter stays until then
      if (!/^\d{5,25}$/.test(x.guild) || !/^(a_)?[0-9a-f]{32}$/.test(x.icon)) return;
      const src = "https://cdn.discordapp.com/icons/" + x.guild + "/" + x.icon + ".png?size=96";
      const ico = $(".srv-ico", el);
      if (ico.__src === src) return;
      ico.__src = src;
      const img = new Image(48, 48);
      img.alt = "";
      img.decoding = "async";
      img.onload = () => {
        if (ico.__src !== src) return;
        ico.replaceChildren(img);
        if (!still.matches) img.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 300, easing: OPEN });
      };
      img.src = src;
    };
    // the busiest server goes first; the cards slide to their new places
    const order = () => {
      const sorted = [...cards].sort((a, b) => (b.__online ?? -1) - (a.__online ?? -1));
      if (sorted.every((el, i) => box.children[i] === el)) return;
      const top = new Map(cards.map((el) => [el, el.getBoundingClientRect().top]));
      box.append(...sorted);
      for (const el of cards) { el.__move?.cancel(); el.__move = null; }
      if (still.matches) return;
      for (const el of cards) {
        const d = top.get(el) - el.getBoundingClientRect().top;
        if (d && !el.hidden) el.__move = el.animate([{ transform: "translateY(" + d + "px)" }, { transform: "none" }], { duration: 460, easing: OPEN });
      }
    };

    // ---- once now, then every minute while the page is in view; an answer that fails keeps the last one
    let last = 0, busy = false;
    const load = async () => {
      if (busy) return;
      busy = true; last = Date.now();
      const all = [...cards, ...extras];
      const got = await Promise.allSettled(all.map(ask));
      got.forEach((g, i) => { if (g.status === "fulfilled") show(all[i], g.value, i); });
      const known = cards.filter((el) => el.__online != null);
      if (known.length) {
        roll(total, known.reduce((t, el) => t + el.__online, 0).toLocaleString("en"));
        totalBox.classList.add("in");
      }
      order();
      busy = false;
    };
    load();
    setInterval(() => { if (!document.hidden) load(); }, 60000);
    document.addEventListener("visibilitychange", () => { if (!document.hidden && Date.now() - last > 30000) load(); });
  }

  const main = document.querySelector("main");
  const page = main?.dataset.page;
  const beta = main?.dataset.channel === "beta";
  if (document.body.classList.contains("home")) home();
  else if (page === "download") download(beta);
  else if (page === "releases") releases();
  else if (page === "issues") issues();
  else if (page === "servers") servers();
})();
