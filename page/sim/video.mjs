// Sends recordings of the simulated call to a stand-in for Discord, and says what in the video that arrives is not what
// was played. The recordings are the ones `scripts/simulate.sh --keep` leaves.
//
//   npm run video -- <folder of recordings> [--keep=<folder>]
import { execFile, spawn } from "node:child_process";
import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";
import { channels, WEBHOOK } from "./channel.mjs";
import { ANA, BIA, CAIO, FLASH_EVERY_MS, LOOKS, ME } from "./script.ts";

const run = promisify(execFile);
const [source, ...flags] = process.argv.slice(2);
const keep = flags.find((f) => f.startsWith("--keep="))?.slice(7);
const folder = await mkdtemp(join(tmpdir(), "recorder-video-"));
await cp(source, folder, { recursive: true });
if (keep) await mkdir(keep, { recursive: true });

const failures = [];
const expect = (ok, what) => ok || (failures.push(what), console.log("WRONG", what));

/** Meet's button says that I was muted for these seconds, and my microphone went on being recorded. The simulation may have
 * made the video already, out of what the button really said. */
const MUTED = { from: 9, to: 19 };
async function mute(id) {
  await rm(join(folder, id, "video.mp4"), { force: true });
  const [log, started] = [join(folder, id, "events.jsonl"), JSON.parse(await readFile(join(folder, id, "recording.json"), "utf8")).started_at];
  const events = (await readFile(log, "utf8")).trim().split("\n").map((line) => JSON.parse(line)).filter((event) => event.kind !== "microphone");
  for (const [second, muted] of [[0, false], [MUTED.from, true], [MUTED.to, false]]) events.push({ kind: "microphone", t: started + second * 1000, muted });
  await writeFile(log, `${events.sort((a, b) => a.t - b.t).map((event) => JSON.stringify(event)).join("\n")}\n`);
}

/** The core with its questions, over a folder and services of ours. */
async function desk(env) {
  const core = spawn(process.env.RECORDER ?? "../target/debug/recorder", ["record", folder], { env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "inherit"] });
  const waiting = new Map();
  const heard = [];
  createInterface({ input: core.stdout }).on("line", (line) => {
    const { answer, value, error, notice } = JSON.parse(line);
    if (notice?.kind === "deliveries") heard.push(notice);
    if (answer === undefined) return;
    const { done, failed } = waiting.get(answer);
    if (error === undefined) done(value);
    else failed(new Error(error));
  });
  const ask = (what, data = null) =>
    new Promise((done, failed) => {
      waiting.set(waiting.size + 1, { done, failed });
      core.stdin.write(`${JSON.stringify({ question: { number: waiting.size, what, data } })}\n`);
    });
  const settled = async (id) => {
    for (let i = 0; i < 1200; i += 1) {
      const last = heard.filter((notice) => notice.id === id).at(-1)?.deliveries[0];
      if (last && last.state.is !== "waiting") return last;
      await new Promise((done) => setTimeout(done, 100));
    }
    throw new Error("nothing settled in two minutes");
  };
  const close = () => new Promise((done) => core.on("exit", done).stdin.end());
  return { ask, settled, close };
}

/** Sends one recording to a channel with a limit, and gives back what is in the channel. */
async function send(id, limit) {
  const service = await channels({ limit });
  const { ask, settled, close } = await desk(service.env);
  const { channels: opened } = await ask("open-channels", { service: "discord", key: WEBHOOK });
  await ask("add-channel", { id: opened[0].id });
  const started = Date.now();
  await ask("send", { id, channel: opened[0].id, transcript: true });
  const delivery = await settled(id);
  await close();
  service.close();
  await rm(join(folder, "sending.json"));
  return { posted: service.posted, delivery, took: Date.now() - started };
}

const RATE = 8000;
const STEP_MS = 1000 / 15;
const decode = async (args) => (await run("ffmpeg", ["-v", "error", ...args, "-"], { encoding: "buffer", maxBuffer: 1 << 30 })).stdout;

/** How loud a tone is in each 20 ms. */
function loudness(samples, tone) {
  const size = RATE / 50;
  const out = [];
  for (let from = 0; from + size <= samples.length; from += size) {
    let [re, im] = [0, 0];
    for (let i = 0; i < size; i += 1) {
      const angle = (2 * Math.PI * tone * i) / RATE;
      re += samples[from + i] * Math.cos(angle);
      im += samples[from + i] * Math.sin(angle);
    }
    out.push((2 * Math.hypot(re, im)) / size);
  }
  return out;
}

const starts = (on, step) => on.flatMap((now, i) => (now && i > 0 && !on[i - 1] ? [i * step] : []));
const median = (list) => [...list].sort((a, b) => a - b)[list.length >> 1];
const lateness = (times, zero) =>
  median(times.map((t) => ((((zero + t) % FLASH_EVERY_MS) + FLASH_EVERY_MS * 1.5) % FLASH_EVERY_MS) - FLASH_EVERY_MS / 2));

