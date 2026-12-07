// The pages themselves, as plain template strings.

import { DISCORD, PLATFORMS, REPO, SERVERS, VERIFIED_SERVERS, VERIFY_CHANNEL } from "./config.mjs";
import { esc } from "./md.mjs";
import { pageShell, u } from "./layout.mjs";
import { downloadLine, downloadTable, homeDownload, issueList, latestBeta, latestStable, releaseList } from "./releases.mjs";
import { OS_ICONS } from "./os-icons.mjs";
import { UI_ICONS } from "./ui-icons.mjs";
import { RADIO_PARTNER } from "./config.mjs";
import { LANGUAGES } from "./flags.mjs";

const NEEDS_OMSI = `<b>You need OMSI&nbsp;2 installed first.</b> openOMSI has no game content of its own. It uses the maps,
vehicles and files of your OMSI&nbsp;2 install and won't start without it. Nothing in your OMSI&nbsp;2 folder is ever changed.`;

// ------------------------------------------------------------------------------------------------
export function homePage(ctx) {
  const { groups } = ctx;
  const dl = homeDownload(ctx.gh);
  const docLinks = groups.filter((g) => g.id !== "notes").map((g) => `<div><h3>${esc(g.title)}</h3><ul>${g.items.slice(0, 4).map((d) => `<li><a href="${u(d.url)}">${esc(d.title)}</a></li>`).join("")}</ul></div>`).join("");
  const tile = (href, text, label, cls = "") => `<a class="tile${cls ? " " + cls : ""}" href="${href}"><p class="tile-text">${text}</p><p class="tile-label">${label}</p></a>`;
  const body = `<main id="main" class="home-v2" data-latest="${esc(ctx.gh?.latest || "")}">
<section class="wrap hero2" aria-labelledby="h-hero">
  <p class="hero-meta"><span id="home-version">${dl.version}</span><span id="home-players" hidden></span><span class="warn">Early development, expect bugs</span></p>
  <h1 id="h-hero" class="hero-title">OMSI&nbsp;2, rebuilt from scratch in Rust.</h1>
  <p class="hero-lead">Your OMSI&nbsp;2 maps, buses and mods run unchanged on a new 64-bit engine. Windows, macOS, Linux and Android.</p>
  <div class="hero-actions">
    <div class="hero-dls" id="hero-download">${dl.button}</div>
    <a class="btn pill-quiet" href="${u("docs/")}">Read the docs</a>
  </div>
  <p class="hero-note">You still need OMSI&nbsp;2 installed. openOMSI ships no game content and never touches your OMSI&nbsp;2 folder.</p>
</section>

<section class="wrap tiles" aria-label="What it does">
  ${tile(u("docs/formats/"), "Existing maps, buses and mods work without converting anything.", "Compatibility", "wide")}
  ${tile(u("docs/architecture/"), "64-bit, so the 2&nbsp;GB memory limit is gone. Renders with Vulkan, Metal or DirectX&nbsp;12.", "Engine")}
  ${tile(u("docs/graphics/"), "Four graphics modes, from Vanilla up to ray-traced Enhanced+.", "Graphics")}
  ${tile(u("docs/launcher/"), "Pick the map, line, tour and bus on one screen.", "Launcher")}
  ${tile(u("docs/driving/"), "Timetables, ticket sales, passengers and AI traffic work like in OMSI&nbsp;2.", "Driving")}
  ${tile(u("docs/rail/"), "Trams, metros and trains, plus trolleybuses that really run on the overhead wire.", "Rail and trolleybuses")}
  ${tile(u("docs/server/"), "Drive together over LAN or on a headless dedicated server.", "Multiplayer", "wide dark")}
  ${tile(u("docs/android/"), "The full game on Android phones. On Windows, drive in an OpenXR headset.", "Android and VR")}
  ${tile(u("docs/modding/"), "PBR materials, 16K textures and plugins in Lua, WebAssembly or as DLLs.", "Modding", "wide")}
</section>

<section class="wrap home-grid">
  <div class="home-block" aria-labelledby="h-get">
    <h2 id="h-get" class="block-title">Download</h2>
    <p class="get-version muted" id="get-version">${dl.info}</p>
    <ul class="get-others" id="get-others">${dl.others}</ul>
    <p class="get-links"><a href="${u("download/")}">All downloads and install steps</a> · <a href="${u("download/beta/")}">Beta</a> · <a href="https://github.com/${REPO}">Source code</a></p>
  </div>
  <div class="home-block" aria-labelledby="h-rel">
    <h2 id="h-rel" class="block-title">Latest release</h2>
    <div class="gh rel-notes" id="home-notes">${dl.notes}</div>
    <p class="get-links"><a href="${u("releases/")}">All release notes</a></p>
  </div>
</section>

<section class="wrap home-docs" aria-labelledby="h-docs">
  <h2 id="h-docs" class="section-title">Documentation</h2>
  <div class="doc-cols">${docLinks}</div>
  <p class="get-links"><a href="${u("docs/")}">All docs</a></p>
</section>

<section class="wrap tiles tiles-2" aria-label="Community">
  ${tile(DISCORD, "Ask questions and share screenshots and mods on Discord.", "Community")}
  ${tile(u("issues/"), "Found a bug or missing a feature? Open an issue.", "Issues")}
</section>
<p class="wrap home-fine">Free and open source, licensed under the GNU AGPL v3. The team also maintains the <a href="https://github.com/openOMSI-org/openOMSI-Plugins">plugin catalog</a> and the <a href="https://github.com/openOMSI-org/openOMSI-Development-Tools">Development Tools</a>.</p>
</main>`;
  return pageShell({
    title: "",
    path: "/",
    body,
    bodyClass: "home",
    scripts: ["data.js", "dynamic.js"],
    head: `<script src="${u("assets/js/legacy.js")}"></script>\n`,
    assetVersion: ctx.v,
  });
}

