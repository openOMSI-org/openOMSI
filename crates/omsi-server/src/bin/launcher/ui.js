// The server's panel (served by openomsi-server-launcher, see web.rs). The settings page is
// drawn from the server's own catalog (settings_catalog.json), so every key has its field.
"use strict";
const TOKEN = document.querySelector("meta[name=token]").content;
const TEXT = {
  en: {
    running: "Running", stopped: "Stopped", stopping: "Stopping", starting: "Restarting in {n} s",
    todo: "To do", done: "Done", stepRoot: "Choose your OMSI 2 folder", stepMap: "Choose the map",
    stepPassword: "Set an admin password, so that this page can control the running server",
    stepStart: "Press Start. A big map takes a while to load.", go: "Open",
    codeName: "Join code", urlName: "Internet address", copy: "Copy", copied: "Copied",
    offline: "Start the server to change these.", sent: "Sent.", noPlayers: "No players connected.",
    player: "Player", vehicle: "Bus", line: "Line", online: "Online", kick: "Kick", ban: "Ban", unban: "Unban",
    kickAsk: "Kick {name}?", banAsk: "Ban {name}?", unbanAsk: "Let {name} in again?",
    stopAsk: "Stop the server with {n} players connected?", restartAsk: "Restart the server with {n} players connected? They have to rejoin.",
    waiting: "Saved, but the running server does not have it yet: {list}.",
    found: "{n} settings", none: "No setting matches. Try another word.", more: "{n} advanced settings hidden.",
    live: "Applies at once.", world: "Applies when the world is rebuilt.", standard: "Use the standard ({v})", emptyValue: "empty",
    unsaved: "{n} changes not saved", unsavedOne: "1 change not saved", saved: "Saved.", savedLive: "Saved, and applied to the running server.",
    passwordSet: "One is set. Type to change it.", passwordNone: "None is set.", show: "Show", hide: "Hide", clear: "Remove the password",
    on: "On", off: "Off", mapDefault: "The map's own", cycle: "One after another", addBus: "Add a bus", choose: "Choose",
    program: "This computer", root: "OMSI 2 folder", rootHelp: "The folder with Omsi.exe, maps and Vehicles. The server needs the original game.",
    findRoot: "Find it", rootOk: "OMSI 2 found.", rootBad: "Not a complete original OMSI 2. Missing: {list}",
    auto: "Start again after a crash", autoHelp: "At most ten times an hour.",
    icon: "Server picture", iconHelp: "A PNG, square, which players see beside the name. Applies when the server restarts.", removeIcon: "Remove", iconBig: "The picture has to be a PNG under 256 KB.",
    noCommand: "Start the server to give it commands.", errNumber: "A number from {min} to {max}", errWhole: "A whole number from {min} to {max}",
    errEmpty: "This cannot be empty", errShort: "At least {min} characters", steady: "Yes ({v})", slow: "No, it is slow ({v})", warming: "Starting"
  },
  pt: {
    skip: "Pular pro conteúdo", dedicated: "Servidor dedicado", start: "Iniciar", restart: "Reiniciar", stop: "Parar",
    applyWorld: "Refazer o mundo (os jogadores ficam)", applyRestart: "Reiniciar o servidor (os jogadores entram de novo)",
    tabHome: "Servidor", tabSettings: "Configurações", tabLog: "Console", ready: "Antes de ligar pela primeira vez",
    join: "Como os jogadores entram", joinHelp: "Mande um destes pra eles. No jogo: Multijogador, Entrar.",
    map: "Mapa", players: "Jogadores", time: "Hora da sessão", weather: "Clima", health: "Dando conta", controls: "Mudar agora",
    apply: "Aplicar", sayAll: "Mensagem pra todos os jogadores", send: "Enviar", connected: "Jogadores conectados", bans: "Banidos",
    find: "Procurar uma configuração", advanced: "Mostrar as avançadas", commandTitle: "Dar um comando ao servidor",
    command: "Comando (help mostra todos)", log: "O que o servidor diz", follow: "Seguir as linhas novas",
    discard: "Descartar", save: "Salvar", reason: "Motivo (opcional), que o jogador vê", cancel: "Cancelar",
    running: "Rodando", stopped: "Parado", stopping: "Parando", starting: "Reiniciando em {n} s",
    todo: "Falta", done: "Pronto", stepRoot: "Escolher a pasta do OMSI 2", stepMap: "Escolher o mapa",
    stepPassword: "Criar uma senha de admin, pra esta página controlar o servidor ligado",
    stepStart: "Apertar Iniciar. Mapa grande demora um pouco pra carregar.", go: "Abrir",
    codeName: "Código pra entrar", urlName: "Endereço na internet", copy: "Copiar", copied: "Copiado",
    offline: "Ligue o servidor pra mudar isto.", sent: "Enviado.", noPlayers: "Nenhum jogador conectado.",
    player: "Jogador", vehicle: "Ônibus", line: "Linha", online: "Online", kick: "Expulsar", ban: "Banir", unban: "Desbanir",
    kickAsk: "Expulsar {name}?", banAsk: "Banir {name}?", unbanAsk: "Deixar {name} entrar de novo?",
    stopAsk: "Parar o servidor com {n} jogadores conectados?", restartAsk: "Reiniciar o servidor com {n} jogadores conectados? Eles vão ter que entrar de novo.",
    waiting: "Salvo, mas o servidor ligado ainda não tem: {list}.",
    found: "{n} configurações", none: "Nada com essa palavra. Tente outra.", more: "{n} avançadas escondidas.",
    live: "Vale na hora.", world: "Vale quando o mundo é refeito.", standard: "Usar o padrão ({v})", emptyValue: "vazio",
    unsaved: "{n} mudanças sem salvar", unsavedOne: "1 mudança sem salvar", saved: "Salvo.", savedLive: "Salvo, e já vale no servidor ligado.",
    passwordSet: "Já tem uma. Digite pra trocar.", passwordNone: "Nenhuma definida.", show: "Mostrar", hide: "Esconder", clear: "Tirar a senha",
    on: "Ligado", off: "Desligado", mapDefault: "O do mapa", cycle: "Um depois do outro", addBus: "Adicionar um ônibus", choose: "Escolher",
    program: "Este computador", root: "Pasta do OMSI 2", rootHelp: "A pasta com Omsi.exe, maps e Vehicles. O servidor precisa do jogo original.",
    findRoot: "Procurar", rootOk: "OMSI 2 encontrado.", rootBad: "Não é um OMSI 2 original completo. Falta: {list}",
    auto: "Ligar de novo se cair", autoHelp: "No máximo dez vezes por hora.",
    icon: "Imagem do servidor", iconHelp: "Um PNG quadrado, que os jogadores veem ao lado do nome. Vale quando o servidor reiniciar.", removeIcon: "Tirar", iconBig: "A imagem precisa ser um PNG de menos de 256 KB.",
    noCommand: "Ligue o servidor pra dar comandos.", errNumber: "Um número de {min} a {max}", errWhole: "Um número inteiro de {min} a {max}",
    errEmpty: "Não pode ficar vazio", errShort: "Pelo menos {min} caracteres", steady: "Sim ({v})", slow: "Não, está lento ({v})", warming: "Iniciando"
  }
};
const COMMANDS = ["help", "status", "list", "settings", "get ", "set ", "say ", "tell ", "kick ", "ban ", "unban ", "vmute ", "unstick ",
  "service repair all", "service refuel all", "service wash all", "clock 28800", "speed 1", "weather next", "traffic 30", "passengers 1",
  "timings on", "timings report", "tps", "reload", "restart", "restart server", "update", "stop"];

