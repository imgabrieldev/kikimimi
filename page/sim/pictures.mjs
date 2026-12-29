// Takes the pictures of the README: the app's own screens over the real core, light and dark, on a Thursday of people
// who do not exist.
//
//   npm run pictures -- <folder for the pictures>
import { execFileSync } from "node:child_process";
import { cp, mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openApp } from "./app.mjs";
import { channels, TOKEN, WEBHOOK } from "./channel.mjs";
import { PEOPLE, portrait } from "./people.mjs";

const shots = process.argv[2];
await mkdir(shots, { recursive: true });
const folder = await mkdtemp(join(tmpdir(), "recorder-pictures-"));
const at = (day, hour) => Date.parse(`2026-12-${day}T${hour}:00-03:00`);
const NOW = at("17", "15:48");
const ME = "Davi Melo";
const [ANA, BIA, CAIO, , EVA] = Object.keys(PEOPLE);
const TEAM = [ANA, BIA, CAIO, ME];

// ---- what was said
const DAILY = "dai-lyte-amx", PRODUCT = "pro-duct-wkl", REVIEW = "des-ignr-evw", HUDDLE = "slack-huddle";
/** The stretch of the review that its picture shows, from minute 12 on. */
const REVIEW_FROM = 726;
const REVIEW_SAID = [
  [ANA, 7, "Let’s look at the reading list next. Caio, you tried it with five people last week, right?"],
  [CAIO, 8, "Yes. Four of them found it on their own. The fifth one looked for it in the profile."],
  [BIA, 7, "Same as last time, then. People think of it as theirs, so they go to the profile first."],
  [ME, 9, "What if the profile had a link to it? We keep the tab and stop losing that one person."],
  [ANA, 5, "I like that. It is one row, and nothing else has to move."],
  [CAIO, 7, "I can add it to the prototype today and try it on Friday with the next group."],
  [BIA, 6, "And the empty list? Right now it only says that there is nothing there."],
  [ME, 9, "It could show three books that people nearby are borrowing. We have that list already."],
  [ANA, 9, "Good. Caio adds the row, Bia writes the words for the empty list, and we look at both on Monday."],
  [BIA, 4, "Works for me. You get the text tomorrow morning."],
];
const FILLER = ["Yes, that is what I meant.", "Let me show you the other version.", "I would keep it as it is for now.", "Does anybody see a problem with that?"];

/** Turns of everybody through a whole call, the same ones every time. */
function talk(people, first, seconds, seed) {
  let dice = seed;
  const roll = (n) => (dice = (dice * 48_271) % 2_147_483_647) % n;
  const lines = [];
  let who = 0;
  for (let t = 4; t < seconds - 20; ) {
    const long = 5 + roll(seconds > 1500 ? 60 : 26);
    lines.push({ who: people[who], from: t, to: Math.min(t + long, seconds - 4), text: lines.length ? FILLER[roll(FILLER.length)] : first });
    who = (who + 1 + roll(people.length - 1)) % people.length;
    t += long + 1 + roll(5);
  }
  return lines;
}
function review(seconds) {
  let t = REVIEW_FROM;
  const said = REVIEW_SAID.map(([who, long, text]) => ({ who, from: t, to: (t += long) - 1, text }));
  const rest = talk(TEAM, "Can everybody see my screen?", seconds, 11);
  return [...rest.filter((line) => line.to < REVIEW_FROM), ...said, ...rest.filter((line) => line.from > t)];
}

