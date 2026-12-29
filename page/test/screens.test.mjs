// The app's own screens in jsdom: what the engine of the Mac allows only inside a click, and what comes by itself.
// Accounts, channels, languages and colours have files of their own beside this one. The way through all of them is checked
// in a browser, over the real core, by sim/screens.mjs.
import assert from "node:assert/strict";
import { it, mock } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const ID = "20261223T143000Z-abc-defg-hij";
const track = (name, media, offset, end) => ({ name, media, mime: "video/mp4", offset, end, bytes: 10 });
const recording = {
  id: ID, title: "Weekly", duration: 26_000, problems: [],
  tracks: [track("sound", "sound", 0, 46_000), track("camera-00", "camera", 30, 25_000), track("camera-03", "own_camera", 18_000, 46_000)],
  tiles: [{ tile: "camera-00", name: "Ana Lima", at: 0 }],
};
const DAILY = { id: "discord-1", service: "discord", name: "daily", team: "", private: false, limit: 1e7 };
const missed = { channel: DAILY.id, name: "daily", transcript: false, asked_at: 0, state: { is: "failed", why: { kind: "gone" } }, progress: { parts: 0, posted: 0 }, tries: 1, doing: null };
const answers = {
  state: { now: null, in_call: false, goes_to: null },
  window: { wide: true, pad: 0, seq: 1, tab: "library" },
  settings: { own_name: "", record_automatically: true, huddles: true, backup_folder: "", caption_language: "pt-BR", look: "system", language: null },
  agenda: { state: "not_connected" },
  huddles: { can: true, slack: true, sound: "unknown", microphone: "unknown", names: "unknown", picture: "unknown", words: { is: "missing", megabytes: 672 } },
  recordings: [{ id: ID, title: "Weekly", code: "abc-defg-hij", started_at: Date.now(), duration: 26_000, people: ["Ana Lima"], first_words: "Hello.", bytes: 30, cover: null, video: { is: "none" }, words: { is: "none" } }],
  recording: { recording, transcript: { lines: [{ speaker: "Ana Lima", is_self: false, start: 1000, end: 2000, text: "Hello." }] }, files: ["a", "b", "c"], faces: [], screens: [], deliveries: [] },
  sending: { can_make: true, channels: [DAILY], meetings: [] },
  text: "Ana Lima: Hello.",
  drives: [],
};
const { window, document, location, asked } = openScreens("pt-BR", answers);
const played = [];
const copied = [];
const media = window.HTMLMediaElement.prototype;
const running = new WeakSet();
Object.defineProperty(media, "paused", { get() { return !running.has(this); } });
media.play = function () { running.add(this); played.push({ file: this.src, muted: this.muted }); return Promise.resolve(); };
media.pause = function () { running.delete(this); };
media.load = () => {};
window.HTMLCanvasElement.prototype.getContext = () => null;
Object.defineProperty(window.navigator, "clipboard", { value: { writeText: async (text) => void copied.push(text) } });
const { player } = await import(new URL("app.js", UI));

const $ = (id) => document.getElementById(id);
const settled = () => new Promise((done) => setTimeout(done, 50));
const tell = (news) => window.__shell.on(news);
const film = (video) => {
  answers.recordings[0].video = video;
  tell({ kind: "video", id: ID, video });
};
const inList = () => {
  const row = document.querySelector("#days .ri");
  return { says: row.querySelector("p").textContent, bar: row.querySelector(".load"), strip: row.querySelector(".strip"), get: row.querySelector(".get") };
};
const toList = async () => {
  // What is being said there is over.
  if (!$("lamp-k").hidden) $("lamp-k").click();
  await settled();
  document.querySelector("[role=tab][data-tab=library]").click();
  if (!$("lib-rec").hidden) $("back").click();
  await settled();
};
const count = (question, id) => asked.filter(([what, data]) => what === question && (id === undefined || data.id === id)).length;
await settled();

it("copies and plays before the click ends", async () => {
  document.querySelector("#days .rc").click();
  await settled();

  $("copy").click();
  assert.deepEqual(copied, ["Ana Lima: Hello."]);

  $("pp").click();
  assert.deepEqual(played.map((p) => p.file.at(-1)).sort(), ["a", "b", "c"], "the camera that comes at 18 s is started too");
  assert.equal(played.find((p) => p.file.endsWith("a")).muted, false, "the sound is heard from the start");
  await settled();
  const later = [...document.querySelectorAll("video")].find((v) => v.src.endsWith("c"));
  assert.equal(later.paused, true, "what is not due waits");
  player.close();
});

