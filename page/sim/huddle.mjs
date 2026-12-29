// A huddle in which people say and show what is known, and whether the recording of it has the same. On a Mac the
// stand-in for Slack takes it (slack/), and elsewhere the core is told what there would be to see and to hear.
//
//   node huddle.mjs write <turns> <file> [inside]                `turns` has a line for each: who, a sound's file, its
//                                                                words. `inside`: it is a part of Slack's large window
//   node huddle.mjs check <recordings> <file> <what Slack said>  waits for the recording and its words, and measures it
//   node huddle.mjs film <recording> <file> <what Slack said>    measures nothing but its film, and waits for nothing
//   node huddle.mjs play <recordings> <file> [<echo>]            plays it to the core, and measures that. `echo` is how
//                                                                much of the others the microphone hears: 0 with
//                                                                headphones on
import { execFile, spawn } from "node:child_process";
import { readdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";
import { film } from "./film.mjs";

const USER = "Davi";
/** Who speaks after the user closed the huddle's window. Nobody can tell who that is. */
const UNSEEN = "Others";
const TITLE = "#deploy";
/**
 * What is to be seen, each so many seconds after the one before. The first of them comes while somebody speaks. A
 * window of the huddle's own is covered by another app for a while, in which one more camera comes on, and then it is
 * put away. Slack's large one is moved.
 */
const CAMERAS_COME = [[2, USER, "camera on"], [3, "Ana Lima", "camera on"]];
const OWN = [
  ...CAMERAS_COME, [2, "window", "covered"], [2, "Caio Reis", "camera on"], [4, "window", "free"],
  [1.5, "Ana Lima", "screen on"], [5, "Ana Lima", "screen off"], [1, "window", "minimised"], [8, "window", "back"], [3, USER, "camera off"],
];
const INSIDE = [
  ...CAMERAS_COME, [3, "window", "moves"], [0, "window", "stands"], [2, "Caio Reis", "camera on"],
  [3, "Ana Lima", "screen on"], [6, "Ana Lima", "screen off"], [3, USER, "camera off"],
];
/** The first time the speech model has to come over the network, and a borrowed Mac is slow. */
const PATIENCE_MS = 15 * 60_000;
/** How many of the words have to be right, and how many may be there that nobody said. */
const RIGHT = 0.8, TOO_MANY = 0.25;
/** How far from the moments at which the window went and came nobody can tell who speaks, as they cannot in between. */
const AWAY_MS = 1_000;
/** How far from the moment somebody began their line may begin. */
const IN_STEP_MS = 1_500;
const RATE = 8000;
/** How loud a side is on average while it is heard, and while it is not. */
const HEARD = 0.01, SILENT = 0.001;
/** How much what is heard has to rise and fall as what was played does, step by step, and how far from its moment. */
const LIKE = 0.9, STEP_MS = 20, BESIDE_MS = 500;

const run = promisify(execFile);
const read = async (...path) => JSON.parse(await readFile(join(...path), "utf8"));
const wordsOf = (text) => text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
const mean = (all) => all.reduce((sum, one) => sum + one, 0) / Math.max(1, all.length);

async function write(turns, file, where) {
  const says = (await readFile(turns, "utf8")).trim().split("\n").map((line) => line.split("\t")).map(([who, sound, words]) => ({ who, sound, words }));
  const others = [...new Set(says.map(({ who }) => who).filter((who) => ![USER, UNSEEN].includes(who)))];
  const shows = (where ? INSIDE : OWN).map(([after, who, what]) => ({ after, who, what }));
  // Slack's large window has the name of what is open in it beside the huddle, and nothing says whom that is with.
  const [title, called] = where ? ["deploy (Channel) - Acme - Slack", ""] : [`Huddle: ${TITLE} - Acme - Slack`, TITLE];
  await writeFile(file, JSON.stringify({ title, called, isInside: Boolean(where), wait: 5, people: [USER, ...others], says, shows }, null, 2));
}

const huddlesIn = async (recordings) => (await readdir(recordings).catch(() => [])).filter((name) => name.endsWith("-slack-huddle")).map((name) => join(recordings, name));

/** The folder of the first huddle there is, when its words are written down and its video is made. */
async function recorded(recordings) {
  for (const until = Date.now() + PATIENCE_MS; Date.now() < until; await new Promise((done) => setTimeout(done, 2000)))
    for (const folder of await huddlesIn(recordings)) {
      const { state, words_due, video_due } = await read(folder, "recording.json").catch(() => ({}));
      if (state === "finished" && !words_due && !video_due) return folder;
    }
  throw new Error(`no huddle was finished: ${await huddlesIn(recordings)}`);
}

/** How many words of one text are in the other, in their order. */
function shared(one, other) {
  let row = new Array(other.length + 1).fill(0);
  for (const word of one) row = other.reduce((next, its, i) => [...next, its === word ? row[i] + 1 : Math.max(next[i], row[i + 1])], [0]);
  return row.at(-1);
}

/** How loud each side of a sound is in each step: the others, and the user. */
async function loudness(file) {
  const { stdout } = await run("ffmpeg", ["-v", "error", "-i", file, "-ac", "2", "-ar", String(RATE), "-f", "f32le", "-"], { encoding: "buffer", maxBuffer: 1 << 28 });
  const samples = new Float32Array(stdout.buffer.slice(stdout.byteOffset, stdout.byteOffset + stdout.length)), count = (RATE * STEP_MS) / 1000;
  return [0, 1].map((side) => {
    const squares = new Float64Array(Math.floor(samples.length / 2 / count));
    for (let i = 0; i < squares.length * count; i += 1) squares[Math.floor(i / count)] += samples[2 * i + side] ** 2 / count;
    return Array.from(squares, Math.sqrt);
  });
}

/** How alike two sounds rise and fall, however loud each of them is: 1 when they do it together. */
function alike(one, other) {
  const [a, b] = [mean(one), mean(other)], together = mean(one.map((x, i) => (x - a) * ((other[i] ?? 0) - b)));
  return together / Math.sqrt(mean(one.map((x) => (x - a) ** 2)) * mean(other.map((x) => (x - b) ** 2)) || 1);
}

/** What Slack told, line by line: `<when> <who> begins` and `ends`, and what came and went. */
async function toldBy(log, { started_at }) {
  const text = await readFile(log, "utf8"), all = [...text.matchAll(/^(\d{13}) (.+?) (begins|ends|(?:camera|screen) o(?:n|ff)|[a-z]+)$/gm)];
  const told = all.map(([, when, who, what]) => ({ at: when - started_at, who, what })), isSaid = ({ what }) => ["begins", "ends"].includes(what);
  return { said: told.filter(isSaid), shown: told.filter((change) => !isSaid(change)), wrong: [...text.matchAll(/^WRONG (.*)$/gm)].map(([, what]) => `in Slack: ${what}`) };
}

/**
 * Who a line is of. While the window is put away nobody can tell, and that is what has to stand there: it is taken for
 * whoever spoke, so that a wrong name is still a wrong one.
 */
function whoseLine({ start, speaker }, says, { said, shown }) {
  const [from, to] = ["minimised", "back"].map((what) => shown.find((change) => change.who === "window" && change.what === what)?.at ?? Infinity);
  const isAway = speaker === UNSEEN && start > from - AWAY_MS && start < to + AWAY_MS;
  const turn = says.findIndex((_, i) => start < (said[2 * i + 1]?.at ?? Infinity) + AWAY_MS / 2);
  return isAway && turn >= 0 ? says[turn].who : speaker;
}

/** Whether the film has all that was to be seen. */
async function filmed(folder, { people, shows }, { shown }, recording) {
  const all = (changes) => changes.map(({ who, what }) => `${who} ${what}`).join(", "), planned = [{ who: "window", what: "open" }, ...shows, { who: "window", what: "closed" }];
  const wrong = all(shown) === all(planned) ? [] : [`Slack showed ${all(shown)}`];
  return [...wrong, ...(await film(folder, recording, people, shown).catch((error) => [`the film cannot be measured: ${error.message}`]))];
}

function judge(wrong) {
  for (const what of wrong) console.log(`WRONG ${what}`);
  process.exitCode = wrong.length ? 1 : 0;
}

/** `apart`: the user has headphones on, so that nobody else is in the microphone. */
async function check(recordings, file, log, { apart = false, hasFilm = true } = {}) {
  const wrong = [], expect = (ok, what) => ok || wrong.push(what);
  const huddle = await read(file), { people, says, called } = huddle;
  const folder = await recorded(recordings);
  const [recording, transcript] = [await read(folder, "recording.json"), await read(folder, "transcript.json")];
  const told = await toldBy(log, recording), moments = told.said.map(({ at }) => at);
  const lines = transcript.lines.map((line) => ({ ...line, speaker: whoseLine(line, says, told) }));
  for (const { start, speaker, text } of lines) console.log(`${(start / 1000).toFixed(1).padStart(6)} ${speaker}: ${text}`);
  expect((await huddlesIn(recordings)).length === 1, "there is more than one recording");
  expect(recording.title === called, `it is called "${recording.title}"`);
  expect(recording.problems.length === 0, `it says ${recording.problems}`);
  for (const who of new Set([...people, ...says.map((turn) => turn.who), ...lines.map((line) => line.speaker)])) {
    const said = wordsOf(says.filter((turn) => turn.who === who).map((turn) => turn.words).join(" "));
    const heard = wordsOf(lines.filter((line) => line.speaker === who).map((line) => line.text).join(" "));
    const right = shared(said, heard);
    console.log(`${who}: ${right} of ${said.length} words, and ${heard.length - right} more`);
    expect(right >= RIGHT * said.length && heard.length - right <= TOO_MANY * said.length, `the words of ${who}`);
    for (const { text } of lines.filter((line) => line.speaker === who)) expect(2 * shared(said, wordsOf(text)) >= wordsOf(text).length, `"${text}" is not of ${who}`);
  }
  wrong.push(...told.wrong);
  const events = (await readFile(join(folder, "events.jsonl"), "utf8")).trim().split("\n").map((line) => JSON.parse(line));
  const strangers = events.flatMap(({ seen }) => seen?.window?.tiles ?? []).filter(({ name }) => !people.includes(name));
  expect(strangers.length === 0, `there is somebody in it who is called "${strangers[0]?.name}"`);
  expect(moments.length === 2 * says.length, `Slack told ${moments.length} moments`);
  const sides = await loudness(join(folder, "sound.mp4")), [voice] = await loudness(join(folder, "video.mp4")).catch(() => [[]]);
  for (const [i, { who, sound }] of says.entries()) {
    const [from, to] = moments.slice(2 * i, 2 * i + 2), [its, across] = who === USER ? [1, 0] : [0, 1], [played] = await loudness(sound);
    const late = Math.min(...lines.filter((line) => line.speaker === who).map((line) => Math.abs(line.start - from)));
    const heard = (all, ms) => all.slice(Math.max(0, Math.round((from + ms) / STEP_MS))).slice(0, played.length);
    const places = Array.from({ length: 151 }, (_, step) => (step - 75) * STEP_MS).map((ms) => ({ ms, like: alike(played, heard(sides[its], ms)) }));
    const { ms, like } = places.reduce((best, one) => (one.like > best.like ? one : best));
    expect(alike(played, heard(voice, ms)) >= LIKE, `the sound of ${who} at ${from} ms in the video`);
    const loud = (side) => Math.sqrt(mean(sides[side].slice((from + 500) / STEP_MS, (to - 500) / STEP_MS).map((x) => x * x)));
    console.log(`${who} at ${from} ms: a line ${late} ms from there, the sound ${ms} ms from there and ${like.toFixed(2)} like what was played, ${loud(its).toFixed(4)} loud, and the other side ${loud(across).toFixed(4)}`);
    expect(late <= IN_STEP_MS, `${who} is ${late} ms out of step`);
    expect(like >= LIKE && Math.abs(ms) <= BESIDE_MS, `the sound of ${who} at ${from} ms`);
    expect(loud(its) > HEARD && (loud(across) < SILENT || (who !== USER && !apart)), `whose sound it is while ${who} speaks`);
  }
  expect(Math.abs(recording.duration - moments.at(-1)) < 20_000, `it is ${recording.duration} ms long`);
  expect(!(await readdir(folder)).some((name) => name.endsWith(".pcm")), "its two sides were left behind");
  const { stdout: seconds } = await run("ffprobe", ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", join(folder, "video.mp4")]).catch(() => ({ stdout: "" }));
  expect(Math.abs(seconds * 1000 - recording.duration) < 1000, `its video has ${seconds.trim() || "no"} s`);
  if (hasFilm) wrong.push(...(await filmed(folder, huddle, told, recording)));
  judge(wrong);
}

async function checkFilm(folder, file, log) {
  const recording = await read(folder, "recording.json"), told = await toldBy(log, recording);
  judge([...told.wrong, ...(await filmed(folder, await read(file), told, recording))]);
}

const PLAYED_RATE = 48_000, LOOK_MS = 250, PAUSE_MS = 700, ECHO_MS = 80;
/** Slack shows this late that somebody speaks, and goes on showing it for so long. */
const LATE_MS = 500, ON_MS = 1_500;
/** No room is quite silent. */
const NOISE = 20;

async function play(recordings, file, echo = "0") {
  const { title, people, says } = await read(file);
  const at = (ms) => (ms * PLAYED_RATE) / 1000;
  const turns = [];
  let end = PAUSE_MS;
  for (const { who, sound } of says) {
    const { stdout } = await run("ffmpeg", ["-v", "error", "-i", sound, "-ac", "1", "-ar", String(PLAYED_RATE), "-f", "s16le", "-"], { encoding: "buffer", maxBuffer: 1 << 28 });
    const samples = new Int16Array(stdout.buffer.slice(stdout.byteOffset, stdout.byteOffset + stdout.length));
    turns.push({ who, samples, from: end, to: end + (samples.length * 1000) / PLAYED_RATE });
    end = Math.round((turns.at(-1).to + PAUSE_MS) / LOOK_MS) * LOOK_MS;
  }
  const length = Math.ceil((end + ON_MS) / LOOK_MS);
  const [others, user] = [new Int16Array(at(length * LOOK_MS)), new Int16Array(at(length * LOOK_MS))];
  for (const { who, samples, from } of turns) (who === USER ? user : others).set(samples, Math.round(at(from)));
  for (let i = 0; i < user.length; i += 1) user[i] += Number(echo) * (others[i - at(ECHO_MS)] ?? 0) + NOISE * (Math.random() * 2 - 1);

  const core = spawn(process.env.RECORDER ?? "target/debug/recorder", ["record", recordings], { stdio: ["pipe", "pipe", "inherit"] });
  const tell = (line) => core.stdin.write(`${JSON.stringify(line)}\n`);
  // Nobody begins to talk before it listens. And when it cannot write something down, it says why.
  const listens = new Promise((done) => createInterface({ input: core.stdout }).on("line", (line) => {
    const { answer, notice } = JSON.parse(line);
    if (answer) done();
    if (notice?.kind === "words" && notice.words.is === "failed") console.log(line);
  }));
  const given = "given";
  tell({ slack: { slack: true, sound: given, microphone: given, names: given, picture: given } });
  tell({ question: { number: 1, what: "settings" } });
  await listens;
  const start = Date.now(), closed = turns.find(({ who }) => who === UNSEEN)?.from ?? Infinity;
  for (let i = 0; i < length; i += 1) {
    await new Promise((done) => setTimeout(done, start + i * LOOK_MS - Date.now()));
    const now = i * LOOK_MS, speaks = (name) => turns.some(({ who, from, to }) => who === name && now >= from + LATE_MS && now < to + ON_MS);
    const tiles = people.map((name) => ({ name, is_user: name === USER, speaks: speaks(name) }));
    tell({ look: { microphone: true, playing: true, window: now < closed ? { title, tiles } : { title: "", tiles: [] } } });
    for (const [side, samples] of Object.entries({ others, user })) {
      const data = Buffer.from(samples.slice(at(now), at(now + LOOK_MS)).buffer).toString("base64");
      tell({ heard: { side, at: start + now, rate: PLAYED_RATE, data } });
    }
  }
  const over = setInterval(() => tell({ look: { microphone: false, playing: false, window: null } }), 1000);
  const log = `${file}.moments`;
  await writeFile(log, turns.flatMap(({ who, from, to }) => [`${Math.round(start + from)} ${who} begins`, `${Math.round(start + to)} ${who} ends`]).join("\n"));
  // There is no window here, so nobody films one.
  await check(recordings, file, log, { apart: Number(echo) === 0, hasFilm: false }).finally(() => {
    clearInterval(over);
    core.stdin.end();
  });
}

const [command, ...rest] = process.argv.slice(2);
await { write, check, play, film: checkFilm }[command](...rest);
