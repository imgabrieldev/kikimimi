// Reads a recording of the simulated call back and says what in it is not what was played.
import { execFile } from "node:child_process";
import { readFile, stat } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";
import { ANA, BIA, CAIO, DUDA, FLASH_EVERY_MS, FLASH_MS, LOOKS, ME, PORTRAIT, SAID, STEPS } from "./script.ts";

const run = promisify(execFile);
const decode = async (args) => (await run("ffmpeg", ["-v", "error", ...args, "-"], { encoding: "buffer", maxBuffer: 1 << 30 })).stdout;

/** A picture and its sound further apart than this are seen to be. */
const IN_STEP_MS = 150;
const STEP_MS = 20;
const RATE = 8000;

const NAMES = { [ANA.id]: ANA.name, [BIA.id]: BIA.name, [CAIO.id]: CAIO.name, [ME]: "me" };
const seatAt = STEPS.find((s) => s.do === "seat").at;
const leaveAt = STEPS.find((s) => s.do === "leave").at;
const cameraSteps = STEPS.filter((s) => s.do === "camera").map((s) => s.at);

/** Whose colour each 20 ms of a camera's file has, with `null` for a flash. */
async function looks(file) {
  const pixels = await decode(["-i", file, "-vf", `fps=${1000 / STEP_MS}:start_time=0,scale=1:1:flags=area`, "-f", "rawvideo", "-pix_fmt", "rgb24"]);
  return Array.from({ length: pixels.length / 3 }, (_, i) => {
    const pixel = pixels.subarray(i * 3, i * 3 + 3);
    if (Math.min(...pixel) > 215) return null;
    const far = (who) => LOOKS[who].color.reduce((sum, c, k) => sum + (c - pixel[k]) ** 2, 0);
    return Object.keys(LOOKS).reduce((a, b) => (far(a) <= far(b) ? a : b));
  });
}

/** How loud a tone is in each 20 ms of one side of the sound. */
function loudness(samples, side, tone) {
  const size = (RATE * STEP_MS) / 1000;
  const out = [];
  for (let from = 0; from + size <= samples.length / 2; from += size) {
    let [re, im] = [0, 0];
    for (let i = 0; i < size; i += 1) {
      const angle = (2 * Math.PI * tone * i) / RATE;
      re += samples[(from + i) * 2 + side] * Math.cos(angle);
      im += samples[(from + i) * 2 + side] * Math.sin(angle);
    }
    out.push((2 * Math.hypot(re, im)) / size);
  }
  return out;
}

const starts = (on) => on.flatMap((now, i) => (now && i > 0 && !on[i - 1] ? [i * STEP_MS] : []));
const median = (list) => [...list].sort((a, b) => a - b)[list.length >> 1];
/** How late the flashes or beeps of a file are against the wall clock they were made on. */
const lateness = (times, zero) =>
  median(times.map((t) => ((((zero + t) % FLASH_EVERY_MS) + FLASH_EVERY_MS * 1.5) % FLASH_EVERY_MS) - FLASH_EVERY_MS / 2));

