// Opens the app's own screens in Chromium over the real core and real recordings, uses them as a person does,
// and checks what they show. The simulated calls make the recordings.
//
//   npm run screens -- <folder of recordings> [--shots=<folder>]
import { execFileSync, spawn } from "node:child_process";
import { createReadStream } from "node:fs";
import { cp, mkdir, mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";
import { createInterface } from "node:readline";
import { chromium } from "playwright-core";

const [source, ...flags] = process.argv.slice(2);
const shots = flags.find((f) => f.startsWith("--shots="))?.slice(8);
if (shots) await mkdir(shots, { recursive: true });
// The screens rename and delete, so they get a copy.
const folder = await mkdtemp(join(tmpdir(), "recorder-screens-"));
await cp(source, folder, { recursive: true });

const core = spawn(process.env.RECORDER ?? "../target/debug/recorder", ["record", folder], { stdio: ["pipe", "pipe", "inherit"] });
const waiting = new Map();
let number = 0;
const tell = (message) => core.stdin.write(`${JSON.stringify(message)}\n`);
const desk = (what, data = null) =>
  new Promise((done, failed) => {
    waiting.set((number += 1), { done, failed });
    tell({ question: { number, what, data } });
  });

// What the window answers itself, as crates/app does.
const HOUR = 3_600_000;
const asked = [];
let agenda;
const windowAnswers = {
  window: () => ({ wide: true, pad: 0, seq: 1, tab: "home" }),
  tab: () => null,
  viewport: () => null,
  join: () => null,
  home: () => null,
  reveal: () => null,
  drives: () => ["/Users/someone/Library/CloudStorage/GoogleDrive-someone/My Drive"],
  open: ({ link }) => {
    if (!/[a-z]{3}-[a-z]{4}-[a-z]{3}/.test(link)) throw new Error("that is not a Meet call");
    return null;
  },
  agenda: () => agenda ?? desk("agenda"),
};
const answer = async (what, data) => {
  asked.push([what, data]);
  try {
    return { value: await (windowAnswers[what] ? windowAnswers[what](data) : desk(what, data)) };
  } catch (error) {
    return { error: String(error.message ?? error) };
  }
};

const ui = new URL("../../crates/app/ui/", import.meta.url).pathname;
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".mp4": "video/mp4", ".webm": "video/webm" };
const server = createServer(async (request, response) => {
  const { pathname } = new URL(request.url, "http://x");
  const file = pathname.startsWith("/file/") ? decodeURIComponent(pathname.slice(6)) : join(ui, normalize(pathname === "/" ? "index.html" : pathname));
  const size = (await stat(file).catch(() => null))?.size;
  if (size === undefined) return response.writeHead(404).end();
  const [, from = "0", to = ""] = /bytes=(\d+)-(\d*)/.exec(request.headers.range ?? "") ?? [];
  const last = to === "" ? size - 1 : Math.min(Number(to), size - 1);
  const headers = { "Content-Type": TYPES[extname(file)] ?? "text/plain", "Content-Length": last - from + 1, "Accept-Ranges": "bytes" };
  if (request.headers.range) headers["Content-Range"] = `bytes ${from}-${last}/${size}`;
  response.writeHead(request.headers.range ? 206 : 200, headers);
  createReadStream(file, { start: Number(from), end: last }).pipe(response);
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM ?? execFileSync("which", ["chromium"], { encoding: "utf8" }).trim(),
  args: ["--no-sandbox"],
});
const context = await browser.newContext({ viewport: { width: 1360, height: 860 }, locale: "pt-BR", permissions: ["clipboard-read", "clipboard-write"] });
await context.exposeFunction("simAsk", answer);
await context.addInitScript(() => {
  window.__TAURI_INTERNALS__ = {
    convertFileSrc: (path) => `/file/${encodeURIComponent(path)}`,
    invoke: async (_, { what, data }) => {
      const { value, error } = await window.simAsk(what, data);
      if (error !== undefined) throw error;
      return value;
    },
  };
});
const page = await context.newPage();
const failures = [];
const expect = (ok, what) => ok || (failures.push(what), console.log("WRONG", what));
page.on("pageerror", (error) => expect(false, `page error: ${error.message}`));
page.on("console", (message) => message.type() === "error" && expect(false, `console: ${message.text()} ${message.location().url}`));
createInterface({ input: core.stdout }).on("line", (line) => {
  const { answer: to, value, error, notice } = JSON.parse(line);
  if (notice) void page.evaluate((n) => window.__shell?.on(n), notice).catch(() => {});
  if (to === undefined) return;
  const { done, failed } = waiting.get(to);
  if (error === undefined) done(value);
  else failed(new Error(error));
});
const shot = async (name) => shots && (await page.screenshot({ path: join(shots, `${name}.png`) }));
const text = (selector) => page.locator(selector).innerText();
const until = async (what, check) => {
  for (let i = 0; i < 100; i += 1) {
    if (await check()) return true;
    await page.waitForTimeout(100);
  }
  return expect(false, what);
};
const tab = (name) => page.click(`[role=tab][data-tab=${name}]`);