const $ = id => document.getElementById(id);
const stored = k => { try { return localStorage.getItem(k); } catch { return null; } };
const store = (k, v) => { try { localStorage.setItem(k, v); } catch { /* a private window */ } };
let lang = stored("lang") || ((navigator.language || "").toLowerCase().startsWith("pt") ? "pt" : "en");
const english = new Map();
function T(k, values) {
  let s = TEXT[lang][k] ?? english.get(k) ?? TEXT.en[k] ?? k;
  for (const [n, v] of Object.entries(values || {})) s = s.replaceAll(`{${n}}`, v);
  return s;
}
function el(tag, props, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (k in e && k !== "list") e[k] = v; else e.setAttribute(k, v);
  }
  e.append(...children.filter(c => c != null));
  return e;
}
const mapName = m => (m || "").replace(/^maps\//i, "").replace(/\/global\.cfg$/i, "");
const weatherName = w => (w || "").replace(/^Weather\//i, "").replace(/\.owt$/i, "");

async function api(path, body) {
  const raw = body instanceof Blob;
  const r = await fetch(path, {
    method: body === undefined ? "GET" : "POST",
    headers: { "X-Token": TOKEN, "Content-Type": raw ? "image/png" : "application/json" },
    body: body === undefined ? undefined : raw ? body : JSON.stringify(body)
  });
  const v = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(v.error || r.statusText);
  return v;
}
function note(text) { if ($("note").textContent !== (text || "")) $("note").textContent = text || ""; }

let state = null, live = null, catalog = null, weathers = [], buses = null;
const edits = new Map();       // key → the value typed, not saved yet
const problems = new Map();    // key → what is wrong with it
const PROGRAM = ["root", "restart"];

// ---- tabs -------------------------------------------------------------------------------
const tabs = [...document.querySelectorAll("[role=tab]")];
function open(id, focus) {
  for (const t of tabs) {
    const on = t.getAttribute("aria-controls") === id;
    t.setAttribute("aria-selected", on);
    t.tabIndex = on ? 0 : -1;
    $(t.getAttribute("aria-controls")).hidden = !on;
    if (on && focus) t.focus();
  }
  if (id === "log-panel") showLog(true);
}
tabs.forEach((t, i) => {
  t.onclick = () => open(t.getAttribute("aria-controls"));
  t.onkeydown = e => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (step) open(tabs[(i + step + tabs.length) % tabs.length].getAttribute("aria-controls"), true);
  };
});
function goTo(key) {
  $("find").value = "";
  open("settings");
  drawSettings();
  const f = $("f-" + key);
  if (f) { f.focus(); f.scrollIntoView({ block: "center" }); }
}

// ---- the server's page ------------------------------------------------------------------
function showState() {
  const s = state.status, st = state.settings, c = state.server_cfg;
  $("dot").className = "dot" + (s.running ? " on" : s.stopping || s.restarting_in_s != null ? " wait" : "");
  const text = s.running ? T("running") : s.stopping ? T("stopping")
    : s.restarting_in_s != null ? T("starting", { n: s.restarting_in_s }) : T("stopped");
  if ($("state").textContent !== text) $("state").textContent = text;
  $("start").disabled = s.running || s.wanted || s.stopping || !st.root_ok;
  $("stop").disabled = !s.running && !s.wanted;
  $("restart").disabled = !s.running;
  $("title").textContent = c.name || "openOMSI server";
  $("meta").textContent = `${state.version} · UDP ${c.port}`;
  note(s.note);
  showSteps();
  showJoin();
  showWaiting();
  showLog();
  if (!s.running) $("s-map").textContent = mapName(c.map) || "-";
}
function showSteps() {
  const c = state.server_cfg, st = state.settings;
  const steps = [
    ["stepRoot", st.root_ok, "root"],
    ["stepMap", st.root_ok && state.server_cfg_exists && state.maps.some(m => m.toLowerCase() === c.map.toLowerCase()), "map"],
    ["stepPassword", c.admin_password_set, "admin_password"]
  ];
  const all = steps.every(s => s[1]);
  $("ready").hidden = (all && state.server_cfg_exists) || state.status.running;
  const sign = lang + JSON.stringify(steps);
  if ($("steps").dataset.sign === sign) return;
  $("steps").dataset.sign = sign;
  $("steps").replaceChildren(...steps.map(([text, done, key]) => el("li", { className: done ? "done" : "" },
    el("span", { className: "state" }, T(done ? "done" : "todo")), el("span", {}, T(text)),
    done ? null : el("button", { onclick: () => goTo(key), "aria-label": `${T("go")}: ${T(text)}` }, T("go")))),
    el("li", {}, el("span", { className: "state" }, T("todo")), el("span", {}, T("stepStart"))));
}
function showJoin() {
  const s = state.status, rows = [["codeName", s.join_code], ["urlName", s.join_url]].filter(r => r[1]);
  $("join").hidden = !rows.length;
  const sign = lang + JSON.stringify(rows);
  if ($("join-list").dataset.sign === sign) return;
  $("join-list").dataset.sign = sign;
  $("join-list").replaceChildren(...rows.map(([name, value]) => {
    const b = el("button", {}, T("copy"));
    b.setAttribute("aria-label", `${T("copy")}: ${T(name)}`);
    b.onclick = async () => {
      try { await navigator.clipboard.writeText(value); b.textContent = T("copied"); }
      catch { getSelection().selectAllChildren(code); }
    };
    const code = el("span", { className: "join" }, value);
    return el("div", { className: "ctl" }, el("strong", {}, T(name)), el("div", { className: "row" }, code, b));
  }));
}
function labelOf(key) { const s = catalog?.settings.find(s => s.key === key); return s ? s[lang][0] : key; }
function showWaiting() {
  const w = state.status.running ? state.waiting : [];
  $("waiting").hidden = !w.length;
  $("waiting-text").textContent = T("waiting", { list: w.map(x => labelOf(x.key)).join(", ") });
  $("apply-world").hidden = !w.length || !w.every(x => x.world);
}
const seconds = s => { const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60); return h ? `${h} h ${m} min` : `${m} min`; };
function table(head, rows) {
  const t = el("table");
  if (head) t.append(el("thead", {}, el("tr", {}, ...head.map(h => el("th", { scope: "col" }, h)))));
  t.append(el("tbody", {}, ...rows.map(r => el("tr", {}, ...r.map(c =>
    c instanceof Array ? el("td", { className: "acts" }, ...c.flatMap(b => [b, " "])) : el("td", {}, c))))));
  return t;
}
function showLive() {
  const on = live.running && !live.error && live.server;
  for (const id of ["w-sel", "w-apply", "t-in", "t-set", "say-in", "say"]) $(id).disabled = !on;
  const said = on ? "" : live.running ? live.error || "" : T("offline");
  if ($("ctl-note").dataset.sent !== "1" && $("ctl-note").textContent !== said) $("ctl-note").textContent = said;
  // (drawn again only when it changed: a focused Kick button stays where it is)
  const sign = lang + JSON.stringify([on && live.players, on && live.bans]);
  if ($("players").dataset.sign !== sign) {
    $("players").dataset.sign = sign;
    showPlayers(on ? live.players || [] : [], on ? live.bans || [] : []);
  }
  if (!on) {
    $("s-players").textContent = `0 / ${state?.server_cfg.max_players ?? "-"}`;
    $("s-time").textContent = $("s-weather").textContent = $("s-health").textContent = "-";
    return;
  }
  const srv = live.server;
  $("s-map").textContent = mapName(srv.map) || "-";
  $("s-players").textContent = `${srv.players} / ${srv.max_players}`;
  $("s-time").textContent = srv.time || "-";
  $("s-weather").textContent = srv.metar ? `METAR ${srv.metar}` : weatherName(srv.weather) || "-";
  const share = srv.tps == null ? null : Math.min(100, Math.round(100 * srv.tps / srv.target_tps));
  $("s-health").textContent = share == null ? T("warming") : T(share >= 90 ? "steady" : "slow", { v: share + "%" });
}
function showPlayers(players, bans) {
  const button = (verb, name, cls, onclick) => el("button", { className: cls, onclick, "aria-label": `${T(verb)} ${name}` }, T(verb));
  $("players").replaceChildren(players.length
    ? table([T("player"), T("vehicle"), T("line"), T("online"), ""], players.map(p => {
      const target = { id: p.id, conn: p.conn };
      return [p.name, p.vehicle || "-", [p.line, p.tour].filter(Boolean).join(" / ") || "-", p.online_secs == null ? "-" : seconds(p.online_secs),
        [button("kick", p.name, "", () => moderate("kick", p.name, target)), button("ban", p.name, "danger", () => moderate("ban", p.name, target))]];
    }))
    : el("p", { className: "muted" }, T("noPlayers")));
  $("bans-box").hidden = !bans.length;
  $("bans").replaceChildren(table(null, bans.map(b => [b.name, b.reason || "-", [button("unban", b.name, "", async () => {
    if (await ask(T("unbanAsk", { name: b.name }), T("unban"), false) !== null) op({ op: "unban", id: b.id });
  })]])));
}
// A question on the page itself (the app's window shows no browser dialogs): the reason
// typed, or "" without one; null when cancelled.
function ask(text, yes, why) {
  $("ask-text").textContent = text;
  $("ask-yes").textContent = yes;
  $("ask-why").hidden = !why;
  $("ask-reason").value = "";
  const d = $("ask");
  d.returnValue = "";
  d.showModal();
  (why ? $("ask-reason") : $("ask-yes")).focus();
  return new Promise(done => { d.onclose = () => done(d.returnValue === "yes" ? $("ask-reason").value.trim() : null); });
}
// (Enter in the reason is the answer yes, not the first button of the form)
$("ask-reason").onkeydown = e => { if (e.key === "Enter") { e.preventDefault(); $("ask").close("yes"); } };
async function moderate(verb, name, target) {
  const reason = await ask(T(verb + "Ask", { name }), T(verb), true);
  if (reason !== null) op({ op: verb, target, reason });
}
async function op(body) {
  const n = $("ctl-note");
  n.dataset.sent = "1";
  try { await api("/api/op", body); n.textContent = T("sent"); setTimeout(refreshLive, 800); }
  catch (e) { n.textContent = e.message; }
  setTimeout(() => { n.dataset.sent = ""; }, 6000);
}

