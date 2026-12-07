// The frame every page shares: head, header, footer. No icon font, no images in the chrome but
// the wordmark; the little glyphs are drawn in CSS.

import { DISCORD, REPO, SEASON, SEASON_END, SITE_URL } from "./config.mjs";

// "January 1": the day the seasonal look ends, as the appearance menu names it
const SEASON_UNTIL = SEASON_END ? new Date(SEASON_END).toLocaleDateString("en-US", { month: "long", day: "numeric", timeZone: "UTC" }) : "";
import { esc } from "./md.mjs";
import { OS_ICONS } from "./os-icons.mjs";
import { UI_ICONS } from "./ui-icons.mjs";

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
<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' https: data:; connect-src 'self' https://api.github.com https://raw.githubusercontent.com https://presence.openomsi.org https://discord.com; object-src 'none'; base-uri 'self'; form-action 'none'">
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
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="${SEASON === "winter" ? "#0a1216" : "#050505"}" data-base="#050505" data-season-color="#0a1216" data-base-light="#ffffff" data-season-color-light="#f8fbfc">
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
    { href: "download/beta/", label: "Beta", text: "Get changes early" },
    { href: "download/#h-server", label: "Dedicated server", text: "Windows and Linux" },
  ] },
  { href: "releases/", label: "Releases", match: "/releases/", menu: [
    { href: "releases/", label: "Stable releases", text: "Changelogs for every version" },
    { href: "releases/beta/", label: "Beta releases", text: "Builds for testing" },
    { href: `https://github.com/${REPO}/releases`, label: "On GitHub", text: "Every file and checksum" },
  ] },
  { href: "servers/", label: "Servers", match: "/servers/", menu: [
    { href: "servers/", label: "Server list", text: "Verified community servers" },
    { href: "docs/server/", label: "Host a server", text: "Run your own session" },
    { href: "download/#h-server", label: "Server downloads", text: "Windows and Linux" },
  ] },
  { href: "issues/", label: "Issues", match: "/issues/", menu: [
    { href: "issues/", label: "All issues", text: "Bug reports and feature requests" },
    { href: `https://github.com/${REPO}/issues/new/choose`, label: "Report a bug", text: "Needs a GitHub account" },
    { href: "DISCORD", label: "Ask on Discord", text: "Help from the community" },
  ] },
];
const navHref = (h) => (h === "DISCORD" ? DISCORD : /^https?:/.test(h) ? h : u(h));
const navDrop = (n) => `<div class="nav-drop"><div class="nav-drop-in${n.menu.length > 6 ? " two" : ""}">${n.menu.map((m) => `<a href="${esc(navHref(m.href))}">${m.icon ? OS_ICONS[m.icon] : ""}<span><b>${esc(m.label)}</b><small>${esc(m.text)}</small></span></a>`).join("")}</div></div>`;

// the menu of the Download button, set by build.mjs once it knows the latest release; without one
// the button is a plain link to the download page
let dlMenu = "";
export const setDownloadMenu = (html) => { dlMenu = html || ""; };