const kept = await desk("recordings");
await page.goto(origin);
await until("the home screen lists the recordings", async () => (await page.locator("#recent .rc").count()) === kept.length);
expect((await text("#home .day")).includes("página inicial do Meet"), "the home screen says where the meetings come from");
await page.waitForTimeout(2500);
await shot("home");

const now = Date.now();
const hasAsked = (what, data) => asked.some(([w, d]) => w === what && JSON.stringify(d) === JSON.stringify(data));
const seen = async (meetings) => {
  tell({ event: { kind: "agenda", t: now, meetings } });
  await desk("state");
  await page.evaluate(() => window.__shell.on({ kind: "agenda" }));
};
await seen([]);
await until("a page without meetings is not called a free day", async () => (await text("#home .day")).includes("Não encontrei"));
await seen([{ title: "Do Meet", start: now - 60_000, end: now + HOUR, code: null, card: "abc_20261223T143000Z" }]);
await until("what Meet's page shows is on the home screen", async () => (await text("#home .day")).includes("Do Meet"));
await shot("home-meetings");
await page.click("#home .day .btn");
await until("and is joined by its card", async () => hasAsked("join", { card: "abc_20261223T143000Z" }));
await tab("home");

agenda = {
  state: "read",
  meetings: [
    { title: "Weekly", start: now - 2 * HOUR, end: now - HOUR, code: "xyz-abcd-efg", people: ["Ana Lima", "Bia"] },
    { title: "Planejamento", start: now + 600_000, end: now + HOUR, code: "abc-defg-hij", people: ["Ana Lima", "Caio Reis", "Bia"] },
  ],
};
await tab("agenda");
await until("the agenda shows the day", async () => (await text("#agenda .day")).includes("Planejamento"));
await page.fill("#link", "https://example.com/call");
await page.click("#join button");
await until("a link that is not Meet's is refused", () => page.isVisible("#link-error"));
await shot("agenda");
await page.fill("#link", "https://meet.google.com/abc-defg-hij");
await page.click("#join button");
await until("a Meet link opens the call's tab", async () => (await page.getAttribute("body", "data-tab")) === "call");
await shot("call");

await tab("library");
await page.fill("#q-list", "amanha");
await until("the search finds words without their accents", async () => (await page.locator("#days mark").count()) === kept.length);
await shot("search");
// The oldest of the list is the call where nothing went wrong.
await page.locator("#days .rc").last().click();
await until("the recording opens", async () => (await page.locator(".cell").count()) > 0);
const at = () => page.evaluate(async () => (await import("./app.js")).player.currentTime);
await until("a result opens at the words found", async () => Math.abs((await at()) - 10.3) < 1.5);
expect((await page.locator("#lines .ln").count()) === 7, "the transcript has its seven lines");
expect((await text("#lines")).includes("Você"), "the user's own lines say Você");
await page.waitForTimeout(800);
await shot("recording-paused");

await page.click("#lines .ln >> nth=0");
await page.waitForTimeout(4000);
const drift = await page.evaluate(async () => (await import("./app.js")).player.drift());
console.log("cameras against the sound, in ms:", JSON.stringify(drift));
expect(drift.length === 3 && drift.every(([, ms]) => Math.abs(ms) <= 100), `the three cameras play in step: ${JSON.stringify(drift)}`);
expect((await page.locator(".cell:visible").count()) === 3, "the three cameras are in sight");
expect((await page.locator("#lines .ln.cur").count()) === 1, "the line being said is marked");
await shot("recording-playing");
await page.locator(".cell:visible").first().click();
await until("a click puts one person in front", () => page.isVisible("#mosaic.solo .cell.main"));
await shot("recording-solo");
await page.locator(".cell.main").click();

