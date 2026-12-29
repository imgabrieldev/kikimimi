// Who writes down what was said: what the settings say of each choice, and what the lists and the page of a recording say
// while that goes on, in jsdom. The writing itself is the core's: tests/words.rs.
import assert from "node:assert/strict";
import { afterEach, beforeEach, it, mock } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const MINUTE = 60_000;
// Far from midnight, whenever this runs.
const now = new Date().setHours(12, 0, 0, 0);
mock.timers.enable({ apis: ["Date"], now });
const READY = { is: "ready" }, OFFLINE = { kind: "offline" };
const settings = { own_name: "", record_automatically: true, huddles: true, backup_folder: "", caption_language: "pt-BR", transcription: "apple", look: "system", language: null };
const HUDDLES = { can: true, slack: true, sound: "given", microphone: "given", names: "given", picture: "given", words: READY };
const NO_SLACK = { ...HUDDLES, slack: false };
const BOTH = { calls: "apple", huddles: "apple", apple: READY, parakeet: READY };
/** A Mac that has none of macOS's own, for that reason. */
const without = (why, parakeet = READY) => ({ calls: null, huddles: "parakeet", apple: { is: "cannot", why }, parakeet });

const line = (speaker, start, end, text) => ({ speaker, is_self: speaker === "Bia", start, end, text });
const CAPTIONS = [line("Ana Lima", 1000, 9000, "Oi Bia"), line("Bia", 10_000, 14_000, "Oi Ana")];
const HEARD = [line("Ana Lima", 1000, 9000, "Oi, Bia."), line("Bia", 10_000, 14_000, "Oi, Ana."), line("Caio Reis", 15_000, 17_000, "Bom dia.")];
const item = (id, more) => ({ id, code: "abc-defg-hij", title: "Weekly", started_at: now - 40 * MINUTE, duration: 25 * MINUTE, people: [], first_words: "Oi Bia", bytes: 30, cover: null, video: { is: "none" }, words: { is: "none" }, ...more });
const HUDDLE = item("20261223T143000Z-slack-huddle", { code: "slack-huddle", title: "" });
const SOUND = { name: "sound", media: "sound", mime: "audio/mp4", offset: 0, end: 25 * MINUTE, bytes: 10 };
const holds = (by, lines, more) => ({ recording: { duration: 25 * MINUTE, problems: [], tracks: [SOUND], tiles: [], ...more }, transcript: { lines }, files: ["a"], faces: [], screens: [], deliveries: [], by });

const answers = {};
const first = {
  state: { now: null, in_call: false, goes_to: null },
  window: { wide: true, pad: 0, seq: 1, tab: "home" },
  settings,
  "save-settings": (saved) => { answers.settings = saved; },
  recordings: [],
  recording: holds("captions", CAPTIONS),
  sending: { can_make: true, channels: [], meetings: [] },
  drives: [],
  accounts: { accounts: [], signing_in: null, waits_for: null, call: null },
  agenda: { state: "read", from: "calendar", at: now, meetings: [], can_connect: false },
  huddles: HUDDLES,
  transcription: BOTH,
};
/** Answers the settings, which the screens read when they open. */
let tellSettings;
Object.assign(answers, first, { settings: () => new Promise((done) => { tellSettings = done; }) });
const { window, document, asked } = openScreens("pt-BR", answers);
window.HTMLCanvasElement.prototype.getContext = () => null;
window.HTMLMediaElement.prototype.load = window.HTMLMediaElement.prototype.pause = () => {};
window.HTMLMediaElement.prototype.play = async () => {};
/** Where the screens went last. */
let at = "";
window.HTMLElement.prototype.scrollIntoView = function () { at = this.id; };
/** What went wrong in whatever a click or some news began. Nobody waits for that. */
const wrong = [];
window.addEventListener("error", ({ message }) => { wrong.push(message); });
const opens = import(new URL("app.js", UI));

