// node textures.mjs <folder of the source photos> <texture folder to write>   (CHROME=<browser>)
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [raw, to] = process.argv.slice(2).map((p) => resolve(p));
const chrome = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const page = new URL("textures.html", import.meta.url);
page.searchParams.set("raw", pathToFileURL(raw).href);
const html = execFileSync(
  chrome,
  ["--headless=new", "--disable-gpu", "--allow-file-access-from-files", "--virtual-time-budget=60000", "--dump-dom", page.href],
  { maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "ignore"] },
).toString();
const files = JSON.parse(html.slice(html.indexOf("{", html.indexOf("<body>")), html.lastIndexOf("}") + 1));
for (const [name, url] of Object.entries(files)) {
  const path = join(to, name);
  mkdirSync(dirname(path), { recursive: true });
  const bytes = Buffer.from(url.slice(url.indexOf(",") + 1), "base64");
  writeFileSync(path, bytes);
  console.log(name, bytes.length);
}
