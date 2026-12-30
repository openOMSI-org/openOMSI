// node --test services/serverlist
import test from "node:test";
import assert from "node:assert/strict";
import { cleanText, tunnelAddress, listingAddress, checkRegistration, checkIcon, statusProves, sourceKey, Limiter, ListingStore, givenUp, expired, MAX_TRIES, publicIp, statusBody, readStatus, MAX_STATUS } from "./logic.js";

test("texts: folded, cut, and refused when they carry hidden characters, addresses or blocked words", () => {
  assert.equal(cleanText("  Berlin   24/7  ", 48), "Berlin 24/7");
  assert.equal(cleanText("x".repeat(100), 10), "xxxxxxxxxx");
  assert.equal(cleanText("a‮b", 48), null);
  assert.equal(cleanText("line\nbreak", 48), null);
  assert.equal(cleanText("join discord.gg/abc", 48), null);
  assert.equal(cleanText("see www.example.org", 48), null);
  assert.equal(cleanText("Free Stuff", 48, ["free"]), null);
  assert.equal(cleanText(5, 48), "");
});

test("a tunnel address is a plain https host name", () => {
  assert.equal(tunnelAddress("https://abc-def.trycloudflare.com"), "https://abc-def.trycloudflare.com");
  assert.equal(tunnelAddress("https://ABC.trycloudflare.com/"), "https://abc.trycloudflare.com");
  for (const bad of ["http://abc.example.org", "https://127.0.0.1", "https://localhost", "https://a.local", "https://x.example.org:8443", "https://user@x.example.org", "https://x.example.org/path", "https://x.example.org/?a=1", "javascript:alert(1)", "", "https://nodots"]) {
    assert.equal(tunnelAddress(bad), null, bad);
  }
});

test("without a tunnel the sender's own public address and the web port are the address", () => {
  assert.equal(listingAddress({ web_port: 27025 }, "8.8.8.8"), "http://8.8.8.8:27025");
  assert.equal(listingAddress({ web_port: 27025 }, "2a00:1450::1"), "http://[2a00:1450::1]:27025");
  assert.equal(listingAddress({ web_port: 80 }, "8.8.8.8"), null);
  assert.equal(listingAddress({ web_port: 27025 }, "192.168.1.5"), null);
  assert.equal(listingAddress({ web_port: 27025 }, "10.0.0.1"), null);
  assert.equal(listingAddress({ web_port: 27025 }, "127.0.0.1"), null);
  assert.equal(listingAddress({ web_port: 27025 }, "::1"), null);
  assert.equal(listingAddress({ web_port: 27025 }, ""), null);
  // a tunnel wins, and nobody else's address can be named by the port field
  assert.equal(listingAddress({ address: "https://a.trycloudflare.com", web_port: 27025 }, "8.8.8.8"), "https://a.trycloudflare.com");
  assert.equal(listingAddress({ address: "http://198.51.100.1:27025", web_port: 27025 }, "8.8.8.8"), "http://8.8.8.8:27025");
});

test("a registration is refused for a name the list would not show", () => {
  const ok = checkRegistration({ name: "My server", motd: "Hello", map: "Berlin", max_players: 16, web_port: 27025, version: "0.3.40", protocol: 14 }, "8.8.8.8", {});
  assert.equal(ok.listing.name, "My server");
  assert.equal(ok.listing.address, "http://8.8.8.8:27025");
  assert.match(checkRegistration({ name: "Visit www.x.org", web_port: 27025 }, "8.8.8.8", {}).error, /name/);
  assert.match(checkRegistration({ name: "", web_port: 27025 }, "8.8.8.8", {}).error, /name/);
  assert.match(checkRegistration({ name: "ok", motd: "a​b", web_port: 27025 }, "8.8.8.8", {}).error, /message/);
  assert.match(checkRegistration({ name: "ok", web_port: 27025 }, "192.168.0.2", {}).error, /address/);
  assert.match(checkRegistration({ name: "badword here", web_port: 27025 }, "8.8.8.8", { BLOCKED_TERMS: "badword" }).error, /name/);
  assert.ok(checkRegistration(null, "1.2.3.4", {}).error);
  // numbers are bounded
  assert.equal(checkRegistration({ name: "x", web_port: 27025, max_players: 99999 }, "8.8.8.8", {}).listing.max_players, 1000);
});

function png(w, h, extra = 40) {
  const b = new Uint8Array(33 + extra);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  new DataView(b.buffer).setUint32(16, w);
  new DataView(b.buffer).setUint32(20, h);
  return Buffer.from(b).toString("base64");
}

test("an icon is a small real PNG", () => {
  assert.ok(checkIcon(png(64, 64)));
  assert.equal(checkIcon(png(65, 64)), null);
  assert.equal(checkIcon(png(0, 64)), null);
  assert.equal(checkIcon(png(64, 64, 20000)), null);
  assert.equal(checkIcon(Buffer.from("GIF89a" + "x".repeat(60)).toString("base64")), null);
  assert.equal(checkIcon("not base64!"), null);
  assert.equal(checkIcon(""), null);
});

