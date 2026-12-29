// Opens the app's own screens in Chromium over the real core and real recordings, uses them as a person does,
// and checks what they show, in Portuguese and then in English. The simulated calls make the recordings.
//
//   npm run screens -- <folder of recordings> [--shots=<folder>]
//
// It takes two calls: one of `scripts/simulate.sh --keep=<folder>`, and then another with `--dead`.
import { execFile } from "node:child_process";
import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { openApp } from "./app.mjs";
import { channels, TOKEN, WEBHOOK } from "./channel.mjs";

const run = promisify(execFile);
const [source, ...flags] = process.argv.slice(2);
const shots = flags.find((f) => f.startsWith("--shots="))?.slice(8);
if (shots) await mkdir(shots, { recursive: true });
// The screens rename and delete, so they get a copy.
const folder = await mkdtemp(join(tmpdir(), "recorder-screens-"));
await cp(source, folder, { recursive: true });
// None has its video yet, and none is being made.
for (const id of (await readdir(folder)).filter((name) => /^\d{8}T/.test(name))) {
  const about = join(folder, id, "recording.json");
  await writeFile(about, JSON.stringify({ ...JSON.parse(await readFile(about, "utf8")), video_due: false }));
  await rm(join(folder, id, "video.mp4"), { force: true });
}

// What the window answers itself, as crates/app does.
const HOUR = 3_600_000;
let agenda;
let inFront = "home";
const windowAnswers = {
  window: () => ({ wide: true, pad: 0, seq: 1, tab: inFront }),
  tab: (to) => { inFront = to.tab; },
  viewport: () => null,
  showing: () => null,
  reveal: () => null,
  "show-download": () => null,
  drives: () => ["/Users/someone/Library/CloudStorage/GoogleDrive-someone/My Drive"],
  agenda: () => agenda ?? desk("agenda"),
};
// Whatever opens Meet's page brings the call's tab to the front.
for (const what of ["open", "join", "new-call", "meet-page"])
  windowAnswers[what] = async (data) => {
    await desk(what, data);
    void page.evaluate(() => window.__shell.on({ kind: "tab", tab: "call" }));
    return null;
  };
const service = await channels({ pause: 1500 });
const { page, origin, asked, tell, desk, wouldEnd, close } = await openApp(folder, {
  answers: windowAnswers,
  env: { ...service.env, LANG: "pt_BR.UTF-8" },
  look: { viewport: { width: 1360, height: 860 }, locale: "pt-BR", colorScheme: "light", permissions: ["clipboard-read", "clipboard-write"] },
});
const failures = [];
const expect = (ok, what) => ok || (failures.push(what), console.log("WRONG", what));
page.on("pageerror", (error) => expect(false, `page error: ${error.message}`));
page.on("console", (message) => message.type() === "error" && expect(false, `console: ${message.text()} ${message.location().url}`));
const shot = async (name) => shots && (await page.screenshot({ path: join(shots, `${name}.png`) }));
const text = (selector) => page.locator(selector).innerText();
/** How long a video may take, in seconds. A computer that is busy with something else is slow at it. */
const TO_MAKE_IT = 60;
const until = async (what, check, seconds = 10) => {
  for (let i = 0; i < seconds * 10; i += 1) {
    if (await check()) return true;
    await page.waitForTimeout(100);
  }
  return expect(false, what);
};
const tab = (name) => page.click(`[role=tab][data-tab=${name}]`);
const TABS = ["home", "call", "library", "agenda", "settings"];
/** As Meet's page says where it is: before a call, or back at the day's meetings. */
const stands = (code) => tell({ event: { kind: "presence", t: Date.now(), code, title: "Meet", in_call: false } });
const ofMeet = async () => (await page.getAttribute("body", "class"))?.includes("onpage") ?? false;
/** Meet's page goes, and the call's tab is the app's own screen again. */
const left = async () => {
  stands("abc-defg-hij");
  stands(null);
  await until("the call's tab is the app's again", async () => !(await ofMeet()));
};
/** As the app tells how far the video of the newest recording is. */
const film = (video) => page.evaluate((e) => window.__shell.on(e), { kind: "video", id: kept[0].id, video });
const openFirst = async () => {
  await page.locator("#days .rc").first().click();
  await page.waitForTimeout(1200);
};
const language = () => page.getAttribute("html", "lang");
/** A window of this width, wide or narrow as the app calls it. */
const shape = async (width, wide, height = 780) => {
  await page.setViewportSize({ width, height });
  await page.evaluate((is) => window.__shell.on({ kind: "shape", wide: is, pad: 0, seq: 2 }), wide);
};
/** Nothing of the screen in sight may stick out of the window. */
const isInside = async (name, width) => {
  const over = await page.evaluate(() => {
    const out = ["#main", ".accs"].flatMap((name) => {
      const box = document.querySelector(name), { right } = box.getBoundingClientRect();
      return [...box.querySelectorAll("*")].filter((e) => e.checkVisibility() && !e.closest("svg, .strip, .trk, option") && e.getBoundingClientRect().right > right + 1);
    });
    // What is said of the recording, of the next meeting and of Slack is there to its last word.
    const said = [...document.querySelectorAll("#lamp-s, .m.nx small, .slack small")].filter((e) => e.checkVisibility() && e.scrollWidth > e.clientWidth);
    out.push(...said);
    return out.map((e) => e.id || e.className || e.tagName).slice(0, 3);
  });
  expect(over.length === 0, `at ${width} points ${name} is wider than the window: ${over}`);
};
/** Goes through the screens in a window of this width. */
const fits = async (width, wide) => {
  await shape(width, wide);
  const look = async (name) => {
    // With a video being made, which has more to show than one that is there.
    await film({ is: "making", share: 42 });
    await isInside(name, width);
    await shot(`${name}-${width}-${await language()}`);
  };
  for (const name of TABS) {
    await tab(name);
    await page.waitForTimeout(300);
    await look(name);
  }
  await tab("library");
  await openFirst();
  await page.click("#send");
  await look("recording");
  await tab("library");
};

const kept = await desk("recordings");
await page.goto(`${origin}/?lang=pt-BR`);
await until("the home screen lists the recordings", async () => (await page.locator("#recent .rc").count()) === kept.length);
expect((await text("#home .day")).includes("Procurando as reuniões de hoje"), "and says that the day's meetings are being looked for");
expect((await text("#side")).includes("Davi Melo"), "the account that was there before is beside them");
await page.waitForTimeout(2500);
await shot("home");