// ---- the settings -----------------------------------------------------------------------
const saved = key => key === "root" ? state.settings.root : key === "restart" ? (state.settings.restart ? "1" : "0") : state.server_cfg[key] ?? "";
const value = key => edits.has(key) ? edits.get(key) : saved(key);
function edit(s, v) {
  const same = s.kind === "password" ? v === null : String(v) === String(saved(s.key));
  if (same) edits.delete(s.key); else edits.set(s.key, v);
  const wrong = same ? "" : check(s, v);
  if (wrong) problems.set(s.key, wrong); else problems.delete(s.key);
  mark(s.key);
}
function check(s, v) {
  const t = String(v ?? "").trim();
  if (!t) return s.empty || s.kind === "password" ? "" : T("errEmpty");
  if (s.kind === "int" || s.kind === "number") {
    const n = Number(t.replace(",", "."));
    if (!Number.isFinite(n) || n < s.min || n > s.max || (s.kind === "int" && !Number.isInteger(n)))
      return T(s.kind === "int" ? "errWhole" : "errNumber", { min: s.min, max: s.max });
  }
  if (s.kind === "password" && t.length < s.min) return T("errShort", { min: s.min });
  return "";
}
function mark(key) {
  const f = $("f-" + key), box = f?.closest(".field");
  if (box) {
    box.classList.toggle("changed", edits.has(key));
    const e = $("e-" + key), wrong = problems.get(key) || "";
    if (e.textContent !== wrong) e.textContent = wrong;
    f.setAttribute("aria-invalid", wrong ? "true" : "false");
  }
  $("savebar").hidden = !edits.size;
  $("unsaved").textContent = edits.size === 1 ? T("unsavedOne") : T("unsaved", { n: edits.size });
}
// (what each kind of setting is changed with; `id` and `described` belong to its input)
const options = (list, now) => list.map(([v, t]) => el("option", { value: v, selected: String(v).toLowerCase() === String(now).toLowerCase() }, t));
const FIELDS = {
  text: (s, a) => el("input", { ...a, value: value(s.key), maxLength: s.max || 500, oninput: e => edit(s, e.target.value) }),
  int: (s, a) => el("input", { ...a, value: value(s.key), inputMode: "numeric", oninput: e => edit(s, e.target.value) }),
  number: (s, a) => el("input", { ...a, value: value(s.key), inputMode: "decimal", oninput: e => edit(s, e.target.value) }),
  time: (s, a) => el("input", { ...a, type: "time", value: value(s.key), oninput: e => edit(s, e.target.value) }),
  date: (s, a) => el("input", { ...a, type: "date", value: value(s.key), oninput: e => edit(s, e.target.value) }),
  choice: (s, a) => el("select", { ...a, onchange: e => edit(s, e.target.value) }, ...options(s.options.map(o => [o, o === "0" ? T("off") : o]), value(s.key))),
  flag: (s, a) => {
    const said = el("span", {}, T(value(s.key) === "1" ? "on" : "off"));
    said.setAttribute("aria-hidden", "true");
    const box = el("input", { ...a, type: "checkbox", checked: value(s.key) === "1", onchange: e => {
      edit(s, e.target.checked ? "1" : "0");
      said.textContent = T(e.target.checked ? "on" : "off");
    } });
    return el("span", { className: "check" }, box, said);
  },
  map: (s, a) => {
    const now = value(s.key), list = state.maps.slice();
    if (now && !list.some(m => m.toLowerCase() === now.toLowerCase())) list.unshift(now);
    return el("select", { ...a, onchange: e => edit(s, e.target.value) }, ...options(list.map(m => [m, mapName(m)]), now));
  },
  weather: (s, a) => {
    const now = value(s.key), list = [["", T("mapDefault")], ["cycle", T("cycle")], ...weathers.map(w => [w, weatherName(w)])];
    if (!list.some(l => l[0].toLowerCase() === now.toLowerCase())) list.push([now, weatherName(now)]);
    return el("select", { ...a, onchange: e => edit(s, e.target.value) }, ...options(list, now));
  },
  password: (s, a) => {
    const input = el("input", { ...a, type: "password", autocomplete: "new-password", value: edits.get(s.key) || "",
      oninput: e => edit(s, e.target.value || null) });
    const show = el("button", { type: "button", onclick: () => {
      input.type = input.type === "password" ? "text" : "password";
      show.textContent = T(input.type === "password" ? "show" : "hide");
    } }, T("show"));
    const set = state.server_cfg[s.key + "_set"];
    const clear = set ? el("button", { type: "button", className: "link", onclick: () => { input.value = ""; edit(s, ""); } }, T("clear")) : null;
    return el("div", { className: "input" }, el("div", { className: "row" }, input, show),
      el("span", { className: "muted" }, T(set ? "passwordSet" : "passwordNone")), clear);
  },
  list: (s, a) => el("textarea", { ...a, value: value(s.key).split(/\s*;\s*/).filter(Boolean).join("\n"), rows: 3, spellcheck: false,
    oninput: e => edit(s, e.target.value.split("\n").map(l => l.trim()).filter(Boolean).join("; ")) }),
  vehicles: (s, a) => {
    const text = FIELDS.list(s, a);
    const pick = el("input", { placeholder: T("addBus"), "aria-label": T("addBus"), list: "bus-list", autocomplete: "off" });
    const known = el("datalist", { id: "bus-list" });
    const fill = () => known.replaceChildren(...buses.map(b => el("option", { value: b })));
    if (buses) fill();
    else pick.onfocus = () => { pick.onfocus = null; api("/api/vehicles").then(v => { buses = v.vehicles; fill(); }).catch(() => {}); };
    const add = () => {
      const bus = pick.value.trim();
      if (!bus) return;
      text.value = [...text.value.split("\n").filter(Boolean), bus].join("\n");
      text.dispatchEvent(new Event("input"));
      pick.value = "";
    };
    pick.onkeydown = e => { if (e.key === "Enter") { e.preventDefault(); add(); } };
    return el("div", { className: "input" }, text, el("div", { className: "row" }, pick, known, el("button", { type: "button", onclick: add }, T("choose"))));
  }
};
function field(s, input, label, help, extra) {
  const id = "f-" + s.key;
  return el("div", { className: "field" + (edits.has(s.key) ? " changed" : "") + (s.kind === "vehicles" ? " wide" : "") },
    el("div", {}, el("label", { htmlFor: id }, label), el("p", { id: "h-" + s.key }, help)),
    el("div", { className: "input" }, input, el("span", { className: "error", id: "e-" + s.key, role: "alert" }, problems.get(s.key) || ""), extra));
}
const attrs = key => ({ id: "f-" + key, "aria-describedby": `h-${key} e-${key}` });
function settingField(s) {
  const [label, help] = s[lang];
  const when = s.applies === "live" ? " " + T("live") : s.applies === "world" ? " " + T("world") : "";
  let back = null;
  if (s.kind !== "password" && s.key !== "map" && String(value(s.key)).toLowerCase() !== s.default.toLowerCase()) {
    const v = s.kind === "flag" ? T(s.default === "1" ? "on" : "off") : s.default || T("emptyValue");
    back = el("button", { type: "button", className: "link", onclick: () => { edit(s, s.default); redraw(s.key); } }, T("standard", { v }));
    back.setAttribute("aria-label", `${label}: ${T("standard", { v })}`);
  }
  return field(s, FIELDS[s.kind](s, attrs(s.key)), label, help + when, back);
}
function programFields() {
  const st = state.settings, root = { key: "root", kind: "text", empty: false }, auto = { key: "restart", kind: "flag" };
  const input = FIELDS.text(root, attrs("root"));
  const find = el("button", { type: "button", onclick: async () => {
    find.disabled = true;
    try { input.value = (await api("/api/find-root", {})).root; edit(root, input.value); }
    catch (e) { problems.set("root", e.message); mark("root"); problems.delete("root"); }
    find.disabled = false;
  } }, T("findRoot"));
  const said = el("span", { className: st.root_ok ? "muted" : "bad" }, st.root_ok ? T("rootOk") : T("rootBad", { list: st.root_missing.join(", ") }));
  const file = el("input", { ...attrs("icon"), type: "file", accept: "image/png", onchange: async () => {
    const f = file.files[0];
    if (f) sendIcon(f.size >= 256 << 10 || f.type !== "image/png" ? null : f);
  } });
  const picture = state.has_icon ? el("img", { className: "icon", alt: "" }) : null;
  if (picture) fetch("/api/icon", { headers: { "X-Token": TOKEN } }).then(r => r.blob()).then(b => { picture.src = URL.createObjectURL(b); }).catch(() => {});
  const drop = state.has_icon ? el("button", { type: "button", className: "link", onclick: () => sendIcon(new Blob([])) }, T("removeIcon")) : null;
  return [
    field(root, el("div", { className: "row" }, input, find), T("root"), T("rootHelp"), said),
    field(auto, FIELDS.flag(auto, attrs("restart")), T("auto"), T("autoHelp")),
    field({ key: "icon" }, file, T("icon"), T("iconHelp"), el("div", { className: "row" }, picture, drop))
  ];
}
async function sendIcon(blob) {
  try {
    if (!blob) throw new Error(T("iconBig"));
    await api("/api/icon", blob);
    await refresh();
    drawSettings();
  } catch (e) { $("e-icon").textContent = e.message; }
}
// (found with or without its accents: `onibus` is `Ônibus`)
const plain = t => t.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
function drawSettings() {
  if (!catalog || !state) return;
  const word = plain($("find").value.trim()), advanced = $("advanced").checked;
  const fits = s => !word || [s.key, ...s.en, ...s.pt, ...(s.words || [])].some(t => plain(t).includes(word));
  let shown = 0, hidden = 0;
  const sections = [];
  const section = (title, fields) => sections.push(el("section", { className: "card" }, el("fieldset", {}, el("legend", {}, title), ...fields)));
  if (!word) section(T("program"), programFields());
  for (const g of catalog.groups) {
    const list = catalog.settings.filter(s => s.group === g.id && fits(s));
    // (a search looks in all of them; one that was changed is never hidden)
    const seen = list.filter(s => advanced || word || !s.advanced || edits.has(s.key));
    shown += seen.length;
    hidden += list.length - seen.length;
    if (seen.length) section(g[lang], seen.map(settingField));
  }
  $("form").replaceChildren(...sections);
  $("form").style.cssText = "display:flex;flex-direction:column;gap:18px";
  $("found").textContent = word ? (shown ? T("found", { n: shown }) : T("none")) : hidden ? T("more", { n: hidden }) : "";
  for (const key of problems.keys()) mark(key);
}
function redraw(key) { drawSettings(); mark(key); $("f-" + key)?.focus(); }
async function readWeathers() {
  weathers = await api("/api/weathers").then(v => v.weathers, () => []);
  $("w-sel").replaceChildren(...weathers.map(w => el("option", { value: w }, weatherName(w))));
}
$("find").oninput = drawSettings;
$("advanced").checked = stored("advanced") === "1";
$("advanced").onchange = () => { store("advanced", $("advanced").checked ? "1" : "0"); drawSettings(); };
$("form").onsubmit = e => { e.preventDefault(); if (edits.size) $("save").click(); };
$("discard").onclick = () => { edits.clear(); problems.clear(); drawSettings(); $("savebar").hidden = true; $("find").focus(); };
$("save").onclick = async () => {
  const first = [...problems.keys()][0];
  if (first) return $("f-" + first)?.focus();
  const program = {}, cfg = {};
  for (const [k, v] of edits) {
    if (k === "root") program.root = v; else if (k === "restart") program.restart = v === "1"; else cfg[k] = v ?? "";
  }
  try {
    if (Object.keys(program).length) await api("/api/settings", program);
    // (another OMSI 2 folder has other weathers and buses)
    if (program.root !== undefined) { buses = null; await readWeathers(); }
    const r = Object.keys(cfg).length || !state.server_cfg_exists ? await api("/api/server-cfg", cfg) : { live: [] };
    const applied = state.status.running && r.live.length;
    edits.clear();
    await refresh();
    drawSettings();
    $("savebar").hidden = true;
    $("found").textContent = T(applied ? "savedLive" : "saved");
  } catch (e) {
    // (the server names the setting it did not take: `key: why`)
    const [, key, why] = /^([a-z_]+): (.*)$/.exec(e.message) || [];
    if (key && $("f-" + key)) { $("e-" + key).textContent = why; $("f-" + key).focus(); } else note(e.message);
  }
};
window.addEventListener("beforeunload", e => { if (edits.size) e.preventDefault(); });