const $ = (selector) => document.querySelector(selector);
const words = (e) => e.textContent.replace(/\s+/g, " ").trim();
const text = (selector) => words($(selector));
const isInSight = (e) => !e.closest("[hidden]");
/** What a part of the screen says, or that it is not there. */
const says = (selector) => isInSight($(selector)) && text(selector);
/** How much of a bar is full, or that there is none. */
const bar = (e) => isInSight(e) && e.getAttribute("aria-valuenow");
const settled = () => new Promise((done) => setTimeout(done, 20));
const count = (question) => asked.filter(([what]) => what === question).length;
const tell = async (news) => { window.__shell.on(news); await settled(); };
const tab = async (name) => { $(`[role=tab][data-tab=${name}]`).click(); await settled(); };
/** Picks something in a menu, as the user does. */
const pick = async (menu, value) => {
  $(menu).value = value;
  $(menu).dispatchEvent(new window.Event("change"));
  await settled();
};
/** Leaves a question open, and answers it when that is asked for. */
const leaveOpen = (question) => {
  const all = [], open = () => new Promise((done) => { all.push(done); });
  answers[question] = open;
  return (said) => {
    for (const answer of all) answer(said);
    if (answers[question] === open) answers[question] = said;
    return settled();
  };
};
const tells = (one, words) => tell({ kind: "words", id: one.id, words });
const writes = (share) => ({ is: "writing", share });
/** Opens the page of a recording that has these. Each needs an id of its own: what was read once is not read again. */
const open = async (one, opened) => {
  Object.assign(answers, { recordings: [one], recording: opened });
  await tab("home");
  await tab("library");
  $("#days .rc").click();
  await settled();
};
await settled();
const isUnsaid = $("#scribe-t").hidden && $("#model").hidden;
// The app may go on fetching while the screens open, and says so before they know anything. The huddles are known first.
const answer = leaveOpen("transcription");
await tell({ kind: "transcription" });
await answer(BOTH);
const reads = count("transcription");
tellSettings(settings);
const { player } = await opens;
await settled();
const byItself = count("transcription") - reads;

beforeEach(async () => {
  Object.assign(answers, first);
  if (!$("#lamp-k").hidden) $("#lamp-k").click();
  if (!$("#lib-rec").hidden) $("#back").click();
  await tab("settings");
  await tab("home");
  asked.length = 0;
});
afterEach(() => assert.deepEqual(wrong.splice(0), []));

// ---- the card in the settings
const GO_ON = "Nas chamadas, as legendas do Meet continuam ligadas, para saber quem está falando.";
const INSTEAD = "No lugar dela, o Kikimimi transcreve os huddles, e as chamadas ficam com as legendas do Meet.";
const FEW = "O Meet escreve as legendas durante a chamada. Huddle não tem legenda: quem transcreve é o Kikimimi.";
const COMING = { is: "coming", share: 42, megabytes: 390 }, FETCHING = ["Baixando o modelo de fala, 42%. Ainda falta: 390 MB.", "42", false, false];
/** The line under the choice, and then what is being fetched for it: its text, its bar, whether it is red, and whether the
 *  user can try again. */
const card = async (chosen, now, slack = HUDDLES) => {
  Object.assign(answers, { settings: { ...settings, transcription: chosen }, transcription: now, huddles: slack });
  await tab("home");
  await tab("settings");
  assert.equal($("#scribe").value, chosen);
  return [says("#scribe-t"), says("#model") && [text("#model-t"), bar($("#model-bar")), $("#model").classList.contains("bad"), isInSight($("#model-again"))]];
};

it("asks by itself who can write down what is said, and says nothing of it before it knows", () => {
  assert.deepEqual([isUnsaid, byItself], [true, 1], "and before anybody goes to the settings");
});