const CALLS = [
  { title: "Interview with Eva", code: "int-evie-wab", start: at("17", "14:00"), minutes: 31, people: [EVA, ME], first: "Thank you for making the time. Is it all right with you that I record this?", seed: 5 },
  { title: "#reading-list", code: HUDDLE, start: at("17", "11:20"), minutes: 9, people: [BIA, ME, CAIO], first: "Do you two have five minutes for the empty list?", seed: 13 },
  { title: "Team daily", code: DAILY, start: at("17", "09:30"), minutes: 14, people: TEAM, first: "Good morning! I will start: the search screen is done.", seed: 23 },
  { title: "Design review", code: REVIEW, start: at("16", "15:00"), minutes: 42, people: TEAM, whole: true },
  { title: "Team daily", code: DAILY, start: at("16", "09:31"), minutes: 12, people: [CAIO, ANA, BIA, ME], first: "I am still on the import. It should be ready today.", seed: 41 },
  { title: "Planning", code: "pla-nnin-gxy", start: at("15", "10:00"), minutes: 55, people: [BIA, ANA, CAIO, ME], first: "We have nine days this time, because of the holiday.", seed: 7 },
  { title: "Team daily", code: DAILY, start: at("15", "09:30"), minutes: 16, people: [ANA, CAIO, BIA, ME], first: "Two things from yesterday, and then I need some help.", seed: 90 },
  { title: "Team daily", code: DAILY, start: at("14", "09:30"), minutes: 13, people: [BIA, CAIO, ANA, ME], first: "I spent Friday on the reading list.", seed: 77 },
  { title: "Product weekly", code: PRODUCT, start: at("10", "16:00"), minutes: 47, people: [EVA, ANA, BIA, ME], first: "Three things today: the release, the survey and the visit.", seed: 31 },
  { title: "Product weekly", code: PRODUCT, start: at("03", "16:02"), minutes: 44, people: [EVA, ANA, BIA, ME], first: "The numbers of November are in.", seed: 60 },
];
const READ = { service: "google", name: ME, is: "connected", read_at: NOW - 4 * 60_000 };
const ACCOUNTS = [{ ...READ, id: 1, address: "davi@readingroom.example" }, { ...READ, id: 2, address: "davi.melo@example.com" }];
const [WORK, HOME] = ACCOUNTS.map(({ id }) => id);
/** As Meet's page gives it: no code, and nobody's name. */
const met = (title, from, to, account) => ({ title, start: at("17", from), end: at("17", to), code: null, people: [], ways: [{ account, card: title }] });
const DAY = [met("Team daily", "09:30", "09:45", WORK), met("Interview with Eva", "14:00", "14:30", WORK), met("Product weekly", "16:00", "17:00", WORK), met("Book club", "19:00", "20:00", HOME)];

