// The two languages of the screens: every text has both, and the English app says nothing in Portuguese. The other
// tests of the screens read them in Portuguese.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { it } from "node:test";
import { JSDOM } from "jsdom";
import { openScreens, UI } from "./ui.mjs";

const { PORTUGUESE } = await import(new URL("pt-BR.js", UI));
const read = (file) => readFileSync(new URL(file, UI), "utf8");
const sources = readdirSync(UI).filter((file) => file.endsWith(".js") && !["language.js", "pt-BR.js"].includes(file));
const TEXT = String.raw`'((?:[^'\\]|\\.)*)'`;
/** The texts of each place where a script says something: `t('…')`, or `many(n, '…', '…')`. */
const said = (source) => [...source.matchAll(new RegExp(String.raw`(?<![\w.])(?:t\(${TEXT}|many\([^']+${TEXT}, ${TEXT}\))`, "g"))].map(([, ...texts]) => texts.filter(Boolean));
const SAME_IN_BOTH = ["Kikimimi", "brew install ffmpeg", "meet.google.com/abc-defg-hij", "https://discord.com/api/webhooks/…", "xoxb-…"];
/** What can be read in a page, without what is marked as the same in every language. */
function written(page) {
  const own = (e) => !e.closest("[translate=no], script, style"), found = [];
  const texts = page.createTreeWalker(page.body, 4);
  while (texts.nextNode()) if (own(texts.currentNode.parentElement)) found.push(texts.currentNode.data);
  for (const name of ["title", "aria-label", "placeholder"]) for (const e of page.querySelectorAll(`[${name}]`)) if (own(e)) found.push(e.getAttribute(name));
  return found.map((text) => text.trim().replace(/\s+/g, " ")).filter((text) => /\p{L}{2}/u.test(text) && !SAME_IN_BOTH.includes(text));
}

it("has every text in Portuguese, and none that is not used", () => {
  const used = new Set([...written(new JSDOM(read("index.html")).window.document), ...sources.flatMap((file) => said(read(file)).flat())]);
  assert.deepEqual([...used].filter((text) => !(text in PORTUGUESE)), [], "not in Portuguese");
  assert.deepEqual(Object.keys(PORTUGUESE).filter((text) => !used.has(text)), [], "not used");
  const places = (text) => (text.match(/\{\w+\}/g) ?? []).sort();
  for (const [english, portuguese] of Object.entries(PORTUGUESE)) assert.deepEqual(places(portuguese), places(english), english);
});