// The one video of a recording is made when somebody asks for it, and goes to Downloads by itself.
const downloads = () => readdir(join(folder, "downloads")).catch(() => []);
const newest = page.locator("#recent .ri").first();
await newest.locator(".get").click();
await until("a bar says how far the video is", async () => (await newest.locator(".load").isVisible()) && /^Gerando o vídeo, \d+%$/.test(await newest.locator("p").innerText()), TO_MAKE_IT);
expect(await newest.locator(".get").isDisabled(), "and it is asked for once");
await until("which is said beside the button that records too", async () => /^Gerando o vídeo, \d+%$/.test(await text("#lamp-s")) && (await page.isVisible("#lamp-bar")));
await shot("making");
await until("it is saved in Downloads", async () => (await text("#lamp-b")) === "Salvo em Downloads", TO_MAKE_IT);
expect((await downloads()).length === 1 && (await downloads())[0].endsWith(".mp4"), `under the recording's name: ${await downloads()}`);
await shot("downloaded");
await newest.locator(".get").click();
await until("and the same button shows it there", async () => asked.some(([what, data]) => what === "show-download" && data.path.startsWith(join(folder, "downloads"))));

const now = Date.now();
const hasAsked = (what, data) => asked.some(([w, d]) => w === what && JSON.stringify(d) === JSON.stringify(data));
const seen = async (meetings) => {
  tell({ event: { kind: "agenda", t: now, meetings } });
  await desk("state");
  await page.evaluate(() => window.__shell.on({ kind: "agenda" }));
};
tell({ event: { kind: "account", t: now, name: "Davi Melo", address: "davi@example.com" } });
await seen([]);
await until("a page without meetings is not called a free day", async () => (await text("#home .day")).includes("Não encontrei"));
await seen([{ title: "Do Meet", start: now - 60_000, end: now + HOUR, code: null, card: "abc_20261223T143000Z" }]);
await until("what Meet's page shows is on the home screen", async () => (await text("#home .day")).includes("Do Meet"));
await shot("home-meetings");
await page.click("#home .day .btn");
await until("and is joined by its card, with the account that has it", async () => hasAsked("join", { account: 1, card: "abc_20261223T143000Z" }));
await until("which the call's tab says until the call is there", async () => (await text("#call-now")).includes("Abrindo a reunião"));
await shot("call-opening");
stands("abc-defg-hij");
await until("and then it is Meet's page that shows", ofMeet);
await shot("call-of-meet");
await left();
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
await shot("agenda");
await tab("call");
await until("the call's tab has the next meeting alone", async () => (await text("#call .day")).includes("Planejamento") && !(await text("#call .day")).includes("Weekly"));
await page.fill("#link", "https://example.com/call");
await page.click("#join button");
await until("a link that is not Meet's is refused", () => page.isVisible("#link-error"));
await shot("call");
await page.fill("#link", "https://meet.google.com/abc-defg-hij");
await page.click("#join button");
await until("a Meet link opens Meet's page there", ofMeet);
await left();

await tab("library");
await page.fill("#q-list", "amanha");
await until("the search finds words without their accents", async () => (await page.locator("#days mark").count()) === kept.length);
await shot("search");
// The oldest of the list is the call where nothing went wrong.
await page.locator("#days .rc").last().click();
await until("the recording opens", async () => (await page.locator(".cell").count()) > 0);
const at = () => page.evaluate(async () => (await import("./app.js")).player.currentTime);
await until("a result opens at the words found", async () => Math.abs((await at()) - 10.3) < 1.5);
expect((await page.locator("#lines .ln").count()) === 8, "the transcript has its eight lines");
expect((await text("#lines")).includes("Você"), "the user's own lines say Você");
await page.waitForTimeout(800);
await shot("recording-paused");

await page.click("#lines .ln >> nth=0");
await page.waitForTimeout(4000);
const drift = await page.evaluate(async () => (await import("./app.js")).player.drift());
console.log("cameras against the sound, in ms:", JSON.stringify(drift));
expect(drift.length === 3 && drift.every(([, ms]) => Math.abs(ms) <= 100), `the three cameras play in step: ${JSON.stringify(drift)}`);
const inSight = () => page.locator(".cell:visible").count();
expect((await page.locator(".cell:visible video.on").count()) === 3 && (await inSight()) === 4, "the three cameras are in sight, and who has none");
expect((await page.locator("#lines .ln.cur").count()) === 1, "the line being said is marked");
await shot("recording-playing");
await page.locator(".cell:visible").first().click();
await until("a click puts one person in front", () => page.isVisible("#mosaic.solo .cell.main"));
await shot("recording-solo");
await page.locator(".cell.main").click();

// The seat changes hands at 12 s, and the tile is named for who is in it. My camera is off from 14 to 18 s, and Duda,
// who has none, speaks then and leaves at 19 s.
const goTo = (seconds) => page.evaluate(async (to) => { (await import("./app.js")).player.currentTime = to; }, seconds);
const names = async () => (await page.locator(".cell:visible .nm").allInnerTexts()).sort().join();
await page.click("#pp");
await goTo(15.6);
await page.waitForTimeout(1200);
expect((await names()) === "Ana Lima,Caio Reis,Duda Ramos,Você", `at 15.6 s the tiles are ${await names()}`);
// All along the call the tiles are of whoever the core says is there, and the marks of whoever it says speaks.
const { faces: everybody } = await desk("recording", { id: (await desk("recordings")).at(-1).id });
const during = (stretches, ms, near) => stretches.map(([from, to]) => [from - near, to + near]).some(([from, to]) => from <= ms && ms < to);
for (let second = 1.5; second < 25; second += 1) {
  await goTo(second);
  const { there, marked } = await page.evaluate(() => {
    const shown = [...document.querySelectorAll(".cell:not([hidden])")].map((one) => [one.querySelector(".nm").textContent, one.classList.contains("speaks")]);
    return { there: shown.map(([name]) => name), marked: shown.filter(([, speaks]) => speaks).map(([name]) => name) };
  });
  for (const { name, is_user, here, speaks } of everybody) {
    const called = is_user ? "Você" : name, isThere = there.includes(called), isMarked = marked.includes(called);
    if (during(here, second * 1000, -700)) expect(isThere, `${called} is there at ${second} s: ${there}`);
    if (!during(here, second * 1000, 700)) expect(!isThere, `${called} is not there at ${second} s: ${there}`);
    if (during(speaks, second * 1000, -100)) expect(isMarked, `${called} speaks at ${second} s: ${marked}`);
    if (!during(speaks, second * 1000, 100)) expect(!isMarked, `${called} does not speak at ${second} s: ${marked}`);
  }
}
await goTo(15.6);
await page.waitForTimeout(1200);
const cell = (name) => page.locator(".cell:visible", { hasText: name });
expect(await cell("Duda Ramos").locator("img").evaluate((image) => image.naturalWidth === 256), "who has a picture in Meet is there with it");
expect(await cell("Você").locator(".av svg").isVisible(), "and I am a face while my camera is off");
expect((await page.locator(".cell.speaks:visible .nm").allInnerTexts()).join() === "Duda Ramos", "whoever speaks is marked, and nobody else");
await shot("recording-faces");
await cell("Duda Ramos").click();
await until("a face can be in front as a camera can", async () => (await page.locator(".cell.main .nm").innerText()) === "Duda Ramos");
await shot("recording-face-solo");
await cell("Duda Ramos").click();
await page.click("#pp");
await goTo(22);
await until("Caio and I are back at 22 s", async () => (await names()) === "Ana Lima,Caio Reis,Você");
await until("the call ends where it ended, and not where the files do", async () => (await page.evaluate(async () => { const { player } = await import("./app.js"); return player.paused && Math.abs(player.currentTime - player.duration) < 0.2; })));
expect((await text("#t-now")) === (await text("#t-all")), `and says so: ${await text(".ctl .t")}`);

