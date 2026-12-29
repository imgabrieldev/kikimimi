// Opens the app's own screens in Chromium, over the real core and a folder of recordings. What the window answers by
// itself in the app (crates/app) is answered by whoever opens them.
import { execFileSync, spawn } from "node:child_process";
import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";
import { createInterface } from "node:readline";
import { chromium } from "playwright-core";

const UI = new URL("../../crates/app/ui/", import.meta.url).pathname;
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".mp4": "video/mp4", ".webm": "video/webm", ".jpg": "image/jpeg", ".png": "image/png" };

/** The files of the screens, and under `/file/` those of the recordings, a part at a time for whoever plays them. */
async function serve() {
  const server = createServer(async (request, response) => {
    const { pathname } = new URL(request.url, "http://x");
    const file = pathname.startsWith("/file/") ? decodeURIComponent(pathname.slice(6)) : join(UI, normalize(pathname === "/" ? "index.html" : pathname));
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
  return { origin: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}

/** Longer than the core takes for any answer. */
const PATIENCE_MS = 30_000;

/** The core as a process, asked what the screens ask. `heard` gets what it tells without being asked. It says when the app would end for a newer version, and here it goes on. */
function openCore(folder, env, heard) {
  const core = spawn(process.env.RECORDER ?? "../target/debug/recorder", ["record", folder], { env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "inherit"] });
  const waiting = new Map();
  let number = 0, ends = false;
  const tell = (message) => core.stdin.write(`${JSON.stringify(message)}\n`);
  const desk = (what, data = null) =>
    new Promise((done, failed) => {
      waiting.set((number += 1), { done, failed });
      tell({ question: { number, what, data } });
      setTimeout(() => failed(new Error(`the core does not answer "${what}"`)), PATIENCE_MS).unref();
    });
  createInterface({ input: core.stdout }).on("line", (line) => {
    const { answer: to, value, error, notice, quit } = JSON.parse(line);
    if (quit === null) ends = true;
    if (notice) heard(notice);
    if (to === undefined) return;
    const { done, failed } = waiting.get(to);
    if (error === undefined) done(value);
    else failed(new Error(error));
  });
  return { tell, desk, wouldEnd: () => ends, close: () => core.stdin.end() };
}

/**
 * `answers` has what the window says to each question that is its own; the rest is asked of the core. `env` is the core's,
 * and `look` the browser's: the size of the window, the language, light or dark. The page is not opened yet.
 */
export async function openApp(folder, { answers = {}, env = {}, look = {} } = {}) {
  const files = await serve();
  const asked = [];
  let page;
  const core = openCore(folder, env, (notice) => void page?.evaluate((n) => window.__shell?.on(n), notice).catch(() => {}));
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM ?? execFileSync("which", ["chromium"], { encoding: "utf8" }).trim(),
    args: ["--no-sandbox"],
  });
  const context = await browser.newContext(look);
  await context.exposeFunction("simAsk", async (what, data) => {
    asked.push([what, data]);
    try {
      return { value: (await (answers[what] ? answers[what](data) : core.desk(what, data))) ?? null };
    } catch (error) {
      return { error: String(error.message ?? error) };
    }
  });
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
  page = await context.newPage();
  const close = async () => {
    await browser.close();
    core.close();
    files.close();
  };
  return { page, origin: files.origin, asked, tell: core.tell, desk: core.desk, wouldEnd: core.wouldEnd, close };
}
