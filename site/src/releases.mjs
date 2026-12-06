// Releases, downloads and issues as HTML, written when the site is built from the data src/github.mjs
// read. The pages open complete; static/js/dynamic.js only asks GitHub in the background whether
// something newer is out, and redraws when it is.

import { PLATFORMS, REPO } from "./config.mjs";
import { esc } from "./md.mjs";
import { u } from "./layout.mjs";
import { OS_ICONS } from "./os-icons.mjs";
import { UI_ICONS } from "./ui-icons.mjs";

export const DL_ICON = `<svg class="dl-ico" viewBox="0 0 512 512" width="16" height="16" aria-hidden="true" fill="currentColor"><path d="M210.731,386.603c24.986,25.002,65.508,25.015,90.51,0.029c0.01-0.01,0.019-0.019,0.029-0.029l68.501-68.501 c7.902-8.739,7.223-22.230-1.516-30.132c-8.137-7.357-20.527-7.344-28.649,0.03l-62.421,62.443l0.149-329.109 C277.333,9.551,267.782,0,256,0l0,0c-11.782,0-21.333,9.551-21.333,21.333l-0.192,328.704L172.395,288 c-8.336-8.330-21.846-8.325-30.176,0.011c-8.330,8.336-8.325,21.846,0.011,30.176L210.731,386.603z"/><path d="M490.667,341.333L490.667,341.333c-11.782,0-21.333,9.551-21.333,21.333V448c0,11.782-9.551,21.333-21.333,21.333H64 c-11.782,0-21.333-9.551-21.333-21.333v-85.333c0-11.782-9.551-21.333-21.333-21.333l0,0C9.551,341.333,0,350.885,0,362.667V448 c0,35.346,28.654,64,64,64h384c35.346,0,64-28.654,64-64v-85.333C512,350.885,502.449,341.333,490.667,341.333z"/></svg>`;

