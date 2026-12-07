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
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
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
<meta name="theme-color" content="${SEASON === "winter" ? "#07110c" : "#050505"}" data-base="#050505" data-season-color="#07110c" data-base-light="#ffffff" data-season-color-light="#fbf8f1">
<link rel="preload" href="${u("assets/fonts/Inter-latin.woff2")}" as="font" type="font/woff2" crossorigin>
<script src="${u("assets/js/theme.js")}${v}"></script>
<link rel="stylesheet" href="${u("assets/css/site.css")}${v}">
${SEASON ? `<link rel="stylesheet" href="${u(`assets/css/${SEASON}.css`)}${v}">
` : ""}
${head}</head>
<body class="${esc(bodyClass)}" data-base="${esc(BASE)}">
<a class="skip" href="#main">Skip to content</a>
${header(pagePath)}
${tabbar(pagePath)}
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
        <span class="sheet-grip" aria-hidden="true"></span>
        <div class="ap-switch ap-night"><svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path fill="currentColor" d="M14,24A12.013,12.013,0,0,1,2,12C1.847,3.044,12.031-2.985,19.791,1.509l1.553.862-1.543.88c-6.7,3.688-6.21,13.87.8,16.906l1.621.731-1.467,1.006A11.921,11.921,0,0,1,14,24Z"/></svg><span id="ap-night">Night mode</span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-night" data-night-toggle checked><i aria-hidden="true"></i></label></div>
        ${SEASON ? `<div class="ap-sep"></div>
        <div class="ap-season"><div class="ap-switch"><svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true" fill="currentColor"><path d="m24,20.998c0,1.657-1.343,3-3,3l-17.999.002c-1.657,0-3.001-1.343-3.001-3v-.002c0-1.657,1.343-3,3-3h18c1.657,0,3,1.343,3,3ZM21,1.998c-.18,0-.353.023-.524.053C19.289,1.019,17.525-.002,15.143-.002,11.116-.002,4.323,4.393,2.297,15.998h19.337c-.408-2.334-1.016-4.359-1.747-6.133-2.221-.509-3.887-2.492-3.887-4.865,0-.647.122-1.278.364-1.875.207-.512.79-.758,1.302-.552.512.207.759.79.552,1.302-.145.357-.218.736-.218,1.125,0,1.424.999,2.613,2.331,2.919v-.002c.216.049.438.081.669.081,1.657,0,3-1.343,3-3s-1.343-3-3-3Z"/></svg><span id="ap-season">Christmas theme</span><span class="ap-help"><button type="button" aria-label="About the Christmas theme" aria-describedby="tip-season"><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M12,0A12,12,0,1,0,24,12,12.013,12.013,0,0,0,12,0Zm0,20a1,1,0,1,1,1-1A1,1,0,0,1,12,20Zm1.93-7.494A1.982,1.982,0,0,0,13,14.257V15a1,1,0,0,1-2,0v-.743a3.954,3.954,0,0,1,1.964-3.5,2,2,0,0,0,1-2.125,2.024,2.024,0,0,0-1.6-1.595A2,2,0,0,0,10,9,1,1,0,0,1,8,9a4,4,0,1,1,5.930,3.505Z"/></svg></button><span class="ap-tip" role="tooltip" id="tip-season"><b><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M12,0A12,12,0,1,0,24,12,12.013,12.013,0,0,0,12,0Zm1,11.879a1,1,0,0,1-.469.848l-3.84,2.4a1,1,0,1,1-1.062-1.7L11,11.325V7a1,1,0,0,1,2,0Z"/></svg>Limited time</b><span data-season-left>Here until ${SEASON_UNTIL}.</span></span></span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-season" data-season-toggle data-season-name="${SEASON}"><i aria-hidden="true"></i></label></div>
        <div class="ap-switch"><svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true" fill="currentColor"><path d="M22.761,13.971l-2.445.646a2.7,2.7,0,0,0-.984.491L16.738,13.6a5.042,5.042,0,0,0,0-3.2l2.594-1.509a2.7,2.7,0,0,0,.984.491s2.617.679,2.7.679A1,1,0,0,0,23.272,8.1l-2.444-.647a.715.715,0,0,1-.508-.873l.647-2.444a1,1,0,1,0-1.934-.512l-.646,2.444a2.7,2.7,0,0,0-.061,1.1l-2.6,1.51A5,5,0,0,0,13,7.1v-3a2.707,2.707,0,0,0,.919-.6l1.788-1.788A1,1,0,0,0,14.293.293L12.505,2.081a.718.718,0,0,1-1.010,0L9.707.293A1,1,0,0,0,8.293,1.707L10.081,3.5A2.707,2.707,0,0,0,11,4.1v3A5,5,0,0,0,8.270,8.674l-2.6-1.510a2.7,2.7,0,0,0-.061-1.1L4.967,3.620a1,1,0,1,0-1.934.512L3.680,6.576a.715.715,0,0,1-.508.873L.728,8.1a1,1,0,0,0,.254,1.966c.085,0,2.7-.679,2.7-.679a2.7,2.7,0,0,0,.984-.491L7.262,10.4a5.042,5.042,0,0,0,0,3.2L4.668,15.108a2.7,2.7,0,0,0-.984-.491l-2.445-.646A1,1,0,0,0,.728,15.9l2.444.647a.715.715,0,0,1,.508.873l-.647,2.444a1,1,0,1,0,1.934.512l.646-2.444a2.7,2.7,0,0,0,.061-1.1l2.6-1.510A5,5,0,0,0,11,16.9v3a2.707,2.707,0,0,0-.919.6L8.293,22.293a1,1,0,0,0,1.414,1.414L11.5,21.919a.718.718,0,0,1,1.010,0l1.788,1.788a1,1,0,0,0,1.414-1.414l-1.788-1.788A2.707,2.707,0,0,0,13,19.9v-3a5,5,0,0,0,2.730-1.573l2.6,1.510a2.7,2.7,0,0,0,.061,1.1l.646,2.444a1,1,0,0,0,1.934-.512l-.647-2.444a.715.715,0,0,1,.508-.873l2.444-.647a1,1,0,1,0-.511-1.933Z"/></svg><span id="ap-snow">Snow</span><span class="ap-help"><button type="button" aria-label="About snow" aria-describedby="tip-snow"><svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M12,0A12,12,0,1,0,24,12,12.013,12.013,0,0,0,12,0Zm0,20a1,1,0,1,1,1-1A1,1,0,0,1,12,20Zm1.93-7.494A1.982,1.982,0,0,0,13,14.257V15a1,1,0,0,1-2,0v-.743a3.954,3.954,0,0,1,1.964-3.5,2,2,0,0,0,1-2.125,2.024,2.024,0,0,0-1.6-1.595A2,2,0,0,0,10,9,1,1,0,0,1,8,9a4,4,0,1,1,5.930,3.505Z"/></svg></button><span class="ap-tip" role="tooltip" id="tip-snow">Turns the falling snow on the site on or off.</span></span><label class="ap-toggle"><input type="checkbox" role="switch" aria-labelledby="ap-snow" data-snow-toggle><i aria-hidden="true"></i></label></div></div>` : ""}
      </div>
    </div>
    <div class="dl-menu">
      <a class="top-cta" href="${u("download/")}"${dlMenu ? ' data-dl-open aria-haspopup="true" aria-expanded="false" aria-controls="dl-pop"' : ""}>Download${dlMenu ? UI_ICONS.back.replace('class="back-ico"', 'class="chev-ico"') : ""}</a>
      ${dlMenu ? `<div class="dl-pop" id="dl-pop">
        <span class="sheet-grip" aria-hidden="true"></span>
        ${dlMenu}
      </div>` : ""}
    </div>
  </div>
  <div class="sheet-scrim" aria-hidden="true"></div>