it("has the three that can write it down, macOS's own first", () => {
  assert.deepEqual([...$("#scribe").options].map((one) => [one.value, words(one)]), [
    ["apple", "Transcrição da Apple, que vem com o macOS"],
    ["parakeet", "Transcrição do Kikimimi"],
    ["captions", "Legendas do Meet"],
  ]);
});

it("says how macOS's own stands", async () => {
  const own = (apple) => card("apple", { ...BOTH, apple });
  assert.deepEqual(await own(READY), [`Pronta. ${GO_ON}`, false]);
  assert.deepEqual(await own({ is: "missing", megabytes: null }), [false, ["O macOS baixa o idioma uma vez só, sozinho.", false, false, false]]);
  assert.deepEqual(await own({ is: "coming", share: 42, megabytes: null }), [false, ["O macOS está baixando o idioma, 42%.", "42", false, false]]);
  assert.deepEqual(await own({ is: "failed", why: OFFLINE, megabytes: null }), [false, ["O macOS não conseguiu baixar o idioma. Sem conexão. O app tenta de novo sozinho.", false, true, true]]);
});

it("says why macOS's own is not there, and what happens instead", async () => {
  const cannot = (why) => card("apple", without(why));
  assert.deepEqual(await cannot("system"), [`Ela precisa do macOS 26. ${INSTEAD}`, false]);
  assert.deepEqual(await cannot("computer"), [`Este Mac não tem essa transcrição. Ela vem com o macOS 26, nos Macs com chip da Apple. ${INSTEAD}`, false]);
  assert.deepEqual(await cannot("language"), [`Ela não conhece o idioma escolhido abaixo. ${INSTEAD}`, false]);
});

it("says who does it until macOS has the language, when that could not be fetched", async () => {
  const stands = (apple, parakeet, slack) => card("apple", { calls: null, huddles: "parakeet", apple: { megabytes: null, ...apple }, parakeet }, slack);
  const UNTIL = "Enquanto o macOS não baixa o idioma, o Kikimimi transcreve os huddles, e as chamadas ficam com as legendas do Meet.";
  const refused = { is: "failed", why: { kind: "other", said: "no such asset" } }, says = ["O macOS não conseguiu baixar o idioma. No such asset. O app tenta de novo sozinho.", false, true, true];
  assert.deepEqual(await stands(refused, READY), [UNTIL, says]);
  assert.deepEqual(await stands({ is: "coming", share: 42 }, READY), [UNTIL, ["O macOS está baixando o idioma, 42%.", "42", false, false]], "while it is tried again");
  assert.deepEqual(await stands(refused, COMING), [UNTIL, FETCHING], "the huddles wait for that");
  assert.deepEqual(await stands(refused, COMING, NO_SLACK), [UNTIL, says], "where there are any");
  assert.deepEqual(await stands(READY, READY), [`Pronta. ${GO_ON}`, false], "what the app said before it was chosen tells nothing of it");
});

it("says how Kikimimi's own stands, and what it is", async () => {
  const own = (parakeet) => card("parakeet", { calls: "parakeet", huddles: "parakeet", apple: READY, parakeet }, NO_SLACK);
  assert.deepEqual(await own(READY), [`Pronta. É o Parakeet, da NVIDIA. ${GO_ON}`, false]);
  assert.deepEqual(await own({ is: "missing", megabytes: 672 }), ["É o Parakeet, da NVIDIA.", ["O modelo de fala é baixado uma vez só, sozinho: 672 MB.", false, false, false]]);
  assert.deepEqual(await own(COMING), ["É o Parakeet, da NVIDIA.", FETCHING]);
  assert.deepEqual(await own({ is: "failed", why: OFFLINE, megabytes: 390 }), ["É o Parakeet, da NVIDIA.", ["Não foi possível baixar o modelo de fala. Sem conexão. O app tenta de novo sozinho.", false, true, true]]);
  assert.deepEqual(await card("parakeet", { ...without("system"), calls: "parakeet" }), [`Pronta. É o Parakeet, da NVIDIA. ${GO_ON}`, false], "whatever keeps macOS's own from listening");
});

