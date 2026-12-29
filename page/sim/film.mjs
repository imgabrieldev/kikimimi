// Whether a film of a huddle's window has what the stand-in for Slack showed (slack/looks.cjs), and how much later.
// Every picture of it is looked at. All times are in milliseconds from the beginning of the recording.
import { execFile, spawn } from "node:child_process";
import { join } from "node:path";
import { promisify } from "node:util";
import { CAMERAS, PLACES, placeAt, SCREEN } from "./slack/looks.cjs";

/** How late something may be in the film. The first picture of a camera takes Slack's page longer to draw. */
const LATE_MS = 400, FIRST_MS = 1_000;
/** How long after a recording began its film may begin, and how long before it is over it may end. */
const BEGINS_MS = 3_000, ENDS_MS = 1_000;
/**
 * A window that is put away takes a moment to go and to come, and is filmed again once it has stood still for a moment.
 * It is the same after Slack's large window was moved: nothing of it is filmed meanwhile, or a message could get in.
 */
const COMES_MS = 1_500;
/** The last moments before it is put away or moved may be missing: nothing is filmed of a part that nobody has looked at
 * since. */
const BEFORE_MS = 800;
/** What is further than this from its moment is not in the film. The block is back in its place after ten seconds. */
const FAR_MS = 4_500;
/** Of everything else on the screen the most magenta has 166 here, and magenta itself 214. */
const PRIVATE = 190;

/** The size at which a film is looked at. Each dot of colour is for two of light, both ways. */
const [WIDTH, HEIGHT] = [160, 90];
/** How much colour a dot of a camera's or a screen's own colour has, how near to it, and in how much of the film. */
const VIVID = 60, ALIKE = Math.cos((26 * Math.PI) / 180), LEAST = (WIDTH * HEIGHT) / 100;

const run = promisify(execFile);
const middle = (all) => [...all].sort((a, b) => a - b)[all.length >> 1];
const spread = (all) => (all.length === 0 ? "nothing to measure" : `${[Math.min(...all), middle(all), Math.max(...all)].map(Math.round).join(" / ")} ms late`);
const seconds = (ms) => `${(ms / 1000).toFixed(2)} s`;

/** Which way a colour lies from grey, as a film keeps it: how blue it is, and how red. */
function way([red, green, blue]) {
  const light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  const [across, up] = [(blue - light) / 1.8556, (red - light) / 1.5748], far = Math.hypot(across, up);
  return [across / far, up / far];
}

/** Everything that a file says, in pieces of one size. */
async function* pieces(file, size, ...how) {
  const ffmpeg = spawn("ffmpeg", ["-v", "error", "-i", file, ...how, "-f", "rawvideo", "-"], { stdio: ["ignore", "pipe", "inherit"] });
  let rest = Buffer.alloc(0);
  for await (const more of ffmpeg.stdout) {
    rest = Buffer.concat([rest, more]);
    let from = 0;
    for (; from + size <= rest.length; from += size) yield rest.subarray(from, from + size);
    rest = rest.subarray(from);
  }
}

/** From where to where there is a good deal of something. */
function span(counts) {
  const least = Math.max(...counts) / 4, has = (count) => count > least;
  return [counts.findIndex(has), counts.findLastIndex(has) + 1];
}