</header>`;
}

// ---- the tab bar at the bottom of a phone (and of a window as narrow as one), as in Telegram:
// the main sections, and More for the rest, which opens as a sheet. Icons: Uicons by Flaticon.
const TAB_ICONS = {
  // fi-sr-house-chimney
  home: `<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" fill="currentColor"><path d="M22,5.724V2c0-.552-.447-1-1-1s-1,.448-1,1v2.366L14.797,.855c-1.699-1.146-3.895-1.146-5.594,0L2.203,5.579c-1.379,.931-2.203,2.48-2.203,4.145v9.276c0,2.757,2.243,5,5,5h2c.553,0,1-.448,1-1V14c0-.551,.448-1,1-1h6c.552,0,1,.449,1,1v9c0,.552,.447,1,1,1h2c2.757,0,5-2.243,5-5V9.724c0-1.581-.744-3.058-2-4Z"/></svg>`,
  // fi-sr-book-open-cover
  docs: `<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" fill="currentColor"><path d="M12,24c-.555,0-1.109-.077-1.648-.231l-6.726-1.921c-2.135-.61-3.626-2.587-3.626-4.808V4c0-.552,.448-1,1-1s1,.448,1,1v13.04c0,1.333,.895,2.519,2.176,2.885l6.726,1.921c.719,.205,1.478,.205,2.198,0l6.725-1.921c1.281-.366,2.176-1.552,2.176-2.885V3c0-.552,.448-1,1-1s1,.448,1,1v14.04c0,2.22-1.491,4.197-3.626,4.808l-6.726,1.921c-.54,.154-1.094,.231-1.648,.231ZM18.023,.155c-.728-.269-1.539-.202-2.26,.086l-.877,.35c-1.139,.455-1.887,1.559-1.887,2.786v14.496c-.328,.084-.663,.127-1,.127s-.672-.043-1-.127V3.377c0-1.227-.747-2.331-1.887-2.786l-.878-.351c-.721-.288-1.532-.355-2.26-.085-1.215,.45-1.976,1.583-1.976,2.822V15.691c0,1.339,.888,2.516,2.175,2.884l4.176,1.194c.538,.153,1.093,.23,1.648,.23s1.11-.077,1.648-.23l4.176-1.194c1.288-.368,2.175-1.545,2.175-2.884V2.977c0-1.239-.762-2.373-1.977-2.822Z"/></svg>`,
  // fi-sr-download
  download: `<svg viewBox="0 0 512 512" width="22" height="22" aria-hidden="true" fill="currentColor"><path d="M210.731,386.603c24.986,25.002,65.508,25.015,90.51,0.029c0.01-0.01,0.019-0.019,0.029-0.029l68.501-68.501c7.902-8.739,7.223-22.23-1.516-30.132c-8.137-7.357-20.527-7.344-28.649,0.03l-62.421,62.443l0.149-329.109C277.333,9.551,267.782,0,256,0l0,0c-11.782,0-21.333,9.551-21.333,21.333l-0.192,328.704L172.395,288c-8.336-8.33-21.846-8.325-30.176,0.011c-8.33,8.336-8.325,21.846,0.011,30.176L210.731,386.603z"/><path d="M490.667,341.333L490.667,341.333c-11.782,0-21.333,9.551-21.333,21.333V448c0,11.782-9.551,21.333-21.333,21.333H64c-11.782,0-21.333-9.551-21.333-21.333v-85.333c0-11.782-9.551-21.333-21.333-21.333l0,0C9.551,341.333,0,350.885,0,362.667V448c0,35.346,28.654,64,64,64h384c35.346,0,64-28.654,64-64v-85.333C512,350.885,502.449,341.333,490.667,341.333z"/></svg>`,
  // fi-sr-database
  servers: `<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true" fill="currentColor"><path d="m21 17h-11v2a1 1 0 0 1 -2 0v-2h-2v2a1 1 0 0 1 -2 0v-2h-1a3 3 0 0 0 0 6h18a3 3 0 0 0 0-6z"/><path d="m21 9h-11v2a1 1 0 0 1 -2 0v-2h-2v2a1 1 0 0 1 -2 0v-2h-1a3 3 0 0 0 0 6h18a3 3 0 0 0 0-6z"/><path d="m21 1h-11v2a1 1 0 0 1 -2 0v-2h-2v2a1 1 0 0 1 -2 0v-2h-1a3 3 0 0 0 0 6h18a3 3 0 0 0 0-6z"/></svg>`,
  // fi-sr-menu-dots
  more: `<svg viewBox="0 0 512 512" width="22" height="22" aria-hidden="true" fill="currentColor"><circle cx="42.667" cy="256" r="42.667"/><circle cx="256" cy="256" r="42.667"/><circle cx="469.333" cy="256" r="42.667"/></svg>`,
};
// the GitHub and Discord marks, next to the links to them (fi-brands-github, fi-brands-discord)
const BRAND_PATHS = {
  github: '<path fill-rule="evenodd" d="M12,0.296c-6.627,0-12,5.372-12,12c0,5.302,3.438,9.8,8.206,11.387 c0.6,0.111,0.82-0.26,0.82-0.577c0-0.286-0.011-1.231-0.016-2.234c-3.338,0.726-4.043-1.416-4.043-1.416 C4.421,18.069,3.635,17.7,3.635,17.7c-1.089-0.745,0.082-0.729,0.082-0.729c1.205,0.085,1.839,1.237,1.839,1.237 c1.07,1.834,2.807,1.304,3.492,0.997C9.156,18.429,9.467,17.9,9.81,17.6c-2.665-0.303-5.467-1.332-5.467-5.93 c0-1.31,0.469-2.381,1.237-3.221C5.455,8.146,5.044,6.926,5.696,5.273c0,0,1.008-0.322,3.301,1.23 C9.954,6.237,10.98,6.104,12,6.099c1.02,0.005,2.047,0.138,3.006,0.404c2.29-1.553,3.297-1.23,3.297-1.23 c0.653,1.653,0.242,2.873,0.118,3.176c0.769,0.84,1.235,1.911,1.235,3.221c0,4.609-2.807,5.624-5.479,5.921 c0.43,0.372,0.814,1.103,0.814,2.222c0,1.606-0.014,2.898-0.014,3.293c0,0.319,0.216,0.694,0.824,0.576 c4.766-1.589,8.2-6.085,8.2-11.385C24,5.669,18.627,0.296,12,0.296z"/>',
  discord: '<path d="M20.317,4.37c-1.53-0.702-3.17-1.219-4.885-1.515c-0.031-0.006-0.062,0.009-0.079,0.037 c-0.211,0.375-0.445,0.865-0.608,1.249c-1.845-0.276-3.68-0.276-5.487,0C9.095,3.748,8.852,3.267,8.641,2.892 C8.624,2.864,8.593,2.85,8.562,2.855C6.848,3.15,5.208,3.667,3.677,4.37C3.664,4.375,3.652,4.385,3.645,4.397 c-3.111,4.648-3.964,9.182-3.546,13.66c0.002,0.022,0.014,0.043,0.031,0.056c2.053,1.508,4.041,2.423,5.993,3.029 c0.031,0.01,0.064-0.002,0.084-0.028c0.462-0.63,0.873-1.295,1.226-1.994c0.021-0.041,0.001-0.09-0.042-0.106 c-0.653-0.248-1.274-0.55-1.872-0.892c-0.047-0.028-0.051-0.095-0.008-0.128c0.126-0.094,0.252-0.192,0.372-0.291 c0.022-0.018,0.052-0.022,0.078-0.01c3.928,1.793,8.18,1.793,12.061,0c0.026-0.012,0.056-0.009,0.079,0.01 c0.12,0.099,0.246,0.198,0.373,0.292c0.044,0.032,0.041,0.1-0.007,0.128c-0.598,0.349-1.219,0.645-1.873,0.891 c-0.043,0.016-0.061,0.066-0.041,0.107c0.36,0.698,0.772,1.363,1.225,1.993c0.019,0.027,0.053,0.038,0.084,0.029 c1.961-0.607,3.95-1.522,6.002-3.029c0.018-0.013,0.029-0.033,0.031-0.055c0.5-5.177-0.838-9.674-3.548-13.66 C20.342,4.385,20.33,4.375,20.317,4.37z M8.02,15.331c-1.183,0-2.157-1.086-2.157-2.419s0.955-2.419,2.157-2.419 c1.211,0,2.176,1.095,2.157,2.419C10.177,14.246,9.221,15.331,8.02,15.331z M15.995,15.331c-1.182,0-2.157-1.086-2.157-2.419 s0.955-2.419,2.157-2.419c1.211,0,2.176,1.095,2.157,2.419C18.152,14.246,17.206,15.331,15.995,15.331z"/>',
};
const brandMark = (name, size) => `<svg class="brand-mark" viewBox="0 0 24 24" width="${size}" height="${size}" aria-hidden="true" fill="currentColor">${BRAND_PATHS[name]}</svg>`;