export const mb = (n) => (n < 1048576 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1048576).toFixed(0)} MB`);
export const date = (s) => new Date(s).toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });
const ver = (tag) => tag.replace(/^v/, "");

export function newer(a, b) {
  const x = ver(a).split(".").map(Number), y = ver(b).split(".").map(Number);
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}
export const byVersion = (a, b) => (newer(a.tag_name, b.tag_name) ? -1 : newer(b.tag_name, a.tag_name) ? 1 : 0);

export const latestStable = (gh) => gh?.releases.find((r) => r.tag_name === gh.latest) || null;
export const latestBeta = (gh) => gh?.releases.filter((r) => r.prerelease && newer(r.tag_name, gh.latest)).sort(byVersion)[0] || null;

export function asset(rel, p) {
  const v = ver(rel.tag_name);
  const find = (n) => (rel.assets || []).find((a) => a.name === n);
  const zip = find(`openOMSI-${v}-${p.key}.${p.ext || "zip"}`);
  const setup = p.setup && find(`openOMSI-${v}-${p.key}${p.setup}`);
  return { main: setup || zip, zip: setup && zip ? zip : null };
}

// ---- home: one big button per system (CSS shows the visitor's, see theme.js), the others listed
export function homeDownload(gh) {
  const rel = latestStable(gh);
  if (!rel) return { version: "", button: `<a class="btn primary wide hero-dl" data-for="any" href="${u("download/")}">Download</a>`, info: "", others: "", notes: `<p class="muted">The release notes are on <a href="https://github.com/${REPO}/releases">GitHub</a>.</p>` };
  const v = ver(rel.tag_name);
  const buttons = [`<a class="btn primary wide hero-dl" data-for="any" href="${u("download/")}">Download ${esc(v)}</a>`];
  const others = [];
  for (const p of PLATFORMS) {
    const a = asset(rel, p).main;
    if (!a) continue;
    buttons.push(`<a class="btn primary wide hero-dl" data-for="${esc(p.os)}" href="${esc(a.browser_download_url)}" title="${esc(a.name)}">${OS_ICONS[p.name] || ""}Download for ${esc(p.name)} (${esc(p.arch)})</a>`);
    others.push(`<li data-os="${esc(p.os)}"><a href="${esc(a.browser_download_url)}">${OS_ICONS[p.name] || ""}${esc(p.name)} ${esc(p.arch)}</a><span class="num">${mb(a.size)}</span></li>`);
  }
  return {
    version: `Latest release ${esc(v)}`,
    button: buttons.join(""),
    info: `Version ${esc(v)}, ${date(rel.published_at)}`,
    others: others.join(""),
    notes: rel.body_html || `<p class="muted">No notes.</p>`,
  };
}

// ---- the Download button in the top bar: a menu with the build for the visitor's system (CSS picks
// it, see theme.js), Windows for everyone, and the pages with every file and the release notes
export function headerDownload(gh) {
  const rel = latestStable(gh);
  if (!rel) return "";
  const v = ver(rel.tag_name);
  const gets = [];
  for (const p of PLATFORMS) {
    const a = asset(rel, p).main;
    if (!a) continue;
    gets.push(`<a class="dlm-get" data-for="${esc(p.os)}" href="${esc(a.browser_download_url)}" title="${esc(a.name)}">${OS_ICONS[p.name] || ""}<span><b>${esc(p.name)} ${esc(p.arch)}</b><small><span class="dlm-you">Your system · </span>${mb(a.size)}</small></span></a>`);
  }
  if (!gets.length) return "";
  return `<p class="dlm-head"><b>openOMSI ${esc(v)}</b><span>${date(rel.published_at)}</span></p>
        <div class="dlm-gets">${gets.join("")}</div>
        <div class="dlm-sep"></div>
        <a class="dlm-link" href="${u("download/")}"><b>All downloads</b><small>Every system, the beta and the server</small></a>
        <a class="dlm-link" href="${u("releases/")}"><b>Releases</b><small>What changed in each version</small></a>`;
}

// ---- download page: a table with one column per system, its builds one under another
export function downloadTable(rel, list, ids = "") {
  const cols = [];
  for (const p of list) {
    let c = cols.find((x) => x.name === p.name);
    if (!c) cols.push(c = { name: p.name, items: [] });
    c.items.push(p);
  }
  const rows = Math.max(...cols.map((c) => c.items.length));
  const cell = (p, span = 1) => {
    if (!p) return `<div class="dl-cell empty"></div>`;
    const a = asset(rel, p);
    const ext = a.main ? a.main.name.match(/\.[a-z0-9]+$/)[0] : "";
    return `<div class="dl-cell${span > 1 ? ` span${span}` : ""}" data-os="${esc(p.os || "")}"><p class="dl-arch">${esc(p.arch)}<span class="yours">Your system</span></p>
      <p class="dl-note">${esc(p.note)}</p>
      <div class="dl-actions">${a.main ? `<a class="btn dl-main" href="${esc(a.main.browser_download_url)}" download>${DL_ICON}Download ${esc(ext)}<span class="dl-size">${mb(a.main.size)}</span></a>` : `<span class="muted">Not in this release</span>`}${a.zip ? `<a class="btn dl-alt" href="${esc(a.zip.browser_download_url)}" download>Portable .zip<span class="dl-size">${mb(a.zip.size)}</span></a>` : ""}</div></div>`;
  };
  return `<div class="dl-table dl-c${cols.length} dl-r${rows}">${cols.map((c) => `<div class="dl-col"${ids ? ` id="${ids}-${c.name.toLowerCase()}"` : ""}><div class="dl-head">${OS_ICONS[c.name] || ""}<span>${esc(c.name)}</span></div>${c.items.map((p, k) => cell(p, k === c.items.length - 1 ? rows - k : 1)).join("")}</div>`).join("")}</div>`;
}
export function downloadLine(rel, beta) {
  return `${beta ? "Latest beta" : "Stable"} <b>${esc(ver(rel.tag_name))}</b> · ${date(rel.published_at)} · <a href="${u(`releases/${beta ? "beta/" : ""}`)}">release notes</a>`;
}

// ---- the release list: the newest 15 with their notes in the page, older ones on request
export const NOTES_IN_PAGE = 15;
// a release called "openOMSI 0.3.52" says nothing the version does not
const relName = (r) => {
  const n = (r.name || "").trim();
  return n && n !== r.tag_name && n.replace(/^openOMSI\s+v?/i, "") !== ver(r.tag_name) ? n : "";
};
// the files of a release; static/js/dynamic.js draws the same for older releases it loads
export const FILE_ICON = `<svg class="asset-ico" viewBox="0 0 512 512" width="13" height="13" aria-hidden="true" fill="currentColor"><path d="M320,170.667h139.52c-7.448-19.736-19.019-37.656-33.941-52.565l-74.325-74.368c-14.927-14.905-32.852-26.468-52.587-33.92v139.52C298.667,161.115,308.218,170.667,320,170.667z"/><path d="M468.821,213.333H320c-35.346,0-64-28.654-64-64V0.512C252.565,0.277,249.131,0,245.653,0h-96.32C90.452,0.071,42.737,47.786,42.667,106.667v298.667C42.737,464.214,90.452,511.93,149.333,512h213.333c58.881-0.07,106.596-47.786,106.667-106.667V223.68C469.333,220.203,469.056,216.768,468.821,213.333z"/></svg>`;
export function releaseFiles(assets) {
  if (!assets || !assets.length) return "";
  return `<p class="rel-files-h">Files <span>${assets.length}</span></p><div class="assets">${assets.map((a) => `<a class="asset" href="${esc(a.browser_download_url)}">${FILE_ICON}<span>${esc(a.name)}</span><small>${mb(a.size)}</small></a>`).join("")}</div>`;
}
export function releaseList(gh, beta) {
  if (!gh) return `<p>The release list could not be read. <a href="https://github.com/${REPO}/releases">Releases on GitHub</a></p>`;
  const list = gh.releases.filter((r) => r.prerelease === beta).sort(byVersion);
  if (!list.length) return `<p class="muted">No ${beta ? "beta" : "stable"} release has been published yet.</p>`;
  const latest = beta ? list.findIndex((r) => newer(r.tag_name, gh.latest)) : list.findIndex((r) => r.tag_name === gh.latest);
  const tools = `<div class="rel-tools js-only"><label class="rel-find"><svg class="rel-find-ico" viewBox="0 0 511.786 511.786" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M213.382,426.694c49.214,0.064,96.923-16.963,134.976-48.171l127.275,127.253c8.475,8.185,21.98,7.95,30.165-0.525c7.984-8.267,7.984-21.373,0-29.641L378.545,348.337c74.545-91.24,61.011-225.636-30.229-300.181S122.68-12.855,48.135,78.385S-12.876,304.02,78.364,378.566C116.472,409.701,164.172,426.704,213.382,426.694z"/></svg><input type="search" placeholder="Find a version, e.g. ${esc(ver(list[Math.min(3, list.length - 1)].tag_name))}" aria-label="Find a version" autocomplete="off" spellcheck="false" data-rel-find></label><span class="rel-count" data-rel-count>${list.length} ${list.length === 1 ? "release" : "releases"}</span></div>
  <p class="rel-none muted" hidden>No version matches.</p>`;
  const items = list.map((r, i) => {
    const inPage = i < NOTES_IN_PAGE;
    const top = i === latest;
    const name = relName(r);
    const actions = top ? `<div class="rel-actions"><a class="btn primary" href="${u(beta ? "download/beta/" : "download/")}">${DL_ICON}Download ${esc(ver(r.tag_name))}</a><a class="btn quiet" href="https://github.com/${REPO}/releases/tag/${esc(r.tag_name)}">View on GitHub</a></div>` : "";
    return `<details class="rel${top ? " rel-top" : ""}${i >= NOTES_IN_PAGE ? " rel-old" : ""}" data-tag="${esc(r.tag_name)}" data-find="${esc(`${ver(r.tag_name)} ${name}`.toLowerCase())}"${inPage ? ' data-done="1"' : ""}${top ? " open" : ""}>
      <summary><span class="rel-tag">${esc(ver(r.tag_name))}</span>${top ? `<span class="label ok">${beta ? "Latest beta" : "Latest"}</span>` : ""}${name ? `<span class="rel-name">${esc(name)}</span>` : ""}<time datetime="${esc(r.published_at)}">${date(r.published_at)}</time><svg class="rel-chev" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="currentColor"><path d="M19.061,7.854a1.5,1.5,0,0,0-2.122,0l-4.586,4.585a.5.5,0,0,1-.707,0L7.061,7.854A1.5,1.5,0,0,0,4.939,9.975l4.586,4.586a3.5,3.5,0,0,0,4.95,0l4.586-4.586A1.5,1.5,0,0,0,19.061,7.854Z"/></svg></summary>
      <div class="rel-in">${actions}
      <div class="rel-body gh" data-body>${inPage ? r.body_html || `<p class="muted">No notes.</p>` : `<p class="muted">Loading…</p>`}</div>
      <div class="rel-files" data-assets>${inPage ? releaseFiles(r.assets) : ""}</div></div></details>`;
  }).join("\n");
  const more = list.length > NOTES_IN_PAGE ? `<button class="btn" id="rel-more" type="button">Show older releases (${list.length - NOTES_IN_PAGE})</button>` : "";
  return tools + items + more;
}

// ---- issues: open and closed in the page, the tabs and the filter only hide rows
// (static/js/dynamic.js draws the same row for an issue that is newer than the build)
export const issueState = (i) => (i.state === "open" ? { kind: "open", text: "Open" }
  : i.state_reason === "not_planned" ? { kind: "dropped", text: "Closed as not planned" }
  : i.state_reason === "duplicate" ? { kind: "dropped", text: "Closed as a duplicate" }
  : { kind: "closed", text: "Closed" });
export function issueRow(i) {
  const st = issueState(i);
  const labels = (i.labels || []).map((l) => `<span class="label"${/^[0-9a-f]{6}$/i.test(l.color) ? ` data-c="${esc(l.color)}"` : ""}>${esc(l.name)}</span>`).join(" ");
  const q = [i.title, `#${i.number}`, ...(i.labels || []).map((l) => l.name)].join(" ").toLowerCase();
  const n = i.comments || 0;
  return `<a class="issue-row" data-state="${esc(i.state)}" data-q="${esc(q)}" data-updated="${esc(i.updated_at)}" href="${u(`issues/?n=${i.number}`)}"><span class="st ${st.kind}" title="${st.text}">${UI_ICONS[st.kind]}<span class="vh">${st.text}: </span></span>
    <span class="issue-main"><span class="issue-title">${esc(i.title)}</span>${labels ? ` <span class="issue-labels">${labels}</span>` : ""}<span class="issue-meta">#${i.number} opened by ${esc(i.user?.login)} · updated ${date(i.updated_at)}</span></span>
    <span class="issue-count">${n ? `${UI_ICONS.comment}${n}<span class="vh"> comment${n > 1 ? "s" : ""}</span>` : ""}</span></a>`;
}
export function issueList(gh) {
  if (!gh?.issues) return `<p>The issue list could not be read. <a href="https://github.com/${REPO}/issues">Issues on GitHub</a></p>`;
  const all = [...gh.issues.open, ...gh.issues.closed].sort((a, b) => b.updated_at.localeCompare(a.updated_at));
  return `<div class="issue-list">${all.map(issueRow).join("")}</div>`;
}