/** Where the block is in what a picture has of a colour: `undefined` without any of it, `null` if nobody can tell. */
function blockIn(picture, [across, up]) {
  const [light, blue, red] = [0, 4 * WIDTH * HEIGHT, 5 * WIDTH * HEIGHT];
  const columns = new Array(WIDTH).fill(0), rows = new Array(HEIGHT).fill(0);
  let count = 0;
  for (let i = 0; i < WIDTH * HEIGHT; i += 1) {
    const [u, v] = [picture[blue + i] - 128, picture[red + i] - 128], vivid = Math.hypot(u, v);
    if (vivid < VIVID || u * across + v * up < ALIKE * vivid) continue;
    columns[i % WIDTH] += 1;
    rows[Math.floor(i / WIDTH)] += 1;
    count += 1;
  }
  if (count < LEAST) return undefined;
  const [[left, right], [top, bottom]] = [span(columns), span(rows)];
  const [wide, high] = [(right - left) / PLACES.across, (bottom - top) / PLACES.down];
  const white = Array.from({ length: PLACES.across * PLACES.down }, (_, place) => {
    const [x, y] = [left + (place % PLACES.across) * wide, top + Math.floor(place / PLACES.across) * high];
    let [sum, dots] = [0, 0];
    for (let row = Math.ceil(y + high / 5); row < y + (high * 4) / 5; row += 1)
      for (let column = Math.ceil(x + wide / 5); column < x + (wide * 4) / 5; column += 1) {
        const i = row * WIDTH + column;
        sum += picture[light + 4 * row * WIDTH + 2 * column] - 2 * Math.hypot(picture[blue + i] - 128, picture[red + i] - 128);
        dots += 1;
      }
    return sum / dots;
  });
  const [most, next] = [...white].sort((a, b) => b - a);
  return most > 120 && most - next > 60 ? white.indexOf(most) : null;
}

/** Every picture of a file, with when it stands there and where the block is in each of the colours. */
async function look(file, offset, pace, colours) {
  const ways = Object.entries(colours).map(([what, colour]) => [what, way(colour)]), seen = [];
  for await (const picture of pieces(file, WIDTH * HEIGHT * 6, "-vf", `scale=${2 * WIDTH}:${2 * HEIGHT}:flags=area`, "-pix_fmt", "yuv420p"))
    seen.push({ at: offset + (seen.length * 1000) / pace, blocks: Object.fromEntries(ways.map(([what, its]) => [what, blockIn(picture, its)])) });
  return seen;
}

/** The most magenta dot of a file, and all pictures in which one is too much. A dot of colour is for four of light. */
async function lookForPrivate(file, offset, pace, { width, height }) {
  const wide = width / 2, found = [];
  let most = { much: 0 }, at = offset;
  for await (const picture of pieces(file, (wide * height) / 2, "-filter_complex", "[0:v]extractplanes=u+v[u][v];[u][v]blend=all_mode=darken", "-pix_fmt", "gray")) {
    let dot = 0;
    for (let i = 1; i < picture.length; i += 1) if (picture[i] > picture[dot]) dot = i;
    const its = { at, much: picture[dot], x: 2 * (dot % wide), y: 2 * Math.floor(dot / wide) };
    if (its.much > most.much) most = its;
    if (its.much >= PRIVATE) found.push(its);
    at += 1000 / pace;
  }
  return { most, found };
}

/** What a file is said to be, by who made it. */
async function form(file) {
  const { stdout } = await run("ffprobe", ["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,avg_frame_rate", "-of", "json", file]);
  const [{ width, height, avg_frame_rate }] = JSON.parse(stdout).streams, [pictures, second] = avg_frame_rate.split("/");
  return { width, height, pace: pictures / second };
}

/** What a change is of: "Ana Lima camera" for "Ana Lima" and "camera on". */
const picturedIn = (who, what) => `${who} ${what.replace(/ (on|off)$/, "")}`;