// The seat changes hands at 12 s, and the tile is named for who is in it. My camera is off from 14 to 18 s.
await page.evaluate(async () => { (await import("./app.js")).player.currentTime = 15.5; });
await page.waitForTimeout(1200);
const names = async () => (await page.locator(".cell:visible span").allInnerTexts()).sort().join();
expect((await names()).includes("Ana Lima") && !(await names()).includes("Você"), `at 15.5 s the tiles are ${await names()}`);
await page.evaluate(async () => { (await import("./app.js")).player.currentTime = 22; });
await until("Caio and I are back at 22 s", async () => (await names()) === "Ana Lima,Caio Reis,Você");
await until("the call ends where it ended, and not where the files do", async () => (await page.evaluate(async () => { const { player } = await import("./app.js"); return player.paused && Math.abs(player.currentTime - player.duration) < 0.2; })));

await page.click("#rec-title");
await page.keyboard.press("ControlOrMeta+a");
await page.keyboard.type("Orçamento de março");
await page.keyboard.press("Enter");
await until("the new title is kept", async () => (await desk("recordings")).some((r) => r.title === "Orçamento de março"));
await page.click("#copy");
await until("the transcript is copied", async () => (await page.evaluate(() => navigator.clipboard.readText())).includes("Certo, eu vejo com a Bia."));
await page.fill("#find", "segund");
expect((await page.locator("#lines .ln").count()) === 0 && (await page.isVisible("#no-match")), "a search with no match says so");
await page.fill("#find", "second");
expect((await page.locator("#lines .ln").count()) === 1, "a search in the recording keeps the line that matches");

await page.click("#erase");
await page.waitForTimeout(200);
expect((await desk("recordings")).length === kept.length, "one click does not delete");
await shot("recording-erase");
await page.click("#erase");
await until("the second click deletes", async () => (await desk("recordings")).length === kept.length - 1);
await until("and goes back to the list", () => page.isVisible("#lib-list"));

if (kept.length > 1) {
  await page.fill("#q-list", "");
  await until("the list is whole again", async () => (await page.locator("#days .rc").count()) === kept.length - 1);
  await page.locator("#days .rc").first().click();
  await page.waitForTimeout(1500);
  expect((await page.locator(".cell:visible").count()) === 3, "a recording opens with its pictures in sight");
  expect((await text("#notes")).includes("retomada"), "what went wrong in a recording is said");
  await shot("recording-other");
}

await tab("settings");
await until("the settings show the account's name", async () => (await page.inputValue("#own-name")) === "Davi Melo");
await page.click("#auto");
await until("the switch is saved", async () => (await desk("settings")).record_automatically === false);
expect((await page.inputValue("#language")) === "pt-BR", "the captions are in the language of where the computer is, unless another is chosen");
await page.selectOption("#language", "en-US");
await until("the language is saved", async () => (await desk("settings")).caption_language === "en-US");
await page.click("#drives button");
await until("the folder found is chosen by a click", async () => (await desk("settings")).backup_folder.includes("GoogleDrive"));
await shot("settings");

await page.evaluate(() => window.__shell.on({ kind: "recording", id: "x", since: Date.now() - 65_000, title: "" }));
await until("the control says it records", async () => (await text("#lamp-b")).startsWith("Gravando 01:0"));
await page.setViewportSize({ width: 760, height: 820 });
await page.evaluate(() => window.__shell.on({ kind: "shape", wide: false, pad: 0, seq: 2 }));
await tab("home");
await page.waitForTimeout(600);
const stop = await page.locator("#go").boundingBox();
expect(stop.x + stop.width <= 760, "the stop button fits in a narrow window");
await shot("narrow-home");
await tab("library");
await page.locator("#days .rc").first().click().catch(() => {});
await page.waitForTimeout(1200);
await shot("narrow-recording");

await browser.close();
core.stdin.end();
server.close();
await rm(folder, { recursive: true });
console.log(failures.length === 0 ? "the screens are right" : `${failures.length} things are wrong`);
process.exit(failures.length === 0 ? 0 : 1);