await page.click("#rec-title");
await page.keyboard.press("ControlOrMeta+a");
await page.keyboard.type("Orçamento de março");
await page.keyboard.press("Enter");
await until("the new title is kept", async () => (await desk("recordings")).some((r) => r.title === "Orçamento de março"));
// Its text comes once more with the new title, and until then there is nothing to copy.
await page.waitForTimeout(1000);
await page.click("#copy");
await until("the button says that the transcript is copied", async () => (await text("#copy-t")) === "Copiada");
expect((await page.evaluate(() => navigator.clipboard.readText())).includes("Certo, eu vejo com a Bia."), "the transcript is copied");
await page.fill("#find", "segund");
expect((await page.locator("#lines .ln").count()) === 0 && (await page.isVisible("#no-match")), "a search with no match says so");
await page.fill("#find", "second");
expect((await page.locator("#lines .ln").count()) === 1, "a search in the recording keeps the line that matches");

await page.click("#download");
await until("the line under the title says how far its video is", async () => /^Gerando o vídeo, \d+%\. Ele vai para Downloads/.test(await text("#film")), TO_MAKE_IT);
await shot("recording-making");
await until("and then the button leads to it", async () => (await text("#download")) === "Mostrar no Finder" && !(await page.isVisible("#film")), TO_MAKE_IT);
expect((await downloads()).some((name) => name.startsWith("orcamento-de-marco")), `named by the title it has now: ${await downloads()}`);

// A recording is sent by hand, and its meeting from now on by itself.
const shown = (await desk("recordings")).at(-1);
await page.click("#send");
expect((await text("#post")).includes("Nenhum canal"), "with no channel the card says so");
await shot("send-no-channel");
await page.click("#post-none button");
await until("and goes to where channels are added", () => page.isVisible("#channels-card"));
await page.click("#add-discord");
await page.fill("#webhook", "https://discord.com/api/webhooks/123/wrong");
await page.click("#discord-form [type=submit]");
await until("a webhook that is not there is not added", async () => (await text("#discord-error")).includes("não existe mais"));
await shot("add-discord");
await page.fill("#webhook", WEBHOOK);
await page.fill("#webhook-name", "daily");
await page.click("#discord-form [type=submit]");
await until("the channel is added under the name the user gave", async () => (await page.locator("#channels .ch input").inputValue()) === "daily");
expect(!(await page.isVisible("#discord-form")), "the form goes away");
await page.click("#channels .ch >> text=Testar");
await until("the test says it arrived", async () => (await text("#channels .says")).includes("chegou"));
expect(service.posted.length === 1 && service.posted[0].text.includes("Kikimimi"), "and it did arrive");

await page.click("#add-slack");
await page.fill("#token", "xoxb-another");
await page.click("#slack-form [type=submit]");
await until("a token Slack refuses is explained", async () => (await text("#slack-error")).includes("xoxb-"));
await page.fill("#token", TOKEN);
await page.click("#slack-form [type=submit]");
await until("a token shows the channels", async () => (await page.locator("#pick-list .pk").count()) === 2);
await page.fill("#pick-q", "#ger");
expect((await text("#pick-list")).trim() === "#geral", "and they are found by name");
await shot("add-slack");
await page.click("#pick-list .pk");
await until("a click adds one", async () => (await page.locator("#channels .ch").count()) === 2);
await page.click("#add-slack");
await until("a second channel of the workspace needs no token", () => page.isVisible("#pick"));
expect(await page.locator("#pick-list .pk", { hasText: "#geral" }).isDisabled(), "and the one that is here is not offered");
await page.fill("#pick-q", "");
await shot("channels");
// What a double click and a key that is held do is the browser's own, and only here is it seen.
const [remove, isAsked] = [page.locator("#channels .ch").first().locator("button").last(), async () => (await remove.innerText()) === "Remover mesmo?"];
await remove.dblclick();
expect((await isAsked()) && (await desk("sending")).channels.length === 2, "a double click removes nothing");
await until("and the question goes away", async () => !(await isAsked()));
await remove.focus();
for (let i = 0; i < 3; i += 1) await page.keyboard.down("Enter");
await page.keyboard.up("Enter");
expect((await isAsked()) && (await desk("sending")).channels.length === 2, "nor does a key that is held");

await tab("library");
await until("the recording is where it was, and can be sent now", () => page.isVisible("#post-now .btn"));
await page.selectOption("#post-now select", { label: "daily · Discord" });
await page.click("#post-now [role=switch]");
await shot("send");
await page.click("#post-now .btn");
await until("the screen says how it goes", async () => /Gerando o vídeo|Enviando/.test(await text("#post-list")));
await shot("sending");
await until("the control says it too", async () => /Para daily: (gerando|enviando)|Enviada para daily/.test(`${await text("#lamp-s")} ${await text("#lamp-b")}`));
await until("it arrives", async () => (await text("#post-list")).includes("Enviada hoje"));
const [video, words] = service.posted.at(-1).files;
expect(video.name.endsWith(".mp4") && video.bytes.length > 100_000 && words.bytes.toString().includes("Certo, eu vejo com a Bia."), "with its video and its transcript");
await until("and the control says so", async () => (await text("#lamp-b")).includes("Enviada para daily"));
await shot("sent");
await page.selectOption("#post-then select", { label: "#geral · Time" });
await until("the meeting goes to Slack from now on", async () => (await desk("sending")).meetings.some((m) => m.code === shown.code && m.channel === "slack-T1-C2" && !m.transcript));
await page.click("#post-then [role=switch]");
await until("and its transcript too", async () => (await desk("sending")).meetings.some((m) => m.transcript));
await tab("agenda");
await until("Agenda lists it", async () => (await page.locator("#series .sr select").first().inputValue()) === "slack-T1-C2");
await shot("agenda-series");
await page.locator("#series .sr select").first().selectOption({ label: "Não enviar" });
await until("where it can be stopped", async () => (await desk("sending")).meetings.every((m) => m.channel === null));
await tab("library");

