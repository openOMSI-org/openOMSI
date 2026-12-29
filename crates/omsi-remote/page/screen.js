"use strict";
// The bus's own screen, full size: its picture comes from the game, touches go back.
(() => {
  const img = document.getElementById("screen");
  let token = null;
  try { token = localStorage.getItem("openomsi.token"); } catch (_) {}
  if (!token) { location.replace("/"); return; }
  let ws = null, down = false, heard = 0;
  const send = m => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(m)); };
  function connect() {
    ws = new WebSocket(`ws://${location.host}/ws`);
    ws.onopen = () => { heard = Date.now(); send({ t: "hello", token }); };
    ws.onmessage = e => {
      heard = Date.now();
      if (typeof e.data !== "string") return;
      const m = JSON.parse(e.data);
      if (m.t === "denied" && m.reason === "token") location.replace("/");
      if (m.t !== "screen") return;
      img.hidden = !m.has;
      if (m.has) {
        document.title = m.name;
        img.src = `/vt/~screen.jpg?k=${encodeURIComponent(token)}&v=${m.v}`;
      }
    };
    ws.onclose = () => { img.hidden = true; setTimeout(connect, 1000); };
  }
  setInterval(() => {
    send({ t: "ping" });
    if (ws && ws.readyState === 1 && Date.now() - heard > 5000) ws.close();
  }, 1000);
  // The picture keeps its shape, so the touch is measured on the part of the element it fills.
  function at(e) {
    const r = img.getBoundingClientRect();
    const s = Math.min(r.width / img.naturalWidth, r.height / img.naturalHeight);
    const w = img.naturalWidth * s, h = img.naturalHeight * s;
    const u = (e.clientX - r.left - (r.width - w) / 2) / w;
    const v = (e.clientY - r.top - (r.height - h) / 2) / h;
    return { u: Math.min(1, Math.max(0, u)), v: Math.min(1, Math.max(0, v)), in: u >= 0 && u <= 1 && v >= 0 && v <= 1 };
  }
  function touch(k, e) {
    const p = at(e);
    send({ t: "screen", k, u: p.u, v: p.v });
  }
  img.addEventListener("pointerdown", e => {
    if (!at(e).in) return;
    e.preventDefault();
    img.setPointerCapture(e.pointerId);
    down = true;
    touch("down", e);
  });
  img.addEventListener("pointermove", e => { if (down) touch("move", e); });
  const up = e => { if (down) { down = false; touch("up", e); } };
  img.addEventListener("pointerup", up);
  img.addEventListener("pointercancel", up);
  connect();
})();
