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
    findPlayer: "Find a player", noMatch: "Nobody by that name.", offlinePeople: "Start the server to see its players and chat.",
    manage: "Open", joining: "joining", driving: "driving", on_foot: "on foot", aboard: "a passenger", admin: "admin", moderator: "moderator",
    lineOf: "line {v}", onlineFor: "here for {v}", muted: "voice silenced",
    repair: "Repair", refuel: "Refuel", wash: "Wash", unstick: "Free a stuck bus", mute: "Silence the voice", unmute: "Allow the voice",
    run: "Until the server restarts", day: "1 day", week: "7 days", month: "30 days", good: "For good",
    until: "until {v}", from: "every server of yours", here: "this server", by: "by {v}", nobodyWrote: "Nobody has written yet.", noHistory: "Nothing yet.",
    did_kick: "Kicked", did_ban: "Banned until the restart", did_hwban: "Banned", did_unban: "Lifted a ban", did_say: "To everybody", did_tell: "To",
    did_service: "Service:", did_unstick: "Freed the bus of", did_vmute: "Silenced the voice of", did_vunmute: "Allowed the voice of",
    did_clock: "Clock", did_weather: "Weather",
    applied: "done", pending: "sent", queued: "waiting", rejected: "refused", unreadChat: "new",
    offline: "Start the server to change these.", sent: "Sent.", noPlayers: "No players connected.",
    player: "Player", vehicle: "Bus", line: "Line", online: "Online", kick: "Kick", ban: "Ban", unban: "Unban",
    unbanAsk: "Let {name} in again?",
    tabMods: "Mods", modsWait: "Waiting for you", modsHelp: "Buses players brought that this server does not have. Nobody else gets one before you approve it.",
    modsDone: "Approved and refused", noMods: "Nothing is waiting.", noModsDone: "Nothing yet.", approve: "Approve", refuse: "Refuse", author: "Author", unknown: "not named", size: "Size", sentBy: "Driven by",
    refuseAsk: "Refuse {name}? It is deleted here and not taken again.", approved: "approved", refused: "refused", did_mod: "Mod:",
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
    findPlayer: "Procurar um jogador", noMatch: "Ninguém com esse nome.", offlinePeople: "Ligue o servidor pra ver os jogadores e o chat.",
    tabChat: "Chat", chatTitle: "Chat da sessão", history: "O que os admins fizeram", noBans: "Ninguém está banido.", close: "Fechar",
    gone: "Este jogador saiu.", tell: "Mensagem que só este jogador lê", help: "Ações", away: "Mandar embora",
    banLong: "Quanto dura um banimento", banAll: "Em todos os meus servidores",
    manage: "Abrir", joining: "entrando", driving: "dirigindo", on_foot: "a pé", aboard: "de passageiro", admin: "admin", moderator: "moderador",
    lineOf: "linha {v}", onlineFor: "aqui há {v}", muted: "voz silenciada",
    repair: "Consertar", refuel: "Abastecer", wash: "Lavar", unstick: "Soltar ônibus preso", mute: "Silenciar a voz", unmute: "Liberar a voz",
    run: "Até o servidor reiniciar", day: "1 dia", week: "7 dias", month: "30 dias", good: "Pra sempre",
    until: "até {v}", from: "todos os seus servidores", here: "este servidor", by: "por {v}", nobodyWrote: "Ninguém escreveu ainda.", noHistory: "Nada ainda.",
    did_kick: "Expulsou", did_ban: "Baniu até reiniciar", did_hwban: "Baniu", did_unban: "Tirou um banimento", did_say: "Pra todos", did_tell: "Pra",
    did_service: "Serviço:", did_unstick: "Soltou o ônibus de", did_vmute: "Silenciou a voz de", did_vunmute: "Liberou a voz de",
    did_clock: "Relógio", did_weather: "Clima",
    applied: "feito", pending: "enviado", queued: "esperando", rejected: "recusado", unreadChat: "novas",
    offline: "Ligue o servidor pra mudar isto.", sent: "Enviado.", noPlayers: "Nenhum jogador conectado.",
    player: "Jogador", vehicle: "Ônibus", line: "Linha", online: "Online", kick: "Expulsar", ban: "Banir", unban: "Desbanir",
    unbanAsk: "Deixar {name} entrar de novo?",
    tabMods: "Mods", modsWait: "Esperando você", modsHelp: "Ônibus que os jogadores trouxeram e este servidor não tem. Ninguém mais recebe nenhum antes de você aprovar.",
    modsDone: "Aprovados e recusados", noMods: "Nada esperando.", noModsDone: "Nada ainda.", approve: "Aprovar", refuse: "Recusar", author: "Autor", unknown: "sem nome", size: "Tamanho", sentBy: "Quem dirige",
    refuseAsk: "Recusar {name}? Ele é apagado daqui e não é aceito de novo.", approved: "aprovado", refused: "recusado", did_mod: "Mod:",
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
  "timings on", "timings report", "tps", "reload", "restart", "restart server",
  "update", "update install", "update back", "stop"];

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
    document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
    if (on && focus) t.focus();
  }
  if (id === "log-panel") showLog(true);
  if (id === "chat") { read = said.at(-1)?.seq || 0; showChat(true); }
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
  const why = said => on ? "" : live.running ? live.error || "" : T(said);
  if ($("ctl-note").dataset.sent !== "1") put("ctl-note", why("offline"));
  put("people-note", why("offlinePeople"));
  put("chat-note", why("offlinePeople"));
  if ($("mods-note").dataset.sent !== "1") put("mods-note", why("offline"));
  showPlayers(on ? live.players || [] : [], on);
  showBans(on ? live.bans || [] : []);
  showMods(on ? live.mods || [] : [], on);
  showPlayer();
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
const put = (id, text) => { if ($(id).textContent !== text) $(id).textContent = text; };
const day = s => new Date(s * 1000).toLocaleString(lang === "pt" ? "pt-BR" : "en-GB", { dateStyle: "short", timeStyle: "short" });
// (`web#1 (127.0.0.1)`: this very page; the address says nothing here)
const byWhom = a => a.replace(/ \([\d.:a-f]+\)$/i, "");
const pingOf = p => p.ping_ms != null && `${p.ping_ms} ms`;
const busName = v => (v || "").split(/[\\/]/).pop().replace(/\.(bus|ovh)$/i, "");
// `box` drawn again only when what it shows changed, the button that had the focus keeping it.
function drawIn(box, sign, make) {
  sign = lang + JSON.stringify(sign);
  if (box.dataset.sign === sign) return;
  box.dataset.sign = sign;
  const key = box.contains(document.activeElement) ? document.activeElement.dataset.key : null;
  box.replaceChildren(...make());
  if (key) [...box.querySelectorAll("[data-key]")].find(b => b.dataset.key === key)?.focus();
}
const action = (verb, name, key, onclick, cls) => el("button", { className: cls || "", onclick, "data-key": key, "aria-label": `${T(verb)}: ${name}` }, T(verb));
function showPlayers(players, on) {
  put("n-players", players.length ? `(${players.length})` : "");
  const q = $("who").value.trim().toLowerCase();
  const rows = players.filter(p => `${p.name} #${p.id}`.toLowerCase().includes(q)).map(p => [p.id, p.conn, p.name,
    [p.admin && T(p.admin), p.voice_muted && T("muted"), pingOf(p)].filter(Boolean).join(", "), p.state === "driving" ? busName(p.vehicle) : T(p.state),
    [p.line, p.tour].filter(Boolean).join(" / ") || "-", seconds(p.online_secs)]);
  drawIn($("players"), [on, players.length, rows], () => rows.length
    ? [table([T("player"), T("vehicle"), T("line"), T("online"), ""], rows.map(([id, conn, name, tags, ...cells]) =>
      [el("span", {}, name, " ", el("small", { className: "muted" }, `#${id}${tags ? " · " + tags : ""}`)), ...cells,
        [action("manage", name, `p${id}#${conn}`, () => openPlayer({ id, conn, name }))]]))]
    : on ? [el("p", { className: "muted" }, T(players.length ? "noMatch" : "noPlayers"))] : []);
}
function showBans(bans) {
  $("ban-none").hidden = bans.length > 0;
  drawIn($("bans"), bans, () => !bans.length ? [] : [table(null, bans.map(b => [b.name,
    [b.reason, b.until ? T("until", { v: day(b.until) }) : T("good"), T(b.scope === "all" ? "from" : "here"), T("by", { v: byWhom(b.by) })].filter(Boolean).join(" · "),
    [action("unban", b.name, "b" + b.id, async () => {
      if (await ask(T("unbanAsk", { name: b.name }), T("unban"))) op({ op: "unban", id: b.id }, "people-note");
    })]]))]);
}