await page.dblclick("#erase");
await page.waitForTimeout(200);
expect((await desk("recordings")).length === kept.length, "a double click does not delete");
await shot("recording-erase");
await page.click("#erase");
await until("the second click deletes", async () => (await desk("recordings")).length === kept.length - 1);
await until("and goes back to the list", () => page.isVisible("#lib-list"));

if (kept.length > 1) {
  await page.fill("#q-list", "");
  await until("the list is whole again", async () => (await page.locator("#days .rc").count()) === kept.length - 1);
  await page.locator("#days .rc").first().click();
  await page.waitForTimeout(1500);
  expect((await inSight()) === 4, "a recording opens with everybody in sight");
  expect((await text("#notes")).includes("retomada"), "what went wrong in a recording is said");
  await shot("recording-other");
}

// Slack is one click away from what is left to allow before its huddles are recorded. The stand-in for it is told from here
// what the user allows and what goes on in it, and its huddle is recorded, put together and written down as any other.
await tab("home");
expect(!(await page.isVisible("#side .slack")), "nothing is said of Slack on a computer without its app");
const allow = (given) => tell({ slack: { slack: true, sound: "unknown", microphone: "given", names: "refused", picture: "unknown", ...given } });
allow({});
await page.evaluate(() => window.dispatchEvent(new Event("focus")));
await until("Slack stands with the accounts where its app is", async () => (await page.isVisible("#side .slack")) && (await text("#side .slack")).includes("Huddles ainda não estão configurados"));
await page.click("#side .slack");
const topOf = async (selector) => (await page.locator(selector).boundingBox())?.y;
await until("and leads to what is left to do", async () => (await page.isVisible("#huddles-steps")) && (await topOf("#huddles-card")) >= 0 && (await topOf("#huddles-card")) < 60);
await shot("huddles");
await page.click("#huddles-steps li[data-need=sound] button");
const rest = { sound: "given", names: "given" }, ofPicture = "#huddles-steps li[data-need=picture] button";
allow(rest);
await until("which the card sees done by itself, and a huddle is recorded without its pictures", async () => (await text("#side .slack")).includes("Huddles são gravados sem imagem") && (await page.isVisible("#huddles-ready")));
await tab("home");
await until("which can be had, as Home says", () => page.isVisible("#pictures"));
await shot("home-pictures");
await page.click("#pictures-set-up");
await until("where it leads to how", async () => (await page.isVisible(ofPicture)) && (await topOf("#huddles-card")) >= 0 && (await topOf("#huddles-card")) < 60);
await shot("huddles-pictures");
await page.click(ofPicture);
allow({ ...rest, picture: "after_reopening" });
await until("the card says what is left when macOS waits for the app to be opened again", async () => (await page.isVisible("#reopen")) && !(await page.isVisible(ofPicture)));
expect(hasAsked("allow-huddles", { need: "picture" }), "after macOS was asked for them");
await shot("huddles-reopen");
allow({ ...rest, picture: "given" });
await until("and then nothing is left to do", async () => (await text("#side .slack small")) === "Huddles são gravados" && !(await page.isVisible("#huddles-steps")));
await shot("huddles-ready");
await tab("home");
expect(!(await page.isVisible("#pictures")), "and Home says no more of it");
await tab("settings");
await page.click("#huddles-on");
await until("nobody has to have them recorded", async () => (await desk("settings")).huddles === false && (await text("#accounts .slack")).includes("Huddles não são gravados") && !(await page.isVisible("#side .slack")));
await page.click("#huddles-on");
await until("and can have them again", async () => (await desk("settings")).huddles === true);