it("says that only calls have captions, and who writes down the huddles", async () => {
  assert.deepEqual(await card("captions", { ...BOTH, calls: null, huddles: "parakeet" }), [FEW, false]);
});

it("says how the model stands for the huddles that nobody else writes down, where they are recorded", async () => {
  const cases = [
    ["captions", { ...BOTH, calls: null, huddles: "parakeet", parakeet: COMING }, FEW],
    ["apple", without("computer", COMING), `Este Mac não tem essa transcrição. Ela vem com o macOS 26, nos Macs com chip da Apple. ${INSTEAD}`],
  ];
  for (const [chosen, now, means] of cases) {
    assert.deepEqual(await card(chosen, now, NO_SLACK), [means, false], "it is not fetched where nobody has any");
    assert.deepEqual(await card(chosen, now), [means, FETCHING]);
    $("#huddles-on").click();
    await settled();
    assert.deepEqual([says("#scribe-t"), says("#model")], [means, false], "nor for whoever wants none recorded");
  }
  assert.deepEqual(await card("apple", { ...BOTH, parakeet: COMING }), [`Pronta. ${GO_ON}`, false], "nor for whoever has macOS's own");
});

it("has what could not be fetched tried again", async () => {
  await card("apple", { ...BOTH, apple: { is: "failed", why: OFFLINE, megabytes: null } });
  asked.length = 0;
  $("#model-again").click();
  await settled();
  assert.deepEqual(asked, [["fetch-again", null]], "the app says by itself how that goes");
  answers.transcription = BOTH;
  await tell({ kind: "transcription" });
  assert.deepEqual([says("#model"), says("#scribe-t")], [false, `Pronta. ${GO_ON}`]);
});

it("saves who writes it down and in which language, and asks how that stands once it is saved", async () => {
  await tab("settings");
  /** What is saved when the user picks that, and how often the two were asked before it was saved, and after. */
  const saves = async (menu, value) => {
    asked.length = 0;
    const isSaved = leaveOpen("save-settings"), asks = () => ["transcription", "huddles"].map(count);
    await pick(menu, value);
    const [[, change]] = asked, before = asks();
    answers.settings = change;
    await isSaved(null);
    return [change, before, asks()];
  };
  const NOT_YET = [0, 0], BY_THEN = [1, 1];
  answers.transcription = without("language");
  assert.deepEqual(await saves("#scribe", "captions"), [{ ...settings, transcription: "captions" }, NOT_YET, BY_THEN]);
  assert.equal(says("#scribe-t"), FEW);
  assert.deepEqual(await saves("#scribe", "apple"), [settings, NOT_YET, BY_THEN]);
  assert.deepEqual(await saves("#language", "ja-JP"), [{ ...settings, caption_language: "ja-JP" }, NOT_YET, BY_THEN]);
  assert.equal(says("#scribe-t"), `Ela não conhece o idioma escolhido abaixo. ${INSTEAD}`);
});

it("looks again when the app says that it changed, and shows what was asked last", async () => {
  await tab("settings");
  let answerFirst;
  answers.transcription = () => new Promise((done) => { answerFirst = done; });
  await tell({ kind: "transcription" });
  answers.transcription = BOTH;
  await tell({ kind: "transcription" });
  answerFirst(without("system"));
  await settled();
  assert.equal(says("#scribe-t"), `Pronta. ${GO_ON}`);
});

it("says beside the huddles that they are not written down, and leads to why", async () => {
  const beside = () => says("#unwritten") && text("#unwritten span");
  answers.huddles = { ...HUDDLES, words: COMING };
  await tab("settings");
  assert.equal(beside(), false);
  answers.huddles = { ...HUDDLES, words: { is: "failed", why: OFFLINE, megabytes: 390 } };
  await tell({ kind: "transcription" });
  assert.deepEqual([beside(), text("#accounts .slack small")], ["Huddles são gravados, mas sem transcrição", "Huddles são gravados, mas sem transcrição"]);
  $("#unwritten-why").click();
  assert.deepEqual([document.body.dataset.tab, at], ["settings", "transcription-card"]);
  $("#huddles-on").click();
  await settled();
  assert.equal(beside(), false, "nobody misses it who has none recorded");
});

