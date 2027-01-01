import test from "node:test";
import assert from "node:assert/strict";
import { objectState } from "../serverlist/runtime.mjs";
import { challengeOf } from "./logic.js";

const { Book } = await import("./worker.js");

// A connection whose other end never answers a close: it stays in the list, as Cloudflare keeps it.
class Socket {
  readyState = WebSocket.OPEN;
  sent = [];
  close() { this.readyState = WebSocket.CLOSING; }
  send(text) { this.sent.push(text); }
  serializeAttachment(a) { this.attachment = structuredClone(a); }
  deserializeAttachment() { return structuredClone(this.attachment); }
}

// (Node makes no answer with status 101)
const Answer = globalThis.Response;
globalThis.Response = class extends Answer {
  constructor(body, init = {}) {
    super(body, { ...init, status: init.status === 101 ? 200 : init.status });
    if (init.status === 101) Object.defineProperty(this, "status", { value: 101 });
  }
};
globalThis.WebSocketRequestResponsePair = class {};
globalThis.WebSocketPair = class { 0 = new Socket(); 1 = new Socket(); };

async function book() {
  const sockets = [];
  const state = {
    ...objectState(),
    setWebSocketAutoResponse() {},
    getWebSocketAutoResponseTimestamp: () => null,
    acceptWebSocket(ws, tags) { sockets.push(Object.assign(ws, { tags })); },
    getWebSockets: (tag) => sockets.filter((ws) => !tag || ws.tags.includes(tag)),
    getTags: (ws) => ws.tags,
  };
  const b = new Book(state, {});
  const signIn = async (steamId, nonce) => {
    const verifier = "v".repeat(43);
    const { code } = (await b.signedIn(steamId, nonce, await challengeOf(verifier))).body;
    return (await b.signIn("ip", { code, verifier, name: "Ana" })).body.token;
  };
  const connect = async (token) => (await b.fetch(new Request("https://x/v1/live", { headers: { Authorization: "Bearer " + token } }))).status;
  return { b, sockets, signIn, connect };
}

test("a connection that was signed out changes nothing any more", async () => {
  const { b, sockets, signIn, connect } = await book();
  const here = await signIn("76561197960287930", "1"), lost = await signIn("76561197960287930", "2");
  assert.equal(await connect(lost), 101);
  assert.equal(await connect(here), 101);
  const [old, mine] = sockets;
  const name = async () => b.friends.account(await b.who(here)).name;
  b.webSocketMessage(old, JSON.stringify({ do: "name", name: "Before" }));
  assert.equal(await name(), "Before");
  await b.signOutOthers(here);
  b.webSocketMessage(old, JSON.stringify({ do: "name", name: "After" }));
  assert.equal(await name(), "Before");
  b.webSocketMessage(mine, JSON.stringify({ do: "name", name: "Mine" }));
  assert.equal(await name(), "Mine");
});

test("an account has eight open connections, and sixty-four with those that do not close", async () => {
  const { sockets, signIn, connect } = await book();
  const ana = await signIn("76561197960287930", "1"), ben = await signIn("76561197960287931", "2");
  for (let i = 0; i < 64; i++) assert.equal(await connect(ana), 101);
  assert.equal(sockets.filter((ws) => ws.readyState === WebSocket.OPEN).length, 8);
  assert.equal(await connect(ana), 429);
  assert.equal(await connect(ben), 101);
  sockets.splice(0, 1);
  assert.equal(await connect(ana), 101);
});