/** A second of a tone, as it comes out of Slack or of the microphone. */
const tone = (hertz) => Buffer.from(Int16Array.from({ length: 48_000 }, (_, i) => 6000 * Math.sin((2 * Math.PI * hertz * i) / 48_000)).buffer).toString("base64");
const sides = { others: tone(440), user: tone(880) };
const word = (text, start, end) => ({ text, start, end });
tell({ speech: { others: [word("Vamos", 300, 700), word("publicar", 750, 1300), word("hoje?", 1350, 1800)], user: [word("Vamos", 2300, 2700), word("sim.", 2750, 3200)] } });
await tab("home");
const began = Date.now();
for (let second = 0; second < 4; second += 1) {
  const at = began + second * 1000, others = second < 2;
  const tiles = [{ name: "Davi Melo", is_user: true, speaks: !others }, { name: "Ana Lima", is_user: false, speaks: others }];
  tell({ look: { microphone: true, playing: true, window: { title: "Huddle: #deploy - Acme - Slack", tiles } } });
  for (const [side, data] of Object.entries(sides)) tell({ heard: { side, at, rate: 48_000, data } });
  if (second === 1) await until("a huddle is recorded from when it begins, and it is said with whom", async () => (await text("#lamp-s")) === "Huddle do Slack · #deploy" && (await text("#lamp-b")).startsWith("Gravando 00:0"));
  await page.waitForTimeout(Math.max(0, began + (second + 1) * 1000 - Date.now()));
}
await shot("huddle-on");
await page.click("#go");
await until("it is there when it ends", async () => (await text("#recent .rc >> nth=0")).includes("#deploy"));
await page.locator("#recent .rc").first().click();
await until("its words wait for the huddle, which goes on in Slack", async () => (await text("#lib-rec")).includes("A transcrição espera a chamada ou o huddle acabar"));
await shot("huddle-stopped");
// The core looks at the stand-in when it is told to, and a huddle is over when there was none for a while.
const over = setInterval(() => tell({ look: { microphone: false, playing: false, window: null } }), 1000);
await until("and come by themselves", async () => (await page.locator("#lines .ln").count()) === 2, TO_MAKE_IT);
clearInterval(over);
expect(/Ana Lima\s+Vamos publicar hoje\?\s+[\s\S]*Você\s+Vamos sim\./.test(await text("#lines")), `each with who said it: ${await text("#lines")}`);
const lasts = () => page.evaluate(async () => (await import("./app.js")).player.duration);
await until("and both sides as one sound", async () => Math.abs((await lasts()) - 4) < 0.5 && (await desk("recording", { id: (await desk("recordings"))[0].id })).files.length === 1);
expect((await names()) === "Ana Lima,Você", `and everybody who was in it: ${await names()}`);
// What Slack showed is no more what marks them. It was their words that came.
await until("whoever speaks is marked by the words", async () => (await page.locator(".cell.speaks").count()) === 0);
await page.waitForTimeout(500);
await shot("huddle");
// On a Mac it has a film of its window, which here was out of sight for its last two seconds.
const { id: ofHuddle } = (await desk("recordings"))[0], its = (name) => join(folder, ofHuddle, name);
const people = ["0x5b8def", "0x58a27c", "0xc07a4a"].map((colour, i) => `drawbox=${140 + i * 560}:360:520:360:${colour}:fill`);
const drawn = `color=0x2f1b36:s=1920x1080:r=15:d=4,${people}`;
await run("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", drawn, "-pix_fmt", "yuv420p", its("window.mp4")]);
const heard = JSON.parse(await readFile(its("recording.json"), "utf8")), window_gone = [{ from: 2000, to: 4000 }];
const itsFilm = { name: "window", media: "window", mime: "video/mp4", offset: 0, width: 1920, height: 1080, bytes: 1, end: 4000 };
await writeFile(its("recording.json"), JSON.stringify({ ...heard, tracks: [...heard.tracks, itsFilm], window_gone }));
await tab("home");
await page.locator("#recent .rc").first().click();
await goTo(1);
await until("a huddle has the film of its window", async () => (await inSight()) === 1 && (await page.isVisible("#mosaic video.on")) && (await names()) === "");
await page.waitForTimeout(500);
await shot("huddle-film");
await goTo(3);
await until("and everybody's face where the window was out of sight", async () => (await names()) === "Ana Lima,Você" && !(await page.isVisible("#mosaic video.on")));
await shot("huddle-film-gone");
await desk("delete", { id: ofHuddle });
await tab("home");
await until("and it can be deleted as any other", async () => !(await text("#recent")).includes("#deploy"));

await tab("settings");
await until("the settings show the account's name", async () => (await page.inputValue("#own-name")) === "Davi Melo");
expect((await page.locator("#accounts .acc b").allInnerTexts()).join() === "Davi Melo,Slack,Time", "every account is listed, and Slack, and its workspaces");
await page.click("#auto");
await until("the switch is saved", async () => (await desk("settings")).record_automatically === false);
expect((await page.inputValue("#language")) === "pt-BR", "the captions are in the language of where the computer is, unless another is chosen");
await page.selectOption("#language", "en-US");
await until("the language is saved", async () => (await desk("settings")).caption_language === "en-US");
const means = async (choice, start) => (await page.inputValue("#scribe")) === choice && (await text("#scribe-t")).startsWith(start);
await until("macOS's own is the one that writes, and what it needs is said where it cannot", () => means("apple", "Ela precisa do macOS 26. No lugar dela, o Kikimimi transcreve os huddles"));
tell({ apple: true });
await tab("home");
await tab("settings");
await until("and that it is ready where it can", () => means("apple", "Pronta. Nas chamadas, as legendas do Meet continuam ligadas"));
for (const [choice, start] of [["captions", "O Meet escreve as legendas durante a chamada."], ["parakeet", "Pronta. É o Parakeet, da NVIDIA."], ["apple", "Pronta."]]) {
  await page.selectOption("#scribe", choice);
  await until(`somebody else can be chosen (${choice})`, async () => (await desk("settings")).transcription === choice && (await means(choice, start)));
}
// A call has what Meet wrote during it, and is written down by whoever listens to it. Here that hears the same.
const [{ id: ofCall }] = await desk("recordings"), { transcript: captions } = await desk("recording", { id: ofCall });
const heardOf = (isUser) => captions.lines.filter((line) => line.is_self === isUser).flatMap(({ text, start, end }) => {
  const said = text.split(" "), lasts = (end - start) / said.length;
  return said.map((one, i) => word(one, Math.round(start + i * lasts), Math.round(start + (i + 1) * lasts)));
});
tell({ speech: { others: heardOf(false), user: heardOf(true) } });
// Who wrote it, for a core that does not say.
let by = "captions";
windowAnswers.recording = async (data) => ({ by, ...(await desk("recording", data)) });
await tab("library");
if (await page.isVisible("#lib-rec")) await tab("library");
await openFirst();
await until("under a transcript is who wrote it", async () => (await text("#words-t")) === "Legendas do Meet" && (await text("#write-down")) === "Transcrever de novo");
await goTo(10);
by = "apple";
await page.click("#write-down");
await until("and somebody else can", async () => (await text("#words-t")) === "Transcrição da Apple" && (await text("#lamp-b")) === "A transcrição está pronta" && (await desk("recordings"))[0].words.is === "none");
expect((await page.locator("#lines .ln").count()) > 0 && Math.abs((await at()) - 10) < 0.5, "with the lines in their place, and the recording where it was");
await shot("recording-written");
// A core that says who wrote it can also give back what Meet did, for whoever chooses that.
if ((await desk("recording", { id: ofCall })).by) {
  await tab("settings");
  await page.selectOption("#scribe", "captions");
  await until("whoever has Meet's captions chosen", () => means("captions", "O Meet escreve"));
  await tab("library");
  await page.click("#write-down");
  await until("has them back in a call", async () => (await text("#words-t")) === "Legendas do Meet" && !(await page.isVisible("#write-down")));
  expect((await page.locator("#lines .ln p").allInnerTexts()).join() === captions.lines.map((line) => line.text).join(), "as Meet wrote them");
  await shot("recording-back");
  await tab("settings");
  await page.selectOption("#scribe", "apple");
  await until("and can choose otherwise", () => means("apple", "Pronta."));
}
await tab("settings");
await page.click("#drives button");
await until("the folder found is chosen by a click", async () => (await desk("settings")).backup_folder.includes("GoogleDrive"));
expect((await page.inputValue("#look")) === "system", "the app is light or dark as the computer is");
expect((await text("#updates-card")).includes("Este é o Kikimimi") && (await text("#updates-says")) === "Esta é a versão mais nova.", "there is no newer version than this");
await page.click("#updates-look");
await until("the app is asked to look for one", async () => hasAsked("look-for-updates", null) && (await text("#updates-says")) === "Esta é a versão mais nova.");
await page.click("#updates-on");
await until("nobody has to have the app update by itself", async () => (await desk("settings")).update_by_itself === false);
await page.selectOption("#look", "dark");
await until("unless one of them is chosen", async () => (await desk("settings")).look === "dark");
await shot("settings");

