// The frame every page shares: head, header, footer. No icon font, no images in the chrome but
// the wordmark; the little glyphs are drawn in CSS.

import { DISCORD, REPO, SEASON, SEASON_END, SITE_URL } from "./config.mjs";

// "January 1": the day the seasonal look ends, as the appearance menu names it
const SEASON_UNTIL = SEASON_END ? new Date(SEASON_END).toLocaleDateString("en-US", { month: "long", day: "numeric", timeZone: "UTC" }) : "";
import { esc } from "./md.mjs";
import { OS_ICONS } from "./os-icons.mjs";

export const BASE = (process.env.SITE_BASE || "/").replace(/\/?$/, "/");
export const u = (p) => BASE + String(p).replace(/^\//, "");

export function pageShell({ title, description, path: pagePath, body, bodyClass = "", head = "", scripts = [], assetVersion = "0", noindex = false }) {
  const full = title ? `${title} · openOMSI` : "openOMSI: OMSI 2 recreated from scratch in Rust";
  const desc = description || "openOMSI is OMSI 2 recreated from scratch in Rust: your maps, buses and mods on a new 64-bit engine for Windows, macOS, Linux and Android.";
  const canonical = SITE_URL + (pagePath || "/");
  const v = `?v=${assetVersion}`;
  return `<!doctype html>
<html lang="en"${SEASON ? ` data-season="${SEASON}" data-season-end="${SEASON_END}"` : ""}>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' https: data:; connect-src 'self' https://api.github.com https://raw.githubusercontent.com https://openomsi.savvabestbrother.workers.dev; object-src 'none'; base-uri 'self'; form-action 'none'">
<title>${esc(full)}</title>
<meta name="description" content="${esc(desc)}">
<link rel="canonical" href="${esc(canonical)}">
${noindex ? '<meta name="robots" content="noindex">\n' : ""}<meta property="og:title" content="${esc(full)}">
<meta property="og:description" content="${esc(desc)}">
<meta property="og:type" content="website">
<meta property="og:url" content="${esc(canonical)}">
<meta property="og:image" content="${SITE_URL}/assets/icon.png">
<meta name="twitter:card" content="summary">
<link rel="icon" type="image/svg+xml" href="${u("assets/icon.svg")}">
<link rel="apple-touch-icon" href="${u("assets/icon.png")}">
<meta name="color-scheme" content="dark light">
<meta name="theme-color" content="${SEASON === "winter" ? "#0a1216" : "#0d0d0d"}" data-base="#0d0d0d" data-season-color="#0a1216" media="(prefers-color-scheme: dark)">
<meta name="theme-color" content="${SEASON === "winter" ? "#f8fbfc" : "#ffffff"}" data-base="#ffffff" data-season-color="#f8fbfc" media="(prefers-color-scheme: light)">
<link rel="preload" href="${u("assets/fonts/Inter-latin.woff2")}" as="font" type="font/woff2" crossorigin>
<script src="${u("assets/js/theme.js")}${v}"></script>
<link rel="stylesheet" href="${u("assets/css/site.css")}${v}">
${SEASON ? `<link rel="stylesheet" href="${u(`assets/css/${SEASON}.css`)}${v}">
` : ""}
${head}</head>
<body class="${esc(bodyClass)}" data-base="${esc(BASE)}">
<a class="skip" href="#main">Skip to content</a>
${header(pagePath)}
${body}
${footer()}
<script src="${u("assets/js/site.js")}${v}" defer></script>
${SEASON ? `<script src="${u(`assets/js/${SEASON}.js`)}${v}" defer></script>` : ""}
${scripts.map((s) => `<script src="${u(`assets/js/${s}`)}${v}" defer></script>`).join("\n")}
</body>
</html>
`;
}

const NAV = [
  { href: "docs/", label: "Docs", match: "/docs/", menu: [
    { href: "docs/getting-started/", label: "Getting started", text: "From install to your first bus" },
    { href: "docs/driving/", label: "Driving", text: "Controls, cockpit and routes" },
    { href: "docs/modding/", label: "Modding", text: "Maps, buses and new keywords" },
    { href: "docs/plugins/", label: "Plugins", text: "Write and install plugins" },
    { href: "docs/formats/", label: "File formats", text: "Every OMSI 2 format explained" },
    { href: "docs/server/", label: "Dedicated server", text: "Host a multiplayer session" },
    { href: "docs/", label: "All documentation", text: "The full index" },
  ] },
  { href: "download/", label: "Download", match: "/download/", menu: [
    { href: "download/#get-windows", label: "Windows", text: "x64 and ARM64", icon: "Windows" },
    { href: "download/#get-macos", label: "macOS", text: "Apple silicon and Intel", icon: "macOS" },
    { href: "download/#get-linux", label: "Linux", text: "x86-64 and ARM64", icon: "Linux" },
    { href: "download/#get-android", label: "Android", text: "arm64, Android 8.0+", icon: "Android" },
    { href: "download/beta/", label: "Beta", text: "Try upcoming changes" },
    { href: "download/#h-server", label: "Dedicated server", text: "Windows and Linux" },
  ] },
  { href: "releases/", label: "Releases", match: "/releases/", menu: [
    { href: "releases/", label: "Stable releases", text: "Versions with their notes" },
    { href: "releases/beta/", label: "Beta releases", text: "Builds for testing" },
    { href: `https://github.com/${REPO}/releases`, label: "On GitHub", text: "Every file and checksum" },
  ] },
  { href: "issues/", label: "Issues", match: "/issues/", menu: [
    { href: "issues/", label: "All issues", text: "Bugs and wishes from GitHub" },
    { href: `https://github.com/${REPO}/issues/new/choose`, label: "Report a bug", text: "Needs a GitHub account" },
    { href: "DISCORD", label: "Ask on Discord", text: "Help from the community" },
  ] },
];
const navHref = (h) => (h === "DISCORD" ? DISCORD : /^https?:/.test(h) ? h : u(h));
const navDrop = (n) => `<div class="nav-drop"><div class="nav-drop-in${n.menu.length > 6 ? " two" : ""}">${n.menu.map((m) => `<a href="${esc(navHref(m.href))}">${m.icon ? OS_ICONS[m.icon] : ""}<span><b>${esc(m.label)}</b><small>${esc(m.text)}</small></span></a>`).join("")}</div></div>`;

function header(pagePath = "/") {
  const links = NAV.map((n) => `<div class="nav-item"><a class="nav-top" href="${u(n.href)}"${pagePath.startsWith(n.match) ? ' aria-current="page"' : ""}>${n.label}</a>${navDrop(n)}</div>`).join("");
  return `<header class="topbar">
  <div class="topbar-in">
    <a class="brand" href="${u("")}" aria-label="openOMSI, home"><img class="on-dark" src="${u("assets/logos/openomsi-wordmark-mono-light.svg")}" alt="openOMSI" height="22"><img class="on-light" src="${u("assets/logos/openomsi-wordmark-mono-dark.svg")}" alt="" height="22"></a>
    <nav class="topnav" aria-label="Main">${links}</nav>
    <span class="grow"></span>
    <button class="search-btn" type="button" data-search-open aria-label="Search the documentation" hidden><svg class="search-ico" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><circle cx="7" cy="7" r="4.6" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M10.5 10.5 14 14" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg><span>Search docs</span></button>
    <div class="appearance">
      <button class="theme-btn" type="button" data-appearance-open aria-haspopup="true" aria-expanded="false" aria-controls="appearance" aria-label="Site settings"><svg viewBox="0 0 20 20" width="19" height="19" aria-hidden="true"><path d="M3 6.5h7.2M14.8 6.5H17M3 13.5h2.2M9.8 13.5H17" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><circle cx="12.5" cy="6.5" r="2.3" fill="none" stroke="currentColor" stroke-width="1.6"/><circle cx="7.5" cy="13.5" r="2.3" fill="none" stroke="currentColor" stroke-width="1.6"/></svg></button>
      <div class="appearance-pop" id="appearance">
        <p class="ap-label">Theme</p>
        <div class="ap-themes" role="group" aria-label="Colour theme">
          <button type="button" data-theme-set="light"><span class="sw sw-light" aria-hidden="true"></span><span>Light</span></button>
          <button type="button" data-theme-set="dark"><span class="sw sw-dark" aria-hidden="true"></span><span>Dark</span></button>
        </div>
        ${SEASON ? `<div class="ap-sep"></div>
        <div class="ap-switch"><svg viewBox="0 0 16 16" width="17" height="17" aria-hidden="true"><path d="M3 11.6C3.4 7.4 5.4 3.7 8.7 3.2c2.5-.4 4.1 1.4 4.5 4.3M11.9 11.6c-.1-2.3-.5-4.4-1.4-6" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/><circle cx="13.2" cy="9" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3"/><rect x="1.8" y="11.6" width="11.4" height="2.8" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.3"/></svg><span id="ap-season">Christmas theme</span><span class="ap-help"><button type="button" aria-label="About the Christmas theme" aria-describedby="tip-season"><svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M6.2 6.3a1.9 1.9 0 1 1 2.6 1.8c-.5.2-.8.6-.8 1.1v.4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><circle cx="8" cy="11.5" r=".85" fill="currentColor"/></svg></button><span class="ap-tip" role="tooltip" id="tip-season"><b><svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M8 4.4V8l1.9 3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>Limited time</b><span data-season-left>Here until ${SEASON_UNTIL}.</span></span></span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-season" data-season-toggle data-season-name="${SEASON}"><i aria-hidden="true"></i></label></div>
        <div class="ap-switch"><svg viewBox="0 0 16 16" width="17" height="17" aria-hidden="true"><path d="M6 2.2v9M2.1 4.45l7.8 4.5M2.1 8.95l7.8-4.5M12.6 9.7v4.8M10.5 10.9l4.2 2.4M10.5 13.3l4.2-2.4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg><span id="ap-snow">Snow</span><span class="ap-help"><button type="button" aria-label="About snow" aria-describedby="tip-snow"><svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true"><circle cx="8" cy="8" r="6.3" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M6.2 6.3a1.9 1.9 0 1 1 2.6 1.8c-.5.2-.8.6-.8 1.1v.4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><circle cx="8" cy="11.5" r=".85" fill="currentColor"/></svg></button><span class="ap-tip" role="tooltip" id="tip-snow">Turns the falling snow on the site on or off.</span></span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-snow" data-snow-toggle><i aria-hidden="true"></i></label></div>` : ""}
      </div>
    </div>
    <a class="top-cta" href="${u("download/")}">Download</a>
    <button class="menu-btn" type="button" data-menu-toggle aria-expanded="false" aria-controls="site-menu" aria-label="Menu"><span aria-hidden="true"></span></button>
  </div>
  <nav class="site-menu" id="site-menu" aria-label="Site">
    ${NAV.map((n) => `<a href="${u(n.href)}"${pagePath.startsWith(n.match) ? ' aria-current="page"' : ""}>${n.label}</a>`).join("")}
    <a href="${u("docs/getting-started/")}">Getting started</a>
    <a href="https://github.com/${REPO}">GitHub</a>
    <a href="${DISCORD}">Discord</a>
  </nav>
</header>`;
}

function footer() {
  return `<footer class="footer">
  <div class="footer-in">
    <div class="footer-top">
    <p class="footer-claim">Free and open source under the GNU&nbsp;AGPL&nbsp;v3.</p>
    <div class="footer-cols">
      <div>
        <h2>openOMSI</h2>
        <ul>
          <li><a href="${u("download/")}">Download</a></li>
          <li><a href="${u("releases/")}">Releases</a></li>
          <li><a href="${u("issues/")}">Issues</a></li>
          <li><a href="https://github.com/${REPO}">Source code</a></li>
        </ul>
      </div>
      <div>
        <h2>Documentation</h2>
        <ul>
          <li><a href="${u("docs/getting-started/")}">Getting started</a></li>
          <li><a href="${u("docs/modding/")}">Modding</a></li>
          <li><a href="${u("docs/plugins/")}">Plugins</a></li>
          <li><a href="${u("docs/formats/")}">File formats</a></li>
        </ul>
      </div>
      <div>
        <h2>Family</h2>
        <ul>
          <li><a href="https://github.com/openOMSI-org/openOMSI-Plugins">Plugin catalog</a></li>
          <li><a href="https://github.com/openOMSI-org/openOMSI-Development-Tools">Development Tools</a></li>
        </ul>
      </div>
      <div>
        <h2>Community</h2>
        <ul>
          <li><a href="${DISCORD}">Discord</a></li>
          <li><a href="https://github.com/${REPO}">GitHub</a></li>
        </ul>
      </div>
    </div>
    </div>
    <div class="footer-base">
      <p>An independent project, not affiliated with the makers of OMSI&nbsp;2. OMSI&nbsp;2 is required to play.
      <a href="https://github.com/${REPO}/blob/main/LICENSE">GNU AGPL v3</a> · <a href="${u("privacy/")}">Privacy</a></p>
      <div class="theme-seg" role="group" aria-label="Colour theme">
        <button type="button" data-theme-set="light">Light</button><button type="button" data-theme-set="dark">Dark</button>
      </div>
    </div>
  </div>
</footer>
<dialog class="search" id="search" aria-label="Search the documentation">
  <div class="search-form">
    <svg class="search-ico" viewBox="0 0 16 16" width="18" height="18" aria-hidden="true"><circle cx="7" cy="7" r="4.6" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M10.5 10.5 14 14" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>
    <input type="search" id="search-input" placeholder="Search the documentation" autocomplete="off" spellcheck="false" aria-label="Search the documentation">
    <button class="search-close" type="button" aria-label="Close search"><svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg></button>
  </div>
  <div class="search-results" id="search-results" role="listbox"></div>
</dialog>`;
}