// ---- the lists
/** What the row of a recording shows: its words, its bar, and who spoke in how many stretches. */
const row = () => {
  const r = $("#recent .ri"), strip = r.querySelector(".strip");
  return [words(r.querySelector("p")), bar(r.querySelector(".load")), isInSight(strip) && strip.children.length];
};

it("keeps what a call has in the lists while it is written down", async () => {
  const call = item("20261223T103000Z-abc-defg-hij");
  answers.recordings = [call];
  await tab("home");
  assert.deepEqual(row(), ["Oi Bia", false, 2]);
  await tells(call, { is: "waiting" });
  assert.deepEqual(row(), ["Oi Bia", "0", 2]);
  await tells(call, writes(42));
  assert.deepEqual([row(), text("#lamp-s")], [["Oi Bia", "42", 2], "Escrevendo o que foi dito, 42%"]);
  assert.equal($("#recent .ri p").classList.contains("none"), false);
  await tell({ kind: "video", id: call.id, video: { is: "waiting" } });
  assert.deepEqual(row(), ["Oi Bia", "42", 2], "its video waits for that");
  await tells(call, { is: "waiting" });
  await tell({ kind: "video", id: call.id, video: { is: "making", share: 7 } });
  assert.deepEqual(row(), ["Gerando o vídeo, 7%", "7", false], "as with every video");
});

it("says how far it is in place of the words of a recording that has none", async () => {
  const call = item("20261223T113000Z-abc-defg-hij", { first_words: "", words: writes(5) });
  Object.assign(answers, { recordings: [call], recording: holds(null, []) });
  await tab("home");
  assert.deepEqual(row(), ["Escrevendo o que foi dito, 5%", "5", false]);
});

it("does not lose who spoke while what was written down is read", async () => {
  const call = item("20261223T123000Z-abc-defg-hij", { words: writes(98) });
  answers.recordings = [call];
  await tab("home");
  answers.recordings = [{ ...call, first_words: "Oi, Bia.", words: { is: "none" } }];
  const answer = leaveOpen("recording");
  await tells(call, { is: "none" });
  assert.deepEqual(row(), ["Oi, Bia.", false, 2]);
  await answer(holds("apple", HEARD));
  assert.deepEqual([row(), text("#recent .l1 span")], [["Oi, Bia.", false, 3], "Hoje, 11:20 · Ana, você e Caio"]);
  assert.deepEqual([text("#lamp-b"), text("#lamp-k")], ["A transcrição está pronta", "Ver em Gravações"]);
  asked.length = 0;
  await tab("home");
  assert.equal(count("recording"), 0, "it is read once");
});

// ---- the page of a recording
/** What is said of its words, its bar, and what the user can do. */
const page = () => isInSight($("#words")) && [text("#words-t"), bar($("#words-bar")), says("#write-down")];
const isUnder = () => $("#words").classList.contains("under");
const NOTHING = "Esta gravação não tem transcrição: nenhuma legenda do Meet foi lida nesta chamada.";

