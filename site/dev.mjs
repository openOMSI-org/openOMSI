// Local preview server for site/dist with proper MIME types and no-cache headers.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const dist = path.join(here, "dist");
const MISSING = Symbol("missing");
const port = Number(process.env.PORT || 8765);

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".woff2": "font/woff2",
  ".ico": "image/x-icon",
  ".xml": "application/xml; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
};

const NO_CACHE = "no-store, no-cache, must-revalidate";

// true when `p` is dist itself or lies inside it (compared after symlinks are resolved)
const inside = (root, p) => {
  const rel = path.relative(root, p);
  return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel));
};

// the real file for a request path, or MISSING: symlinks are followed and must still end in dist
function resolve(urlPath) {
  let realDist;
  try { realDist = fs.realpathSync(dist); } catch { return MISSING; }
  let p = path.resolve(dist, "." + path.posix.normalize("/" + urlPath));
  if (!inside(dist, p)) return MISSING;
  try {
    p = fs.realpathSync(p);
    if (!inside(realDist, p)) return MISSING;
    if (fs.statSync(p).isDirectory()) {
      p = fs.realpathSync(path.join(p, "index.html"));
      if (!inside(realDist, p)) return MISSING;
    }
    return fs.statSync(p).isFile() ? p : MISSING;
  } catch {
    return MISSING;
  }
}

function send404(res) {
  res.writeHead(404, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": NO_CACHE });
  const page = resolve("/404.html");
  res.end(page === MISSING ? "Not found" : fs.readFileSync(page));
}

const server = http.createServer((req, res) => {
  let urlPath;
  try {
    urlPath = decodeURIComponent((req.url || "/").split("?")[0].split("#")[0]);
  } catch {
    // a malformed %-sequence: answer the request, keep the server running
    res.writeHead(400, { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": NO_CACHE });
    res.end("Bad request");
    return;
  }
  if (urlPath.includes("\0")) return send404(res);
  const filePath = resolve(urlPath);
  if (filePath === MISSING) return send404(res);
  const ext = path.extname(filePath).toLowerCase();
  res.writeHead(200, { "Content-Type": MIME[ext] || "application/octet-stream", "Cache-Control": NO_CACHE });
  fs.createReadStream(filePath)
    .on("error", () => res.destroy())
    .pipe(res);
});

server.listen(port, "127.0.0.1", () => {
  console.log(`Preview server running at http://127.0.0.1:${port}/`);
});
