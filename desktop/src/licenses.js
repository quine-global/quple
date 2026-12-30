// The open source licenses page: what the app is built from (the list is
// made by build_licenses.rs when the app is built).
import { h } from "preact";
import { useEffect, useState } from "preact/hooks";
import htm from "htm";

const html = htm.bind(h);

export function Licenses({ onBack }) {
  const [data, setData] = useState(null);
  const [error, setError] = useState("");
  const [open, setOpen] = useState(null);
  useEffect(() => {
    window.__TAURI__.core
      .invoke("licenses")
      .then((raw) => setData(JSON.parse(raw)))
      .catch((err) => setError(String(err)));
  }, []);
  return html`
    <section class="screen">
      <div class="card">
        <h1>Open source licenses</h1>
        <p class="muted">
          Quple is built with this software. Calls run on Jitsi Meet (Apache License 2.0), from your Quple server's own Jitsi.
        </p>
        <button type="button" class="secondary" onClick=${onBack}>Back</button>
      </div>
      <div class="card licenses">
        ${error && html`<p class="error">${error}</p>`}
        ${!data && !error && html`<p class="muted">Loading…</p>`}
        ${data &&
        data.packages.map((p, i) => {
          const isOpen = open === i;
          return html`<div class="license" key=${i}>
            <button type="button" class="link-btn" aria-expanded=${isOpen} onClick=${() => setOpen(isOpen ? null : i)}>
              ${p.name} ${p.version}
            </button>
            <span class="muted">${p.license}</span>
            ${isOpen &&
            html`<p class="muted url">${p.url}</p>
              ${p.texts.length === 0 && html`<p class="muted">It came without a copy of its license; see its site.</p>`}
              ${p.texts.map((t) => html`<pre>${data.texts[t]}</pre>`)}`}
          </div>`;
        })}
      </div>
    </section>
  `;
}