// The window makes the page dark, which here is the browser's to do.
const ground = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const byDay = await ground();
await page.emulateMedia({ colorScheme: "dark" });
expect((await ground()) !== byDay, "the page follows the window into the dark");
await tab("library");
if (await page.isVisible("#lib-rec")) await tab("library");
await openFirst();
await goTo(15.6);
await page.waitForTimeout(1200);
await shot("dark-recording");
await tab("library");
for (const name of TABS) {
  await tab(name);
  await page.waitForTimeout(300);
  await shot(`dark-${name}`);
}
await page.emulateMedia({ colorScheme: "light" });

// A newer version, in each of the moments that are over too soon to be seen otherwise.
const NEWER = { mine: "0.2.0", can: true, newest: "0.3.0", how: { is: "found" }, window: false, asked: false, by_itself: false, only_tells: false, came: null };
const failedFor = (kind) => ({ is: "failed", at: "placing", why: { kind } });
const updatesAre = async (more) => {
  windowAnswers.updates = () => ({ ...NEWER, ...more });
  await page.evaluate(() => window.__shell.on({ kind: "updates" }));
};
const inWindowOf = async (width, height) => {
  await page.setViewportSize({ width, height });
  await page.evaluate((wide) => window.__shell.on({ kind: "shape", wide, pad: 0, seq: 3 }), width >= 960);
};
const newerVersion = async ({ here, coming, asks, updated }) => {
  const lang = await page.getAttribute("html", "lang"), take = (name) => shot(`update-${name}-${lang}`);
  await updatesAre({ window: true, by_itself: true, how: { is: "coming", share: 42 } });
  await until("a window says that there is a newer version", async () => (await page.isVisible("#update")) && (await text("#update-t")) === here && (await text("#update-says")).endsWith(coming));
  // Whoever was writing when it came must not open a page in the browser with the next key.
  await until("the button that says no has the keyboard", () => page.evaluate(() => document.activeElement?.id === "update-no"));
  await take("coming");
  await updatesAre({ window: true, how: failedFor("not_allowed") });
  await until("and why it does not come", () => page.isVisible("#update-allow"));
  await take("refused");
  await updatesAre({ window: true });
  await until("or asks for it", async () => (await text("#update-do")) === asks);
  await take("asks");
  await page.emulateMedia({ colorScheme: "dark" });
  await take("asks-dark");
  await page.emulateMedia({ colorScheme: "light" });
  await inWindowOf(380, 560);
  await take("asks-380");
  const window = await page.locator("#update").boundingBox(), row = await page.locator("#update .line").boundingBox();
  expect(window.x >= 0 && window.x + window.width <= 380 && row.x + row.width <= window.x + window.width, "it has room in a narrow window");
  windowAnswers.updates = () => NEWER;
  await page.click("#update-no");
  await until("whoever says no has their screens again", async () => hasAsked("not-now", null) && !(await page.isVisible("#update")));
  for (const width of [380, 760, 959]) {
    await inWindowOf(width, 780);
    const boxes = await Promise.all(["[role=tab][data-tab=settings]", "#news-do", "#go"].map((what) => page.locator(what).boundingBox()));
    expect(boxes.every((box, i) => box && box.x >= (i ? boxes[i - 1].x + boxes[i - 1].width : 0) && box.x + box.width <= width), `at ${width} points the bar has room for the update too: ${JSON.stringify(boxes)}`);
    await take(`line-${width}`);
  }
  await inWindowOf(1360, 860);
  await until("and a line beside them", async () => (await text("#news")).includes(here) && (await page.isVisible("#news-do")));
  await take("line");
  await updatesAre({ asked: true, how: { is: "waiting", for: "call" } });
  await take("line-waits");
  await updatesAre({ by_itself: true, how: { is: "ready" } });
  await tab("settings");
  await page.locator("#updates-card").scrollIntoViewIfNeeded();
  await take("card");
  await updatesAre({ how: failedFor("not_allowed") });
  await until("the settings say what is in the way", () => page.isVisible("#updates-allow"));
  await page.locator("#updates-card").scrollIntoViewIfNeeded();
  await take("card-refused");
  await updatesAre({ only_tells: true });
  await until("and that somebody else has to do it", async () => (await page.isVisible("#updates-bad")) && !(await page.isVisible("#updates-on")));
  await page.locator("#updates-card").scrollIntoViewIfNeeded();
  await take("card-tells");
  await tab("home");
  await updatesAre({ mine: "0.3.0", newest: null, how: { is: "newest" }, came: { is: "updated", version: "0.3.0" } });
  await until("and after it one line says so", async () => (await text("#lamp-b")) === updated);
  await take("done");
  delete windowAnswers.updates;
  await page.evaluate(() => window.__shell.on({ kind: "updates" }));
};
await newerVersion({ here: "O Kikimimi 0.3.0 chegou", coming: "Baixando, 42%.", asks: "Atualizar", updated: "O Kikimimi foi atualizado para 0.3.0." });