/** The colours in a video, on a grid of dots, one grid for each picture. */
const GRID = { width: 32, height: 18 };
async function looks(file) {
  const pixels = await decode(["-i", file, "-vf", `fps=15:start_time=0,scale=${GRID.width}:${GRID.height}:flags=area`, "-f", "rawvideo", "-pix_fmt", "rgb24"]);
  const size = GRID.width * GRID.height * 3;
  return Array.from({ length: pixels.length / size }, (_, i) => pixels.subarray(i * size, (i + 1) * size));
}

/** Who has a part of the picture, and how much of it. A flash is everybody's. */
function seen(grid) {
  const found = {};
  for (let i = 0; i < grid.length; i += 3) {
    const pixel = [grid[i], grid[i + 1], grid[i + 2]];
    if (Math.max(...pixel) < 70) continue;
    const far = (color) => color.reduce((sum, c, k) => sum + (c - pixel[k]) ** 2, 0);
    const known = [...Object.entries(LOOKS).map(([who, look]) => [who, look.color]), ["flash", [255, 255, 255]]];
    const who = known.reduce((a, b) => (far(a[1]) <= far(b[1]) ? a : b))[0];
    found[who] = (found[who] ?? 0) + 3 / grid.length;
  }
  return found;
}

const NAMES = { [ANA.id]: "Ana", [BIA.id]: "Bia", [CAIO.id]: "Caio", [ME]: "me", flash: "flash" };

async function measure(id, { posted }) {
  const recording = JSON.parse(await readFile(join(folder, id, "recording.json"), "utf8"));
  let from = 0;
  for (const [i, message] of posted.entries()) {
    const file = join(keep ?? folder, `${id}-${i}.mp4`);
    await writeFile(file, message.files[0].bytes);
    const { stdout } = await run("ffprobe", ["-v", "error", "-of", "json", "-show_entries", "stream=codec_name,width,height,channels,pix_fmt,nb_frames:format=duration", file]);
    const { streams, format } = JSON.parse(stdout);
    const [video, sound] = streams;
    const length = Number(format.duration) * 1000;
    console.log(`  ${message.files.map((f) => `${f.name} ${f.bytes.length}`).join(", ")}: ${video.width}x${video.height}, ${(length / 1000).toFixed(2)} s, ${video.nb_frames} pictures`);
    expect(video.codec_name === "h264" && video.pix_fmt === "yuv420p" && sound.codec_name === "aac" && sound.channels === 1, "a browser may not play it");

    const raw = await decode(["-i", file, "-ac", "1", "-ar", String(RATE), "-f", "f32le"]);
    const samples = new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length - (raw.length % 4)));
    const zero = recording.started_at + from;
    const grids = await looks(file);
    const shown = grids.map(seen);
    const flash = starts(shown.map((s) => (s.flash ?? 0) > 0.5), STEP_MS);
    const beeps = starts(loudness(samples, LOOKS[ANA.id].tone).map((l) => l > 0.05), 20);
    const [eye, ear] = [lateness(flash, zero), lateness(beeps, zero)];
    console.log(`  flashes ${eye.toFixed(0)} ms late, beeps ${ear.toFixed(0)} ms late`);
    expect(Math.abs(eye - ear) <= 150, `the picture is ${eye - ear} ms from the sound`);

    // Who is in sight, and when that changes.
    const story = shown.map((s) => Object.entries(s).filter(([who, share]) => who !== "flash" && share > 0.04).map(([who]) => NAMES[who]).sort().join("+"));
    const changes = story.map((who, at) => [Math.round((from + at * STEP_MS) / 100) / 10, who]).filter(([, who], at) => who !== "" && who !== story[at - 1]);
    console.log(`  in sight: ${changes.filter(([, who], k) => k === 0 || who !== changes[k - 1][1]).map(([at, who]) => `${at} ${who}`).join(", ")}`);
    const mine = starts(loudness(samples, LOOKS[ME].tone).map((l) => l > 0.05), 20).map((t) => (from + t) / 1000);
    console.log(`  my beeps, in seconds: ${mine.map((t) => t.toFixed(1)).join(", ")}`);
    expect(mine.some((t) => t < MUTED.from - 2) && mine.some((t) => t > MUTED.to), "I am not heard when I was not muted");
    expect(!mine.some((t) => t >= MUTED.from && t <= MUTED.to - 1), "I am heard while I was muted");
    from += length;
  }
  expect(Math.abs(from - recording.duration) < 200, `the video has ${from} ms and the call ${recording.duration}`);
}

for (const id of (await readdir(folder)).filter((name) => /^\d{8}T\d{6}Z-/.test(name)).sort()) {
  await mute(id);
  const whole = await send(id, 20 * 1024 * 1024);
  console.log(`${id}: ${whole.delivery.state.is} in ${(whole.took / 1000).toFixed(1)} s`);
  console.log(whole.posted[0]?.text.replaceAll("\n", "\n  "));
  expect(whole.delivery.state.is === "sent" && whole.posted.length === 1, `it was not sent: ${JSON.stringify(whole.delivery)}`);
  if (whole.posted.length > 0) await measure(id, whole);
}
await rm(folder, { recursive: true });
console.log(failures.length === 0 ? "the video is right" : `${failures.length} things are wrong`);
process.exit(failures.length === 0 ? 0 : 1);