it("leaves the keys of a list to the list", async () => {
  const pressed = (on) => {
    const key = new window.KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    on.dispatchEvent(key);
    return key.defaultPrevented;
  };
  assert.equal(pressed(document.querySelector("#post-now select")), false, "a space opens it");
  assert.equal(pressed(document.body), true, "and plays the recording anywhere else");
  player.pause();
});

it("leaves the keys to a window that is in front of the recording", () => {
  const picker = $("connect"), escape = () => document.body.dispatchEvent(new window.KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  document.querySelector("[data-connect]").click();
  assert.equal(picker.open, true);
  escape();
  assert.equal($("lib-rec").hidden, false, "only that window goes");
  picker.close();
  escape();
  assert.equal($("lib-rec").hidden, true);
  document.querySelector("#days .rc").click();
});

it("says where the call goes when it ends, and takes a no in a window of any width", async (t) => {
  mock.timers.enable({ apis: ["setInterval"] });
  t.after(() => mock.timers.reset());
  const since = Date.now();
  const goes_to = { channel: DAILY, transcript: false };
  answers.state = { now: { kind: "recording", id: ID, since }, in_call: true, goes_to: null };
  tell({ kind: "recording", id: ID, since, title: "" });
  await settled();
  const link = $("lamp-k");
  assert.equal(link.hidden, true, "it goes nowhere");

  // The user left, and came back: the app says nothing of it.
  answers.state.goes_to = goes_to;
  mock.timers.tick(5000);
  await settled();
  assert.deepEqual([$("lamp-s").textContent, link.textContent, link.title], ["Vai para daily quando terminar.", "Não enviar desta vez", "Vai para daily quando terminar."]);
  assert.equal(link.classList.contains("keep"), true, "the one link that a narrow window shows");
  tell({ kind: "shape", wide: false, pad: 0, seq: 2 });
  mock.timers.tick(500);
  assert.equal(link.textContent, "Não enviar");
  answers.state.goes_to = null;
  link.click();
  assert.deepEqual(asked.at(-1), ["hold", { id: ID, channel: DAILY.id }]);
  await settled();
  assert.equal(link.hidden, true);
  answers.state = { now: null, in_call: false, goes_to: null };
  tell({ kind: "saved", id: ID });
  await settled();
  assert.equal(link.classList.contains("keep"), false, "the way to the recording is another link");
  const before = asked.length;
  mock.timers.tick(20_000);
  assert.equal(asked.slice(before).some(([what]) => what === "state"), false, "nothing is asked of a call that is over");
});

it("keeps saying that a recording stopped by itself, until its recording was seen or there is another one", async (t) => {
  mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => mock.timers.reset());
  const shown = () => [$("lamp-b").textContent, $("lamp-s").textContent, $("lamp-k").hidden];
  const full = ["A gravação parou", "O disco está cheio. O que já foi gravado está salvo."];
  const stop = () => {
    tell({ kind: "recording", id: ID, since: Date.now(), title: "" });
    // As the app tells them when the disk is full in the middle of a call: all three at once.
    tell({ kind: "failed", id: ID, what: "the disk is full" });
    tell({ kind: "saving", id: ID });
    tell({ kind: "saved", id: ID });
  };
  stop();
  assert.deepEqual(shown(), [...full, false], "with the way to what there is of it");
  mock.timers.tick(12_000);
  assert.deepEqual(shown(), [...full, true], "nobody has to be looking in those seconds");
  film({ is: "making", share: 42 });
  assert.deepEqual([...shown(), $("lamp-bar").hidden], [...full, true, true], "and a bar has nothing to do with it");
  film({ is: "none" });

  stop();
  $("lamp-k").click();
  mock.timers.reset();
  await settled();
  assert.deepEqual(shown(), ["Não está gravando", "Entre em uma chamada: ela é gravada automaticamente.", true], "it was seen");
  stop();
  tell({ kind: "recording", id: ID, since: Date.now(), title: "" });
  tell({ kind: "saved", id: ID });
  assert.deepEqual(shown(), ["Gravação salva", "", false]);
  $("lamp-k").click();
  await settled();
  player.close();
});

