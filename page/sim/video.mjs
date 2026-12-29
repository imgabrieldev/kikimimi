// Sends recordings of the simulated call to a stand-in for Discord, and says what in the video that arrives is not what
// was played. The recordings are the ones `scripts/simulate.sh --keep` leaves.
//
//   npm run video -- <folder of recordings> [--keep=<folder>]
import { execFile, spawn } from "node:child_process";
import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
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

/**
 * Sends one recording to a channel with a limit, and gives back what is in the channel, and who the core says was
 * there.
 */
async function send(id, limit) {
  const service = await channels({ limit });
  const { ask, settled, close } = await desk(service.env);
  const { channels: opened } = await ask("open-channels", { service: "discord", key: WEBHOOK });
  await ask("add-channel", { id: opened[0].id });
  const started = Date.now();
  await ask("send", { id, channel: opened[0].id, transcript: true });
  const delivery = await settled(id);
  const { faces = [] } = await ask("recording", { id });
  await close();
  service.close();
  await rm(join(folder, "sending.json"));
  return { posted: service.posted, delivery, faces, took: Date.now() - started };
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

/** The player's accent, and the circles of who has no picture. */
const ACCENT = [177, 176, 255];
const ROUNDS = [[252, 158, 180], [131, 195, 255], [233, 179, 100], [134, 211, 150], [207, 171, 249], [77, 212, 219], [255, 161, 145], [175, 181, 255], [194, 196, 105], [240, 160, 213]];
const WIDTH = 1280;

/** The circle of each: the app's colour for the name, or the next that is free. The user chooses last. */
function roundsOf(faces) {
  const used = new Set();
  const choose = ({ name }) => {
    let own = 7;
    for (const letter of name) own = (own * 31 + letter.codePointAt(0)) >>> 0;
    const free = ROUNDS.map((_, i) => (own + i) % ROUNDS.length).find((i) => !used.has(i)) ?? own % ROUNDS.length;
    used.add(free);
    return ROUNDS[free];
  };
  const chosen = new Map([...faces].sort((a, b) => a.is_user - b.is_user).map((face) => [face, choose(face)]));
  return faces.map((face) => chosen.get(face));
}

const pictureAt = (file, ms) => decode(["-ss", (ms / 1000).toFixed(3), "-i", file, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24"]);
const isLike = (pixels, dot, colour, near = 14) => colour.every((part, c) => Math.abs(part - pixels[dot * 3 + c]) < near);

/** How many dots of a picture have a colour, in all of it or in one tile. */
function dots(pixels, colour, { left, top, right, bottom } = { left: 0, top: 0, right: WIDTH - 1, bottom: pixels.length / 3 / WIDTH - 1 }, near) {
  let count = 0;
  for (let y = top; y <= bottom; y += 1) for (let x = left; x <= right; x += 1) count += isLike(pixels, y * WIDTH + x, colour, near);
  return count;
}

/**
 * The tiles that have a border: each one is a line of the accent that nothing else touches. One that still comes or
 * goes has another colour, and what is left of it here and there is no line around anything.
 */
function bordered(pixels) {
  const waits = Uint8Array.from({ length: pixels.length / 3 }, (_, dot) => isLike(pixels, dot, ACCENT));
  const tiles = [];
  for (let first = 0; first < waits.length; first += 1) {
    if (!waits[first]) continue;
    const line = [first], tile = { left: WIDTH, top: Infinity, right: 0, bottom: 0 };
    waits[first] = 0;
    for (const dot of line) {
      const [x, y] = [dot % WIDTH, Math.floor(dot / WIDTH)];
      Object.assign(tile, { left: Math.min(tile.left, x), top: Math.min(tile.top, y), right: Math.max(tile.right, x), bottom: Math.max(tile.bottom, y) });
      for (const next of [dot - 1, dot + 1, dot - WIDTH, dot + WIDTH]) if (waits[next]) { waits[next] = 0; line.push(next); }
    }
    if (tile.right - tile.left > 100 && tile.bottom - tile.top > 60) tiles.push(tile);
  }
  return tiles;
}

/** Whoever is there without a camera is seen in their circle, and only then. Whoever speaks has the border. */
async function measureFaces(id, recording, faces, file, from, length) {
  const isIn = (stretches, at) => stretches.some(([begin, end]) => begin <= at && at < end);
  const isNear = (stretches, at, near) => stretches.some(([begin, end]) => begin - near <= at && at < end + near);
  const cameras = (face) => recording.tracks.filter((track) => /camera/.test(track.media)).flatMap((track) => {
    if (track.media === "own_camera") return face.is_user ? [[track.offset, track.end]] : [];
    const names = recording.tiles.filter((tile) => tile.tile === track.name.split(".")[0]);
    return names.flatMap((tile, i) => (tile.name === face.name ? [[Math.max(track.offset, tile.at), Math.min(track.end, names[i + 1]?.at ?? track.end)]] : []));
  });
  const picture = (face) => decode(["-i", join(folder, id, basename(face.picture)), "-vf", "scale=1:1:flags=area", "-f", "rawvideo", "-pix_fmt", "rgb24"]);
  const rounds = roundsOf(faces);
  const colours = await Promise.all(faces.map(async (face, i) => (face.picture ? [...(await picture(face))] : rounds[i])));
  const filmedIn = (face) => (face.is_user ? LOOKS[ME] : LOOKS[[ANA, BIA, CAIO].find(({ name }) => name === face.name)?.id])?.color;
  /** Whose tile it is, by their circle or by what their camera films. All of the cameras are white in a flash. */
  const whose = (pixels, tile) => {
    const seen = faces.map((face, i) => {
      const camera = filmedIn(face);
      return { name: face.name, count: Math.max(dots(pixels, colours[i], tile), camera ? dots(pixels, camera, tile, 40) : 0) };
    });
    const most = seen.reduce((a, b) => (a.count >= b.count ? a : b));
    return most.count > 1000 ? most.name : dots(pixels, [255, 255, 255], tile, 40) > 10_000 ? "flash" : "nobody";
  };
  // What changes is given its time: a picture may be a second early, and a face that comes or goes five late.
  const [story, marked] = [[], []];
  for (let at = from + 500; at < from + length - 500; at += 1000) {
    const pixels = await pictureAt(file, at - from);
    const circles = colours.map((colour) => dots(pixels, colour));
    faces.forEach((face, i) => {
      const [filmed, here] = [cameras(face), face.here];
      const isFace = isIn(here, at - 5000) && isIn(here, at) && isIn(here, at + 1100) && !isNear(filmed, at, 1100);
      const isNone = isIn(filmed.map(([begin, end]) => [begin + 1100, end - 1100]), at) || !isNear(here, at, 5100);
      if (isFace) expect(circles[i] > 1000, `${face.name} is there without a camera at ${at}, and not in the video: ${circles[i]} dots`);
      if (isNone) expect(circles[i] < 300, `${face.name} has a face at ${at}, with a camera or without being there: ${circles[i]} dots`);
      if (isFace) story.push(`${(at / 1000).toFixed(1)} ${face.name}`);
    });
    const borders = bordered(pixels).map((tile) => whose(pixels, tile)).sort();
    const speaking = faces.filter((face) => isIn(face.speaks.map(([begin, end]) => [begin + 300, end - 100]), at) && isIn(face.here, at));
    const near = faces.filter((face) => isNear(face.speaks, at, 300)).map((face) => face.name);
    const isRight = speaking.every((face) => borders.includes(face.name) || borders.includes("flash")) && borders.every((name) => name === "flash" || near.includes(name));
    expect(isRight && borders.length <= near.length, `${speaking.map((face) => face.name).join() || "nobody"} speaks at ${at}, and the border is on ${borders.join() || "nobody"}`);
    if (borders.length > 0) marked.push(`${(at / 1000).toFixed(1)} ${borders.join("+")}`);
  }
  console.log(`  faces: ${story.join(", ") || "none"}`);
  console.log(`  borders: ${marked.join(", ") || "none"}`);
}

const NAMES = { [ANA.id]: "Ana", [BIA.id]: "Bia", [CAIO.id]: "Caio", [ME]: "me", flash: "flash" };

async function measure(id, { posted, faces }) {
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
    if (faces.length > 0) await measureFaces(id, recording, faces, file, from, length);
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