it("says of a call why it has no transcript, or how far it is, where the transcript would be", async () => {
  const call = item("20261222T103000Z-abc-defg-hij", { first_words: "" });
  await open(call, holds(null, []));
  assert.deepEqual([page(), isUnder(), $("#write-down").className], [[NOTHING, false, "Transcrever"], false, "gbtn"]);
  for (const [how, says, share] of [
    [writes(3), "Escrevendo o que foi dito, 3%", "3"],
    [{ is: "after_the_call", share: 3 }, "A transcrição espera a chamada ou o huddle acabar", "3"],
    [{ is: "fetching" }, "A transcrição espera o modelo de fala", "0"],
    [{ is: "waiting" }, "A transcrição ainda não foi escrita", "0"],
  ]) {
    await tells(call, how);
    assert.deepEqual(page(), [says, share, false]);
  }
  await tells(call, { is: "failed", why: { kind: "disk_full" } });
  assert.deepEqual(page(), ["Não foi possível escrever o que foi dito. O disco está cheio.", false, "Tentar de novo"]);
  await tells(call, { is: "none" });
  asked.length = 0;
  $("#write-down").click();
  await settled();
  assert.deepEqual(asked[0], ["write-down", { id: call.id }]);
});

it("offers to write down a call only where somebody would listen to it", async () => {
  const offers = async (transcription, opened, id) => {
    answers.transcription = transcription;
    await tell({ kind: "transcription" });
    await open(item(id, { first_words: "" }), opened);
    return page();
  };
  assert.deepEqual(await offers(BOTH, holds(null, [], { tracks: [] }), "20261221T103000Z-abc-defg-hij"), [NOTHING, false, false], "it has no sound");
  assert.deepEqual(await offers(without("system"), holds(null, []), "20261221T113000Z-abc-defg-hij"), [NOTHING, false, false]);
  answers.transcription = BOTH;
  await tell({ kind: "transcription" });
  assert.deepEqual(page(), [NOTHING, false, "Transcrever"], "and as soon as somebody does");
});

it("offers to write down a huddle always: its two sides are there before they are one sound", async () => {
  answers.transcription = without("system");
  await tell({ kind: "transcription" });
  await open({ ...HUDDLE, first_words: "" }, holds(null, [], { tracks: [] }));
  assert.deepEqual(page(), ["Este huddle não tem transcrição.", false, "Transcrever"]);
});

it("says under a transcript who wrote it, and has it written down again", async () => {
  const said = async (by, id) => {
    $("#back").click();
    await open(item(id), holds(by, CAPTIONS));
    return [page(), isUnder(), $("#write-down").className];
  };
  const again = "Transcrever de novo";
  assert.deepEqual(await said("apple", "20261220T103000Z-abc-defg-hij"), [["Transcrição da Apple", false, again], true, "lk"]);
  assert.deepEqual(await said("parakeet", "20261220T113000Z-abc-defg-hij"), [["Transcrição do Kikimimi", false, again], true, "lk"]);
  assert.deepEqual(await said("captions", "20261220T123000Z-abc-defg-hij"), [["Legendas do Meet", false, again], true, "lk"]);
  assert.equal((await said(undefined, "20261220T133000Z-abc-defg-hij"))[0], false, "nothing is said when the app does not know");

  answers.transcription = without("system");
  await tell({ kind: "transcription" });
  assert.deepEqual((await said("captions", "20261220T143000Z-abc-defg-hij"))[0], ["Legendas do Meet", false, false], "Meet would write the same");
  assert.deepEqual((await said("apple", "20261220T153000Z-abc-defg-hij"))[0], ["Transcrição da Apple", false, again], "which is how to have Meet's back");
  assert.deepEqual((await said("parakeet", "20261220T163000Z-abc-defg-hij"))[0], ["Transcrição do Kikimimi", false, again]);
});

it("says how far it is under the transcript that is there, and that it went wrong", async () => {
  const call = item("20261219T103000Z-abc-defg-hij");
  await open(call, holds("captions", CAPTIONS));
  $("#write-down").click();
  await settled();
  assert.deepEqual(asked.filter(([what]) => what === "write-down"), [["write-down", { id: call.id }]]);
  await tells(call, { is: "fetching" });
  assert.deepEqual([page(), isUnder()], [["A transcrição espera o modelo de fala", "0", false], true]);
  await tells(call, writes(42));
  assert.deepEqual([page(), $("#lines").children.length], [["Escrevendo o que foi dito, 42%", "42", false], 2]);
  await tells(call, { is: "failed", why: { kind: "disk_full" } });
  assert.deepEqual([page(), isUnder(), $("#lines").children.length], [["Não foi possível escrever o que foi dito. O disco está cheio.", false, "Transcrever de novo"], true, 2]);
});