it("changes only the words that are others, so that what is under the pointer can be clicked", async (t) => {
  await toList();
  mock.timers.enable({ apis: ["setInterval"] });
  t.after(() => mock.timers.reset());
  answers.state = { now: { kind: "recording", id: ID, since: Date.now() - 65_000 }, in_call: true, goes_to: { channel: DAILY, transcript: false } };
  tell({ kind: "recording", id: ID, since: Date.now() - 65_000, title: "" });
  await settled();
  const [says, link] = ["lamp-s", "lamp-k"].map((id) => $(id).firstChild);
  assert.equal(link.data, "Não enviar");
  mock.timers.tick(500);
  assert.deepEqual([$("lamp-s").firstChild === says, $("lamp-k").firstChild === link], [true, true], "it counts beside them twice a second");
  answers.state = { now: null, in_call: false, goes_to: null };
  tell({ kind: "saved", id: ID });
  await settled();

  film({ is: "making", share: 1 });
  const row = document.querySelector("#days .ri"), parts = () => [".l1 span", "p", ".dur"].map((part) => row.querySelector(part).firstChild);
  const before = parts();
  document.querySelector("#days .rc").click();
  await settled();
  const take = $("download").querySelector("span").firstChild;
  film({ is: "making", share: 2 });
  assert.deepEqual([parts().every((one, i) => one === before[i]), $("download").querySelector("span").firstChild === take], [true, true]);
  assert.equal(row.querySelector("p").textContent, "Gerando o vídeo, 2%");
  film({ is: "none" });
  answers.search = [{ id: ID, line: { text: "Hello again.", start: 1000 } }];
  await toList();
  $("q-list").value = "again";
  $("q-list").dispatchEvent(new window.Event("input"));
  await settled();
  const mark = document.querySelector("#days mark");
  assert.equal(mark.textContent, "again");
  film({ is: "making", share: 3 });
  assert.equal(document.querySelector("#days mark"), mark, "nor are the words that were found");
  film({ is: "none" });
  $("q-list").value = "";
  $("q-list").dispatchEvent(new window.Event("input"));
  await settled();
  player.close();
});

it("does not take a double click on the button that records for a start and a stop", async () => {
  const before = count("record");
  const click = (detail) => $("go").dispatchEvent(new window.MouseEvent("click", { bubbles: true, cancelable: true, detail }));
  click(1);
  tell({ kind: "recording", id: ID, since: Date.now(), title: "" });
  click(2);
  assert.deepEqual([count("record"), asked.findLast(([what]) => what === "record")[1]], [before + 1, { on: true }]);
  tell({ kind: "saved", id: ID });
  await settled();
});

it("reads the meetings again when a sending did not arrive, and leads to its recording", async () => {
  const event = (state) => ({ kind: "deliveries", id: ID, deliveries: [{ ...missed, state }] });
  tell(event({ is: "waiting", from: 0, why: null }));
  answers.sending.meetings = [{ code: "abc-defg-hij", title: "Weekly", rhythm: { every: "day" }, minute: 690, days: 4, last: Date.now(), channel: DAILY.id, transcript: false, last_sent: { id: ID, deliveries: [missed] } }];
  const before = count("sending");
  tell(event(missed.state));
  await settled();
  assert.deepEqual([$("lamp-b").textContent, count("sending")], ["Não foi enviada para daily", before + 1]);
  document.querySelector("[role=tab][data-tab=agenda]").click();
  await settled();
  document.querySelector("#series .bad button").click();
  await settled();
  assert.deepEqual([document.body.dataset.tab, $("lib-rec").hidden, $("rec-title").textContent], ["library", false, "Weekly"]);
  player.close();
});