export async function measure(folder, joinedAt, hadDeadRecorder) {
  const wrong = [];
  const expect = (ok, what) => ok || wrong.push(what);
  const recording = JSON.parse(await readFile(join(folder, "recording.json"), "utf8"));
  const { lines } = JSON.parse(await readFile(join(folder, "transcript.json"), "utf8"));
  const zero = recording.started_at;
  const played = joinedAt - zero;
  console.log(`started ${-played} ms after joining, ${recording.duration} ms long, problems: ${JSON.stringify(recording.problems)}`);
  expect(Math.abs(recording.duration - leaveAt) < 4000, `it lasts ${recording.duration} ms and the call ${leaveAt}`);
  expect(recording.title === "Weekly", `it is called ${recording.title}`);
  expect((recording.problems.length > 0) === hadDeadRecorder, `its problems: ${recording.problems}`);

  const said = SAID.map(([who, text]) => `${who === ME ? "Davi Melo" : who}: ${text}`);
  const read = lines.map((l) => `${l.speaker}: ${l.text}`);
  console.log(read.map((l, i) => `  ${(lines[i].start / 1000).toFixed(1)} ${l}`).join("\n"));
  expect(JSON.stringify(said) === JSON.stringify(read), `the transcript should be ${JSON.stringify(said)}`);

  const events = (await readFile(join(folder, "events.jsonl"), "utf8")).trim().split("\n").map((line) => JSON.parse(line));
  const gone = events.filter((event) => event.kind === "tile_gone").map((event) => [event.participant, event.t - joinedAt]);
  const left = [[BIA.id, seatAt], [DUDA.id, STEPS.find((s) => s.do === "gone").at]];
  const isTold = left.every(([who, at], i) => gone[i]?.[0] === who && Math.abs(gone[i][1] - at) < 1500);
  expect(gone.length === left.length && isTold, `the tiles that went: ${JSON.stringify(gone)}`);
  const [kept, ...more] = recording.portraits;
  expect(kept?.name === DUDA.name && more.length === 0, `the pictures kept: ${JSON.stringify(recording.portraits)}`);
  if (kept !== undefined) {
    const pixels = await decode(["-i", join(folder, kept.file), "-f", "rawvideo", "-pix_fmt", "rgb24"]);
    const isTheirs = PORTRAIT.every((color, i) => Math.abs(color - pixels[i]) < 12);
    expect(pixels.length === 256 * 256 * 3 && isTheirs, `the picture has ${pixels.length} bytes and begins with ${[...pixels.subarray(0, 3)]}`);
  }

  const file = (track) => join(folder, `${track.name}.${track.mime.includes("webm") ? "webm" : "mp4"}`);
  const sound = recording.tracks.find((t) => t.media === "sound");
  const raw = await decode(["-i", file(sound), "-ac", "2", "-ar", String(RATE), "-f", "f32le"]);
  const samples = new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length - (raw.length % 8)));
  const heard = (side, who) => starts(loudness(samples, side, LOOKS[who].tone).map((l) => l > 0.05));
  const beeps = { left: { [ANA.id]: heard(0, ANA.id), [BIA.id]: heard(0, BIA.id) }, right: heard(1, ME) };
  const soundLate = lateness(beeps.left[ANA.id], zero + sound.offset);
  console.log(`${sound.name} ${sound.mime}: ${(samples.length / 2 / RATE).toFixed(1)} s, beeps ${soundLate} ms late, own beeps ${lateness(beeps.right, zero + sound.offset)} ms`);
  const flashes = Math.floor(leaveAt / FLASH_EVERY_MS) - 1;
  for (const [who, times] of [["Ana", beeps.left[ANA.id]], ["Bia", beeps.left[BIA.id]], ["me", beeps.right]])
    expect(times.length >= flashes, `${times.length} beeps of ${who}, and at least ${flashes} were played`);
  // What encodes the sound writes the two sides together, and leaves about a tenth of one in the other.
  for (const [who, its] of [[ME, 1], [ANA.id, 0], [BIA.id, 0]]) {
    const [voice, leak] = [its, 1 - its].map((side) => Math.max(...loudness(samples, side, LOOKS[who].tone)));
    console.log(`${NAMES[who]}: ${voice.toFixed(3)} loud, and ${leak.toFixed(3)} on the other side`);
    expect(leak < voice / 4, `${NAMES[who]} can be heard on the other side`);
  }

  const cameras = recording.tracks.filter((t) => t.media !== "sound");
  const wanted = hadDeadRecorder ? 5 : 4;
  expect(cameras.length === wanted, `${cameras.length} camera files, and it should be ${wanted}`);
  for (const track of cameras) {
    const shown = await looks(file(track));
    const white = shown.map((who) => who === null);
    const at = (ms) => shown[Math.round(ms / STEP_MS)];
    const people = [...new Set(shown.filter((who) => who !== null))];
    const late = lateness(starts(white), zero + track.offset);
    const tile = track.name.split(".")[0];
    const names = recording.tiles.filter((t) => t.tile === tile).map((t) => `${t.name} at ${(t.at / 1000).toFixed(1)}`);
    const size = (await stat(file(track))).size;
    console.log(
      `${track.name} ${track.mime}: ${(track.offset / 1000).toFixed(1)}-${(track.end / 1000).toFixed(1)} s, file ${((shown.length * STEP_MS) / 1000).toFixed(1)} s, shows ${people.map((p) => NAMES[p])}, named ${names}, flashes ${late} ms late`,
    );
    // The file was rewritten to open at once. Its frames are the same, and the index around them is not: up to
    // some 150 bytes a piece, which is 3% of these small cameras.
    expect(Math.abs(size - track.bytes) < track.bytes / 20, `${track.name} has ${size} bytes and was given ${track.bytes}`);
    expect(Math.abs(late - soundLate) <= IN_STEP_MS, `${track.name} is ${late - soundLate} ms from the sound`);
    if (track.media === "own_camera") {
      expect(people.join() === ME, `${track.name} shows ${people}`);
      continue;
    }
    // The tile's names have to say who the pixels show, before and after the seat changes hands.
    for (const ms of [2000, seatAt + 4000].map((t) => played + t - track.offset)) {
      if (ms < 0 || ms >= shown.length * STEP_MS) continue;
      const who = [at(ms), at(ms + FLASH_MS + 100)].find((w) => w !== null);
      const name = recording.tiles.filter((t) => t.tile === tile && t.at <= ms + track.offset).at(-1)?.name;
      expect(NAMES[who] === name, `${track.name} shows ${NAMES[who]} at ${ms} ms and is called ${name}`);
    }
  }
  const own = cameras.filter((t) => t.media === "own_camera");
  expect(own.length === 2 && Math.abs(own[0].end - (played + cameraSteps[0])) < 1500, "my camera's first file does not end when I turned it off");
  return wrong;
}