// The mods players sent: an admin's word on each (`mods::vehicles::approval`).
function showMods(mods, on) {
  const wait = mods.filter(m => m.ok == null), done = mods.filter(m => m.ok != null);
  put("n-mods", wait.length ? `(${wait.length})` : "");
  const word = (m, ok) => action(ok ? "approve" : "refuse", busName(m.bus), `m${ok}${m.id}`, async () => {
    if (ok || await ask(T("refuseAsk", { name: busName(m.bus) }), T("refuse"))) op({ op: "mod", id: m.id, ok }, "mods-note");
  }, ok ? "go" : "");
  const what = m => el("span", {}, busName(m.bus), " ", el("small", { className: "muted" }, `${m.bus} · ${m.id.slice(3, 15)}`));
  const rows = (list, last, acts) => [table([T("vehicle"), T("author"), T("size"), last, ""], list.map(m => [what(m),
    [m.author || T("unknown"), m.link].filter(Boolean).join(" · "), m.bytes ? `${Math.max(1, Math.round(m.bytes / 1e6))}\u00a0MB` : "-",
    m.ok == null ? m.from.join(", ") || "-" : `${T(m.ok ? "approved" : "refused")}, ${T("by", { v: byWhom(m.by) })}`, acts(m)]))];
  const none = text => on ? [el("p", { className: "muted" }, T(text))] : [];
  drawIn($("mods-wait"), [on, wait], () => wait.length ? rows(wait, T("sentBy"), m => [word(m, true), word(m, false)]) : none("noMods"));
  drawIn($("mods-done"), [on, done], () => done.length ? rows(done, "", m => [word(m, !m.ok)]) : none("noModsDone"));
}

