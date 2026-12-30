// The incoming-call panel (incoming.html). ring.rs sets window.QUPLE_CALL
// before this runs.
(function () {
  const call = window.QUPLE_CALL || { meetingId: "", from: "", server: "" };
  const { emitTo } = window.__TAURI__.event;

  document.getElementById("name").textContent = call.from;
  // Which Quple server they're on: a username is only unique there.
  document.getElementById("server").textContent = `on ${call.server}`;
  const avatar = document.getElementById("avatar");
  avatar.textContent = (call.from.trim()[0] || "?").toUpperCase();
  // A steady colour per caller.
  let hash = 0;
  for (const ch of call.from) hash = (hash * 31 + ch.codePointAt(0)) >>> 0;
  avatar.style.setProperty("--hue", String(hash % 360));

  let sent = false;
  const send = (action) => {
    if (sent) return;
    sent = true;
    // app.js answers or declines; the panel closes when the ringing stops.
    emitTo("main", "call-panel", { action, meetingId: call.meetingId });
  };
  document.getElementById("accept").addEventListener("click", () => send("accept"));
  document.getElementById("decline").addEventListener("click", () => send("decline"));
})();