// ---- the one video of a recording
it("shows how far a video is in the list, on the recording's page and beside the button that records", async () => {
  await toList();
  assert.deepEqual([inList().says, inList().bar.hidden, inList().strip.hidden], ["Hello.", true, false]);
  film({ is: "waiting" });
  assert.deepEqual([inList().says, inList().bar.hidden, inList().strip.hidden], ["O vídeo está na fila", false, true]);
  film({ is: "making", share: 41 });
  film({ is: "making", share: 42 });
  assert.deepEqual([inList().says, inList().bar.firstElementChild.style.width], ["Gerando o vídeo, 42%", "42%"]);
  assert.deepEqual([$("lamp-b").textContent, $("lamp-s").textContent, $("lamp-bar").hidden, $("lamp-bar").getAttribute("aria-valuenow")], ["Não está gravando", "Gerando o vídeo, 42%", false, "42"]);
  // Another call began, and the video stays where it is until that is over.
  film({ is: "after_the_call", share: 42 });
  assert.deepEqual([inList().says, inList().bar.firstElementChild.style.width, inList().get.disabled], ["O vídeo espera a chamada ou o huddle acabar", "42%", false]);
  film({ is: "making", share: 42 });

  document.querySelector("#days .rc").click();
  await settled();
  assert.deepEqual([$("film").hidden, $("film-t").textContent, $("film-bar").firstElementChild.style.width, $("film-again").hidden], [false, "Gerando o vídeo, 42%", "42%", true]);
  film({ is: "ready" });
  assert.deepEqual([$("film").hidden, $("lamp-bar").hidden, $("lamp-b").textContent, $("lamp-k").textContent], [true, true, "O vídeo está pronto", "Ver em Gravações"]);
  assert.deepEqual([inList().says, inList().bar.hidden, inList().strip.hidden], ["Hello.", true, false]);
  assert.equal(count("download"), 0, "nobody asked for it in Downloads");
});

it("takes a video that is not made yet to Downloads as soon as it is, and shows it there", async () => {
  await toList();
  film({ is: "none" });
  answers["make-video"] = { is: "waiting" };
  answers.download = { path: "/Users/someone/Downloads/Weekly.mp4" };
  assert.equal(inList().get.title, "Baixar o vídeo");
  inList().get.click();
  await settled();
  assert.deepEqual(asked.at(-1), ["make-video", { id: ID }]);
  assert.equal(window.localStorage.getItem("wanted in Downloads"), JSON.stringify([ID]), "kept for when the app is opened again");
  film({ is: "making", share: 3 });
  assert.deepEqual([inList().get.disabled, inList().get.title], [true, "Ele vai para Downloads quando ficar pronto."]);
  film({ is: "after_the_call", share: 3 });
  assert.equal(inList().get.disabled, true, "after another call, too");
  film({ is: "making", share: 3 });
  document.querySelector("#days .rc").click();
  await settled();
  assert.equal($("film-t").textContent, "Gerando o vídeo, 3%. Ele vai para Downloads quando ficar pronto.");
  assert.equal(count("download"), 0);
  film({ is: "ready" });
  film({ is: "ready" });
  await settled();
  assert.deepEqual([count("download"), $("lamp-b").textContent, $("lamp-s").textContent, $("lamp-k").textContent], [1, "Salvo em Downloads", "Weekly.mp4", "Mostrar no Finder"]);
  assert.deepEqual([$("download").textContent, $("download").title], ["Mostrar no Finder", "Salvo em Downloads: Weekly.mp4"]);
  assert.equal(window.localStorage.getItem("wanted in Downloads"), "[]");

  $("download").click();
  await settled();
  assert.deepEqual(asked.at(-1), ["show-download", { path: "/Users/someone/Downloads/Weekly.mp4" }]);
  assert.equal(count("download"), 1, "there is one copy of it");
  answers["show-download"] = () => Promise.reject("it is not in the downloads");
  $("download").click();
  await settled();
  assert.equal(count("download"), 2, "unless it was thrown away");
});

it("still takes a video to Downloads that was asked for before the app was opened again", async () => {
  await toList();
  const { recordings } = answers;
  // Another recording stands for the same one on a new page, which knows nothing of the click but what was kept.
  const opened = async (id, is) => {
    window.localStorage.setItem("wanted in Downloads", JSON.stringify([id]));
    answers.recordings = [...recordings, { ...recordings[0], id, video: { is } }];
    const before = count("download");
    tell({ kind: "saved", id });
    await settled();
    return count("download") - before;
  };
  const [late, early] = ["20261224T143000Z-abc-defg-hij", "20261225T143000Z-abc-defg-hij"];
  assert.equal(await opened(late, "waiting"), 0);
  tell({ kind: "video", id: late, video: { is: "ready" } });
  await settled();
  assert.deepEqual(asked.at(-1), ["download", { id: late }]);
  assert.equal(await opened(early, "ready"), 1, "one that was made while no page was there");
  tell({ kind: "saved", id: early });
  await settled();
  assert.deepEqual([count("download", early), window.localStorage.getItem("wanted in Downloads")], [1, "[]"], "once");
  answers.recordings = recordings;
  tell({ kind: "saved", id: ID });
  await settled();
});

