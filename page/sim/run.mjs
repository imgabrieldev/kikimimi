// Plays the simulated call in Chromium against the real core, and measures what was recorded.
//
//   npm run sim -- [--hl=pt] [--toolbar=switch] [--classes=known] [--dead] [--keep=<folder>]
//
// `--dead` makes one camera's recorder go silent in the middle.
// CHROMIUM and RECORDER say where the browser and the core's `recorder` are, when they are elsewhere.
import { execFileSync, spawn } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium } from "playwright-core";
import { measure } from "./measure.mjs";
import { DUDA, PORTRAIT } from "./script.ts";

const args = Object.fromEntries(process.argv.slice(2).map((a) => a.replace(/^--/, "").split("=")).map(([k, v]) => [k, v ?? true]));
const here = new URL(".", import.meta.url);
const [script, sim, html] = await Promise.all(["../dist/page.js", "../dist/sim.js", "page.html"].map((f) => readFile(new URL(f, here), "utf8")));
const folder = args.keep ?? (await mkdtemp(join(tmpdir(), "recorder-sim-")));

// A computer in English in Brazil, where the calls are in Portuguese.
const env = { ...process.env, LANG: "en_BR.UTF-8" };
const core = spawn(process.env.RECORDER ?? "../target/debug/recorder", ["record", folder], { env, stdio: ["pipe", "pipe", "inherit"] });
const coreEnded = new Promise((done) => core.on("exit", done));
const say = (message) => core.stdin.write(`${JSON.stringify(message)}\n`);

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM ?? execFileSync("which", ["chromium"], { encoding: "utf8" }).trim(),
  args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"],
});
const context = await browser.newContext();
await context.route("**/*", (route) => {
  const { origin, hostname, pathname } = new URL(route.request().url());
  if (origin === new URL(DUDA.portrait).origin) {
    // As Google's server does: any page may show it, and Meet's may read it.
    const headers = { "access-control-allow-origin": "https://meet.google.com" };
    const picture = `<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256"><rect width="256" height="256" fill="rgb(${PORTRAIT})"/></svg>`;
    return route.fulfill({ headers, contentType: "image/svg+xml", body: picture });
  }
  if (hostname !== "meet.google.com") return route.abort();
  if (pathname === "/sim.js") return route.fulfill({ contentType: "text/javascript", body: sim });
  return route.fulfill({ contentType: "text/html", body: html });
});
const SAYS = { feed_event: ({ event }) => ({ event }), feed_piece: (piece) => ({ piece }), feed_portrait: (portrait) => ({ portrait }) };
await context.exposeFunction("simInvoke", (command, payload) => say(SAYS[command](payload)));
await context.addInitScript("window.__TAURI_INTERNALS__ = { invoke: (c, p) => window.simInvoke(c, p) };");
if (args.dead)
  await context.addInitScript(() => {
    // The second recorder that is made, a camera's, says that it records and gives nothing after 9 s.
    const add = MediaRecorder.prototype.addEventListener;
    let made = 0;
    MediaRecorder.prototype.addEventListener = function (type, listener, ...rest) {
      if (type !== "dataavailable") return add.call(this, type, listener, ...rest);
      const doomed = ++made === 2;
      const from = Date.now();
      return add.call(this, type, (event) => (doomed && Date.now() - from > 9000 ? undefined : listener.call(this, event)), ...rest);
    };
  });
await context.addInitScript(script);
const page = await context.newPage();
page.on("pageerror", (error) => console.log("page error:", error.message));
page.on("console", (message) => message.type() === "error" && console.log("console:", message.text()));

const saved = new Promise((done) => {
  let last;
  createInterface({ input: core.stdout }).on("line", (line) => {
    const { ask, track, language, notice } = JSON.parse(line);
    if (ask !== undefined) void page.evaluate(([a, t]) => void window.__recorder[a](t), [ask, track ?? language]).catch(() => {});
    if (ask === "check" || notice !== undefined) console.log(line);
    if (notice?.kind === "saved") last = notice;
    // The files are still rewritten after the recording is saved, so what is measured is what is kept.
    if (notice?.kind === "failed") done(notice);
    if (notice?.kind === "completed" && notice.id === last?.id) done(last);
  });
});

const query = new URLSearchParams({ hl: args.hl ?? "en", toolbar: args.toolbar ?? "dialog", classes: args.classes ?? "unknown" });
await page.goto(`https://meet.google.com/abc-defg-hij?${query}`);
const notice = await Promise.race([saved, new Promise((_, no) => setTimeout(() => no(new Error("nothing was saved in 90 s")), 90_000))]);
const joinedAt = await page.evaluate(() => window.simJoinedAt);
const [spoken, translated] = await page.evaluate(() => window.simLanguages());
await browser.close();
core.stdin.end();
await coreEnded;

const failures = notice.kind === "saved" ? await measure(join(folder, notice.id), joinedAt, args.dead === true) : [notice.what];
if (spoken !== "pt-BR" || translated !== "") failures.push(`the captions listen for ${spoken} and translate into "${translated}"`);
for (const failure of failures) console.log("WRONG", failure);
if (args.keep === undefined) await rm(folder, { recursive: true });
else console.log(`kept in ${folder}/${notice.id}`);
console.log(failures.length === 0 ? "the recording is right" : `${failures.length} things are wrong`);
process.exit(failures.length === 0 ? 0 : 1);