it("finds in a recording what was typed before it was read", async () => {
  answers.recordings = [item("20261218T093000Z-abc-defg-hij")];
  await tab("library");
  const answer = leaveOpen("recording");
  $("#days .rc").click();
  await settled();
  $("#find").value = "bia";
  $("#find").dispatchEvent(new window.Event("input"));
  await answer(holds("captions", CAPTIONS));
  assert.deepEqual([...document.querySelectorAll("#lines .ln p")].map(words), ["Oi Bia"]);
});

it("says nothing under the transcript of a recording that has no sound", async () => {
  const call = item("20261218T103000Z-abc-defg-hij");
  await open(call, holds("captions", CAPTIONS, { tracks: [{ ...SOUND, name: "camera-00", media: "camera" }] }));
  assert.equal(page(), false);
  await tells(call, { is: "waiting" });
  assert.equal(page(), false);
});

it("puts what was written down in place of the captions, and whatever plays goes on", async () => {
  const call = item("20261217T103000Z-abc-defg-hij", { words: writes(98) });
  await open(call, holds("captions", CAPTIONS));
  player.currentTime = 7;
  answers.recordings = [{ ...call, first_words: "Oi, Bia.", words: { is: "none" } }];
  const answer = leaveOpen("recording");
  await tells(call, { is: "none" });
  assert.deepEqual(page(), ["Escrevendo o que foi dito, 98%", "98", false], "until it is read");
  await answer(holds("apple", HEARD));
  assert.deepEqual([[...document.querySelectorAll("#lines .ln p")].map(words), page()], [["Oi, Bia.", "Oi, Ana.", "Bom dia."], ["Transcrição da Apple", false, "Transcrever de novo"]]);
  assert.equal(player.currentTime, 7);
});

it("has Meet's captions back a moment after they were asked for, and nobody is told that somebody wrote", async () => {
  const call = item("20261216T103000Z-abc-defg-hij", { first_words: "Oi, Bia." });
  answers.transcription = without("system");
  await tell({ kind: "transcription" });
  await open(call, holds("apple", HEARD));
  $("#write-down").click();
  await tells(call, { is: "none" });
  assert.deepEqual(page(), ["Transcrição da Apple", false, "Transcrever de novo"]);
  Object.assign(answers, { recordings: [{ ...call, first_words: "Oi Bia" }], recording: holds("captions", CAPTIONS) });
  await tells(call, { is: "none" });
  assert.deepEqual([$("#lines").children.length, page(), text("#lamp-b")], [2, ["Legendas do Meet", false, false], "Não está gravando"]);
  $("#back").click();
  assert.deepEqual([text("#days .ri p"), $("#days .ri .strip").children.length], ["Oi Bia", 2]);
});

it("takes what was read before the last news of a recording for old", async () => {
  const call = item("20261216T113000Z-abc-defg-hij");
  answers.recordings = [call];
  const answer = leaveOpen("recording");
  await tab("home");
  answers.recording = holds("captions", CAPTIONS);
  await tells(call, { is: "none" });
  await answer(holds("apple", HEARD));
  assert.deepEqual(row(), ["Oi Bia", false, 2]);
});