it("writes each text in English where it is said", () => {
  for (const file of sources) {
    const source = read(file), calls = source.match(/(?<![\w.])(?:t|many)\(/g) ?? [];
    assert.equal(said(source).length, calls.length, `${file} says something that is not written there`);
    assert.doesNotMatch(source, /[À-ÖØ-öø-ÿ]/, file);
  }
  assert.doesNotMatch(read("index.html").replace("Português (Brasil)", ""), /[À-ÖØ-öø-ÿ]/);
});

const now = Date.now(), HOUR = 3_600_000;
const channel = { id: "discord-1", service: "discord", name: "daily", team: "", private: false, limit: 20 * 1024 * 1024 };
const id = "20261223T143000Z-abc-defg-hij", huddle = "20241120T101500Z-slack-huddle";
const account = (id, is) => ({ id, service: "google", name: "Bia Souza", address: `bia${id}@example.com`, is, read_at: now });
const answers = {
  accounts: { accounts: ["connected", "reading", "signing_in", "signed_out", "silent", "leaving"].map((is, i) => account(i + 1, is)), signing_in: 3, waits_for: 3, call: null },
  state: { now: null, in_call: false, goes_to: null },
  window: { wide: true, pad: 0, seq: 1, tab: "home" },
  settings: { own_name: "Bia", record_automatically: true, huddles: true, backup_folder: "", caption_language: "en-US", transcription: "apple", look: "system", language: null },
  agenda: { state: "read", from: "meet", at: now, can_connect: true, meetings: [
    { title: "Weekly", start: now - HOUR / 60, end: now + HOUR / 60, code: "abc-defg-hij", people: ["Ana Lima", "Caio Reis"], ways: [{ account: 1, card: null }, { account: 4, card: null }] },
    { title: "", start: now + HOUR / 30, end: now + HOUR / 20, code: null, people: [], ways: [{ account: 1, card: null }] },
  ] },
  recordings: [
    { id, title: "", code: "abc-defg-hij", started_at: now, duration: 1_560_000, people: ["Ana Lima"], first_words: "", bytes: 1_250_000_000, cover: null, video: { is: "making", share: 42 }, words: { is: "none" } },
    { id: "20261221T101500Z-abc-defg-hij", title: "Monthly", code: "abc-defg-hij", started_at: new Date(2024, 11, 21, 10, 15).getTime(), duration: 45_000, people: ["Ana Lima", "Bia", "Caio Reis", "Davi"], first_words: "Hello.", bytes: 30, cover: null, video: { is: "none" }, words: { is: "none" } },
    { id: huddle, title: "", code: "slack-huddle", started_at: new Date(2024, 10, 20, 10, 15).getTime(), duration: 600_000, people: ["Bia", "Others"], first_words: "", bytes: 30, cover: null, video: { is: "none" }, words: { is: "none" } },
  ],
  recording: (asked) => ({
    recording: { id, title: "", duration: 1_560_000, tracks: [{ name: "sound", media: "sound", mime: "audio/mp4", offset: 0, end: 1_560_000, bytes: 1_250_000_000 }], tiles: [], problems: asked.id === huddle ? ["Nothing was heard of the others."] : ["camera-00 stopped giving pieces. Its recorder was started again."] },
    transcript: { lines: asked.id === id ? [{ speaker: "Ana Lima", is_self: false, start: 1000, end: 2000, text: "Hello." }, { speaker: "x", is_self: true, start: 3000, end: 4000, text: "Hi." }] : [] },
    files: [], faces: [], screens: [], deliveries: [], by: asked.id === id ? "captions" : null,
  }),
  sending: { can_make: false, channels: [channel], meetings: [{ code: "abc-defg-hij", title: "Weekly", rhythm: { every: "day" }, minute: 690, days: 4, last: now, channel: channel.id, transcript: true, last_sent: null }] },
  drives: ["/Users/someone/Library/CloudStorage/GoogleDrive-someone/My Drive"],
  huddles: { can: true, slack: true, sound: "given", microphone: "given", names: "refused", picture: "refused", words: { is: "failed", why: { kind: "disk_full" }, megabytes: 672 } },
  transcription: { calls: null, huddles: "parakeet", apple: { is: "cannot", why: "computer" }, parakeet: { is: "failed", why: { kind: "disk_full" }, megabytes: 672 } },
};

it("is all in English when it is opened in English", async () => {
  const { window, document } = openScreens("en", answers);
  window.HTMLCanvasElement.prototype.getContext = () => null;
  window.HTMLMediaElement.prototype.load = window.HTMLMediaElement.prototype.pause = () => {};
  const settled = () => new Promise((done) => setTimeout(done, 40));
  assert.equal(document.documentElement.lang, "", "it is not in sight before it is in the user's language");
  const { player } = await import(new URL("app.js", UI));
  await settled();
  const $ = (name) => document.getElementById(name), text = (name) => $(name).textContent.trim();
  assert.equal(document.documentElement.lang, "en");

  assert.deepEqual([text("lamp-b"), text("lamp-s"), text("go")], ["Not recording", "Making the video, 42%", "Record"]);
  assert.match(text("hello"), /^Good (morning|afternoon|evening)$/);
  assert.match(text("today"), /^\w+day, \w+ \d+$/);
  assert.equal($("recent").querySelectorAll(".l1 b")[1].textContent, "Monthly");
  assert.equal($("recent").querySelectorAll(".l1 span")[1].textContent, "December 21, 2024, 10:15 · Ana, Bia, Caio and 1 more");
  assert.equal($("recent").querySelectorAll(".l1")[2].textContent, "November 20, 2024, 10:15NewSlack huddle · Bia and Others");
  assert.match($("recent").querySelector(".l1 b").textContent, /^Today, \d\d:\d\d$/);
  for (const tab of ["call", "agenda", "settings", "library"]) {
    document.querySelector(`[role=tab][data-tab=${tab}]`).click();
    await settled();
  }
  assert.equal($("series").querySelector("small").textContent, "Every weekday at 11:30 · last one today");
  assert.deepEqual([...document.querySelectorAll("#agenda .foot")].map((e) => e.textContent), [
    "bia3@example.com is waiting for you to sign in, and its meetings may be missing here. Show the window",
    "bia4@example.com is signed out, and its meetings may be missing here. Sign in again",
    "bia5@example.com did not answer, and its meetings may be missing here. Try again",
  ]);
  assert.match(text("accounts"), /meetings read today at \d\d:\d\d.*looking for meetings….*Waiting for you to sign in….*Show the window.*Signed out.*It did not answer.*Signing out…/);
  assert.equal(document.querySelector("#side .slack").textContent, "SlackHuddles are recorded without names");
  assert.equal(document.querySelector("#huddles-steps li:last-child button").textContent, "Open System Settings");
  assert.equal(text("scribe-t"), "This Mac does not have it. It comes with macOS 26 on a Mac with an Apple chip. Kikimimi’s own writes down the huddles instead, and calls keep Meet’s captions.");
  assert.equal(text("model-t"), "The speech model could not be fetched. The disk is full. The app tries again by itself.");
  assert.equal(text("lib-sum"), "3 recordings, 37 min in all");
  document.querySelector("#days .rc").click();
  await settled();
  assert.equal(text("rec-size"), "On this computer, 1.3 GB");
  assert.equal(text("notes-list"), "A camera stopped coming for a few seconds, and went on being recorded after that.");
  assert.deepEqual([...document.querySelectorAll("#lines b")].map((b) => b.textContent), ["Ana Lima", "You"]);
  assert.equal(text("words-t"), "Meet’s captions");
  $("speed").click();
  assert.equal(text("speed"), "1.25×");

  $("back").click();
  document.querySelectorAll("#days .rc")[2].click();
  await settled();
  assert.deepEqual([text("rec-title"), text("words-t")], ["Slack huddle", "This huddle has no transcript."]);
  assert.equal(text("notes-list"), "Nothing was heard of the others. If they did speak, see in Settings that Kikimimi may hear Slack.");
  $("back").click();
  document.querySelector("#days .rc").click();
  await settled();

  const delivery = (state, progress) => ({ channel: channel.id, name: "daily", transcript: true, asked_at: 0, state, progress: { limit: 0, parts: 3, posted: 0, until: 0, ...progress }, tries: 0, doing: null });
  window.__shell.on({ kind: "deliveries", id, deliveries: [delivery({ is: "sent", at: now }, { posted: 3 }), delivery({ is: "failed", why: { kind: "gone" } }, { posted: 1 })] });
  assert.match($("post-list").textContent, /Sent today at \d\d:\d\d, in 3 files\..*Not sent\. The channel is not there any more.* 1 of 3 files is already in the channel\./);

  const portuguese = new Set(Object.entries(PORTUGUESE).filter(([english, text]) => english.split("|")[0] !== text).map(([, text]) => text));
  const all = written(document);
  assert.ok(all.length > 200, `the whole app was looked at: ${all.length}`);
  assert.deepEqual(all.filter((text) => portuguese.has(text) || /[À-ÖØ-öø-ÿ]/.test(text)), []);
  player.close();
});