const since = Date.now() - 65_000;
// Names with no place to break them.
const LONG = "equipe".repeat(12);
await desk("rename", { id: (await desk("recordings"))[0].id, title: `Planejamento${LONG}` });
const [first] = (await desk("sending")).channels;
const goes_to = { channel: { ...first, name: `daily${LONG}` }, transcript: false };
windowAnswers.state = () => ({ now: { kind: "recording", id: "x", since }, in_call: true, goes_to });
await page.evaluate((t) => window.__shell.on({ kind: "recording", id: "x", since: t, title: "" }), since);
await until("the control says it records", async () => (await text("#lamp-b")).startsWith("Gravando 01:"));
await until("and where it goes", async () => (await text("#lamp-s")).includes("Vai para daily"));
// Three accounts, of which two need the user, and a day that they were read for.
const one = { id: 1, service: "google", name: "Davi Melo", address: "davi@example.com", is: "connected", read_at: now };
const three = [one, { ...one, id: 2, address: `davi@${LONG}.example`, is: "signed_out" }, { ...one, id: 3, address: "davi@example.org", is: "silent" }];
const ways = three.map(({ id }) => ({ account: id, card: `d_${id}` }));
const theirs = (title, from, to, ...ways) => ({ title, start: now + from * HOUR, end: now + to * HOUR, code: null, people: [], ways });
/** Whoever has everything still to allow for huddles, and nothing that writes down what is said. */
const noModel = { is: "failed", why: { kind: "offline" }, megabytes: 672 };
const noHuddles = { can: true, slack: true, sound: "refused", microphone: "unknown", names: "refused", picture: "refused", words: noModel };
const noWords = { calls: null, huddles: "parakeet", apple: { is: "cannot", why: "system" }, parakeet: noModel };
const oneDay = { state: "read", from: "meet", at: now, meetings: [theirs("Weekly", -2, -1, ways[0]), theirs(`Planejamento${LONG}`, 0.2, 1, ...ways), theirs("Almoço", 2, 3, ways[1])] };
const fitsEverywhere = async () => {
  Object.assign(windowAnswers, { accounts: () => ({ accounts: three, signing_in: null, waits_for: 2, call: null }), agenda: () => oneDay, huddles: () => noHuddles, transcription: () => noWords });
  await page.evaluate(() => { for (const kind of ["accounts", "transcription"]) window.__shell.on({ kind }); });
  await until("three accounts have one day", async () => (await page.locator("#home .day .foot").count()) === 2);
  await fits(1180, true);
  await fits(960, true);
  for (const width of [959, 760, 380]) {
    await fits(width, false);
    // From left to right: the tabs, the way to keep this call here, the way to stop.
    const boxes = await Promise.all(["[role=tab][data-tab=settings]", "#lamp-k", "#go"].map((what) => page.locator(what).boundingBox()));
    const inOrder = boxes.every((box, i) => box && box.x >= (i ? boxes[i - 1].x + boxes[i - 1].width : 0) && box.x + box.width <= width);
    expect(inOrder, `at ${width} points the bar has room for all of it: ${JSON.stringify(boxes)}`);
  }
  for (const what of ["accounts", "huddles", "transcription"]) delete windowAnswers[what];
  windowAnswers.agenda = () => agenda ?? desk("agenda");
  await page.evaluate(() => window.__shell.on({ kind: "accounts" }));
};
/** A part of the screen, by day and by night. */
const looks = async (name, part) => {
  for (const colorScheme of ["light", "dark"]) {
    await page.emulateMedia({ colorScheme });
    if (shots) await page.locator(part).screenshot({ path: join(shots, `${name}-${colorScheme}-${await language()}.png`) });
  }
  await page.emulateMedia({ colorScheme: "light" });
};
/** Whoever has all of a huddle but its pictures: how each answer of macOS looks in the settings, and Home's line. */
const picturesEverywhere = async () => {
  const has = { can: true, slack: true, sound: "given", microphone: "given", names: "given", picture: "unknown", words: { is: "ready", megabytes: 0 } };
  const answers = { unknown: {}, refused: { picture: "refused" }, after_reopening: { picture: "after_reopening" }, given: { names: "refused", picture: "given" } };
  const say = async (now) => {
    windowAnswers.huddles = () => ({ ...has, ...now });
    await page.evaluate(() => window.__shell.on({ kind: "transcription" }));
    await page.waitForTimeout(150);
  };
  const placeOf = async (what) => { const { x, y } = await page.locator(what).boundingBox(); return `${Math.round(x)} ${Math.round(y)}`; };
  for (const [width, wide] of [[1180, true], [960, true], [959, false], [760, false], [380, false]]) {
    // As high as the card is, so that all of it is in the picture.
    await shape(width, wide, 1300);
    await tab("settings");
    await page.evaluate(() => document.querySelector("#huddles-card").scrollIntoView({ block: "start" }));
    const places = [];
    for (const [answer, now] of Object.entries(answers)) {
      await say(now);
      await isInside(`the step for the pictures (${answer})`, width);
      if (answer !== "given") places.push(await placeOf(answer === "after_reopening" ? "#reopen" : ofPicture));
      await looks(`huddles-${answer}-${width}`, "#huddles-card");
    }
    expect(new Set(places).size === 1, `at ${width} points what stands under the step stays where it is: ${places}`);
    await shape(width, wide);
    // Whoever has them given is told nothing of them again, and that may still be on its way.
    await say({});
    await page.evaluate(() => localStorage.removeItem("told of the pictures of huddles"));
    await say({});
    await tab("home");
    await until(`at ${width} points Home says that there are pictures`, () => page.isVisible("#pictures"));
    await isInside("the line on Home", width);
    await looks(`home-pictures-${width}`, "body");
  }
  await page.click("#pictures-no");
  expect(!(await page.isVisible("#pictures")), "whoever closes that line sees it no more");
  await page.reload();
  await until("the app opens again", () => page.isVisible("#side .slack"));
  expect((await text("#side .slack small")).length > 0 && !(await page.isVisible("#pictures")), "and not when the app is opened again either");
  delete windowAnswers.huddles;
};
const READY = { is: "ready" };
/** The window as it opens the first time, the narrowest that has its parts side by side, and the smallest there is. */
const SIZES = [[1180, true], [960, true], [380, false]];
/** Who writes down what is said: each choice in the settings, however it stands, for whoever has huddles recorded. */
const choicesEverywhere = async () => {
  const coming = { is: "coming", share: 42, megabytes: 390 }, unsaid = { megabytes: null };
  const apples = (apple) => ["apple", { calls: "apple", huddles: "apple", apple, parakeet: READY }];
  const none = (why, parakeet) => ["apple", { calls: null, huddles: "parakeet", apple: { is: "cannot", why }, parakeet }];
  const refused = (parakeet) => ["apple", { calls: null, huddles: "parakeet", apple: { is: "failed", why: { kind: "other", said: "speech: it ended, exit status: 1: no such asset" }, ...unsaid }, parakeet }];
  const own = (parakeet) => ["parakeet", { calls: "parakeet", huddles: "parakeet", apple: READY, parakeet }];
  const meets = (parakeet) => ["captions", { calls: null, huddles: "parakeet", apple: READY, parakeet }];
  const choices = {
    "apple-ready": apples(READY), "apple-missing": apples({ is: "missing", ...unsaid }), "apple-coming": apples({ ...coming, ...unsaid }), "apple-failed": apples({ ...noModel, ...unsaid }),
    "apple-refused": refused(READY), "apple-refused-coming": refused(coming),
    "apple-system": none("system", READY), "apple-computer": none("computer", coming), "apple-language": none("language", noModel),
    "own-ready": own(READY), "own-missing": own({ is: "missing", megabytes: 672 }), "own-coming": own(coming), "own-failed": own(noModel),
    "captions-ready": meets(READY), "captions-coming": meets(coming), "captions-failed": meets(noModel),
  };
  for (const [width, wide] of SIZES) {
    await shape(width, wide, 1300);
    for (const [name, [chosen, now]] of Object.entries(choices)) {
      Object.assign(windowAnswers, {
        settings: async () => ({ ...(await desk("settings")), transcription: chosen }),
        transcription: () => now,
        huddles: () => ({ can: true, slack: true, sound: "given", microphone: "given", names: "given", picture: "given", words: now[now.huddles] }),
      });
      // The settings are read when they are opened.
      await tab("home");
      await tab("settings");
      await page.waitForTimeout(150);
      expect((await page.inputValue("#scribe")) === chosen, `the settings show the choice (${name})`);
      await isInside(`the choice (${name})`, width);
      await looks(`transcription-${name}-${width}`, "#transcription-card");
    }
    await looks(`huddles-unwritten-${width}`, "#huddles-card");
  }
  for (const what of ["settings", "transcription", "huddles"]) delete windowAnswers[what];
};
/** A call that has its captions, while it is written down and when that goes wrong: in the list, and under its
 *  transcript. Before that, one that has none. */