// ------------------------------------------------------------------------------------------------
export function downloadPage(beta, ctx) {
  const rel = beta ? latestBeta(ctx.gh) : latestStable(ctx.gh);
  const line = rel ? downloadLine(rel, beta)
    : beta ? `There's no beta newer than the stable release right now. <a href="${u("download/")}">Download stable</a> or look through <a href="${u("releases/beta/")}">past betas</a>.`
    : `Couldn't load the release list. All files are also on <a href="https://github.com/${REPO}/releases/latest">GitHub</a>.`;
  const tabs = `<nav class="tabs" aria-label="Release channel"><a href="${u("download/")}"${beta ? "" : ' aria-current="page"'}>Stable</a><a href="${u("download/beta/")}"${beta ? ' aria-current="page"' : ""}>Beta</a></nav>`;
  const body = `<main id="main" class="wrap page" data-page="download" data-channel="${beta ? "beta" : "stable"}" data-latest="${esc(ctx.gh?.latest || "")}">
  <header class="page-head">
    <h1>${beta ? "Beta downloads" : "Download openOMSI"}</h1>
    <p class="lead" id="dl-lead">${beta
      ? `Betas get new changes first and can break things that used to work. For normal play, use the <a href="${u("download/")}">stable release</a>.`
      : `The stable release is the one for normal play. Want new changes early? Try a <a href="${u("download/beta/")}">beta</a>.`}</p>
    ${tabs}
  </header>

  <aside class="notice" role="note"><p>${NEEDS_OMSI}</p></aside>
  <aside class="notice notice-warn" role="note"><p><b>${beta ? "This is a test build." : "Early development, expect bugs."}</b>
  ${beta ? `If something breaks, report it on <a href="${u("issues/")}">Issues</a> with the version number. To go back to stable, switch the update channel in the launcher settings.`
         : `Some features are missing or broken, and things can change between versions. Please report what you find on <a href="${u("issues/")}">Issues</a>.`}</p></aside>

  <p class="release-line" id="dl-version" aria-live="polite">${line}</p>

  <section aria-labelledby="h-game">
    <h2 id="h-game">Game and launcher</h2>
    <div id="dl-games">${rel ? downloadTable(rel, PLATFORMS, "get") : [...new Set(PLATFORMS.map((p) => p.name.toLowerCase()))].map((n) => `<span id="get-${n}"></span>`).join("")}</div>
  </section>

  <section aria-labelledby="h-server">
    <h2 id="h-server">Dedicated server</h2>
    <p class="muted">Only needed to host a session on a machine nobody plays on. To play, download the game above. More in the <a href="${u("docs/server/")}">dedicated server guide</a>.</p>
    <div id="dl-servers">${rel ? downloadTable(rel, SERVERS) : ""}</div>
  </section>

  <section aria-labelledby="install" class="install">
    <h2 id="install">Installing</h2>
    <div class="install-grid">
      <div id="os-windows"><h3>${OS_ICONS.Windows}Windows</h3>
        <p>Run the setup. It installs openOMSI for your user and doesn't ask for admin rights. For the <i>Portable .zip</i>, unpack it into any folder outside <code>Program Files</code> and run <code>openomsi.exe</code>.</p>
        <p>If SmartScreen warns about an unknown app, click <i>More info</i>, then <i>Run anyway</i>. Most PCs need <b>x64</b>. <b>ARM64</b> is only for Snapdragon laptops.</p></div>
      <div id="os-macos"><h3>${OS_ICONS.macOS}macOS</h3>
        <p>Open the <code>.dmg</code>, drag <code>openOMSI.app</code> into Applications and launch it. Pick <b>Apple silicon</b> for M1 and newer, <b>Intel</b> for older Macs.</p>
        <p>If macOS blocks the app, right-click it and choose <i>Open</i> twice, or run this once:</p>
        <figure class="code bare"><pre><code>xattr -dr com.apple.quarantine openOMSI.app</code></pre></figure></div>
      <div id="os-linux"><h3>${OS_ICONS.Linux}Linux</h3>
        <p>Unpack the archive and run <code>./openomsi</code>. If it won't start, run <code>chmod +x openomsi</code> first. You need Vulkan or OpenGL drivers, plus <b>WebKitGTK 4.1</b> for the launcher:</p>
        <table class="plain"><tbody>
          <tr><td>Debian, Ubuntu</td><td><code>libwebkit2gtk-4.1-0</code></td></tr>
          <tr><td>Fedora</td><td><code>webkit2gtk4.1</code></td></tr>
          <tr><td>Arch</td><td><code>webkit2gtk-4.1</code></td></tr></tbody></table></div>
      <div id="os-android"><h3>${OS_ICONS.Android}Android</h3>
        <p>Install the <code>.apk</code> and allow access to all files. Then copy your whole OMSI&nbsp;2 folder to <code>openOMSI/OMSI 2</code> on the phone. Details in the <a href="${u("docs/android/")}">Android guide</a>.</p></div>
    </div>
    <h3>Mods and updates</h3>
    <ul class="tight">
      <li>Add mods on the launcher's <b>Mods</b> page (folders, <code>.zip</code>, <code>.7z</code> and <code>.rar</code> all work), or drop them into the <code>Mods</code> folder next to the game. Your OMSI&nbsp;2 folder stays untouched.</li>
      <li>The launcher checks for updates when it starts. Choose Stable or Beta under <b>Settings, General, Updates</b>. If no update shows up, download it here or from <a id="dl-github" href="${rel?.html_url || `https://github.com/${REPO}/releases/latest`}">GitHub</a>.</li>
      <li>Every release has a <code>SHA256SUMS</code> file with checksums for all its files.</li>
      <li>Version numbers follow <code>MAJOR.MINOR.PATCH</code>, see <a href="${u("docs/versioning/")}">Versioning</a>. Older versions are on <a href="${u("releases/")}">Releases</a>.</li>
    </ul>
  </section>
</main>`;
  return pageShell({
    title: beta ? "Beta downloads" : "Download",
    description: beta ? "Beta builds of openOMSI for testing." : "Download openOMSI for Windows, macOS, Linux and Android.",
    path: beta ? "/download/beta/" : "/download/",
    body,
    scripts: ["data.js", "dynamic.js"],
    assetVersion: ctx.v,
  });
}

// ------------------------------------------------------------------------------------------------
export function releasesPage(beta, ctx) {
  const body = `<main id="main" class="wrap page" data-page="releases" data-channel="${beta ? "beta" : "stable"}">
  <header class="page-head">
    <h1>${beta ? "Beta releases" : "Stable releases"}</h1>
    <p class="lead">${beta ? `Every beta, newest first. Betas get new features sooner and can break.`
      : `Every stable version, newest first, with its changes and downloads.`}</p>
    <nav class="tabs" aria-label="Release channel"><a href="${u("releases/")}"${beta ? "" : ' aria-current="page"'}>Stable</a><a href="${u("releases/beta/")}"${beta ? ' aria-current="page"' : ""}>Beta</a></nav>
  </header>
  <div id="rel-list" class="rel-list">${releaseList(ctx.gh, beta)}</div>
</main>`;
  return pageShell({
    title: beta ? "Beta releases" : "Releases",
    description: "Every openOMSI version with its release notes and files.",
    path: beta ? "/releases/beta/" : "/releases/",
    body, scripts: ["data.js", "dynamic.js"], assetVersion: ctx.v,
  });
}

export function issuesPage(ctx) {
  const open = ctx.gh?.issues?.open.length || 0, closed = ctx.gh?.issues?.closed.length || 0;
  const body = `<main id="main" class="wrap page" data-page="issues">
  <header class="page-head">
    <h1>Issues</h1>
    <p class="lead">Bug reports and feature requests from GitHub. You need a GitHub account to open an issue or reply.</p>
    <p class="actions"><a class="btn primary" href="https://github.com/${REPO}/issues/new">New issue</a><a class="btn quiet" href="https://github.com/${REPO}/issues">${UI_ICONS.external}Issues on GitHub</a></p>
  </header>
  <div id="issues-root">
    ${ctx.gh?.issues ? `<div class="issue-bar js-only">
      <div class="tabs" role="group" aria-label="Which issues">${[["open", "Open", open], ["closed", "Closed", closed], ["all", "All", open + closed]].map(([s, name, n]) => `<button type="button" data-s="${s}"${s === "open" ? ` class="on" aria-pressed="true"` : ` aria-pressed="false"`}>${name} <span class="tab-n">${n}</span></button>`).join("")}</div>
      <label class="rel-find"><svg class="rel-find-ico" viewBox="0 0 511.786 511.786" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M213.382,426.694c49.214,0.064,96.923-16.963,134.976-48.171l127.275,127.253c8.475,8.185,21.98,7.95,30.165-0.525c7.984-8.267,7.984-21.373,0-29.641L378.545,348.337c74.545-91.24,61.011-225.636-30.229-300.181S122.68-12.855,48.135,78.385S-12.876,304.02,78.364,378.566C116.472,409.701,164.172,426.704,213.382,426.694z"/></svg><input id="iq" type="search" placeholder="Search by title, label or number" aria-label="Search the issues" autocomplete="off" spellcheck="false"></label>
    </div>` : ""}
    <div id="issue-list">${issueList(ctx.gh)}</div>
    <p class="issue-empty muted" id="issue-empty" hidden>No issues match the search.</p>
  </div>
</main>`;
  return pageShell({
    title: "Issues",
    description: "Bug reports and feature requests for openOMSI.",
    path: "/issues/",
    body, scripts: ["data.js", "dynamic.js"], assetVersion: ctx.v,
  });
}

// ------------------------------------------------------------------------------------------------
export function serversPage(ctx) {
  const find = `<svg class="rel-find-ico" viewBox="0 0 511.786 511.786" width="15" height="15" aria-hidden="true" fill="currentColor"><path d="M213.382,426.694c49.214,0.064,96.923-16.963,134.976-48.171l127.275,127.253c8.475,8.185,21.98,7.95,30.165-0.525c7.984-8.267,7.984-21.373,0-29.641L378.545,348.337c74.545-91.24,61.011-225.636-30.229-300.181S122.68-12.855,48.135,78.385S-12.876,304.02,78.364,378.566C116.472,409.701,164.172,426.704,213.382,426.694z"/></svg>`;
  const lang = (c) => {
    if (!LANGUAGES[c]) throw new Error(`servers: unknown language "${c}", add it to src/flags.mjs`);
    return LANGUAGES[c];
  };
  const card = (s) => `<article class="srv" data-invite="${esc(s.invite)}" data-langs="${esc(s.languages.join(" "))}" data-q="${esc([s.name, ...s.languages.map((c) => lang(c).name), s.maps].join(" ").toLowerCase())}">
      <div class="srv-ico"><span>${esc([...s.name][0].toUpperCase())}</span></div>
      <div class="srv-main">
        <h2 class="srv-name"><span>${esc(s.name)}</span><span class="srv-vf" tabindex="0">${UI_ICONS.verified}<span class="vh">Verified</span><span class="srv-tip" aria-hidden="true"><b>Verified server</b>The openOMSI moderators checked that it exists and can be joined from different countries.</span></span>${s.official ? `<span class="srv-tag">Official</span>` : ""}</h2>
        <p class="srv-motd">${esc(s.about)}</p>
        <p class="srv-meta">${s.languages.map((c) => `<span>${lang(c).flag}${esc(lang(c).name)}</span>`).join("")}${s.maps ? `<span>${UI_ICONS.map}${esc(s.maps)}</span>` : ""}</p>
      </div>
      <div class="srv-side">
        <p class="srv-count js-only"><span class="srv-on" aria-hidden="true"></span><b class="roll" data-n="online"><span></span></b> online <span class="srv-sep" aria-hidden="true">·</span> <span class="roll" data-n="members"><span></span></span> members</p>
        <a class="btn srv-join" href="https://discord.gg/${esc(s.invite)}" rel="noopener">Join on Discord</a>
      </div>
    </article>`;
  // the filter offers the languages the servers speak, the most common first
  const spoken = new Map();
  for (const s of VERIFIED_SERVERS) for (const c of s.languages) spoken.set(c, (spoken.get(c) || 0) + 1);
  const langs = [...spoken].sort((a, b) => b[1] - a[1] || lang(a[0]).name.localeCompare(lang(b[0]).name))
    .map(([c]) => `<button type="button" class="srv-lang" data-lang="${esc(c)}" aria-pressed="false">${lang(c).flag}${esc(lang(c).name)}</button>`).join("");
  const body = `<main id="main" class="wrap page" data-page="servers">
  <div class="srv-head">
    <header class="page-head">
      <h1>Servers</h1>
      <p class="lead">Multiplayer servers run by the community. Every server on this list has been verified by the openOMSI moderators.</p>
      <p class="actions"><a class="btn primary" href="${u("docs/server/")}">Host a server</a><a class="btn quiet" href="${u("download/#h-server")}">Server downloads</a></p>
    </header>
    <dl class="srv-stats">
      <div class="js-only" id="st-online-box"><dt>Online on Discord</dt><dd><span class="roll" id="st-online"><span></span></span></dd></div>
      <div><dt>Servers</dt><dd>${VERIFIED_SERVERS.length}</dd></div>
    </dl>
  </div>
  <div class="srv-bar js-only">
    <label class="rel-find">${find}<input id="sq" type="search" placeholder="Search by name, language or map" aria-label="Search the servers" autocomplete="off" spellcheck="false"></label>
    <div class="srv-langs" role="group" aria-label="Language"><button type="button" class="srv-lang on" data-lang="" aria-pressed="true">All</button>${langs}</div>
  </div>
  <div id="srv-list" class="srv-list">
    ${VERIFIED_SERVERS.map(card).join("\n    ")}
  </div>
  <p class="srv-note muted" id="srv-empty" hidden>No servers match the search.</p>
  <section class="band srv-radio" aria-labelledby="radio-partner">
    <div class="band-head">
      <h2 id="radio-partner">Radio partner</h2>
      <p>Music on the road, built into the game. Prefer your own stations? The <a href="${u("docs/radio/")}">radio guide</a> shows how.</p>
    </div>
    <div class="srv-list">
      <article class="srv" data-invite="${esc(RADIO_PARTNER.invite)}">
        <div class="srv-ico"><span>M</span></div>
        <div class="srv-main">
          <h2 class="srv-name"><span>${esc(RADIO_PARTNER.name)}</span><span class="srv-tag">Radio partner</span></h2>
          <p class="srv-motd">${esc(RADIO_PARTNER.about)}</p>
        </div>
        <div class="srv-side">
          <p class="srv-count js-only"><span class="srv-on" aria-hidden="true"></span><b class="roll" data-n="online"><span></span></b> online <span class="srv-sep" aria-hidden="true">·</span> <span class="roll" data-n="members"><span></span></span> members</p>
          <p class="srv-btns"><a class="btn srv-join" href="${esc(RADIO_PARTNER.url)}" rel="noopener">Listen</a><a class="btn srv-join" href="https://discord.gg/${esc(RADIO_PARTNER.invite)}" rel="noopener">Join on Discord</a></p>
        </div>
      </article>
    </div>
  </section>
  <section class="band srv-add" aria-labelledby="add-server">
    <div class="band-head">
      <h2 id="add-server">Add your server</h2>
      <p>Verification links the server to your account and puts it on the official list. It usually takes less than a day, a week at most.</p>
    </div>
    <div>
      <ol class="srv-steps">
        <li><b>Prepare the server</b><span>It needs a dedicated static IP address. For the check, run it with the default server.cfg and the default Berlin-Spandau map, so the moderators can see that it exists and can be joined from different countries. Dynamic IP addresses and tunnelling services can't be verified.</span></li>
        <li><b>Apply on Discord</b><span>Applications go through the openOMSI Discord. Follow the steps in <a href="${VERIFY_CHANNEL}" rel="noopener">#verify-you-server</a>.</span></li>
        <li><b>Post the code</b><span>Once the server is verified, you get a verification code. Post it in the Public Server Owners chat: the server gets the Active status and players can see it.</span></li>
      </ol>
      <p class="srv-after">After that you can set the server up as you like, with any map. A verified server has to follow the verified server rules.</p>
      <p class="actions"><a class="btn primary" href="${DISCORD}" rel="noopener">Join the openOMSI Discord</a></p>
    </div>
  </section>
</main>`;
  return pageShell({
    title: "Servers",
    description: "Verified openOMSI multiplayer servers run by the community.",
    path: "/servers/",
    body, scripts: ["data.js", "dynamic.js"], assetVersion: ctx.v,
  });
}

export function notFoundPage(ctx) {
  const body = `<main id="main" class="wrap page">
  <header class="page-head">
    <h1>Page not found</h1>
    <p class="lead">It may have moved when the site was rebuilt. Try searching the docs, or start from the index.</p>
    <p class="actions"><button class="btn primary js-only" type="button" data-search-open>Search the docs</button>
    <a class="btn" href="${u("docs/")}">All documentation</a><a class="btn quiet" href="${u("")}">Home</a></p>
  </header>
</main>`;
  return pageShell({ title: "Not found", path: "/404.html", body, noindex: true, assetVersion: ctx.v });
}

export function privacyPage(inner, ctx) {
  const body = `<main id="main" class="wrap page prose-page"><article class="doc">${inner}</article></main>`;
  return pageShell({
    title: "Privacy",
    description: "How openOMSI handles information in the game, on openomsi.org and in its community services.",
    path: "/privacy/", body, assetVersion: ctx.v,
  });
}

// ------------------------------------------------------------------------------------------------
// Documentation

export function docsIndexPage(groups, ctx) {
  // three kinds of reader, each with the groups written for them
  const AUDIENCES = [
    { id: "play", title: "Play", text: "Installing, settings, driving, mods, multiplayer and the platform guides.", groups: ["start", "play", "multiplayer"] },
    { id: "create", title: "Create", text: "Maps, vehicles, objects, routes, plugins and the file format reference.", groups: ["transport", "content", "plugins", "reference"] },
    { id: "develop", title: "Develop", text: "Building from source, architecture, test plans and licensing notes.", groups: ["project", "notes"] },
  ];
  const byId = new Map(groups.map((g) => [g.id, g]));
  const rows = (g) => g.items.map((d) =>
    `<li><a href="${u(d.url)}"><b>${esc(d.title)}</b><span>${esc(d.summary)}</span></a></li>`).join("");
  const group = (g) => `<section class="dg" aria-labelledby="g-${g.id}"><h3 id="g-${g.id}">${esc(g.title)}</h3><ul>${rows(g)}</ul></section>`;
  const used = new Set();
  const bands = AUDIENCES.map((a) => {
    const gs = a.groups.map((id) => byId.get(id)).filter((g) => g && g.items.length);
    gs.forEach((g) => used.add(g.id));
    return { ...a, gs };
  });
  const rest = groups.filter((g) => !used.has(g.id) && g.items.length);
  if (rest.length) bands[bands.length - 1].gs.push(...rest);
  const quick = [
    ["Install openOMSI", "docs/getting-started/"],
    ["Keys and controls", "docs/driving/"],
    ["Install mods", "docs/mods/"],
    ["Play together", "docs/multiplayer/"],
    ["Fix a problem", "docs/troubleshooting/"],
  ].map(([t, h]) => `<a class="chip" href="${u(h)}">${t}</a>`).join("");
  const body = `<main id="main" class="wrap page docs-home">
  <header class="dh-head">
    <h1>Documentation</h1>
    <p class="lead">How to play openOMSI and how to make content for it.</p>
    <button class="dh-search js-only" type="button" data-search-open><svg viewBox="0 0 511.786 511.786" width="18" height="18" aria-hidden="true" fill="currentColor"><path d="M213.382,426.694c49.214,0.064,96.923-16.963,134.976-48.171l127.275,127.253c8.475,8.185,21.980,7.950,30.165-0.525 c7.984-8.267,7.984-21.373,0-29.641L378.545,348.337c74.545-91.240,61.011-225.636-30.229-300.181S122.680-12.855,48.135,78.385 S-12.876,304.020,78.364,378.566C116.472,409.701,164.172,426.704,213.382,426.694z"/></svg><span>Search the documentation</span></button>
    <nav class="chips" aria-label="Common questions">${quick}</nav>
  </header>
  ${bands.map((b) => `<section class="band" id="${b.id}" aria-labelledby="b-${b.id}">
    <div class="band-head"><h2 id="b-${b.id}">${b.title}</h2><p>${b.text}</p></div>
    <div class="band-groups">${b.gs.map(group).join("")}</div>
  </section>`).join("")}
  <p class="dh-foot muted">The docs live in the same repository as the code and cover the latest version. Missing something? <a href="https://github.com/${REPO}/issues/new/choose">Open an issue on GitHub</a> or ask on <a href="${DISCORD}">Discord</a>.</p>
</main>`;
  return pageShell({
    title: "Documentation", description: "The openOMSI documentation: playing, making maps and content, plugins, file formats and internals.",
    path: "/docs/", body, scripts: [], assetVersion: ctx.v,
  });
}

export const readMin = (doc) => Math.max(1, Math.round(doc.words / 220));
const pageMin = (p) => Math.max(1, Math.round(p.text.split(/\s+/).length / 220));

function navTree(groups, current) {
  const curDoc = current.doc;
  return groups.map((g) => {
    const open = g.items.includes(curDoc);
    return `<details class="nav-group"${open ? " open" : ""}><summary>${esc(g.title)}<span class="num">${g.items.length}</span></summary><ul>${g.items.map((d) => {
      const active = d === curDoc;
      const head = `<a href="${u(d.url)}"${active && current.kind !== "chapter" && current.kind !== "section" ? ' aria-current="page"' : ""}>${esc(d.title)}</a>`;
      let sub = "";
      if (active && d.pages.length > 1) {
        const overview = d.pages[0];
        const chapters = overview.children;
        sub = `<ul class="nav-sub">${chapters.map((c) => {
          const here = c === current || c.children.includes(current);
          const kids = here && c.children.length
            ? `<ul class="nav-sub">${c.children.map((s) => `<li><a href="${u(s.url)}"${s === current ? ' aria-current="page"' : ""}>${esc(s.title)}</a></li>`).join("")}</ul>` : "";
          return `<li><a href="${u(c.url)}"${c === current ? ' aria-current="page"' : ""}>${esc(c.title)}</a>${kids}</li>`;
        }).join("")}</ul>`;
      }
      return `<li${active ? ' class="is-open"' : ""}>${head}${sub}</li>`;
    }).join("")}</ul></details>`;
  }).join("");
}

function tocOf(page) {
  const lo = page.level + 1, hi = page.level + 2;
  const hs = page.headings.filter((h) => h.level >= lo && h.level <= hi);
  if (hs.length < 2) return "";
  return hs.map((h) => `<li class="lv${h.level - lo + 1}"><a href="#${esc(h.id)}">${esc(h.text)}</a></li>`).join("");
}

export function docPage(page, ctx) {
  const doc = page.doc;
  const toc = tocOf(page);
  const crumbs = [`<a href="${u("docs/")}">Docs</a>`];
  if (doc.group.title !== doc.title) crumbs.push(`<span>${esc(doc.group.title)}</span>`);
  if (page.kind === "chapter" || page.kind === "section") crumbs.push(`<a href="${u(doc.url)}">${esc(doc.title)}</a>`);
  if (page.kind === "section") crumbs.push(`<a href="${u(page.parent.url)}">${esc(page.parent.title)}</a>`);
  const isDocRoot = page.kind === "single" || page.kind === "overview";
  const lead = isDocRoot ? (doc.summary || "") : "";
  const edit = `https://github.com/${REPO}/edit/main/docs/${doc.file}.md`;
  const meta = [
    `${isDocRoot ? readMin(doc) : pageMin(page)} min read`,
    `${doc.group.title}`,
  ].filter(Boolean).map((m) => `<span>${m}</span>`).join("");

  let chapterList = "";
  if (page.kind === "overview") {
    chapterList = `<h2 id="chapters">Chapters</h2><ol class="doc-cards chapter-cards">${page.children.map((c, i) => {
      const first = c.sections[0]?.text?.slice(0, 150) || "";
      return `<li><a class="doc-card" href="${u(c.url)}"><b>${i + 1}. ${esc(c.title)}</b><span>${esc(first)}${first.length >= 150 ? "…" : ""}</span><small>${pageMin(c)} min read</small></a></li>`;
    }).join("")}</ol>`;
  } else if (page.kind === "chapter" && page.children.length) {
    chapterList = `<h2 id="sections">In this chapter</h2><ul class="section-list">${page.children.map((c) =>
      `<li><a href="${u(c.url)}">${esc(c.title)}</a><span class="num">${pageMin(c)} min</span></li>`).join("")}</ul>`;
  }

  const pn = (p, dir) => !p ? "" : `<a class="pn pn-${dir}" href="${u(p.url)}"><span>${dir === "prev" ? "Previous" : "Next"}</span><b>${esc(p.title)}</b>${p.doc !== doc ? `<small>${esc(p.doc.title)}</small>` : ""}</a>`;

  const body = `<div class="docs-layout">
  <nav class="docs-nav" id="docs-nav" aria-label="Documentation"><div class="nav-head"><a href="${u("docs/")}">All documentation</a><button type="button" class="nav-close" data-nav-close aria-label="Close the menu"><svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true" fill="currentColor"><path d="M18,6h0a1,1,0,0,0-1.414,0L12,10.586,7.414,6A1,1,0,0,0,6,6H6A1,1,0,0,0,6,7.414L10.586,12,6,16.586A1,1,0,0,0,6,18H6a1,1,0,0,0,1.414,0L12,13.414,16.586,18A1,1,0,0,0,18,18h0a1,1,0,0,0,0-1.414L13.414,12,18,7.414A1,1,0,0,0,18,6Z"/></svg></button></div><div class="nav-filter js-only"><svg class="filter-ico" viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path fill="currentColor" d="m14 24a1 1 0 0 1 -.6-.2l-4-3a1 1 0 0 1 -.4-.8v-5.62l-7.016-7.893a3.9 3.9 0 0 1 2.916-6.487h14.2a3.9 3.9 0 0 1 2.913 6.488l-7.013 7.892v8.62a1 1 0 0 1 -1 1z"/></svg><input type="search" placeholder="Filter pages" aria-label="Filter the documentation pages" data-nav-filter></div>${navTree(ctx.groups, page)}<p class="nav-none muted" hidden>No page matches.</p></nav>
  <div class="nav-scrim" data-nav-close aria-hidden="true"></div>
  <script src="${u("assets/js/nav.js")}?v=${ctx.v}"></script>
  <main id="main" class="docs-main">
    <div class="docs-bar"><button class="nav-toggle js-only" type="button" data-nav-toggle aria-expanded="false" aria-controls="docs-nav"><span class="burger" aria-hidden="true"></span>Menu</button><span class="docs-bar-title">${esc(doc.title)}</span></div>
    <article class="doc">
      <header class="doc-head">
        <p class="crumbs">${crumbs.join(" <i>/</i> ")}</p>
        <h1${page.id ? ` id="${esc(page.id)}"` : ""}>${esc(page.title)}</h1>
        ${lead ? `<p class="lead">${esc(lead)}</p>` : ""}
        <p class="meta">${meta}</p>
        ${toc ? `<details class="toc-m"><summary>On this page</summary><ol>${toc}</ol></details>` : ""}
      </header>
      <div class="doc-body">
        ${page.html}
        ${chapterList}
      </div>
      <nav class="prevnext" aria-label="Previous and next page">${pn(page.prev, "prev")}${pn(page.next, "next")}</nav>
      <p class="doc-foot muted">Something wrong or missing? <a href="${edit}" class="ext">Fix it on GitHub</a> or <a href="https://github.com/${REPO}/issues/new" class="ext">open an issue</a>.</p>
    </article>
  </main>
  <aside class="docs-toc" aria-label="On this page">${toc ? `<h2>On this page</h2><ol>${toc}</ol>` : ""}<div class="toc-tools"><a href="#main" data-top>Back to top</a><a href="${edit}">Edit this page</a><a href="https://github.com/${REPO}/issues/new/choose">Report a problem</a></div></aside>
</div>`;
  const desc = (isDocRoot ? doc.summary : page.sections[0]?.text?.slice(0, 160)) || doc.summary;
  return pageShell({
    title: page.kind === "single" || page.kind === "overview" ? doc.title : `${page.title} · ${doc.title}`,
    description: desc,
    path: page.url,
    body, bodyClass: "docs", scripts: [], assetVersion: ctx.v,
  });
}