/** All that the files of a film have in them, and what is wrong with the files. */
async function read(folder, recording, tracks, colours) {
  const wrong = [], pictures = [], leaks = [];
  let most = { much: 0 }, end = tracks[0].offset;
  for (const { name, offset, end: toldEnd } of tracks) {
    const file = join(folder, `${name}.mp4`), { width, height, pace } = await form(file);
    if (offset - end > LATE_MS) wrong.push(`there is no film from ${seconds(end)} to ${seconds(offset)}`);
    const its = await look(file, offset, pace, colours);
    end = offset + (its.length * 1000) / pace;
    console.log(`${name}.mp4: ${its.length} pictures of ${width}x${height}, ${pace} a second, from ${seconds(offset)} to ${seconds(end)} of ${seconds(recording.duration)}`);
    if (width !== 1920 || height !== 1080 || pace !== 15) wrong.push(`${name}.mp4 has ${pace} pictures of ${width}x${height} a second`);
    if (Math.abs(end - toldEnd) > LATE_MS) wrong.push(`${name}.mp4 ends at ${seconds(end)}, and is said to do so at ${seconds(toldEnd)}`);
    const dots = await lookForPrivate(file, offset, pace, { width, height });
    if (dots.most.much > most.much) most = dots.most;
    leaks.push(...dots.found);
    pictures.push(...its);
  }
  if (tracks[0].offset > BEGINS_MS) wrong.push(`the film begins at ${seconds(tracks[0].offset)}`);
  if (recording.duration - end > ENDS_MS) wrong.push(`the film ends at ${seconds(end)}`);
  console.log(`the most magenta dot has ${most.much} of 214, at ${seconds(most.at)} and ${most.x},${most.y}`);
  if (leaks.length > 0) wrong.push(`something private is in ${leaks.length} of ${pictures.length} pictures, first at ${seconds(leaks[0].at)} and ${leaks[0].x},${leaks[0].y}`);
  return { pictures, wrong };
}

/** Whether a moment is in a stretch in which nothing is filmed, or so near to it that nothing is there. */
const isIn = (at, [from, to]) => at > from - BEFORE_MS && at < to + COMES_MS;

/** Whether each picture came and went in the film when it did in Slack, and nothing else did but with the window. */
function changes(pictures, colours, told, gone) {
  const wrong = [], late = [], has = (picture, what) => picture !== undefined && picture.blocks[what] !== undefined;
  const turns = pictures.flatMap((picture, i) => Object.keys(colours).filter((what) => has(picture, what) !== has(pictures[i - 1], what)).map((what) => ({ at: picture.at, what, isOn: has(picture, what) })));
  for (const { at, who, what } of told) {
    const far = (turn) => Math.abs(turn.at - at), isIt = (turn) => turn.what === picturedIn(who, what) && turn.isOn === what.endsWith("on") && far(turn) <= FAR_MS;
    const [turn] = turns.filter(isIt).sort((a, b) => far(a) - far(b));
    console.log(`${who} ${what} at ${seconds(at)}: ${turn ? `${Math.round(turn.at - at)} ms late` : "not in the film"}`);
    if (!turn) wrong.push(`${who} ${what} at ${seconds(at)} is not in the film`);
    else if (far(turn) > FIRST_MS) wrong.push(`${who} ${what} at ${seconds(at)} is ${Math.round(turn.at - at)} ms late`);
    if (!turn) continue;
    turns.splice(turns.indexOf(turn), 1);
    late.push(turn.at - at);
  }
  console.log(`changes: ${late.length} of ${told.length} are there, ${spread(late)}`);
  const others = turns.filter(({ at }) => !gone.some((stretch) => isIn(at, stretch)));
  return [...wrong, ...others.map(({ at, what, isOn }) => `${what} ${isOn ? "comes" : "goes"} in the film at ${seconds(at)}, and did not in Slack`)];
}

/** Every second of the clock at which a block has to step on, and how late it does. `undefined` if it does not. */
function steps(pictures, told, startedAt, gone) {
  return told.filter(({ what }) => what.endsWith(" on")).flatMap(({ at: from, who, what }) => {
    const its = picturedIn(who, what), off = told.find((change) => change.at > from && picturedIn(change.who, change.what) === its)?.at ?? Infinity;
    const first = Math.ceil((startedAt + from + 100) / 1000) * 1000 - startedAt, last = Math.min(off, pictures.at(-1).at) - LATE_MS;
    const every = Array.from({ length: Math.max(0, Math.ceil((last - first) / 1000)) }, (_, i) => first + i * 1000);
    return every.filter((at) => !gone.some((stretch) => isIn(at, stretch))).map((at) => {
      const place = placeAt(startedAt + at), stands = (picture) => picture?.blocks[its] === place;
      const step = pictures.find((picture, i) => Math.abs(picture.at - at) <= FAR_MS && stands(picture) && !stands(pictures[i - 1]));
      return { at, its, late: step && step.at - at };
    });
  });
}