function header(pagePath = "/") {
  const links = NAV.map((n) => `<div class="nav-item"><a class="nav-top" href="${u(n.href)}"${pagePath.startsWith(n.match) ? ' aria-current="page"' : ""}>${n.label}</a>${navDrop(n)}</div>`).join("");
  return `<header class="topbar">
  <div class="topbar-in">
    <a class="brand" href="${u("")}" aria-label="openOMSI, home"><img class="on-dark" src="${u("assets/logos/openomsi-wordmark-mono-light.svg")}" alt="openOMSI" height="22"><img class="on-light" src="${u("assets/logos/openomsi-wordmark-mono-dark.svg")}" alt="" height="22"></a>
    <nav class="topnav" aria-label="Main">${links}</nav>
    <span class="grow"></span>
    <button class="search-btn js-only" type="button" data-search-open aria-label="Search the documentation"><svg class="search-ico" viewBox="0 0 511.786 511.786" width="16" height="16" aria-hidden="true" fill="currentColor"><path d="M213.382,426.694c49.214,0.064,96.923-16.963,134.976-48.171l127.275,127.253c8.475,8.185,21.980,7.950,30.165-0.525 c7.984-8.267,7.984-21.373,0-29.641L378.545,348.337c74.545-91.240,61.011-225.636-30.229-300.181S122.680-12.855,48.135,78.385 S-12.876,304.020,78.364,378.566C116.472,409.701,164.172,426.704,213.382,426.694z"/></svg><span>Search docs</span></button>
    <div class="appearance">
      <button class="theme-btn" type="button" data-appearance-open aria-haspopup="true" aria-expanded="false" aria-controls="appearance" aria-label="Site settings"><svg viewBox="0 0 512.051 512.051" width="19" height="19" aria-hidden="true" fill="currentColor"><path d="M21.359,101.359h58.368c11.520,42.386,55.219,67.408,97.605,55.888c27.223-7.399,48.489-28.665,55.888-55.888h257.472 c11.782,0,21.333-9.551,21.333-21.333s-9.551-21.333-21.333-21.333H233.220C221.700,16.306,178.001-8.716,135.615,2.804 c-27.223,7.399-48.489,28.665-55.888,55.888H21.359c-11.782,0-21.333,9.551-21.333,21.333S9.577,101.359,21.359,101.359z"/><path d="M490.692,234.692h-58.368c-11.497-42.380-55.172-67.416-97.552-55.920c-27.245,7.391-48.529,28.674-55.920,55.920H21.359 c-11.782,0-21.333,9.551-21.333,21.333c0,11.782,9.551,21.333,21.333,21.333h257.493c11.497,42.380,55.172,67.416,97.552,55.920 c27.245-7.391,48.529-28.674,55.920-55.920h58.368c11.782,0,21.333-9.551,21.333-21.333 C512.025,244.243,502.474,234.692,490.692,234.692z"/><path d="M490.692,410.692H233.220c-11.520-42.386-55.219-67.408-97.605-55.888c-27.223,7.399-48.489,28.665-55.888,55.888H21.359 c-11.782,0-21.333,9.551-21.333,21.333c0,11.782,9.551,21.333,21.333,21.333h58.368c11.520,42.386,55.219,67.408,97.605,55.888 c27.223-7.399,48.489-28.665,55.888-55.888h257.472c11.782,0,21.333-9.551,21.333-21.333 C512.025,420.243,502.474,410.692,490.692,410.692z"/></svg></button>
      <div class="appearance-pop" id="appearance">
        <div class="ap-switch ap-night"><svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path fill="currentColor" d="M14,24A12.013,12.013,0,0,1,2,12C1.847,3.044,12.031-2.985,19.791,1.509l1.553.862-1.543.88c-6.7,3.688-6.21,13.87.8,16.906l1.621.731-1.467,1.006A11.921,11.921,0,0,1,14,24Z"/></svg><span id="ap-night">Night mode</span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-night" data-night-toggle checked><i aria-hidden="true"></i></label></div>
        ${SEASON ? `<div class="ap-sep"></div>
        <div class="ap-season"><div class="ap-switch"><svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true" fill="currentColor"><path d="m24,20.998c0,1.657-1.343,3-3,3l-17.999.002c-1.657,0-3.001-1.343-3.001-3v-.002c0-1.657,1.343-3,3-3h18c1.657,0,3,1.343,3,3ZM21,1.998c-.18,0-.353.023-.524.053C19.289,1.019,17.525-.002,15.143-.002,11.116-.002,4.323,4.393,2.297,15.998h19.337c-.408-2.334-1.016-4.359-1.747-6.133-2.221-.509-3.887-2.492-3.887-4.865,0-.647.122-1.278.364-1.875.207-.512.79-.758,1.302-.552.512.207.759.79.552,1.302-.145.357-.218.736-.218,1.125,0,1.424.999,2.613,2.331,2.919v-.002c.216.049.438.081.669.081,1.657,0,3-1.343,3-3s-1.343-3-3-3Z"/></svg><span id="ap-season">Christmas theme</span><span class="ap-help"><button type="button" aria-label="About the Christmas theme" aria-describedby="tip-season"><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M12,0A12,12,0,1,0,24,12,12.013,12.013,0,0,0,12,0Zm0,20a1,1,0,1,1,1-1A1,1,0,0,1,12,20Zm1.93-7.494A1.982,1.982,0,0,0,13,14.257V15a1,1,0,0,1-2,0v-.743a3.954,3.954,0,0,1,1.964-3.5,2,2,0,0,0,1-2.125,2.024,2.024,0,0,0-1.6-1.595A2,2,0,0,0,10,9,1,1,0,0,1,8,9a4,4,0,1,1,5.930,3.505Z"/></svg></button><span class="ap-tip" role="tooltip" id="tip-season"><b><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M12,0A12,12,0,1,0,24,12,12.013,12.013,0,0,0,12,0Zm1,11.879a1,1,0,0,1-.469.848l-3.84,2.4a1,1,0,1,1-1.062-1.7L11,11.325V7a1,1,0,0,1,2,0Z"/></svg>Limited time</b><span data-season-left>Here until ${SEASON_UNTIL}.</span></span></span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-season" data-season-toggle data-season-name="${SEASON}"><i aria-hidden="true"></i></label></div>
        <div class="ap-switch"><svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true" fill="currentColor"><path d="M22.761,13.971l-2.445.646a2.7,2.7,0,0,0-.984.491L16.738,13.6a5.042,5.042,0,0,0,0-3.2l2.594-1.509a2.7,2.7,0,0,0,.984.491s2.617.679,2.7.679A1,1,0,0,0,23.272,8.1l-2.444-.647a.715.715,0,0,1-.508-.873l.647-2.444a1,1,0,1,0-1.934-.512l-.646,2.444a2.7,2.7,0,0,0-.061,1.1l-2.6,1.51A5,5,0,0,0,13,7.1v-3a2.707,2.707,0,0,0,.919-.6l1.788-1.788A1,1,0,0,0,14.293.293L12.505,2.081a.718.718,0,0,1-1.010,0L9.707.293A1,1,0,0,0,8.293,1.707L10.081,3.5A2.707,2.707,0,0,0,11,4.1v3A5,5,0,0,0,8.270,8.674l-2.6-1.510a2.7,2.7,0,0,0-.061-1.1L4.967,3.620a1,1,0,1,0-1.934.512L3.680,6.576a.715.715,0,0,1-.508.873L.728,8.1a1,1,0,0,0,.254,1.966c.085,0,2.7-.679,2.7-.679a2.7,2.7,0,0,0,.984-.491L7.262,10.4a5.042,5.042,0,0,0,0,3.2L4.668,15.108a2.7,2.7,0,0,0-.984-.491l-2.445-.646A1,1,0,0,0,.728,15.9l2.444.647a.715.715,0,0,1,.508.873l-.647,2.444a1,1,0,1,0,1.934.512l.646-2.444a2.7,2.7,0,0,0,.061-1.1l2.6-1.510A5,5,0,0,0,11,16.9v3a2.707,2.707,0,0,0-.919.6L8.293,22.293a1,1,0,0,0,1.414,1.414L11.5,21.919a.718.718,0,0,1,1.010,0l1.788,1.788a1,1,0,0,0,1.414-1.414l-1.788-1.788A2.707,2.707,0,0,0,13,19.9v-3a5,5,0,0,0,2.730-1.573l2.6,1.510a2.7,2.7,0,0,0,.061,1.1l.646,2.444a1,1,0,0,0,1.934-.512l-.647-2.444a.715.715,0,0,1,.508-.873l2.444-.647a1,1,0,1,0-.511-1.933Z"/></svg><span id="ap-snow">Snow</span><span class="ap-help"><button type="button" aria-label="About snow" aria-describedby="tip-snow"><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M12,0A12,12,0,1,0,24,12,12.013,12.013,0,0,0,12,0Zm0,20a1,1,0,1,1,1-1A1,1,0,0,1,12,20Zm1.93-7.494A1.982,1.982,0,0,0,13,14.257V15a1,1,0,0,1-2,0v-.743a3.954,3.954,0,0,1,1.964-3.5,2,2,0,0,0,1-2.125,2.024,2.024,0,0,0-1.6-1.595A2,2,0,0,0,10,9,1,1,0,0,1,8,9a4,4,0,1,1,5.930,3.505Z"/></svg></button><span class="ap-tip" role="tooltip" id="tip-snow">Turns the falling snow on the site on or off.</span></span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-snow" data-snow-toggle><i aria-hidden="true"></i></label></div></div>` : ""}
      </div>
    </div>
    <div class="dl-menu">
      <a class="top-cta" href="${u("download/")}"${dlMenu ? ' data-dl-open aria-haspopup="true" aria-expanded="false" aria-controls="dl-pop"' : ""}>Download${dlMenu ? UI_ICONS.back.replace('class="back-ico"', 'class="chev-ico"') : ""}</a>
      ${dlMenu ? `<div class="dl-pop" id="dl-pop">
        ${dlMenu}
      </div>` : ""}
    </div>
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
          <li><a href="${u("servers/")}">Servers</a></li>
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
      <a href="https://github.com/${REPO}/blob/main/LICENSE">GNU AGPL v3</a> · <a href="${u("privacy/")}">Privacy</a> · <a href="https://www.flaticon.com/uicons">Uicons by Flaticon</a></p>
    </div>
  </div>
</footer>
<dialog class="search" id="search" aria-label="Search the documentation">
  <div class="search-form">
    <svg class="search-ico" viewBox="0 0 511.786 511.786" width="18" height="18" aria-hidden="true" fill="currentColor"><path d="M213.382,426.694c49.214,0.064,96.923-16.963,134.976-48.171l127.275,127.253c8.475,8.185,21.980,7.950,30.165-0.525 c7.984-8.267,7.984-21.373,0-29.641L378.545,348.337c74.545-91.240,61.011-225.636-30.229-300.181S122.680-12.855,48.135,78.385 S-12.876,304.020,78.364,378.566C116.472,409.701,164.172,426.704,213.382,426.694z"/></svg>
    <input type="search" id="search-input" placeholder="Search the documentation" autocomplete="off" spellcheck="false" aria-label="Search the documentation">
    <button class="search-close" type="button" aria-label="Close search"><svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" fill="currentColor"><path d="M18,6h0a1,1,0,0,0-1.414,0L12,10.586,7.414,6A1,1,0,0,0,6,6H6A1,1,0,0,0,6,7.414L10.586,12,6,16.586A1,1,0,0,0,6,18H6a1,1,0,0,0,1.414,0L12,13.414,16.586,18A1,1,0,0,0,18,18h0a1,1,0,0,0,0-1.414L13.414,12,18,7.414A1,1,0,0,0,18,6Z"/></svg></button>
  </div>
  <div class="search-results" id="search-results" role="listbox"></div>
</dialog>`;
}