// ---- the console ------------------------------------------------------------------------
let shownLog = "";
function showLog(now) {
  if (!state || $("log-panel").hidden) return;
  const text = state.lines.join("\n"), log = $("log");
  if (text !== shownLog) { shownLog = text; log.textContent = text; now = true; }
  if (now && $("follow").checked) log.scrollTop = log.scrollHeight;
}
$("cmds").replaceChildren(...COMMANDS.map(c => el("option", { value: c })));
const typed = [];
let at = 0;
$("cmd").onkeydown = e => {
  const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
  if (!step || !typed.length || ($("cmd").value && !typed.includes($("cmd").value))) return;
  e.preventDefault();
  at = Math.max(0, Math.min(typed.length, at + step));
  $("cmd").value = typed[at] || "";
};
$("cmd-form").onsubmit = async e => {
  e.preventDefault();
  const line = $("cmd").value.trim();
  if (!line) return;
  try {
    if (!state.status.running) throw new Error(T("noCommand"));
    await api("/api/command", { line });
    if (typed.at(-1) !== line && !/password/i.test(line)) typed.push(line);
    at = typed.length;
    $("cmd").value = $("cmd-note").textContent = "";
    setTimeout(refresh, 300);
  } catch (err) { $("cmd-note").textContent = err.message; }
};