const writingEverywhere = async () => {
  const [{ id }] = await desk("recordings"), tellWords = (words) => page.evaluate((e) => window.__shell.on(e), { kind: "words", id, words });
  const heightOf = async (what) => Math.round((await page.locator(what).first().boundingBox()).height);
  windowAnswers.transcription = () => ({ calls: "apple", huddles: "apple", apple: READY, parakeet: READY });
  await page.evaluate(() => window.__shell.on({ kind: "transcription" }));
  const whole = windowAnswers.recording, open = async () => {
    await tab("library");
    if (await page.isVisible("#lib-rec")) await tab("library");
    await openFirst();
  };
  for (const [width, wide] of SIZES) {
    await shape(width, wide);
    windowAnswers.recording = async (data) => ({ ...(await whole(data)), transcript: { lines: [] }, by: null });
    await open();
    await isInside("the page of a call without a transcript", width);
    await looks(`words-none-${width}`, ".trw");
    windowAnswers.recording = whole;
    await open();
    await tab("home");
    await page.waitForTimeout(300);
    const row = await heightOf("#recent .ri");
    await tellWords({ is: "writing", share: 42 });
    expect((await heightOf("#recent .ri")) === row && (await page.locator("#recent .ri").first().locator(".strip").isVisible()), `at ${width} points a call keeps its words in the list while it is written down`);
    await isInside("the list while a call is written down", width);
    await looks(`home-writing-${width}`, "body");
    await open();
    const heights = [];
    for (const [name, words] of Object.entries({ writing: { is: "writing", share: 42 }, fetching: { is: "fetching" }, rest: { is: "none" }, failed: { is: "failed", why: { kind: "disk_full" } } })) {
      await tellWords(words);
      await page.waitForTimeout(300);
      heights.push(await heightOf("#words"));
      await isInside(`the page of a call (${name})`, width);
      await looks(`words-${name}-${width}`, ".trw");
    }
    expect(new Set(heights).size === 1, `at ${width} points nothing moves under a transcript when that changes: ${heights}`);
    const box = page.locator(wide ? "#lines" : "#main"), isAt = () => box.evaluate((e) => e.scrollTop);
    await box.evaluate((e) => { e.scrollTop = 40; });
    const was = await isAt();
    await tellWords({ is: "writing", share: 99 });
    await tellWords({ is: "none" });
    await page.waitForTimeout(500);
    expect((await isAt()) === was, `at ${width} points whoever reads stays where they were when the words come: ${was}, ${await isAt()}`);
  }
  delete windowAnswers.transcription;
};
const everywhere = async () => {
  await fitsEverywhere();
  await picturesEverywhere();
  await choicesEverywhere();
  await writingEverywhere();
};
await everywhere();

await page.setViewportSize({ width: 1360, height: 860 });
await tab("settings");
await page.selectOption("#tongue", "en");
await until("the app opens again in English", async () => (await page.getAttribute("html", "lang")) === "en");
expect((await desk("settings")).language === "en", "which it will be the next time too");
await until("where it was", () => page.isVisible("#settings"));
expect((await page.locator("[role=tab] span").allInnerTexts()).join() === "Home,Call,Recordings,Meetings,Settings", "with its tabs in English");
await until("and what it records is said in English", async () => /^Recording \d\d:\d\d/.test(await text("#lamp-b")) && /^Goes to daily.* when it ends\.$/.test(await text("#lamp-s")));
await everywhere();

await page.setViewportSize({ width: 1360, height: 860 });
await tab("settings");
const gone = page.locator("#accounts .acc", { hasText: "Davi Melo" }).locator("button").last();
await gone.click();
expect((await desk("accounts")).accounts.length === 1, "one click does not remove an account");
await gone.click();
await until("the second click does", async () => (await desk("accounts")).accounts.length === 0);
agenda = undefined;
await tab("home");
await until("and the day asks for one", async () => (await text("#home .day")).includes("Connect your Google account"));
await shot("no-account");

delete windowAnswers.state;
await page.goto(`${origin}/?lang=en`);
await until("the screens are there again", () => page.isVisible("#home"));
await newerVersion({ here: "Kikimimi 0.3.0 is here", coming: "Downloading it, 42%.", asks: "Update", updated: "Kikimimi was updated to 0.3.0." });
// And one that is really out, as far as the core knows.
tell({ release: { version: "99.0.0", file: "Kikimimi-99.0.0.zip", bytes: 9, sha256: "0".repeat(64) } });
await tab("settings");
await page.click("#updates-look");
await until("a newer version is found", async () => (await text("#news")).includes("Kikimimi 99.0.0 is here"));
expect(!wouldEnd(), "and nothing happens before somebody asks");
await page.click("#news-do");
await until("and takes the place of this one when somebody does", wouldEnd);

await close();
service.close();
await rm(folder, { recursive: true });
console.log(failures.length === 0 ? "the screens are right" : `${failures.length} things are wrong`);
process.exit(failures.length === 0 ? 0 : 1);