it("says beside the button that records that a call was not written down, and that its captions stay", async () => {
  const failed = { is: "failed", why: OFFLINE }, says = async (one, by, lines) => {
    Object.assign(answers, { recordings: [one], recording: holds(by, lines) });
    await tab("home");
    await tells(one, failed);
    return [text("#lamp-b"), text("#lamp-s"), text("#lamp-k")];
  };
  const see = "Ver em Gravações";
  assert.deepEqual(await says(item("20261215T103000Z-abc-defg-hij"), "captions", CAPTIONS), ["A chamada não foi transcrita", "Sem conexão. Ficam as legendas do Meet.", see]);
  assert.deepEqual(await says(item("20261215T113000Z-abc-defg-hij"), "apple", HEARD), ["A chamada não foi transcrita", "Sem conexão.", see], "it has not lost what somebody wrote before");
  assert.deepEqual(await says(item("20261215T123000Z-abc-defg-hij", { first_words: "" }), null, []), ["A chamada não foi transcrita", "Sem conexão.", see]);
  assert.deepEqual(await says({ ...HUDDLE, first_words: "" }, null, []), ["O huddle não foi transcrito", "Sem conexão.", see]);
});

/** Lays the lines out, which jsdom does not: each is 100 high in a box of 150 that begins at 50, and scrolls. */
const layOut = (t, box) => {
  const all = $("#lines").children, place = (top, height) => ({ top, bottom: top + height, height }), { prototype } = window.HTMLElement;
  const { getBoundingClientRect } = prototype;
  t.after(() => { prototype.getBoundingClientRect = getBoundingClientRect; });
  prototype.getBoundingClientRect = function () {
    return this === box ? place(50, 150) : this.matches(".ln") ? place(50 + 100 * [...all].indexOf(this) - box.scrollTop, 100) : place(0, 0);
  };
};
let shapes = 1;
const shape = (wide) => tell({ kind: "shape", wide, pad: 0, seq: ++shapes });
for (const [wide, selector, id] of [[true, "#lines", "20261214T103000Z-abc-defg-hij"], [false, "#main", "20261214T113000Z-abc-defg-hij"]])
  it(`leaves what somebody is reading where it is when its words are others, in a ${wide ? "wide" : "narrow"} window`, async (t) => {
    const call = item(id, { words: writes(98) }), box = $(selector);
    const lines = (step) => Array.from({ length: 20_000 / step }, (_, i) => line("Ana Lima", i * step, i * step + 500, `${i}`));
    layOut(t, box);
    t.after(() => shape(true));
    await shape(wide);
    await open(call, holds("captions", lines(2000)));
    // What is being said is far from what is read.
    player.currentTime = 19;
    /** When what stands at the top was said, and how much of it is above the edge, after lines that far apart have come. */
    const after = async (scrolled, step) => {
      box.scrollTop = scrolled;
      Object.assign(answers, { recordings: [{ ...call, words: { is: "none" } }], recording: holds("apple", lines(step)) });
      await tells(call, writes(99));
      await tells(call, { is: "none" });
      return [Math.floor(box.scrollTop / 100) * step, box.scrollTop % 100];
    };
    assert.deepEqual(await after(430, 1000), [8000, 30], "it was the fifth line, and is the ninth");
    assert.deepEqual(await after(830, 4000), [8000, 30], "and then the third");
    assert.deepEqual(await after(0, 1000), [0, 0], "whoever is at the beginning stays there");
    box.scrollTop = 430;
    $("#back").click();
    await open(item(id.replace("30", "45")), holds("apple", lines(1000)));
    assert.equal(box.scrollTop, 0, "and another recording begins at its beginning");
  });

it("tells during a call what is missing without Meet's captions", async () => {
  const lamp = async (transcription) => {
    answers.transcription = transcription;
    await tell({ kind: "transcription" });
    await tell({ kind: "no_captions" });
    return [text("#lamp-b"), text("#lamp-s")];
  };
  const turnOn = "Não consegui ligar as legendas do Meet. Ligue na chamada.";
  assert.deepEqual(await lamp(BOTH), ["Gravando sem nomes", turnOn]);
  assert.deepEqual(await lamp(without("system")), ["Gravando sem transcrição", turnOn]);
});
