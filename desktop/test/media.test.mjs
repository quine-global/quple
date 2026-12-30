// node --test desktop/test/*.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { nextMedia } from "../src/media.js";

const on = { audioMuted: false, videoMuted: false };
const off = { audioMuted: true, videoMuted: true };

test("a mic and camera that never opened aren't remembered as off", () => {
  assert.deepEqual(nextMedia(on, off, { audio: false, video: false }), on);
});
test("switching off one that worked is remembered", () => {
  assert.deepEqual(nextMedia(on, off, { audio: false, video: true }), { audioMuted: false, videoMuted: true });
});
test("starting off and staying off stays off; switching on is remembered", () => {
  assert.deepEqual(nextMedia(off, off, { audio: false, video: false }), off);
  assert.deepEqual(nextMedia(off, on, { audio: true, video: true }), on);
});

// The script lib.rs puts in the meeting page, against a stand-in for Jitsi.
function report(tracks, media) {
  const rs = readFileSync(new URL("../src-tauri/src/lib.rs", import.meta.url), "utf8");
  const script = rs.split('MEETING_STATE_SCRIPT: &str = r#"')[1].split('"#;')[0];
  const document = { title: "", head: { appendChild: (el) => (document.style = el) }, createElement: () => ({}) };
  const window = {};
  window.top = window;
  window.APP = {
    conference: { membersCount: 2 },
    store: { getState: () => ({ "features/base/conference": { conference: {} }, "features/base/tracks": tracks, "features/base/media": media }) },
  };
  new Function("window", "document", "location", "setInterval", script)(window, document, {}, (fn) => fn());
  assert.match(document.style.textContent, /\.watermark/); // Jitsi's logo, hidden
  return JSON.parse(document.title.slice("quple-state:".length));
}
test("the meeting page says which of your own devices are working", () => {
  const media = { audio: { muted: false }, video: { muted: 4 } };
  const track = (mediaType, more) => ({ local: true, mediaType, muted: false, jitsiTrack: {}, ...more });
  const s = report([track("audio"), track("video", { local: false })], media);
  assert.deepEqual([s.audioLive, s.videoLive, s.audioMuted, s.videoMuted], [true, false, false, true]);
  // Still waiting for permission: no track yet, though nothing's muted.
  assert.equal(report([track("video", { jitsiTrack: undefined })], media).videoLive, false);
  assert.equal(report([track("video", { muted: true })], media).videoLive, false);
  assert.equal(report(undefined, media).audioLive, false);
});