// ---- one player ---------------------------------------------------------------------------
let picked = null;
function openPlayer(p) {
  picked = p;
  for (const id of ["pl-text", "pl-reason"]) $(id).value = "";
  $("pl-all").checked = false;
  put("pl-note", "");
  $("pl-long").replaceChildren(...["run", "day", "week", "month", "good"].map(k => new Option(T(k), k)));
  $("pl-long").onchange();
  showPlayer();
  $("player").showModal();
}
function showPlayer() {
  if (!picked) return;
  const p = live.players?.find(p => p.id === picked.id && p.conn === picked.conn);
  put("pl-name", picked.name);
  $("pl-gone").hidden = !!p;
  put("pl-facts", !p ? "" : [`#${p.id}`, p.admin && T(p.admin), T(p.state), busName(p.vehicle), p.line && T("lineOf", { v: p.line }),
    T("onlineFor", { v: seconds(p.online_secs) }), p.voice_muted && T("muted"), pingOf(p)].filter(Boolean).join(" · "));
  const tag = `${picked.id}#${picked.conn}`;
  const orders = [["repair", `service repair ${tag}`], ["refuel", `service refuel ${tag}`], ["wash", `service wash ${tag}`], ["unstick", `unstick ${tag}`],
    p?.voice_muted ? ["unmute", `vunmute ${tag}`] : ["mute", `vmute ${tag}`]];
  drawIn($("pl-help"), [orders, !!p], () => orders.map(([verb, line], i) => {
    const b = action(verb, picked.name, "h" + i, () => order(line));
    b.disabled = !p;
    return b;
  }));
  for (const b of [...$("pl-tell").querySelectorAll("button"), $("pl-kick"), $("pl-ban")]) b.disabled = !p;
}
async function order(line) {
  try { await api("/api/command", { line }); put("pl-note", T("sent")); setTimeout(refreshLive, 900); }
  catch (e) { put("pl-note", e.message); }
}
$("pl-close").onclick = () => $("player").close();
$("player").onclose = () => { picked = null; };
$("pl-long").onchange = () => { $("pl-all").disabled = $("pl-long").value === "run"; if ($("pl-all").disabled) $("pl-all").checked = false; };
$("pl-tell").onsubmit = e => {
  e.preventDefault();
  const text = $("pl-text").value.trim();
  if (text && picked) { op({ op: "tell", target: target(), text }, "pl-note"); $("pl-text").value = ""; }
};
const target = () => ({ id: picked.id, conn: picked.conn });
$("pl-kick").onclick = () => op({ op: "kick", target: target(), reason: $("pl-reason").value.trim() }, "pl-note");
$("pl-ban").onclick = () => {
  const long = $("pl-long").value, reason = $("pl-reason").value.trim(), hours = { day: 24, week: 168, month: 720 }[long];
  op(long === "run" ? { op: "ban", target: target(), reason }
    : { op: "hwban", target: target(), reason, scope: $("pl-all").checked ? "all" : "session", ...(hours ? { hours } : {}) }, "pl-note");
};
$("who").oninput = () => { if (live) showLive(); };

