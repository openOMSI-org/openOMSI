// "Sign in through Steam" (OpenID 2.0): Steam's page asks for the password, we only hear which
// account it was.

import { hex } from "../serverlist/logic.js";

export const STEAM = "https://steamcommunity.com/openid/login";
const NS = "http://specs.openid.net/auth/2.0";
const ANY = NS + "/identifier_select";
const FRESH_MS = 30 * 60 * 1000;
const FIELDS = ["ns", "mode", "op_endpoint", "claimed_id", "identity", "return_to", "response_nonce", "assoc_handle", "signed", "sig"];
const SIGNED = ["op_endpoint", "claimed_id", "identity", "return_to", "response_nonce", "assoc_handle"];

export function signInAddress(returnTo) {
  const q = new URLSearchParams({
    "openid.ns": NS,
    "openid.mode": "checkid_setup",
    "openid.return_to": returnTo,
    "openid.realm": new URL(returnTo).origin,
    "openid.identity": ANY,
    "openid.claimed_id": ANY,
  });
  return `${STEAM}?${q}`;
}

/** The SteamID in Steam's answer `query`, once Steam itself has confirmed it; else null. */
export async function steamIdOf(query, returnTo, now, ask = fetch) {
  const one = (k) => {
    const all = query.getAll("openid." + k);
    return all.length === 1 ? all[0] : null;
  };
  const id = /^https?:\/\/steamcommunity\.com\/openid\/id\/(7656119\d{10})$/.exec(one("claimed_id") ?? "");
  const signed = (one("signed") ?? "").split(",");
  if (!id || one("ns") !== NS || one("mode") !== "id_res" || one("op_endpoint") !== STEAM) return null;
  if (one("identity") !== one("claimed_id") || one("return_to") !== returnTo) return null;
  // (it starts with its date; the book remembers it for longer than it is taken here)
  if (!(Math.abs(now - Date.parse((one("response_nonce") ?? "").slice(0, 20))) < FRESH_MS)) return null;
  if (!SIGNED.every((k) => signed.includes(k))) return null;
  // (only the fields read here: Steam must judge the same ones)
  if (FIELDS.some((k) => one(k) === null)) return null;
  const body = new URLSearchParams(FIELDS.map((k) => ["openid." + k, one(k)]));
  body.set("openid.mode", "check_authentication");
  const answer = await ask(STEAM, { method: "POST", body, redirect: "manual", signal: AbortSignal.timeout(10000) });
  if (answer.status !== 200) return null;
  return (await answer.text()).split("\n").includes("is_valid:true") ? id[1] : null;
}

// The key Valve signs app ownership tickets with (its public universe's; exponent 17). Not in
// Valve's documentation: SteamKit's KeyDictionary.cs and node-steam-crypto's system.pem have it.
export const VALVE = BigInt("0xdfec1ad62c10662c17353a14b07c59117f9dd3d82b7ae3e015cd191e46e87b8774a2184631a9031479828ee945a24912a923687389cf69a1b16146bdc1bebfd6011bd881d4dc90fbfe4f527366cb9570d7c58eba1c7a3375a1623446bb60b78068fa13a77a8a374b9ec6f45d5f3a99f99ec43ae963a2bb881928e0e714c04289");
const OMSI2 = 252530;
const SIGNATURE = 128;
const SHA1_PREFIX = "3021300906052b0e03021a05000414";

// (WebCrypto takes no exponent but 3 and 65537 everywhere)
async function signedBy(modulus, data, signature) {
  const number = (bytes) => BigInt("0x" + hex(bytes));
  const s = number(signature);
  if (s >= modulus) return false;
  let m = s;
  for (let i = 0; i < 4; i++) m = (m * m) % modulus;
  m = (m * s) % modulus;
  const digest = SHA1_PREFIX + hex(new Uint8Array(await crypto.subtle.digest("SHA-1", data)));
  return m === BigInt("0x0001" + "ff".repeat(SIGNATURE - 3 - digest.length / 2) + "00" + digest);
}

/** The SteamID a signed, valid ownership ticket (hex) gives OMSI 2 to; else null. */
export async function ownerOf(ticket, now, modulus = VALVE) {
  if (typeof ticket !== "string" || !/^([0-9a-f]{2}){170,8192}$/.test(ticket)) return null;
  const bytes = Uint8Array.from(ticket.match(/../g), (b) => parseInt(b, 16));
  const v = new DataView(bytes.buffer);
  // (u32 length, version; u64 SteamID; u32 app, two addresses, flags, made, expires; licences)
  const length = v.getUint32(0, true);
  if (length !== bytes.length - SIGNATURE || length < 42) return null;
  if (v.getUint32(16, true) !== OMSI2 || v.getUint32(36, true) * 1000 <= now) return null;
  return (await signedBy(modulus, bytes.subarray(0, length), bytes.subarray(length))) ? String(v.getBigUint64(8, true)) : null;
}