it("says why there is no video, and makes it when it is asked again", async () => {
  await toList();
  document.querySelector("#days .rc").click();
  await settled();
  const [made, saved] = [count("make-video"), count("download")];
  film({ is: "failed", why: { kind: "no_tool" } });
  assert.deepEqual([$("film-t").textContent, $("film-bar").hidden, $("film-again").hidden], ["O vídeo não foi gerado. Falta o ffmpeg. No Terminal: brew install ffmpeg.", true, false]);
  assert.deepEqual([$("lamp-b").textContent, $("lamp-s").textContent], ["O vídeo não foi gerado", "Falta o ffmpeg. No Terminal: brew install ffmpeg."]);
  $("film-again").click();
  await settled();
  assert.equal(count("make-video"), made + 1);
  film({ is: "ready" });
  await settled();
  assert.deepEqual([$("film").hidden, count("download")], [true, saved]);
});

it("says why a video is not in Downloads, and tries only that again", async () => {
  await toList();
  document.querySelector("#days .rc").click();
  await settled();
  answers["show-download"] = () => Promise.reject("it is not in the downloads");
  answers.download = () => Promise.reject("Operation not permitted (os error 1)");
  const made = count("make-video");
  $("download").click();
  await settled();
  assert.match($("film-t").textContent, /^Não foi possível salvar o vídeo em Downloads\. O macOS não deixou\. Libere o Kikimimi/);
  answers.download = { path: "/Users/someone/Downloads/Weekly.mp4" };
  $("film-again").click();
  await settled();
  assert.deepEqual([$("film").hidden, $("download").textContent, count("make-video")], [true, "Mostrar no Finder", made]);
});

it("makes a video again that somebody took out of the app's folder", async () => {
  await toList();
  film({ is: "ready" });
  const { recordings } = answers, id = "20261226T143000Z-abc-defg-hij";
  answers.recordings = [{ ...recordings[0], id }];
  tell({ kind: "saved", id });
  await settled();
  const [made, saved] = [count("make-video"), count("download")];
  answers.download = () => Promise.reject("it is not there");
  answers["make-video"] = { is: "waiting" };
  inList().get.click();
  await settled();
  assert.deepEqual([count("download") - saved, count("make-video") - made, window.localStorage.getItem("wanted in Downloads")], [1, 1, JSON.stringify([id])]);
  assert.equal(inList().get.title, "Baixar o vídeo", "what the app says of it comes by itself");
  answers.download = { path: "/Users/someone/Downloads/Weekly.mp4" };
  tell({ kind: "video", id, video: { is: "waiting" } });
  assert.equal(inList().get.title, "Ele vai para Downloads quando ficar pronto.");
  tell({ kind: "video", id, video: { is: "ready" } });
  await settled();
  assert.deepEqual([count("download") - saved, $("lamp-b").textContent], [2, "Salvo em Downloads"]);

  // And when it is the whole recording that is gone, that is said, once.
  answers["show-download"] = answers.download = answers["make-video"] = () => Promise.reject("it is not there");
  inList().get.click();
  await settled();
  assert.deepEqual([count("make-video") - made, $("lamp-b").textContent, $("lamp-s").textContent], [2, "O vídeo não foi gerado", "Não está mais na pasta do app."]);
  answers.recordings = recordings;
  tell({ kind: "saved", id: ID });
  await settled();
});

it("says in the user's language what went wrong while it was recorded", async () => {
  await toList();
  const { recording: opened } = answers;
  const problems = [
    "camera-01 could not be recorded: NotSupportedError.",
    "The recorder did not start: InvalidStateError.",
    "Recording stopped: it is not there.",
    "Recording stopped: the disk is full.",
  ];
  answers.recording = { ...opened, recording: { ...recording, problems } };
  document.querySelector("#days .rc").click();
  await settled();
  assert.deepEqual([...document.querySelectorAll("#notes-list div")].map((note) => note.textContent), [
    "Não foi possível gravar uma câmera.",
    "A página da chamada não deixou a gravação começar.",
    "A gravação parou porque o app não conseguiu mais escrever na pasta dela.",
    "O disco encheu e a gravação parou ali.",
  ]);
  answers.recording = opened;
  tell({ kind: "recording", id: ID, since: Date.now(), title: "" });
  tell({ kind: "failed", id: ID, what: "it is not there" });
  assert.deepEqual([$("lamp-b").textContent, $("lamp-s").textContent], ["A gravação parou", "Não está mais na pasta do app."]);
});