/** Whether every picture moves in the film as it did in Slack. */
function moves(all, kinds, { covered, moved }) {
  const due = all.filter(({ at }) => !isIn(at, moved)), during = ([from, to]) => all.filter(({ at }) => at > from && at < to);
  const tell = (what, some) => {
    const late = some.map((step) => step.late).filter((ms) => ms !== undefined);
    console.log(`${what}: ${late.length} of ${some.length} seconds are there, ${spread(late)}`);
  };
  tell("all pictures", due);
  for (const what of kinds) tell(what, due.filter(({ its }) => its === what));
  if (covered[0] < Infinity) tell(`while the window was covered, from ${covered.map(seconds).join(" to ")}`, during(covered));
  if (moved[0] < Infinity) tell(`while the window was moved, from ${moved.map(seconds).join(" to ")}`, during(moved));
  return kinds.flatMap((what) => {
    const own = due.filter(({ its }) => its === what), still = own.filter(({ late }) => late === undefined);
    const late = own.filter((step) => Math.abs(step.late) > LATE_MS), most = Math.max(...late.map((step) => Math.abs(step.late)));
    const where = (some) => `in ${some.length} of ${own.length} seconds, from ${seconds(some[0].at)} to ${seconds(some.at(-1).at)}`;
    return [
      ...(still.length > 0 ? [`${what} stands still ${where(still)}`] : []),
      ...(late.length > 0 ? [`${what} is late or early by up to ${Math.round(most)} ms ${where(late)}`] : []),
    ];
  });
}

/** Whether the recording says when the window was out of sight, and says it of no other time. */
function sight(recording, gone) {
  const kept = (recording.window_gone ?? []).map(({ from, to }) => [from, to]), was = gone.map(([from, to]) => [from, Math.min(to, recording.duration)]);
  const list = (all) => all.map((one) => one.map(seconds).join(" to ")).join(" and ") || "never";
  console.log(`out of sight: ${list(kept)}. In Slack: ${list(was)}`);
  const isSo = kept.length === was.length && kept.every((one, i) => one.every((at, end) => Math.abs(at - was[i][end]) <= COMES_MS));
  return isSo ? [] : [`the window is said to be out of sight ${list(kept)}, and it was ${list(was)}`];
}

/**
 * Prints what the film of a recording has of all that the stand-in told, and gives what is wrong with it. `told` has
 * every change of a picture and of the window, in its order: `{ at, who, what }`.
 */
export async function film(folder, recording, people, told) {
  const tracks = recording.tracks.filter(({ media }) => media === "window").sort((a, b) => a.offset - b.offset);
  if (tracks.length === 0) return ["there is no film of the huddle's window"];
  const when = (what) => told.find((change) => change.who === "window" && change.what === what)?.at ?? Infinity;
  const gone = [[when("minimised"), when("back")], [when("closed"), Infinity]].filter(([from]) => from < recording.duration - COMES_MS);
  const window = { covered: [when("covered"), when("free")], moved: [when("moves"), when("stands")] };
  const shown = told.filter(({ who }) => who !== "window"), screens = shown.filter(({ what }) => what === "screen on");
  const colours = Object.fromEntries([...people.map((who, i) => [`${who} camera`, CAMERAS[i]]), ...screens.map(({ who }) => [`${who} screen`, SCREEN])]);
  const { pictures, wrong } = await read(folder, recording, tracks, colours);
  if (pictures.length === 0) return [...wrong, "there is not one picture in the film"];
  const all = steps(pictures, shown, recording.started_at, gone);
  return [...wrong, ...changes(pictures, colours, shown, gone), ...moves(all, Object.keys(colours), window), ...sight(recording, gone)];
}