test("a status page proves a listing only with the challenge and the name", () => {
  assert.ok(statusProves({ list_challenge: "abc", name: "N" }, "abc", "N"));
  assert.ok(!statusProves({ list_challenge: "abd", name: "N" }, "abc", "N"));
  const long = "a".repeat(47) + "🚌";
  assert.ok(statusProves({ list_challenge: "abc", name: long }, "abc", cleanText(long, 48)));
  assert.ok(!statusProves({ list_challenge: "abc", name: "Other" }, "abc", "N"));
  assert.ok(!statusProves(null, "abc", "N"));
  assert.ok(!statusProves("abc", "abc", "N"));
  // (the page says the name as server.cfg has it: folded and cut like the listing's)
  assert.ok(statusProves({ list_challenge: "abc", name: "My   server " }, "abc", "My server"));
  assert.ok(statusProves({ list_challenge: "abc", name: "x".repeat(60) }, "abc", "x".repeat(48)));
  // an IPv6 sender counts by its /64
  assert.equal(sourceKey("2001:db8:1:2:aaaa::1"), sourceKey("2001:DB8:1:2:0:0:0:ffff"));
  assert.notEqual(sourceKey("2001:db8:1:3::1"), sourceKey("2001:db8:1:2::1"));
  assert.equal(sourceKey("8.8.8.8"), "8.8.8.8");
});

test("a source may register only so often", () => {
  const l = new Limiter(3, 1000);
  assert.ok(l.allow("a", 0) && l.allow("a", 1) && l.allow("a", 2));
  assert.ok(!l.allow("a", 3));
  assert.ok(l.allow("b", 3));
  assert.ok(l.allow("a", 1500));
  l.sweep(5000);
  assert.equal(l.hits.size, 0);
});

test("listings outlive the object's memory: a woken object reads them back from storage (#4165)", async () => {
  const kept = new Map();
  const storage = {
    async list({ prefix }) { return new Map([...kept].filter(([k]) => k.startsWith(prefix))); },
    async put(k, v) { kept.set(k, structuredClone(v)); },
    async delete(k) { kept.delete(k); },
  };
  const before = new ListingStore(storage);
  await before.load();
  await before.save({ id: "a1", name: "Berlin", beat: 1 });
  await before.save({ id: "b2", name: "Spandau", beat: 1 });
  const l = before.get("a1");
  l.beat = 2;
  await before.save(l);
  await before.delete("b2");
  // (hibernated: a new object over the same storage)
  const after = new ListingStore(storage);
  await after.load();
  assert.equal(after.size, 1);
  assert.equal(after.get("a1").beat, 2);
  assert.equal(after.get("b2"), undefined);
  assert.deepEqual([...after].map(([id]) => id), ["a1"]);
});

test("a server that cannot be reached is told to wait, and its listing lasts until it asks again", () => {
  const min = 60 * 1000;
  const l = { verified: false, tries: MAX_TRIES - 1, beat: 0 };
  assert.equal(givenUp(l), false);
  assert.equal(expired(l, 4 * min), true);
  l.tries = MAX_TRIES;
  assert.equal(givenUp(l), true);
  assert.equal(expired(l, 11 * min), false);
  assert.equal(expired(l, 16 * min), true);
  assert.equal(givenUp({ ...l, verified: true }), false);
  assert.equal(givenUp({ verified: false, beat: 0 }), false, "a listing stored before `tries`");
});

test("only public internet addresses are connected to", () => {
  for (const good of ["8.8.8.8", "1.1.1.1", "100.63.255.255", "100.128.0.0", "172.32.0.1", "223.255.255.255", "2a00:1450::1", "2001:4860:4860::8888"]) assert.ok(publicIp(good), good);
  for (const bad of [
    "0.0.0.0", "10.1.2.3", "100.64.0.1", "100.127.255.255", "127.0.0.1", "169.254.169.254", "172.16.0.1", "172.31.255.255", "192.0.0.1", "192.0.2.1", "192.88.99.1", "192.168.0.1", "198.18.0.1", "198.19.255.255", "198.51.100.1", "203.0.113.1", "224.0.0.1", "239.255.255.255", "240.0.0.1", "255.255.255.255", "010.0.0.1", "256.1.1.1", "1.2.3", "2130706433",
    "::", "::1", "::ffff:127.0.0.1", "::ffff:8.8.8.8", "::ffff:7f00:1", "64:ff9b::7f00:1", "64:ff9b:1::1", "100::1", "2001::1", "2001:2::1", "2001:db8::1", "2002:7f00:1::1", "3ffe::1", "3fff::1", "5f00::1", "fc00::1", "fd12::1", "fe80::1", "fe80::1%eth0", "fec0::1", "ff02::1", "2a00:::::1", "example.org", "", null,
  ]) assert.ok(!publicIp(bad), String(bad));
});