// ---- the chat and the admins' record --------------------------------------------------------
let said = [], read = 0, ops = [];
async function refreshSaid() {
  if (!state?.status.running) { if (said.length || ops.length) { said = []; ops = []; read = 0; showChat(); showHistory(); } return; }
  try {
    const v = await api("/api/said?after=" + (said.at(-1)?.seq || 0));
    ops = v.ops || [];
    // (two looks may be under way at once: a line is taken in once)
    const last = said.at(-1)?.seq || 0, more = (v.chat || []).filter(l => l.seq > last);
    if (more.length) said = [...said, ...more].slice(-300);
    showChat();
    showHistory();
  } catch { /* said beside the players */ }
}
function showChat(now) {
  const box = $("chat-lines"), open = !$("chat").hidden && !document.hidden;
  if (open) read = said.at(-1)?.seq || 0;
  const fresh = said.filter(l => l.seq > read && l.id != null).length;
  put("n-chat", fresh ? `(${fresh} ${T("unreadChat")})` : "");
  // (at its end it follows the new lines; somebody reading further up stays there)
  const end = now || box.scrollHeight - box.scrollTop - box.clientHeight < 40;
  drawIn(box, [said.length, said.at(-1)?.seq, !!live?.running], () => said.length ? said.map(l => el("li", {},
    el("time", {}, day(l.at).split(/,? /).pop()), " ",
    l.id == null ? el("b", {}, l.name) : el("button", { className: "link", "data-key": "c" + l.seq, onclick: () => {
      const p = live?.players?.find(p => p.id === l.id && p.name === l.name);
      openPlayer(p || { id: l.id, conn: -1, name: l.name });
    } }, l.name), " ", el("span", {}, l.text)))
    : live?.running ? [el("li", { className: "muted" }, T("nobodyWrote"))] : []);
  if (end) box.scrollTop = box.scrollHeight;
}
// An operation in words: `Kicked Lukas (#3): afk`. One without words of its own, as recorded.
function deed(o) {
  const verb = "did_" + o.op, texts = ["say", "tell", "kick", "ban", "hwban"];
  if (!TEXT.en[verb]) return o.summary;
  const rest = texts.includes(o.op) ? o.summary.split(": ").slice(1).join(": ") : o.target_name ? "" : o.summary.split(" ").slice(1).join(" ");
  const kind = o.op === "service" ? T(o.summary.split(" ")[1]) : "";
  return [T(verb), kind, o.target_name].filter(Boolean).join(" ") + (rest ? ": " + rest : "");
}
function showHistory() {
  drawIn($("history"), ops, () => ops.length
    ? [table(null, [...ops].reverse().map(o => [day(o.at), byWhom(o.actor),
      deed(o),
      el("span", { className: o.status === "rejected" ? "bad" : "" }, T(o.status), o.status === "rejected" && o.message ? `: ${o.message}` : "")]))]
    : [el("p", { className: "muted" }, T("noHistory"))]);
}
// A question on the page itself (the app's window shows no browser dialogs).
function ask(text, yes) {
  $("ask-text").textContent = text;
  $("ask-yes").textContent = yes;
  const d = $("ask");
  d.returnValue = "";
  d.showModal();
  $("ask-yes").focus();
  return new Promise(done => { d.onclose = () => done(d.returnValue === "yes"); });
}
// An operation, and what the server made of it a moment later, in the note `where`.
async function op(body, where = "ctl-note") {
  const n = $(where);
  n.dataset.sent = "1";
  try {
    const { op: { id } } = await api("/api/op", body);
    put(where, T("sent"));
    for (let i = 0; i < 6; i++) {
      await new Promise(r => setTimeout(r, 400));
      await refreshSaid();
      const o = ops.find(o => o.id === id);
      if (o?.status === "rejected") { put(where, `${T("rejected")}: ${o.message}`); break; }
      if (o && o.status !== "queued") break;
    }
    setTimeout(refreshLive, 700);
  } catch (e) { put(where, e.message); }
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
  return !n || await ask(T(question, { n }), T(verb));
}
$("start").onclick = () => act("/api/start");
$("stop").onclick = async () => { if (await sure("stopAsk", "stop")) act("/api/stop"); };
$("restart").onclick = $("apply-restart").onclick = async () => { if (await sure("restartAsk", "restart")) act("/api/restart"); };
$("apply-world").onclick = async () => { try { await api("/api/command", { line: "restart" }); } catch (e) { note(e.message); } refresh(); };
$("w-apply").onclick = () => { if ($("w-sel").value) op({ op: "weather", file: $("w-sel").value }); };
$("say-form").onsubmit = e => {
  e.preventDefault();
  const text = $("say-in").value.trim();
  if (text) { op({ op: "say", text }, "chat-note"); $("say-in").value = ""; }
};
$("t-set").onclick = () => {
  const m = /^(\d\d):(\d\d)/.exec($("t-in").value);
  if (m) op({ op: "clock", seconds: +m[1] * 3600 + +m[2] * 60 });
};
document.querySelectorAll("[data-t]").forEach(e => english.set(e.dataset.t, e.textContent));
function speak() {
  document.documentElement.lang = lang === "pt" ? "pt-BR" : "en";
  document.querySelectorAll("[data-t]").forEach(e => { e.textContent = T(e.dataset.t); });
  $("who").placeholder = T("findPlayer");
  $("who").setAttribute("aria-label", T("findPlayer"));
  $("lang").value = lang;
  problems.clear();
  drawSettings();
  if (state) showState();
  if (live) { showLive(); showChat(); showHistory(); }
}
$("lang").onchange = () => { lang = $("lang").value; store("lang", lang); speak(); };
open("home");
speak();
Promise.all([api("/api/catalog").then(c => { catalog = c; }), readWeathers()])
  .then(refresh).then(refreshLive).then(refreshSaid).catch(e => note(e.message));
setInterval(refresh, 1500);
setInterval(refreshLive, 3000);
setInterval(refreshSaid, 2000);