// ---- the buttons and the clockwork --------------------------------------------------------
async function refresh() {
  try { state = await api("/api/state"); showState(); if (!$("form").childElementCount) drawSettings(); } catch (e) { note(e.message); }
}
async function refreshLive() { try { live = await api("/api/live"); showLive(); } catch { /* said by refresh */ } }
async function act(path) { try { note(""); const p = api(path, {}); setTimeout(refresh, 200); await p; } catch (e) { return note(e.message); } await refresh(); }
async function sure(question, verb) {
  const n = live?.server?.players || 0;
  return !n || await ask(T(question, { n }), T(verb), false) !== null;
}
$("start").onclick = () => act("/api/start");
$("stop").onclick = async () => { if (await sure("stopAsk", "stop")) act("/api/stop"); };
$("restart").onclick = $("apply-restart").onclick = async () => { if (await sure("restartAsk", "restart")) act("/api/restart"); };
$("apply-world").onclick = async () => { try { await api("/api/command", { line: "restart" }); } catch (e) { note(e.message); } refresh(); };
$("w-apply").onclick = () => { if ($("w-sel").value) op({ op: "weather", file: $("w-sel").value }); };
$("say").onclick = () => { const text = $("say-in").value.trim(); if (text) { op({ op: "say", text }); $("say-in").value = ""; } };
$("say-in").onkeydown = e => { if (e.key === "Enter") $("say").click(); };
$("t-set").onclick = () => {
  const m = /^(\d\d):(\d\d)/.exec($("t-in").value);
  if (m) op({ op: "clock", seconds: +m[1] * 3600 + +m[2] * 60 });
};
document.querySelectorAll("[data-t]").forEach(e => english.set(e.dataset.t, e.textContent));
function speak() {
  document.documentElement.lang = lang === "pt" ? "pt-BR" : "en";
  document.querySelectorAll("[data-t]").forEach(e => { e.textContent = T(e.dataset.t); });
  $("lang").value = lang;
  problems.clear();
  drawSettings();
  if (state) showState();
  if (live) showLive();
}
$("lang").onchange = () => { lang = $("lang").value; store("lang", lang); speak(); };
open("home");
speak();
Promise.all([api("/api/catalog").then(c => { catalog = c; }), readWeathers()])
  .then(refresh).then(refreshLive).catch(e => note(e.message));
setInterval(refresh, 1500);
setInterval(refreshLive, 3000);
