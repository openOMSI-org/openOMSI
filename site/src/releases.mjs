// Releases, downloads and issues as HTML, written when the site is built from the data src/github.mjs
// read. The pages open complete; static/js/dynamic.js only asks GitHub in the background whether
// something newer is out, and redraws when it is.

import { PLATFORMS, REPO } from "./config.mjs";
import { esc } from "./md.mjs";
import { u } from "./layout.mjs";
import { OS_ICONS } from "./os-icons.mjs";

export const DL_ICON = `<svg class="dl-ico" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;

export const mb = (n) => `${(n / 1048576).toFixed(0)} MB`;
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
export function releaseList(gh, beta) {
  if (!gh) return `<p>The release list could not be read. <a href="https://github.com/${REPO}/releases">Releases on GitHub</a></p>`;
  const list = gh.releases.filter((r) => r.prerelease === beta).sort(byVersion);
  if (!list.length) return `<p class="muted">No ${beta ? "beta" : "stable"} release has been published yet.</p>`;
  const latest = beta ? list.findIndex((r) => newer(r.tag_name, gh.latest)) : list.findIndex((r) => r.tag_name === gh.latest);
  const items = list.map((r, i) => {
    const inPage = i < NOTES_IN_PAGE;
    return `<details class="rel${i >= NOTES_IN_PAGE ? " rel-old" : ""}" data-tag="${esc(r.tag_name)}"${inPage ? ' data-done="1"' : ""}${i === latest ? " open" : ""}>
      <summary><span class="rel-tag">${esc(ver(r.tag_name))}</span>${i === latest ? `<span class="label ok">${beta ? "Latest beta" : "Latest"}</span>` : ""}${r.prerelease ? `<span class="label warn">Pre-release</span>` : ""}
      <span class="rel-name">${esc(r.name && r.name !== r.tag_name ? r.name : "")}</span><time datetime="${esc(r.published_at)}">${date(r.published_at)}</time></summary>
      <div class="rel-body gh" data-body>${inPage ? r.body_html || `<p class="muted">No notes.</p>` : `<p class="muted">Loading…</p>`}</div>
      <div class="assets" data-assets>${inPage ? (r.assets || []).map((a) => `<a class="asset" href="${esc(a.browser_download_url)}">${esc(a.name)} <small>${mb(a.size)}</small></a>`).join("") : ""}</div></details>`;
  }).join("\n");
  const more = list.length > NOTES_IN_PAGE ? `<button class="btn" id="rel-more" type="button">Older releases (${list.length - NOTES_IN_PAGE})</button>` : "";
  return items + more;
}

// ---- issues: open and closed in the page, the tabs and the filter only hide rows
export function issueRow(i) {
  const labels = (i.labels || []).map((l) => `<span class="label"${/^[0-9a-f]{6}$/i.test(l.color) ? ` data-c="${esc(l.color)}"` : ""}>${esc(l.name)}</span>`).join(" ");
  const q = [i.title, `#${i.number}`, ...(i.labels || []).map((l) => l.name)].join(" ").toLowerCase();
  return `<a class="issue-row" data-state="${esc(i.state)}" data-q="${esc(q)}" data-updated="${esc(i.updated_at)}" href="${u(`issues/?n=${i.number}`)}"><span class="st ${esc(i.state)}" aria-label="${esc(i.state)}"></span>
    <span><span class="issue-title">${esc(i.title)}</span>${labels}<span class="issue-meta">#${i.number} · ${esc(i.user?.login)} · updated ${date(i.updated_at)}</span></span>
    <span class="issue-count">${i.comments ? `${i.comments} comment${i.comments > 1 ? "s" : ""}` : ""}</span></a>`;
}
export function issueList(gh) {
  if (!gh?.issues) return `<p>The issue list could not be read. <a href="https://github.com/${REPO}/issues">Issues on GitHub</a></p>`;
  const all = [...gh.issues.open, ...gh.issues.closed].sort((a, b) => b.updated_at.localeCompare(a.updated_at));
  return `<div class="issue-list">${all.map(issueRow).join("")}</div>`;
}