// ---- the recordings, as the app leaves them on the disk
const ffmpeg = (...args) => execFileSync("ffmpeg", ["-v", "error", "-y", ...args]);
const files = join(folder, "drawn");
await mkdir(files);
/** Somebody's camera, or nobody's sound, for so many seconds. */
async function drawn(who, seconds) {
  const out = join(files, `${who.split(" ")[0]}-${seconds}.mp4`);
  if (who === "sound") ffmpeg("-f", "lavfi", "-i", "anullsrc=r=24000:cl=mono", "-t", seconds, "-c:a", "aac", "-b:a", "16k", out);
  else ffmpeg("-loop", "1", "-r", "2", "-i", join(files, `${who}.png`), "-t", seconds, "-c:v", "libx264", "-preset", "veryfast", "-g", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart", out);
  return out;
}
async function stage(browserPage) {
  await browserPage.setViewportSize({ width: 640, height: 360 });
  for (const [who, looks] of Object.entries(PEOPLE)) {
    await browserPage.setContent(`<style>body{margin:0}svg{display:block}</style>${portrait(looks)}`);
    await browserPage.screenshot({ path: join(files, `${who}.png`) });
  }
  const short = {};
  for (const who of [...Object.keys(PEOPLE), "sound"]) short[who] = await drawn(who, 12);
  for (const { title, code, start, minutes, people, first, seed, whole } of CALLS) {
    const seconds = minutes * 60, id = `${new Date(start).toISOString().replace(/[-:]|\.\d+/g, "")}-${code}`, own = join(folder, id);
    await mkdir(own);
    const track = (name, media, mime, bytes) => ({ name, media, mime, offset: 0, width: media === "sound" ? 0 : 640, height: media === "sound" ? 0 : 360, bytes, end: seconds * 1000 });
    const tracks = [track("sound", "sound", "audio/mp4", minutes * 960_000)], tiles = [];
    await cp(whole ? await drawn("sound", seconds) : short.sound, join(own, "sound.mp4"));
    for (const [i, who] of code === HUDDLE ? [] : people.entries()) {
      const name = `camera-0${i}`;
      tracks.push(track(name, who === ME ? "own_camera" : "camera", "video/mp4", minutes * 2_700_000));
      tiles.push({ at: 0, tile: name, name: who });
      await cp(whole ? await drawn(who, seconds) : short[who], join(own, `${name}.mp4`));
    }
    const said = whole ? review(seconds) : talk(people, first, seconds, seed);
    const lines = said.map(({ who, from, to, text }) => ({ start: from * 1000, end: to * 1000, speaker: who, is_self: who === ME, text }));
    await writeFile(join(own, "transcript.json"), JSON.stringify({ lines }));
    // Its log says who wrote it down, once there is a word out of its sound in it.
    const [{ start: at, end, text }] = lines, speech = { others: [{ start: at, end, text }], user: [] };
    await writeFile(join(own, "events.jsonl"), `${JSON.stringify({ kind: "speech", t: start + seconds * 1000, speech, by: "apple" })}\n`);
    await writeFile(join(own, "recording.json"), JSON.stringify({ id, code, title, started_at: start, duration: seconds * 1000, state: "finished", tracks, tiles, seekable: true, video_due: false }));
  }
  await writeFile(join(folder, "settings.json"), JSON.stringify({ own_name: ME, record_automatically: true, backup_folder: "", caption_language: "en-US", look: "system", language: null }));
}

// The people are drawn by the browser that takes the pictures, before the core sees the folder.
const { chromium } = await import("playwright-core");
const pencil = await chromium.launch({ executablePath: process.env.CHROMIUM ?? execFileSync("which", ["chromium"], { encoding: "utf8" }).trim(), args: ["--no-sandbox"] });
await stage(await pencil.newPage());
await pencil.close();
await rm(files, { recursive: true });

const service = await channels({ team: "Reading Room" });
const nothing = () => null;
const { page, origin, desk, close } = await openApp(folder, {
  answers: {
    window: () => ({ wide: true, pad: 0, seq: 1, tab: "home" }), tab: nothing, viewport: nothing, drives: () => [],
    accounts: () => ({ accounts: ACCOUNTS, signing_in: null, waits_for: null, call: null }),
    agenda: () => ({ state: "read", from: "meet", at: NOW - 4 * 60_000, meetings: DAY }),
    huddles: () => ({ can: true, slack: true, sound: "given", microphone: "given", names: "given", picture: "given", words: { is: "ready", megabytes: 0 } }),
  },
  env: { ...service.env, LANG: "en_US.UTF-8", TZ: "America/Sao_Paulo" },
  look: { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, locale: "en-US", timezoneId: "America/Sao_Paulo", colorScheme: "light" },
});
await page.clock.setFixedTime(NOW);

const { channels: [discord] } = await desk("open-channels", { service: "discord", key: WEBHOOK });
await desk("add-channel", { id: discord.id });
await desk("describe-channel", { id: discord.id, name: "daily", limit: discord.limit });
const { channels: slack } = await desk("open-channels", { service: "slack", key: TOKEN });
await desk("add-channel", { id: slack[0].id });
await desk("describe-channel", { id: slack[0].id, name: "#product", limit: slack[0].limit });
await desk("choose-channel", { code: DAILY, channel: discord.id, transcript: false });
await desk("choose-channel", { code: PRODUCT, channel: slack[0].id, transcript: true });

const wrong = [];
page.on("pageerror", (error) => wrong.push(error.message));
await page.goto(origin);
// The Mac writes in San Francisco, which only a Mac has. This one is close to it.
await page.addStyleTag({ content: '*{font-family:Inter,"Adwaita Sans",system-ui!important}' });
const drawnRows = () => page.evaluate(() => [...document.querySelectorAll("#recent .strip")].filter((strip) => strip.children.length).length);
while ((await drawnRows()) < 6) await page.waitForTimeout(200);
await page.waitForTimeout(3000);
/** The same screen in the light and in the dark, with 256 colours each: more would take three times the room. */
const take = async (name) => {
  await page.mouse.move(1279, 799);
  const full = join(folder, "full.png");
  for (const [scheme, end] of [["light", ""], ["dark", "-dark"]]) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.waitForTimeout(400);
    await page.screenshot({ path: full });
    ffmpeg("-i", full, "-filter_complex", "split[a][b];[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse=dither=none", join(shots, `${name}${end}.png`));
  }
  await page.emulateMedia({ colorScheme: "light" });
};
await take("home");

await page.click("[role=tab][data-tab=agenda]");
await take("meetings");

await page.click("[role=tab][data-tab=home]");
await page.locator("#recent .rc", { hasText: "Design review" }).click();
await page.locator(".cell video.on").nth(3).waitFor();
await page.evaluate(async (t) => { (await import("./app.js")).player.currentTime = t; }, REVIEW_FROM + 33);
await page.waitForTimeout(2500);
await take("recording");

await close();
service.close();
await rm(folder, { recursive: true });
console.log(wrong.length ? `the page had errors: ${wrong.join("; ")}` : `the pictures are in ${shots}`);
process.exit(wrong.length ? 1 : 0);