// what More holds: the sections that have no tab of their own, then the community
const MORE = [
  { href: "releases/", label: "Releases", text: "What changed in each version", match: "/releases/" },
  { href: "issues/", label: "Issues", text: "Bug reports and feature requests", match: "/issues/" },
  { href: "docs/getting-started/", label: "Getting started", text: "From install to your first bus" },
  { sep: true },
  { href: `https://github.com/${REPO}`, label: "GitHub", text: "The source code", brand: "github" },
  { href: DISCORD, label: "Discord", text: "Help from the community", brand: "discord" },
];

function tabbar(pagePath = "/") {
  // the tab of the section the page is in carries a pill; it slides to the next one on a phone
  const pill = '<span class="tab-pill" aria-hidden="true"></span>';
  const tab = (href, label, ico, here, extra = "") =>
    `<a class="tab" href="${u(href)}"${here ? ' aria-current="page"' : ""}${extra}><span class="tab-ico">${here ? pill : ""}${ico}</span><span>${label}</span></a>`;
  const moreHere = MORE.some((m) => m.match && pagePath.startsWith(m.match));
  return `<nav class="tabbar" aria-label="Sections">
  ${tab("", "Home", TAB_ICONS.home, pagePath === "/")}
  ${tab("docs/", "Docs", TAB_ICONS.docs, pagePath.startsWith("/docs/"))}
  ${tab("download/", "Download", TAB_ICONS.download, pagePath.startsWith("/download/"), dlMenu ? ' data-dl-open aria-haspopup="true" aria-expanded="false" aria-controls="dl-pop"' : "")}
  ${tab("servers/", "Servers", TAB_ICONS.servers, pagePath.startsWith("/servers/"))}
  <button class="tab${moreHere ? " here" : ""}" type="button" data-more-open aria-haspopup="true" aria-expanded="false" aria-controls="more-sheet"><span class="tab-ico">${moreHere ? pill : ""}${TAB_ICONS.more}</span><span>More</span></button>
  <div class="more-sheet" id="more-sheet">
    <span class="sheet-grip" aria-hidden="true"></span>
    ${MORE.map((m) => m.sep ? '<div class="dlm-sep"></div>' : `<a class="dlm-link${m.brand ? " with-mark" : ""}" href="${esc(/^https?:/.test(m.href) ? m.href : u(m.href))}"${m.match && pagePath.startsWith(m.match) ? ' aria-current="page"' : ""}>${m.brand ? `${brandMark(m.brand, 22)}<span>` : ""}<b>${esc(m.label)}</b><small>${esc(m.text)}</small>${m.brand ? "</span>" : ""}</a>`).join("\n    ")}
  </div>
  <div class="sheet-scrim" aria-hidden="true"></div>
</nav>`;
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
          <li><a class="with-mark" href="${DISCORD}">${brandMark("discord", 17)}Discord</a></li>
          <li><a class="with-mark" href="https://github.com/${REPO}">${brandMark("github", 17)}GitHub</a></li>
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
