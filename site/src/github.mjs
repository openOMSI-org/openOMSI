// What the site shows of GitHub (releases, their notes, the issue list) is read once, here, when the
// site is built, and served from openomsi.org itself: a visitor's browser then neither waits for
// GitHub nor runs into its request limit (60 an hour for a visitor without a token), and a bad
// answer from GitHub (it does give out error pages) costs nothing. That holds for the discussions of
// the issues too: their comments are read here and written next to the pages. The page still asks
// GitHub in the background whether something is newer than the build knew (see static/js/dynamic.js).
//
// The last good answer is kept in .cache/: a build that cannot reach GitHub uses it.

import fs from "node:fs";
import path from "node:path";
import { REPO } from "./config.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function api(url, tries = 4) {
  const headers = { Accept: "application/vnd.github+json", "User-Agent": "openomsi-site-build" };
  if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  let last;
  for (let i = 0; i < tries; i++) {
    try {
      const r = await fetch(url, { headers, signal: AbortSignal.timeout(30000) });
      const text = await r.text();
      if (!r.ok) throw new Error(`${r.status}`);
      return JSON.parse(text); // (an error page with status 200 is not JSON: that retries too)
    } catch (e) {
      last = e;
      await sleep(1500 * (i + 1));
    }
  }
  throw new Error(`${url}: ${last?.message}`);
}

async function fetchRaw() {
  const base = `https://api.github.com/repos/${REPO}`;
  const releases = [];
  for (let page = 1; page < 10; page++) {
    const batch = await api(`${base}/releases?per_page=100&page=${page}`);
    releases.push(...batch);
    if (batch.length < 100) break;
  }
  const latest = await api(`${base}/releases/latest`);
  const issues = {};
  for (const state of ["open", "closed"]) {
    const list = await api(`${base}/issues?state=${state}&per_page=100&sort=updated`);
    issues[state] = list.filter((i) => !i.pull_request);
  }
  // every comment of the repository, oldest first: a few pages instead of a request per issue
  let comments = {};
  try {
    for (let page = 1; page <= 50; page++) {
      const batch = await api(`${base}/issues/comments?sort=created&direction=asc&per_page=100&page=${page}`);
      for (const c of batch) {
        const n = Number(c.issue_url?.split("/").pop());
        (comments[n] ||= []).push({ user: who(c.user), created_at: c.created_at, html_url: c.html_url, body: c.body || "" });
      }
      if (batch.length < 100) break;
    }
  } catch (e) {
    console.warn(`  ! GitHub comments: ${e.message}; unchanged discussions are taken from the cached copy`);
    comments = null;
  }
  const numbers = new Set([...issues.open, ...issues.closed].map((i) => i.number));
  return {
    fetched: new Date().toISOString(),
    latest: latest.tag_name,
    releases: releases
      .filter((r) => !r.draft && /^v\d+\.\d+\.\d+$/.test(r.tag_name))
      .map((r) => ({
        tag_name: r.tag_name, name: r.name, prerelease: r.prerelease, published_at: r.published_at, html_url: r.html_url,
        body: r.body || "",
        assets: (r.assets || []).map((a) => ({ name: a.name, size: a.size, browser_download_url: a.browser_download_url })),
      })),
    issues: Object.fromEntries(Object.entries(issues).map(([k, list]) => [k, list.map((i) => ({
      number: i.number, title: i.title, state: i.state, state_reason: i.state_reason || null, comments: i.comments,
      created_at: i.created_at, updated_at: i.updated_at, closed_at: i.closed_at || null, html_url: i.html_url,
      user: who(i.user), labels: (i.labels || []).map((l) => ({ name: l.name, color: l.color })), body: i.body || "",
    }))])),
    comments: comments && Object.fromEntries(Object.entries(comments).filter(([n]) => numbers.has(Number(n)))),
  };
}
// (a deleted account shows as "ghost", as on GitHub)
const who = (u) => ({ login: u?.login || "ghost", avatar_url: u?.avatar_url || "" });

// The comments did not come: an issue that has not changed since the cached copy keeps its discussion
// from there, the others are left out and their pages ask GitHub.
function keepComments(raw, cache) {
  if (raw.comments) return;
  let old = null;
  try { old = JSON.parse(fs.readFileSync(cache, "utf8")); } catch {}
  const before = new Map([...(old?.issues?.open || []), ...(old?.issues?.closed || [])].map((i) => [i.number, i.updated_at]));
  raw.comments = {};
  for (const i of [...raw.issues.open, ...raw.issues.closed]) {
    const kept = old?.comments?.[i.number];
    if (kept && before.get(i.number) === i.updated_at) raw.comments[i.number] = kept;
  }
}

// An issue's discussion is complete when every comment GitHub counts is there; only then is it
// written for the page (an incomplete one would look like the whole thread).
export const discussion = (gh, i) => {
  const list = gh.comments?.[i.number] || [];
  return typeof i.body === "string" && list.length === i.comments ? list : null;
};

export async function loadGithub(cacheDir) {
  fs.mkdirSync(cacheDir, { recursive: true });
  const cache = path.join(cacheDir, "github.json");
  try {
    const raw = await fetchRaw();
    keepComments(raw, cache);
    fs.writeFileSync(cache, JSON.stringify(raw));
    return raw;
  } catch (e) {
    if (fs.existsSync(cache)) {
      console.warn(`  ! GitHub: ${e.message}; using the cached copy`);
      return JSON.parse(fs.readFileSync(cache, "utf8"));
    }
    console.warn(`  ! GitHub: ${e.message}; the pages will ask GitHub themselves`);
    return null;
  }
}

// Release notes are Markdown written by the maintainers; the raw HTML in them is held to a short
// list of tags and attributes (images, mostly), everything else shows as text.
const TAGS = new Set(["img", "picture", "source", "br", "details", "summary", "sub", "sup", "kbd", "b", "i", "em", "strong", "p", "span"]);
const ATTRS = new Set(["src", "srcset", "alt", "width", "height", "title", "align", "media", "class"]);
const escText = (t) => t.replace(/&(?![a-z0-9#]+;)/gi, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const escAttr = (t) => t.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function safeTag(tag) {
  const m = tag.match(/^<(\/?)([a-z][a-z0-9]*)(\s[^>]*?)?\/?>$/i);
  const name = m?.[2].toLowerCase();
  if (!TAGS.has(name)) return escText(tag);
  if (m[1]) return `</${name}>`;
  let out = `<${name}`;
  for (const [, a, , dq, sq, bare] of (m[3] || "").matchAll(/([a-z-]+)\s*=\s*("([^"]*)"|'([^']*)'|([^\s"'=<>`]+))/gi)) {
    const attr = a.toLowerCase();
    const value = dq ?? sq ?? bare;
    if (!ATTRS.has(attr) || ((attr === "src" || attr === "srcset") && !/^https:\/\//i.test(value))) continue;
    out += ` ${attr}="${escAttr(value)}"`;
  }
  return out + ">";
}

export const safeHtml = (html) => html.split(/(<[^<>]*>)/).map((p, i) => (i % 2 ? safeTag(p) : escText(p))).join("");