const bytes = (s) => new TextEncoder().encode(s);
const BODY = '{"name":"Berlin ü","list_challenge":"abc"}';
const LEN = bytes(BODY).length;
const OK = `HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: ${LEN}\r\nConnection: close\r\n\r\n${BODY}`;
const chunked = (...chunks) => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n" + chunks.map((c) => bytes(c).length.toString(16) + "\r\n" + c + "\r\n").join("") + "0\r\n\r\n";

test("a status answer: 200 with a length, chunked, or ended by the close", () => {
  assert.equal(statusBody(bytes(OK)), BODY);
  assert.equal(statusBody(bytes(OK + "junk")), BODY);
  assert.equal(statusBody(bytes(chunked(BODY.slice(0, 10), BODY.slice(10)))), BODY);
  assert.equal(statusBody(bytes("HTTP/1.0 200 OK\r\n\r\n" + BODY)), BODY);
});

test("a status answer is refused when it is not a whole 200 of a sane size", () => {
  for (const [answer, why] of [
    ["HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n", /answered 403/],
    ["HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1/\r\n\r\n", /answered 302/],
    ["SSH-2.0-OpenSSH\r\n", /no HTTP answer/],
    ["", /no HTTP answer/],
    ["HTTP/1.1 200 OK\r\nContent-Length: 10\r\n", /no HTTP answer/],
    [OK.slice(0, -3), /cut short/],
    [chunked(BODY).slice(0, -5), /cut short/],
    ["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffff\r\nabc\r\n", /cut short/],
    ["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n", /cut short/],
    ["HTTP/1.1 200 OK\r\n\r\n" + "x".repeat(MAX_STATUS + 1), /too big/],
  ]) assert.throws(() => statusBody(bytes(answer)), why, answer.slice(0, 40));
});

// A socket as `cloudflare:sockets` gives one, answering with `parts`, then closing or not.
function socketOf(parts, { ends = true } = {}) {
  const seen = { sent: "", closed: false };
  const connect = (to) => {
    seen.to = to;
    return {
      writable: new WritableStream({ write(c) { seen.sent += new TextDecoder().decode(c); } }),
      readable: new ReadableStream({
        start(c) {
          for (const p of parts) c.enqueue(typeof p === "string" ? bytes(p) : p);
          if (ends) c.close();
        },
      }),
      close: async () => { seen.closed = true; },
    };
  };
  return { connect, seen };
}

test("a server without a tunnel is asked over its socket", async () => {
  const { connect, seen } = socketOf([OK.slice(0, 7), OK.slice(7)]);
  assert.equal(await readStatus(connect, "http://8.8.8.8:27025"), BODY);
  assert.deepEqual(seen.to, { hostname: "8.8.8.8", port: 27025 });
  assert.match(seen.sent, /^GET \/status HTTP\/1\.1\r\nHost: 8\.8\.8\.8:27025\r\n.*Connection: close\r\n\r\n$/s);
  assert.ok(seen.closed);
  const v6 = socketOf([OK]);
  await readStatus(v6.connect, "http://[2a00:1450::1]:27025");
  assert.deepEqual(v6.seen.to, { hostname: "[2a00:1450::1]", port: 27025 });
});

test("an answer of the length it names does not wait for the close", async () => {
  const open = socketOf([OK.slice(0, 20), OK.slice(20, -5), OK.slice(-5)], { ends: false });
  assert.equal(await readStatus(open.connect, "http://8.8.8.8:27025", 200), BODY);
  assert.ok(open.seen.closed);
});

test("the socket is given up on when the answer is too big or too slow", async () => {
  const big = socketOf(Array(20).fill(new Uint8Array(8192)), { ends: false });
  await assert.rejects(readStatus(big.connect, "http://8.8.8.8:27025"), /too big/);
  assert.ok(big.seen.closed);
  for (const parts of [[], [OK.slice(0, 20)]]) {
    const slow = socketOf(parts, { ends: false });
    await assert.rejects(readStatus(slow.connect, "http://8.8.8.8:27025", 20), /timed out/);
    assert.ok(slow.seen.closed);
  }
});

test("nothing is opened to a reserved address, a low port or another scheme", async () => {
  const connect = () => assert.fail("connected");
  for (const bad of ["http://127.0.0.1:27025", "http://0x7f000001:27025", "http://[::1]:27025", "http://[::ffff:10.0.0.1]:27025", "http://192.168.1.1:27025", "http://localhost:27025", "http://example.org:27025", "http://8.8.8.8", "http://8.8.8.8:25", "https://8.8.8.8:27025"]) {
    await assert.rejects(readStatus(connect, bad), /not a public address/, bad);
  }
});
