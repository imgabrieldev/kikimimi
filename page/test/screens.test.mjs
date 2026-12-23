// The app's own screens in jsdom, for what the engine of the Mac allows only inside a click. Everything else about
// them is checked in a browser, over the real core, by sim/screens.mjs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { JSDOM } from "jsdom";

const ui = new URL("../../crates/app/ui/", import.meta.url);
const ID = "20261223T143000Z-abc-defg-hij";
const track = (name, media, offset, end) => ({ name, media, mime: "video/mp4", offset, end, bytes: 10 });
const recording = {
  id: ID, title: "Weekly", duration: 26_000, problems: [],
  tracks: [track("sound", "sound", 0, 46_000), track("camera-00", "camera", 30, 25_000), track("camera-03", "own_camera", 18_000, 46_000)],
  tiles: [{ tile: "camera-00", name: "Ana Lima", at: 0 }],
};
const answers = {
  state: { now: null, in_call: false },
  window: { wide: true, pad: 0, seq: 1, tab: "library" },
  settings: { own_name: "", record_automatically: true, backup_folder: "", caption_language: "pt-BR" },
  agenda: { state: "not_connected" },
  recordings: [{ id: ID, title: "Weekly", code: "abc-defg-hij", started_at: Date.now(), duration: 26_000, people: ["Ana Lima"], first_words: "Hello.", bytes: 30, cover: null }],
  recording: { recording, transcript: { lines: [{ speaker: "Ana Lima", is_self: false, start: 1000, end: 2000, text: "Hello." }] }, files: ["a", "b", "c"], folder: "/x" },
  text: "Ana Lima: Hello.",
};

it("copies and plays before the click ends", async () => {
  const { window } = new JSDOM(readFileSync(new URL("index.html", ui), "utf8"), { url: "http://localhost/", pretendToBeVisual: true });
  const played = [];
  const copied = [];
  const media = window.HTMLMediaElement.prototype;
  const stopped = new WeakSet();
  Object.defineProperty(media, "paused", { get() { return !stopped.has(this); } });
  media.play = function () { stopped.add(this); played.push({ file: this.src, muted: this.muted }); return Promise.resolve(); };
  media.pause = function () { stopped.delete(this); };
  media.load = () => {};
  window.HTMLCanvasElement.prototype.getContext = () => null;
  window.__TAURI_INTERNALS__ = { convertFileSrc: (p) => `http://localhost/${p}`, invoke: async (_, { what }) => structuredClone(answers[what] ?? null) };
  Object.defineProperty(window.navigator, "clipboard", { value: { writeText: async (text) => void copied.push(text) } });
  for (const name of ["window", "document", "Event", "EventTarget", "navigator", "innerHeight"])
    Object.defineProperty(globalThis, name, { value: name === "window" ? window : window[name], configurable: true, writable: true });

  const { player } = await import(new URL("app.js", ui));
  const settled = () => new Promise((done) => setTimeout(done, 50));
  await settled();
  window.document.querySelector("#days .rc").click();
  await settled();

  window.document.getElementById("copy").click();
  assert.deepEqual(copied, ["Ana Lima: Hello."]);

  window.document.getElementById("pp").click();
  assert.deepEqual(played.map((p) => p.file.at(-1)).sort(), ["a", "b", "c"], "the camera that comes at 18 s is started too");
  assert.equal(played.find((p) => p.file.endsWith("a")).muted, false, "the sound is heard from the start");
  await settled();
  const later = [...window.document.querySelectorAll("video")].find((v) => v.src.endsWith("c"));
  assert.equal(later.paused, true, "what is not due waits");
  player.close();
});