it("brings the transcript to the moment the user goes to, and leaves the screen where it is", async (t) => {
  await toList();
  const { recording: opened } = answers;
  const lines = [1, 5, 9].map((s) => ({ speaker: "Ana Lima", is_self: false, start: s * 1000, end: s * 1000 + 500, text: `At ${s}.` }));
  answers.recording = { ...opened, transcript: { lines } };
  document.querySelector("#days .rc").click();
  await settled();
  // jsdom lays nothing out: each line is 100 high in a list of 150, whose last 44 fade away.
  const box = $("lines");
  const place = (top, height) => ({ top, bottom: top + height, height });
  const real = window.HTMLElement.prototype.getBoundingClientRect;
  t.after(() => { window.HTMLElement.prototype.getBoundingClientRect = real; });
  window.HTMLElement.prototype.getBoundingClientRect = function () {
    return this === box ? place(0, 150) : this.matches(".ln") ? place(100 * Number(this.dataset.i) - box.scrollTop, 100) : place(0, 0);
  };
  player.currentTime = 9;
  assert.deepEqual([box.querySelector(".cur").dataset.i, box.scrollTop], ["2", 150], "the line is a third down the list");
  player.currentTime = 5;
  assert.equal(box.scrollTop, 50, "back, too");
  box.scrollTop = 160;
  player.currentTime = 9;
  assert.equal(box.scrollTop, 150, "also one whose end fades away");
  box.scrollTop = 100;
  player.currentTime = 5;
  assert.equal(box.scrollTop, 100, "and not one that is in sight");
  $("find").value = "at";
  $("find").dispatchEvent(new window.Event("input"));
  player.currentTime = 1;
  assert.equal(box.scrollTop, 100, "who is searching stays at what was found");
  $("find").value = "";
  answers.recording = opened;
  player.close();
});

it("keeps a recording open while the list is read again", async () => {
  await toList();
  document.querySelector("#days .rc").click();
  await settled();
  tell({ kind: "saved", id: ID });
  await settled();
  film({ is: "making", share: 7 });
  assert.deepEqual([$("lib-rec").hidden, $("film-t").textContent], [false, "Gerando o vídeo, 7%"]);
  film({ is: "ready" });
});

it("does not take an older answer for what was told after the question", async () => {
  await toList();
  const { recordings } = answers;
  let reply;
  answers.recordings = () => new Promise((done) => { reply = done; });
  tell({ kind: "saved", id: ID });
  await settled();
  tell({ kind: "video", id: ID, video: { is: "ready" } });
  reply([{ ...recordings[0], video: { is: "making", share: 98 } }]);
  await settled();
  assert.deepEqual([inList().bar.hidden, $("lamp-bar").hidden], [true, true]);
  answers.recordings = recordings;
});

it("reads the list once more when something changes while it is read", async () => {
  await toList();
  const { recordings } = answers, before = count("recordings"), replies = [];
  answers.recordings = () => new Promise((done) => replies.push(done));
  tell({ kind: "saved", id: ID });
  tell({ kind: "saved", id: ID });
  await settled();
  assert.equal(count("recordings"), before + 1);
  replies[0]([]);
  await settled();
  assert.equal(count("recordings"), before + 2);
  assert.equal(document.querySelectorAll("#days .ri").length, 1, "an answer that is old before it comes is not drawn");
  replies[1]([{ ...recordings[0], title: "Monthly" }]);
  await settled();
  assert.equal(document.querySelector("#days .l1 b").textContent, "Monthly");
  answers.recordings = recordings;
});

it("is opened again in the language that is chosen", async () => {
  document.querySelector("[role=tab][data-tab=settings]").click();
  await settled();
  assert.equal($("tongue").value, "");
  const choose = async (value, spoken) => {
    answers.language = spoken;
    $("tongue").value = value;
    $("tongue").dispatchEvent(new window.Event("change"));
    await settled();
    return asked.findLast(([what]) => what === "save-settings")[1].language;
  };
  assert.deepEqual([await choose("pt-BR", "pt-BR"), location.search], ["pt-BR", "?lang=pt-BR"], "it is in that one already");
  assert.deepEqual([await choose("", "en"), location.search], [null, "lang=en"], "the computer's own");
});
