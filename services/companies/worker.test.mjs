import test from "node:test";
import assert from "node:assert/strict";
import { bound, objectState } from "../serverlist/runtime.mjs";
import { signedText } from "./logic.js";

const { default: worker, Door, Everybody } = await import("./worker.js");
const text = (b) => Buffer.from(b).toString("base64url");

function service() {
  const signIns = new Set(["pc", "phone"]);
  const friends = {
    who: async (token) => (signIns.has(token) ? "S1" : null),
    signOutOthers: async (token) => { for (const t of signIns) if (t !== token) signIns.delete(t); },
  };
  const everybody = new Everybody(objectState(), {});
  const env = { PLAYERS: bound(everybody), FRIENDS: bound(friends), DOOR: bound(new Door(objectState(), {})), LIMIT: { limit: async () => ({ success: true }) } };
  const device = async () => {
    const { publicKey, privateKey } = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
    const key = text(await crypto.subtle.exportKey("raw", publicKey));
    const send = async (what, body) => {
      const path = "/v1/player" + what, b = JSON.stringify(body), time = Date.now();
      const sign = text(await crypto.subtle.sign("Ed25519", privateKey, new TextEncoder().encode(await signedText(path, time, b))));
      const r = await worker.fetch(new Request("https://x" + path, { method: "POST", body: b, headers: { "X-Key": key, "X-Time": String(time), "X-Sign": sign, "CF-Connecting-IP": "8.8.8.8" } }), env);
      return { status: r.status, ...(await r.json()) };
    };
    return { key, send };
  };
  return { friends, signIns, everybody, device };
}

async function twoDevices() {
  const s = service(), pc = await s.device(), phone = await s.device();
  assert.equal((await pc.send("/steam", { token: "pc" })).status, 200);
  assert.equal((await phone.send("/steam", { token: "phone" })).devices.length, 2);
  return { ...s, pc, phone };
}

test("a device that asks while it is being removed stays removed", async () => {
  const { friends, pc, phone } = await twoDevices();
  const end = friends.signOutOthers;
  let asked;
  friends.signOutOthers = async (token) => { asked = await phone.send("/steam", { token: "phone" }); await end(token); };
  assert.equal((await pc.send("/remove", { device: phone.key, token: "pc" })).devices.length, 1);
  assert.equal(asked.status, 200);
  assert.equal((await phone.send("", {})).me, null);
});

test("a removal that is refused leaves the other devices signed in", async () => {
  const { signIns, pc, phone } = await twoDevices();
  assert.equal((await pc.send("/remove", { device: pc.key, token: "pc" })).status, 409);
  assert.equal((await pc.send("/remove", { device: "gone", token: "pc" })).status, 409);
  assert.deepEqual([...signIns], ["pc", "phone"]);
  assert.equal((await pc.send("/remove", { device: phone.key, token: "pc" })).status, 200);
  assert.deepEqual([...signIns], ["pc"]);
});

test("a device whose sign-in ends while it is being added is not added", async () => {
  const { friends, pc, phone } = await twoDevices();
  const who = friends.who;
  friends.who = async (token) => {
    const account = await who(token);
    if (token === "phone" && account) await pc.send("/remove", { device: phone.key, token: "pc" });
    return account;
  };
  assert.equal((await phone.send("/steam", { token: "phone" })).status, 401);
  assert.equal((await phone.send("", {})).me, null);
  assert.equal((await pc.send("", {})).devices.length, 1);
});

test("a Steam sign-in on a full list ends the other sign-ins", async () => {
  const { signIns, everybody, device, pc } = await twoDevices();
  const { me } = await pc.send("", {});
  for (let i = 0; i < 8; i++) {
    const { code } = (await everybody.act(pc.key, "code", {}, null)).body;
    assert.equal((await everybody.act("k" + i, "device", { code }, null)).status, 200);
  }
  signIns.add("new");
  const added = await (await device()).send("/steam", { token: "new" });
  assert.deepEqual([added.status, added.me, added.devices.length], [200, me, 10]);
  assert.deepEqual([...signIns], ["new"]);
});

test("one IPv6 /48 has twenty times what one address has in a day", async () => {
  const door = new Door(objectState(), {});
  let founded = 0;
  for (let i = 0; i < 200; i++) if (await door.may("found", `2001:db8:1:${i.toString(16)}::/64`)) founded++;
  assert.equal(founded, 100);
  assert.equal(await door.may("found", "2001:db8:2:0::/64"), true);
  for (let i = 0; i < 5; i++) assert.equal(await door.may("found", "8.8.8.8"), true);
  assert.equal(await door.may("found", "8.8.8.8"), false);
});
