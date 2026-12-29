// What the screens say of Slack's huddles, and what they ask for them, in jsdom. How one is recorded and written down is
// the core's: tests/huddles.rs and tests/words.rs.
import assert from "node:assert/strict";
import { beforeEach, it, mock } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const MINUTE = 60_000;
// Far from midnight, whenever this runs.
const now = new Date().setHours(12, 0, 0, 0);
mock.timers.enable({ apis: ["Date", "setInterval"], now });
const HOME = { id: 1, service: "google", name: "Bia Souza", address: "bia@example.com", is: "connected", read_at: now };
const book = (...accounts) => ({ accounts, signing_in: null, waits_for: null, call: null });
const SET_UP = { can: true, slack: true, sound: "given", microphone: "given", names: "given", picture: "given", words: { is: "ready", megabytes: 0 } };
/** Whoever had huddles recorded before their pictures were one of the things to allow. */
const NO_PICTURES = { ...SET_UP, picture: "unknown" };
const NOT_SET_UP = { ...NO_PICTURES, sound: "unknown", microphone: "unknown", names: "unknown", words: { is: "missing", megabytes: 672 } };
const settings = { own_name: "", record_automatically: true, huddles: true, backup_folder: "", caption_language: "pt-BR", look: "system", language: null };

const line = (speaker, start, end, text) => ({ speaker, is_self: speaker === "Bia", start, end, text });
const LINES = [line("Ana Lima", 1000, 9000, "Oi."), line("Bia", 10_000, 14_000, "Oi, Ana."), line("Outros", 15_000, 17_000, "Bom dia.")];
const item = (id, more) => ({ id, code: "slack-huddle", title: "", started_at: now - 40 * MINUTE, duration: 25 * MINUTE, people: [], first_words: "Oi.", bytes: 30, cover: null, video: { is: "none" }, words: { is: "none" }, ...more });
const HUDDLE = item("20261223T143000Z-slack-huddle");
const CALL = item("20261223T103000Z-abc-defg-hij", { code: "abc-defg-hij", title: "Weekly", started_at: now - 90 * MINUTE });
const WITH_CAMERA = { ...CALL, id: "20261222T103000Z-abc-defg-hij", cover: "cover" };
const DAILY = { id: "discord-1", service: "discord", name: "daily", team: "", private: false, limit: 1e7 };
const track = (name, media) => ({ name, media, mime: "video/mp4", offset: 0, end: 25 * MINUTE, bytes: 10 });
const opened = { recording: { duration: 25 * MINUTE, problems: [], tracks: [], tiles: [] }, transcript: { lines: LINES }, files: [], faces: [], screens: [], deliveries: [] };

const answers = {};
const first = {
  state: { now: null, in_call: false, goes_to: null },
  window: { wide: true, pad: 0, seq: 1, tab: "home" },
  settings,
  "save-settings": (saved) => { answers.settings = saved; },
  recordings: [HUDDLE, CALL],
  recording: opened,
  sending: { can_make: true, channels: [DAILY], meetings: [] },
  drives: [],
  accounts: book(HOME),
  agenda: { state: "read", from: "calendar", at: now, meetings: [], can_connect: false },
  huddles: NOT_SET_UP,
};
/** Answers the first question, which the screens ask by themselves when they open. */
let tellFirst;
Object.assign(answers, first, { huddles: () => new Promise((done) => { tellFirst = done; }) });
const { window, document, asked } = openScreens("pt-BR", answers);
window.HTMLCanvasElement.prototype.getContext = () => null;
window.HTMLMediaElement.prototype.load = window.HTMLMediaElement.prototype.pause = () => {};
const played = [];
window.HTMLMediaElement.prototype.play = async function () { played.push(this.src); };
/** Where the screens went last. */
let at = "";
window.HTMLElement.prototype.scrollIntoView = function () { at = this.id; };
const { player } = await import(new URL("app.js", UI));
const { longDay } = await import(new URL("words.js", UI));

const $ = (selector) => document.querySelector(selector);
const all = (selector) => [...document.querySelectorAll(selector)];
const words = (e) => e.textContent.replace(/\s+/g, " ").trim();
const text = (selector) => words($(selector));
const isInSight = (e) => !e.closest("[hidden]");
/** How much of a bar is full, or that there is none. */
const bar = (e) => isInSight(e) && e.getAttribute("aria-valuenow");
const settled = () => new Promise((done) => setTimeout(done, 20));
const count = (question) => asked.filter(([what]) => what === question).length;
const tell = async (news) => {
  window.__shell.on(news);
  await settled();
};
const tab = async (name) => {
  $(`[role=tab][data-tab=${name}]`).click();
  await settled();
};
/** What the screens show when this is how it is with huddles. */
const shown = async (huddles) => {
  answers.huddles = huddles;
  await tell({ kind: "huddles" });
};
/** Leaves a question open. The answer that whoever asks it gets later is one from that moment. */
const leaveOpen = (question) => {
  const all = [], open = () => new Promise((done) => { all.push(done); });
  answers[question] = open;
  return (said) => {
    for (const answer of all) answer(said);
    if (answers[question] === open) answers[question] = said;
    return settled();
  };
};
/** Opens a recording that has these too. */
const open = async (one, more) => {
  const held = { ...opened, ...more };
  Object.assign(answers, { recordings: [one], recording: { ...held, recording: { ...held.recording, code: one.code } } });
  await tab("home");
  await tab("library");
  $("#days .rc").click();
  await settled();
};
const byItself = count("huddles");
await tab("settings");
const before = [$("#side .slack"), $("#accounts .slack"), $("#huddles-not").hidden, $("#huddles-here").hidden, $("#pictures").hidden];
answers.huddles = SET_UP;
tellFirst(SET_UP);
await settled();
const after = text("#side .slack");

/** Where these screens keep that nobody has to be told of the pictures again. */
const TOLD = "told of the pictures of huddles";
beforeEach(async () => {
  Object.assign(answers, first);
  if (!$("#lamp-k").hidden) $("#lamp-k").click();
  if (!$("#lib-rec").hidden) $("#back").click();
  await tab("settings");
  await tab("home");
  await tell({ kind: "accounts" });
  window.localStorage.removeItem(TOLD);
  asked.length = 0;
});

// ---- Slack among the accounts
it("asks by itself how it is with Slack's huddles, and says nothing of Slack before it knows", () => {
  assert.equal(byItself, 1, "before anybody goes to the settings");
  assert.deepEqual([before, after], [[null, null, true, true, true], "SlackHuddles são gravados"]);
});

it("shows how it is with huddles by what was asked last", async () => {
  await tab("settings");
  const answer = leaveOpen("huddles");
  window.__shell.on({ kind: "huddles" });
  await settled();
  await shown(SET_UP);
  await answer(NOT_SET_UP);
  assert.equal(text("#side .slack small"), "Huddles são gravados");
});

it("has Slack beside the accounts where its app is, and else says why no huddle is recorded", async () => {
  await tab("settings");
  const says = () => [all("#side .slack, #accounts .slack").length, isInSight($("#huddles-here")), isInSight($("#huddles-not")) && text("#huddles-not")];
  await shown(SET_UP);
  assert.deepEqual(says(), [2, true, false]);
  await shown({ ...SET_UP, slack: false });
  assert.deepEqual(says(), [0, false, "O app do Slack não está neste computador. Um huddle no navegador não é gravado."]);
  await shown({ ...NOT_SET_UP, can: false, slack: false });
  assert.deepEqual(says(), [0, false, "Para isso o Mac precisa do macOS 14.2 ou de um mais novo."]);
});

it("says under Slack's name how it is with its huddles, and in red what goes wrong", async () => {
  const says = () => all("#side .slack small, #accounts .slack small").map((is) => [words(is), is.classList.contains("bad")]);
  const both = (...one) => [one, one];
  const yet = "Huddles ainda não estão configurados", good = "Huddles são gravados", seen = "Huddles são gravados sem imagem";
  const failed = { is: "failed", why: { kind: "offline" }, megabytes: 672 };
  for (const [missing, how, bad] of [
    [NOT_SET_UP, yet, false],
    [{ ...SET_UP, sound: "refused" }, yet, false],
    [{ ...SET_UP, microphone: "unknown" }, yet, false],
    [{ ...NO_PICTURES, names: "refused" }, "Huddles são gravados sem nomes", true],
    [{ ...NO_PICTURES, words: failed }, "Huddles são gravados, mas sem transcrição", true],
    [NO_PICTURES, seen, false],
    [{ ...SET_UP, picture: "refused" }, seen, false],
    [{ ...SET_UP, picture: "after_reopening" }, seen, false],
    [{ ...SET_UP, words: { is: "coming", share: 3, megabytes: 650 } }, good, false],
    [SET_UP, good, false],
  ]) {
    await shown(missing);
    assert.deepEqual(says(), both(how, bad));
  }
  answers.settings = { ...settings, huddles: false };
  await tab("settings");
  assert.deepEqual(says(), [["Huddles não são gravados", false]], "in the settings alone for who wants none");
});

it("has Slack there when there is no account, and counts it as none", async () => {
  Object.assign(answers, { accounts: book(), agenda: { state: "not_connected", can_connect: false } });
  await tell({ kind: "accounts" });
  await tell({ kind: "agenda" });
  assert.deepEqual([all("#side b").map(words), all("#accounts b").map(words)], [["Slack"], ["Slack"]]);
  assert.match(text("#home .day"), /^Conecte sua conta do Google/);
  answers.accounts = book(HOME);
  await tell({ kind: "accounts" });
  assert.deepEqual(all("#side b").map(words), ["Bia Souza", "Slack"], "after the accounts");
  assert.equal($("#call-as").hidden, true, "nothing is to be chosen from one account");
});

it("leads from Slack to how its huddles are recorded, in the sidebar and in the settings", async () => {
  const goes = async (button) => {
    at = "";
    button.click();
    await settled();
    return [document.body.dataset.tab, at];
  };
  const [side, setUp] = [all("#side .ac").at(-1), all("#accounts .acc button").at(-1)];
  assert.equal(words(setUp), "Configurar");
  assert.deepEqual(await goes(side), ["settings", "huddles-card"]);
  assert.deepEqual(await goes(setUp), ["settings", "huddles-card"]);
  assert.deepEqual(await goes($("#side .ac")), ["settings", "accounts-card"], "and from an account to the accounts");
  await shown(NO_PICTURES);
  assert.equal(words(setUp), "Configurar", "there is one thing left");
  await shown(SET_UP);
  assert.equal(words(setUp), "Ver como está", "when nothing is left to do");
});

// ---- what is left to do
it("shows what is left to allow, to the eyes and to the ears, and no steps when nothing is", async () => {
  const done = () => all("#huddles-steps li").map((step) => [step.classList.contains("done"), isInSight(step.querySelector("[role=img][aria-label=Feito]")), !isInSight(step.querySelector("button"))]);
  const seen = () => ["#huddles-steps", "#huddles-ready"].map((part) => isInSight($(part)));
  const [yes, no] = [[true, true, true], [false, false, false]];
  await tab("settings");
  assert.deepEqual([done(), seen()], [[no, no, no, no], [true, false]]);
  await shown({ ...NOT_SET_UP, microphone: "given" });
  assert.deepEqual([done(), seen()], [[no, yes, no, no], [true, false]], "a Mac where the calls of Meet are recorded");
  for (const [i, need] of ["sound", "microphone", "names"].entries()) {
    await shown({ ...SET_UP, [need]: "refused" });
    assert.deepEqual([done(), seen()], [[yes, yes, yes, yes].with(i, no), [true, false]], `without ${need} it is not all there`);
  }
  await shown(NO_PICTURES);
  assert.deepEqual([done(), seen()], [[yes, yes, yes, no], [true, true]], "a huddle is recorded without its pictures, which can still be had");
  await shown(SET_UP);
  assert.deepEqual(seen(), [false, true]);
  assert.match(text("#huddles-ready"), /^Todo huddle com mais alguém é gravado enquanto o Kikimimi estiver aberto, mesmo com a janela fechada\./);
});

it("asks for one thing at a time, and leads to the System Settings when macOS does not ask again", async () => {
  await tab("settings");
  await shown({ ...NOT_SET_UP, names: "refused" });
  const steps = all("#huddles-steps li button");
  assert.deepEqual(steps.map(words), ["Permitir", "Permitir", "Abrir Ajustes do Sistema", "Permitir"]);
  for (const [i, need] of ["sound", "microphone", "names", "picture"].entries()) {
    asked.length = 0;
    steps[i].click();
    await settled();
    assert.deepEqual(asked, [["allow-huddles", { need }], ["huddles", null]], "and looks what came of it");
  }
});

it("says that the app has to be opened again for the pictures, where nothing else is left to do for them", async () => {
  await tab("settings");
  const says = () => { const step = $("#huddles-steps [data-need=picture]"); return [step.classList.contains("done"), isInSight(step.querySelector("button")), isInSight($("#reopen")) && text("#reopen")]; };
  await shown(NO_PICTURES);
  assert.deepEqual(says(), [false, true, false]);
  await shown({ ...SET_UP, picture: "after_reopening" });
  assert.deepEqual(says(), [false, false, "Você já permitiu. Para funcionar, encerre o Kikimimi com ⌘Q e abra de novo."]);
  await shown({ ...SET_UP, names: "refused" });
  assert.deepEqual(says(), [true, false, false]);
});

// ---- the line on the home screen
const isTold = () => isInSight($("#pictures"));
it("tells on Home that there are pictures to allow, to whoever has the rest of what a huddle needs", async () => {
  for (const [huddles, isSaid, why] of [
    [NOT_SET_UP, false, "who has everything to do sees that in the settings"],
    [{ ...NO_PICTURES, sound: "unknown" }, false],
    [{ ...NO_PICTURES, microphone: "refused" }, false],
    [{ ...NO_PICTURES, names: "unknown" }, false],
    [NO_PICTURES, true],
    [{ ...SET_UP, picture: "refused" }, true],
    [{ ...NO_PICTURES, slack: false }, false, "there is no huddle on this computer"],
    [NO_PICTURES, true],
  ]) {
    await shown(huddles);
    assert.equal(isTold(), isSaid, why);
  }
  await tab("settings");
  $("#huddles-on").click();
  await settled();
  await tab("home");
  assert.equal(isTold(), false, "nor does anybody hear of it who wants no huddle recorded");
  await tab("settings");
  $("#huddles-on").click();
  await settled();
  await tab("home");
  assert.equal(isTold(), true);
});

it("leads from that line to the step, where the user reads what macOS will show", async () => {
  await shown(NO_PICTURES);
  at = "";
  asked.length = 0;
  $("#pictures-set-up").click();
  await settled();
  assert.deepEqual([document.body.dataset.tab, at, isInSight($("#huddles-steps [data-need=picture] button"))], ["settings", "huddles-card", true]);
  assert.equal(count("allow-huddles"), 0, "macOS asks when they have read it");
  await tab("home");
  assert.equal(isTold(), true, "who only had a look is told again");
});

it("is done with that line for good when the user closes it, or has allowed the pictures", async () => {
  const kept = () => window.localStorage.getItem(TOLD) !== null;
  await shown(NO_PICTURES);
  assert.deepEqual([isTold(), kept()], [true, false]);
  $("#pictures-no").click();
  assert.deepEqual([isTold(), kept()], [false, true], "also when the app is opened again");
  await shown(NO_PICTURES);
  assert.equal(isTold(), false);
  for (const picture of ["given", "after_reopening"]) {
    window.localStorage.removeItem(TOLD);
    await shown({ ...SET_UP, picture });
    assert.deepEqual([isTold(), kept()], [false, true]);
    await shown(NO_PICTURES);
    assert.equal(isTold(), false, "macOS can take it back, and the settings say so");
  }
});

it("says how far the speech model is, and has it fetched again", async () => {
  await tab("settings");
  const says = () => isInSight($("#model")) && [text("#model-t"), $("#model").classList.contains("bad"), isInSight($("#model-bar")), isInSight($("#model-again"))];
  assert.deepEqual(says(), ["O modelo de fala é baixado uma vez só, sozinho: 672 MB.", false, false, false]);
  await shown({ ...SET_UP, words: { is: "coming", share: 42, megabytes: 390 } });
  assert.deepEqual(says(), ["Baixando o modelo de fala, 42%. Ainda falta: 390 MB.", false, true, false]);
  assert.equal($("#model-bar").getAttribute("aria-valuenow"), "42");
  await shown({ ...SET_UP, words: { is: "failed", why: { kind: "offline" }, megabytes: 390 } });
  assert.deepEqual(says(), ["Não foi possível baixar o modelo de fala. Sem conexão. O app tenta de novo sozinho.", true, false, true]);
  asked.length = 0;
  $("#model-again").click();
  await settled();
  assert.deepEqual(asked, [["fetch-again", null]], "the app says by itself how that goes");
  await shown(SET_UP);
  assert.equal(says(), false);
});

it("lets the user have no huddle recorded, and asks for nothing then", async () => {
  await tab("settings");
  const on = () => $("#huddles-on").getAttribute("aria-checked");
  const seen = () => ["#huddles-steps", "#huddles-ready", "#model", "#huddles-on"].map((part) => isInSight($(part)));
  assert.deepEqual([on(), seen()], ["true", [true, false, true, true]]);
  $("#huddles-on").click();
  await settled();
  assert.deepEqual(asked.find(([what]) => what === "save-settings"), ["save-settings", { ...settings, huddles: false }]);
  assert.deepEqual([on(), seen(), $("#side .slack")], ["false", [false, false, false, true], null]);
  await shown(SET_UP);
  assert.deepEqual(seen(), [false, false, false, true], "and promises none");
  $("#huddles-on").click();
  await settled();
  assert.deepEqual([on(), answers.settings.huddles, text("#side .slack small")], ["true", true, "Huddles são gravados"]);
});

it("looks again whenever it may have changed, and leaves Slack's row where it is", async () => {
  const row = $("#side .slack"), name = row.querySelector("b").firstChild;
  row.focus();
  const reads = async (happens) => {
    const before = count("huddles");
    // It is another one each time.
    answers.huddles = answers.huddles === SET_UP ? NOT_SET_UP : SET_UP;
    await happens();
    await settled();
    assert.equal(text("#side .slack small"), answers.huddles === SET_UP ? "Huddles são gravados" : "Huddles ainda não estão configurados");
    return count("huddles") - before;
  };
  assert.equal(await reads(() => window.dispatchEvent(new window.Event("focus"))), 1, "the user comes back from the System Settings");
  assert.equal(await reads(() => tell({ kind: "huddles" })), 1);
  assert.deepEqual([$("#side .slack") === row, row.querySelector("b").firstChild === name, document.activeElement === row], [true, true, true]);
  assert.equal(await reads(() => tab("settings")), 1);
});

it("looks again and again while something is to be allowed in the settings, since macOS says nothing of an answer", async () => {
  const reads = async (how) => {
    await shown(how);
    const before = count("huddles");
    mock.timers.tick(2000);
    await settled();
    return count("huddles") - before;
  };
  assert.equal(await reads(NOT_SET_UP), 0, "on another screen nobody waits for it");
  await tab("settings");
  assert.equal(await reads(NOT_SET_UP), 1);
  assert.equal(await reads({ ...SET_UP, names: "unknown" }), 1);
  assert.equal(await reads(NO_PICTURES), 1);
  assert.equal(await reads(SET_UP), 0);
  assert.equal(await reads({ ...NOT_SET_UP, slack: false }), 0, "nor where there is nothing to allow");
});

// ---- while one is recorded
const lamp = () => [text("#lamp-b").replace(/ \d.*/, ""), text("#lamp-s"), text("#go")];
const on = (one, title = "") => ({ kind: "recording", id: one.id, since: now, title });

it("says that a huddle is being recorded, and with whom as soon as that is known", async () => {
  answers.state = { now: on(HUDDLE), in_call: false, goes_to: null };
  await tell(on(HUDDLE));
  assert.deepEqual(lamp(), ["Gravando", "Huddle do Slack", "Parar"]);
  await tell(on(HUDDLE, "#deploy"));
  assert.deepEqual(lamp(), ["Gravando", "Huddle do Slack · #deploy", "Parar"]);
  answers.state = first.state;
  await tell({ kind: "saved", id: HUDDLE.id });
  assert.deepEqual([...lamp(), text("#lamp-k")], ["Gravação salva", "", "Gravar", "Ver em Gravações"]);
  assert.deepEqual(all("#recent .tag").map(isInSight), [true, false]);
});

it("shows the call while a huddle goes on beside it, and whichever is left after one of them ends", async () => {
  const says = async (now, ...news) => {
    answers.state = { ...first.state, now };
    for (const one of news) await tell(one);
    if (!$("#lamp-k").hidden) $("#lamp-k").click();
    await tab("home");
    return lamp().slice(0, 2);
  };
  const [call, huddle] = [["Gravando", "Continua gravando nas outras abas."], ["Gravando", "Huddle do Slack"]], none = "Não está gravando";
  assert.deepEqual(await says(on(CALL), on(CALL), on(HUDDLE)), call, "the huddle came later");
  window.__shell.on({ kind: "saved", id: HUDDLE.id });
  assert.equal($("#lamp").classList.contains("on"), true, "it does not go out for a moment either");
  assert.deepEqual(await says(on(CALL)), call);
  assert.deepEqual(await says(on(HUDDLE), { kind: "saving", id: CALL.id }, { kind: "saved", id: CALL.id }), huddle);
  assert.deepEqual(await says(on(CALL), on(CALL)), call, "the call came later");
  assert.equal((await says(null, { kind: "saving", id: CALL.id }, { kind: "saved", id: CALL.id }))[0], none);
  assert.deepEqual(await says(on(HUDDLE), on(HUDDLE)), huddle);
  assert.equal((await says(null, { kind: "saved", id: HUDDLE.id }))[0], none);
});

it("says nothing beside the button of a huddle that ends behind a call, where it would be taken for the call", async () => {
  answers.state = { ...first.state, now: on(CALL) };
  await tell(on(CALL));
  await tell(on(HUDDLE));
  await tell({ kind: "saved", id: HUDDLE.id });
  const said = [...lamp(), $("#lamp-k").hidden];
  answers.state = first.state;
  await tell({ kind: "saved", id: CALL.id });
  $("#lamp-k").click();
  assert.deepEqual(said, ["Gravando", "Continua gravando nas outras abas.", "Parar", true]);
});

it("says which of the two stopped by itself, and goes on showing the other one", async () => {
  const why = "O disco está cheio. O que já foi gravado está salvo.";
  const [ofHuddle, ofCall] = [["A gravação do huddle parou", why], ["A gravação parou", why]];
  const isOn = () => $("#lamp").classList.contains("on"), news = (id) => ({ kind: "failed", id, what: "the disk is full" });
  const stops = (one) => tell(news(one.id));
  answers.state = { ...first.state, now: on(CALL) };
  await tell(on(HUDDLE));
  await tell(on(CALL));
  for (const id of [null, HUDDLE.id]) {
    window.__shell.on(news(id));
    assert.equal(isOn(), true, "the call goes on without a moment out of sight");
  }
  await tell({ kind: "saved", id: HUDDLE.id });
  assert.deepEqual([...lamp(), isOn()], [...ofHuddle, "Parar", true], "what the button stops is the call");
  answers.state = first.state;
  await tell({ kind: "saving", id: CALL.id });
  await tell({ kind: "saved", id: CALL.id });
  assert.deepEqual(lamp(), ["Gravação salva", "", "Gravar"], "nothing went wrong with the call");
  $("#lamp-k").click();

  answers.state = { ...first.state, now: on(HUDDLE) };
  await tell(on(HUDDLE));
  await tell(on(CALL));
  await stops(CALL);
  assert.deepEqual(lamp(), [...ofCall, "Parar"]);
  await tell({ kind: "saving", id: CALL.id });
  await tell({ kind: "saved", id: CALL.id });
  assert.deepEqual(lamp(), [...ofCall, "Parar"]);
  $("#lamp-k").click();
  assert.deepEqual(lamp(), ["Gravando", "Huddle do Slack", "Parar"]);
  await tell({ kind: "failed", id: null, what: "the disk is full" });
  assert.deepEqual(lamp(), ["Não foi possível gravar", "O disco está cheio.", "Parar"], "that was another one, which did not begin");
  answers.state = first.state;
  await tell({ kind: "saved", id: HUDDLE.id });
});

it("lets another one be recorded while the end of the last one finds no room on the disk", async () => {
  await tell(on(CALL));
  await tell({ kind: "saving", id: CALL.id });
  assert.deepEqual([...lamp(), $("#go").disabled], ["Salvando", "", "Gravar", true]);
  await tell({ kind: "failed", id: CALL.id, what: "the disk is full" });
  assert.deepEqual([...lamp(), $("#go").disabled], ["A gravação parou", "O disco está cheio. O que já foi gravado está salvo.", "Gravar", false]);
  await tell({ kind: "saved", id: CALL.id });
});

it("says that something is being saved when that is what goes on", async () => {
  answers.state = { ...first.state, now: { kind: "saving", id: CALL.id } };
  await tell({ kind: "saved", id: HUDDLE.id });
  $("#lamp-k").click();
  assert.deepEqual([...lamp(), $("#go").disabled], ["Salvando", "", "Gravar", true]);
  answers.state = first.state;
  await tell({ kind: "saved", id: CALL.id });
});

it("shows what the app told last, whatever it was still saying about something else", async () => {
  await tell(on(HUDDLE));
  const answer = leaveOpen("state");
  await tell({ kind: "saved", id: HUDDLE.id });
  assert.deepEqual(lamp(), ["Gravação salva", "", "Gravar"]);
  answers.state = { ...first.state, now: on(CALL) };
  await tell(on(CALL));
  const call = ["Gravando", "Continua gravando nas outras abas.", "Parar"];
  assert.deepEqual(lamp(), call, "nobody waits for the last thing that was said to be read");
  await answer(first.state);
  assert.deepEqual(lamp(), call, "that was asked before it began");
  await tell({ kind: "no_captions" });
  await tell({ kind: "saving", id: CALL.id });
  assert.deepEqual(lamp().slice(0, 2), ["Salvando", ""], "nor what went wrong in one that is over");
  answers.state = first.state;
  await tell({ kind: "saved", id: CALL.id });
});

it("leaves what it says for the user in sight while the words of a huddle come along", async () => {
  const goes = (share) => {
    answers.recordings = [{ ...NEW, words: writes(share) }];
    return tell({ kind: "words", id: NEW.id, words: writes(share) });
  };
  answers.recordings = [NEW];
  await tab("home");
  await tell({ kind: "saved", id: CALL.id });
  await goes(5);
  assert.deepEqual(lamp().slice(0, 2), ["Gravação salva", ""]);
  $("#lamp-k").click();
  await goes(6);
  assert.equal(text("#lamp-s"), "Escrevendo o que foi dito, 6%");
});

// ---- the days
it("has another day when the window comes back in the morning, or when it stayed open", async () => {
  const says = () => [text("#hello"), text("#today"), text("#today-2"), text("#recent .l1 b"), text("#rec-when")];
  const [today, later] = [now, now + 20 * 60 * MINUTE].map((at) => longDay(new Date(at)));
  await open(HUDDLE, {});
  assert.deepEqual(says(), ["Boa tarde", today, today, "Hoje, 11:20", "Hoje, 11:20"]);
  await tell({ kind: "hidden" });
  const asks = () => ["recordings", "agenda"].map(count), before = asks();
  mock.timers.setTime(now + 60 * MINUTE);
  window.dispatchEvent(new window.Event("focus"));
  await settled();
  assert.deepEqual([says()[3], asks()], ["Hoje, 11:20", before], "nothing is read again on the same day");
  mock.timers.setTime(now + 20 * 60 * MINUTE);
  window.dispatchEvent(new window.Event("focus"));
  await settled();
  assert.deepEqual([says(), asks()], [["Bom dia", later, later, "Ontem, 11:20", "Ontem, 11:20"], before.map((times) => times + 1)]);
  $("#back").click();
  mock.timers.setTime(now);
  mock.timers.tick(30_000);
  await settled();
  assert.deepEqual(says().slice(0, 4), ["Boa tarde", today, today, "Hoje, 11:20"], "it looks by itself, too");
  mock.timers.setTime(now);
});

it("has another day in when it was sent, and in when a meeting was last held", async () => {
  const sent = { channel: DAILY.id, name: "daily", transcript: false, asked_at: now, state: { is: "sent", at: now - 5 * MINUTE }, progress: { limit: 0, parts: 0, posted: 0, until: 0 }, tries: 0, doing: null };
  const weekly = { code: "abc-defg-hij", title: "Weekly", rhythm: { every: "day", days: [] }, minute: 570, days: 3, last: now - 90 * MINUTE, channel: null, transcript: false, last_sent: null };
  answers.sending = { can_make: true, channels: [DAILY], meetings: [weekly] };
  await tab("agenda");
  await open(HUDDLE, { deliveries: [sent] });
  const says = () => [text("#post-list small"), text("#series .sr small")], today = says();
  await tell({ kind: "hidden" });
  mock.timers.setTime(now + 20 * 60 * MINUTE);
  window.dispatchEvent(new window.Event("focus"));
  await settled();
  const later = says();
  mock.timers.setTime(now);
  assert.deepEqual([today, later].map((all) => all.map((one) => /hoje|ontem/.exec(one)?.[0])), [["hoje", "hoje"], ["ontem", "ontem"]]);
});

// ---- its words, after it
/** One that is not written down yet. Its words are none of what the lists have read already. */
const NEW = item("20261223T160000Z-slack-huddle", { first_words: "" });
const writes = (share) => ({ is: "writing", share });
it("says in the lists and beside the button that records how far the words of a huddle are", async () => {
  const says = () => { const row = $("#recent .ri"); return [words(row.querySelector("p")), bar(row.querySelector(".load")), isInSight(row.querySelector(".strip"))]; };
  const tells = (words) => tell({ kind: "words", id: NEW.id, words });
  const idle = "Entre em uma chamada: ela é gravada automaticamente.";
  answers.recordings = [NEW, CALL];
  await tab("home");
  assert.deepEqual([says(), text("#lamp-s")], [["Sem transcrição", false, true], idle]);
  for (const [how, line, share, beside] of [
    [{ is: "fetching" }, "A transcrição espera o modelo de fala", "0", idle],
    [{ is: "waiting" }, "A transcrição ainda não foi escrita", "0", idle],
    [writes(42), "Escrevendo o que foi dito, 42%", "42", "Escrevendo o que foi dito, 42%"],
    [{ is: "after_the_call", share: 42 }, "A transcrição espera a chamada ou o huddle acabar", "42", idle],
  ]) {
    await tells(how);
    assert.deepEqual([says(), text("#lamp-s")], [[line, share, false], beside]);
  }
  await tells(writes(43));
  await tell({ kind: "video", id: CALL.id, video: { is: "waiting" } });
  assert.equal(text("#lamp-s"), "Escrevendo o que foi dito, 43%", "one thing at a time is under way, and that is said");
});

it("says what is under way of a huddle, and not what waits beside it", async () => {
  const says = async (words, video) => {
    answers.recordings = [{ ...NEW, words, video }];
    await tab("home");
    return text("#recent .ri p");
  };
  assert.equal(await says(writes(42), { is: "waiting" }), "Escrevendo o que foi dito, 42%");
  assert.equal(await says({ is: "waiting" }, { is: "making", share: 3 }), "Gerando o vídeo, 3%");
});

it("says why a huddle has no transcript, or how far it is, where the transcript would be", async () => {
  const says = () => [text("#no-lines-t"), bar($("#no-lines-bar")), isInSight($("#write-down"))];
  const tells = (words) => tell({ kind: "words", id: NEW.id, words });
  await open({ ...NEW, words: writes(1) }, { transcript: { lines: [] } });
  assert.deepEqual([isInSight($("#no-lines")), says()], [true, ["Escrevendo o que foi dito, 1%", "1", false]]);
  await tells(writes(2));
  assert.deepEqual(says(), ["Escrevendo o que foi dito, 2%", "2", false]);
  await tells({ is: "fetching" });
  assert.deepEqual(says(), ["A transcrição espera o modelo de fala", "0", false]);
  await tells({ is: "failed", why: { kind: "disk_full" } });
  assert.deepEqual(says(), ["Não foi possível escrever o que foi dito. O disco está cheio.", false, true]);
  assert.deepEqual(lamp().slice(0, 2), ["O huddle não foi transcrito", "O disco está cheio."]);
  await tells({ is: "none" });
  assert.deepEqual(says(), ["Este huddle não tem transcrição.", false, true], "nobody said anything in it");
  $("#back").click();
  await open({ ...CALL, id: "20261221T103000Z-abc-defg-hij" }, { transcript: { lines: [] } });
  assert.deepEqual(says(), ["Esta gravação não tem transcrição: nenhuma legenda do Meet foi lida nesta chamada.", false, false]);
});

it("writes a huddle down when it is asked again, and says when it cannot", async () => {
  await open(NEW, { transcript: { lines: [] } });
  assert.deepEqual([$("#find").disabled, $("#copy").disabled], [true, true], "there is nothing to search or to copy");
  const answer = leaveOpen("write-down");
  $("#write-down").click();
  await settled();
  assert.deepEqual(asked.at(-1), ["write-down", { id: NEW.id }]);
  await tell({ kind: "words", id: NEW.id, words: { is: "waiting" } });
  assert.deepEqual([text("#no-lines-t"), isInSight($("#write-down"))], ["A transcrição ainda não foi escrita", false]);
  await tell({ kind: "words", id: NEW.id, words: writes(3) });
  await answer(null);
  assert.equal(text("#no-lines-t"), "Escrevendo o que foi dito, 3%", "that it was heard is no news");
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  answers["write-down"] = () => Promise.reject("it is not there");
  $("#write-down").click();
  await settled();
  assert.deepEqual([text("#no-lines-t"), isInSight($("#write-down"))], ["Não foi possível escrever o que foi dito. Não está mais na pasta do app.", true]);
});

it("does not say that it could not be written down while it is being written down", async () => {
  const failed = { ...opened, recording: { ...opened.recording, problems: ["What was said could not be written down."] }, transcript: { lines: [] } };
  await open(NEW, failed);
  assert.equal(isInSight($("#notes")), true);
  // The app takes the note out as soon as it is asked again (write_down::order).
  answers["write-down"] = () => { answers.recording = { ...failed, recording: opened.recording }; };
  $("#write-down").click();
  await settled();
  await tell({ kind: "words", id: NEW.id, words: writes(42) });
  assert.deepEqual([text("#no-lines-t"), isInSight($("#notes"))], ["Escrevendo o que foi dito, 42%", false]);
});

it("puts the transcript in the page that is open as soon as it is there, and takes nothing out of the user's hands", async () => {
  const empty = { ...NEW, words: writes(98) };
  const sound = { recording: { ...opened.recording, tracks: [track("sound", "sound")] }, files: ["a"] };
  const faces = () => all("#mosaic .none .av").map((face) => face.title);
  await open(empty, { ...sound, transcript: { lines: LINES.slice(0, 1) } });
  assert.deepEqual(faces(), ["Ana Lima"]);
  const title = $("#rec-title");
  player.currentTime = 7;
  title.focus();
  title.textContent = "Dep";
  Object.assign(answers, { recordings: [{ ...NEW, first_words: "Oi." }], recording: { ...opened, ...sound } });
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  assert.deepEqual([all("#lines .ln").length, isInSight($("#no-lines"))], [3, false]);
  assert.deepEqual([$("#find").disabled, $("#copy").disabled], [false, false]);
  assert.deepEqual([text("#lamp-b"), text("#lamp-k")], ["A transcrição está pronta", "Ver em Gravações"]);
  assert.equal(player.currentTime, 7, "whatever plays goes on");
  assert.deepEqual([document.activeElement === title, title.textContent], [true, "Dep"], "and the name that is being written stays");
  assert.deepEqual(faces(), ["Ana Lima", "Você", "Outros"], "now that it is known who else spoke");
  title.textContent = title.dataset.was;
  title.blur();
  $("#lamp-k").click();
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  assert.equal(text("#lamp-b"), "Não está gravando", "and it is said once");
});

it("marks who speaks by the words as soon as they are there", async () => {
  const sound = { recording: { ...opened.recording, tracks: [track("sound", "sound")] }, files: ["a"] };
  const ana = { name: "Ana Lima", is_user: false, here: [[0, 60_000]], speaks: [], picture: "/recordings/face-00.jpg" };
  await open({ ...NEW, words: writes(98) }, { ...sound, faces: [ana] });
  player.currentTime = 7;
  const cell = $("#mosaic .cell"), speaks = () => cell.classList.contains("speaks");
  assert.deepEqual([cell.querySelector("img").src, speaks()], ["http://localhost//recordings/face-00.jpg", false]);
  answers.recording = { ...opened, ...sound, faces: [{ ...ana, speaks: [[6000, 9000]] }] };
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  player.currentTime = 7;
  assert.deepEqual([speaks(), $("#mosaic .cell") === cell], [true, true]);
});

it("keeps what a recording holds off the page of another one, when the user leaves before the app answers", async () => {
  let answer;
  const slow = new Promise((done) => { answer = done; });
  const [one, other] = [{ ...HUDDLE, id: "20261220T143000Z-slack-huddle" }, { ...CALL, id: "20261220T103000Z-abc-defg-hij" }];
  const holds = (file, problems) => ({ ...opened, recording: { ...opened.recording, tracks: [track("sound", "sound")], problems }, files: [file] });
  Object.assign(answers, { recordings: [one, other], recording: ({ id }) => (id === one.id ? slow : holds("of-the-call", [])) });
  await tab("library");
  all("#days .rc")[0].click();
  $("#back").click();
  all("#days .rc")[1].click();
  await settled();
  answer(holds("of-the-huddle", ["Nothing was heard of the others."]));
  await settled();
  played.length = 0;
  player.play();
  player.pause();
  assert.deepEqual([text("#rec-title"), $("#notes").hidden, played.length], ["Weekly", true, 1]);
  assert.match(played[0], /of-the-call/);
});

it("has who spoke in the lists as soon as a huddle is written down", async () => {
  const says = () => [text("#recent .l1 span"), all("#recent .ri .strip i").length];
  const ended = { ...NEW, id: "20261223T170000Z-slack-huddle", words: writes(98) };
  Object.assign(answers, { recordings: [ended], recording: { ...opened, transcript: { lines: [] } } });
  await tab("home");
  assert.deepEqual(says(), ["Huddle do Slack", 0]);
  Object.assign(answers, { recordings: [{ ...ended, first_words: "Oi." }], recording: opened });
  await tell({ kind: "words", id: ended.id, words: { is: "none" } });
  assert.deepEqual(says(), ["Huddle do Slack · Ana, você e Outros", 3]);
});

it("says on Home what a recording is while something is looked for in Recordings, and opens it at its beginning", async () => {
  Object.assign(answers, { recordings: [{ ...HUDDLE, first_words: "Primeira linha." }], recording: WITH_SOUND, search: [{ id: HUDDLE.id, line: { ...LINES[1], start: 9000, text: "o painel novo" } }] });
  await tab("library");
  $("#q-list").value = "painel";
  $("#q-list").dispatchEvent(new window.Event("input"));
  await settled();
  const found = text("#days .ri p");
  await tab("home");
  const says = text("#recent .ri p");
  $("#recent .rc").click();
  await settled();
  const at = player.currentTime;
  $("#back").click();
  $("#q-list").value = "";
  $("#q-list").dispatchEvent(new window.Event("input"));
  await settled();
  assert.deepEqual([found, says, at < 1], ["o painel novo", "Primeira linha.", true]);
});

it("does not take what a huddle held before its words came for all of it", async () => {
  const ended = { ...NEW, id: "20261223T180000Z-slack-huddle", words: writes(98) };
  answers.recordings = [ended];
  const answer = leaveOpen("recording");
  await tab("home");
  Object.assign(answers, { recordings: [{ ...ended, first_words: "Oi.", words: { is: "none" } }], recording: opened });
  await tell({ kind: "words", id: ended.id, words: { is: "none" } });
  await answer({ ...opened, transcript: { lines: [] } });
  const says = () => [text("#recent .l1 span"), all("#recent .ri .strip i").length];
  assert.deepEqual(says(), ["Huddle do Slack · Ana, você e Outros", 3]);

  // It is written down once more, and what it had is there until then.
  const again = { ...ended, id: "20261223T190000Z-slack-huddle", words: { is: "waiting" } };
  answers.recordings = [again];
  const late = leaveOpen("recording");
  await tab("home");
  await tell({ kind: "words", id: again.id, words: writes(1) });
  await late(opened);
  await tell({ kind: "words", id: again.id, words: { is: "failed", why: { kind: "disk_full" } } });
  assert.deepEqual(says(), ["Huddle do Slack · Ana, você e Outros", 3]);
});

it("has the words of a huddle that were written down before the list knew of it", async () => {
  const ended = { ...NEW, id: "20261223T200000Z-slack-huddle", words: writes(98) };
  const answer = leaveOpen("recordings");
  await tab("home");
  await tell({ kind: "words", id: ended.id, words: { is: "none" } });
  answers.recordings = [{ ...ended, first_words: "Oi.", words: { is: "none" } }];
  await answer([ended]);
  assert.equal(text("#recent .ri p"), "Oi.");
});

it("keeps what the user picked to send while the words come, which can go along then", async () => {
  answers.sending = { ...first.sending, channels: [DAILY, { ...DAILY, id: "discord-2", name: "other" }] };
  await tab("settings");
  await open({ ...NEW, words: writes(98) }, { transcript: { lines: [] } });
  $("#send").click();
  const [channel, transcript] = ["#post-now select", "#post-now [role=switch]"].map($);
  channel.value = "discord-2";
  channel.dispatchEvent(new window.Event("change"));
  assert.equal(transcript.disabled, true);
  Object.assign(answers, { recordings: [{ ...NEW, first_words: "Oi." }], recording: opened });
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  assert.deepEqual([isInSight(channel), channel.isConnected, channel.value, transcript.disabled], [true, true, "discord-2", false]);
});

it("says nothing of a transcript when there was nothing to write down", async () => {
  const empty = { ...NEW, words: writes(98) };
  answers.recordings = [empty];
  await tab("home");
  answers.recordings = [{ ...empty, words: { is: "none" } }];
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  assert.deepEqual([text("#lamp-b"), words($("#recent .ri p"))], ["Não está gravando", "Sem transcrição"]);
});

const plays = () => {
  played.length = 0;
  player.play();
  player.pause();
  return played.length > 0;
};
const WITH_SOUND = { ...opened, recording: { ...opened.recording, code: NEW.code, tracks: [track("sound", "sound")] }, files: ["a"] };
it("plays a huddle that is open as soon as its two sides are one sound", async () => {
  await open(NEW, {});
  assert.equal(plays(), false);
  player.play();
  assert.deepEqual([player.paused, $("#pp").disabled], [true, true]);
  assert.match(text("#mosaic .none"), /O som deste huddle ainda não está pronto\.$/);
  answers.recording = WITH_SOUND;
  await tell({ kind: "completed", id: CALL.id, backup: "off", why: "" });
  assert.equal(plays(), false, "that was another one");
  await tell({ kind: "completed", id: NEW.id, backup: "off", why: "" });
  assert.deepEqual([plays(), $("#pp").disabled], [true, false]);
  assert.match(text("#mosaic .none"), /Nenhuma câmera nesta gravação, só o som\.$/);
  const before = count("recording");
  await tell({ kind: "completed", id: CALL.id, backup: "done", why: "" });
  assert.equal(text("#rec-size"), "Neste computador, 0 MB", "the copy in Drive is of another one");
  await tell({ kind: "completed", id: NEW.id, backup: "done", why: "" });
  assert.deepEqual([count("recording"), text("#rec-size")], [before, "Neste computador e no Drive, 0 MB"], "once");
});

it("plays a huddle whose sound came while its page was being opened, and says how big it is now", async () => {
  Object.assign(answers, { recordings: [NEW] });
  await tab("library");
  const answer = leaveOpen("recording");
  $("#days .rc").click();
  await settled();
  const tracks = [{ ...track("sound", "sound"), bytes: 9e6 }];
  Object.assign(answers, { recording: { ...WITH_SOUND, recording: { ...opened.recording, tracks } }, recordings: [{ ...NEW, bytes: 9e6 }] });
  await tell({ kind: "completed", id: NEW.id, backup: "off", why: "" });
  assert.deepEqual([plays(), text("#rec-size")], [true, "Neste computador, 9 MB"]);
  await answer(opened);
  assert.equal(plays(), true, "that was read before there was any");
});

it("says on the page that is open why a huddle has no sound yet, when that is known", async () => {
  await open(NEW, {});
  assert.equal(isInSight($("#notes")), false);
  answers.recording = { ...opened, recording: { ...opened.recording, problems: ["The two sides are not one sound yet: the disk is full."] } };
  await tell({ kind: "completed", id: NEW.id, backup: "later", why: "" });
  const notes = () => [isInSight($("#notes")), text("#notes-list")], live = notes();
  $("#back").click();
  $("#days .rc").click();
  await settled();
  assert.deepEqual(live, notes(), "as somebody finds it who opens it now");
});

it("says how big a huddle is whose sound came while its page was not in sight", async () => {
  const joined = { ...WITH_SOUND, recording: { ...opened.recording, tracks: [{ ...track("sound", "sound"), bytes: 23e6 }] } };
  answers.recordings = [{ ...NEW, bytes: 350e6 }];
  await tab("library");
  Object.assign(answers, { recordings: [{ ...NEW, bytes: 23e6 }], recording: joined });
  await tell({ kind: "completed", id: NEW.id, backup: "off", why: "" });
  $("#days .rc").click();
  await settled();
  assert.equal(text("#rec-size"), "Neste computador, 23 MB");
});

it("says how big it is also when the list comes after its page", async () => {
  const joined = { ...WITH_SOUND, recording: { ...opened.recording, tracks: [{ ...track("sound", "sound"), bytes: 23e6 }] } };
  answers.recordings = [{ ...NEW, bytes: 350e6 }];
  await tab("home");
  answers.recording = joined;
  await tell({ kind: "completed", id: NEW.id, backup: "off", why: "" });
  const late = leaveOpen("recordings");
  $("#recent .rc").click();
  await settled();
  await late([{ ...NEW, bytes: 23e6 }]);
  assert.equal(text("#rec-size"), "Neste computador, 23 MB");
});

it("says how big its two sides are until they are one sound", async () => {
  await open({ ...NEW, bytes: 350e6 }, {});
  assert.equal(text("#rec-size"), "Neste computador, 350 MB");
});

it("leaves the page as the user has it when a recording has nothing to play, and is told of again", async () => {
  await open(NEW, {});
  $("#find").value = "ana";
  $("#find").dispatchEvent(new window.Event("input"));
  const before = [...all("#lines .ln"), $("#mosaic .none")], asks = count("recordings");
  $("#main").scrollTop = 321;
  await tell({ kind: "completed", id: NEW.id, backup: "done", why: "" });
  const after = [...all("#lines .ln"), $("#mosaic .none")];
  assert.deepEqual([after.length, after.every((one, i) => one === before[i]), $("#main").scrollTop, count("recordings")], [before.length, true, 321, asks]);
  answers.recording = () => Promise.reject("it is not there");
  await tell({ kind: "completed", id: NEW.id, backup: "done", why: "" });
  assert.equal(all("#lines .ln").length, before.length - 1, "nor does it matter that it was deleted meanwhile");
});

it("leaves the page as the user has it when the sound of a huddle comes", async () => {
  await open(NEW, {});
  $("#find").value = "ana";
  $("#find").dispatchEvent(new window.Event("input"));
  $("#main").scrollTop = 321;
  answers.recording = WITH_SOUND;
  await tell({ kind: "completed", id: NEW.id, backup: "off", why: "" });
  assert.deepEqual([plays(), $("#find").value, $("#main").scrollTop], [true, "ana", 321]);
});

it("opens the page the user went to, whatever comes of the one before", async () => {
  // Each of them asks something for the first page, and is answered when the user is on the second.
  const waits = {
    recording: () => tell({ kind: "completed", id: NEW.id, backup: "off", why: "" }),
    "write-down": () => $("#write-down").click(),
  };
  for (const [question, ask] of Object.entries(waits)) {
    Object.assign(answers, { recordings: [NEW, CALL], recording: opened });
    await tab("library");
    all("#days .rc")[0].click();
    await settled();
    const answer = leaveOpen(question);
    await ask();
    $("#back").click();
    const late = leaveOpen("recording");
    all("#days .rc")[1].click();
    await settled();
    await answer(WITH_SOUND);
    await late(opened);
    assert.deepEqual([text("#rec-title"), all("#lines .ln").length], ["Weekly", 3], question);
    $("#back").click();
  }
});

it("stays in the list when the user goes back before a page is there", async () => {
  answers.recordings = [NEW];
  await tab("library");
  const answer = leaveOpen("recording");
  $("#days .rc").click();
  await settled();
  $("#back").click();
  await answer(WITH_SOUND);
  assert.deepEqual([isInSight($("#days")), isInSight($("#lib-rec")), plays()], [true, false, false]);
});

it("has the transcript that came while its page was being opened", async () => {
  answers.recordings = [{ ...NEW, words: writes(98) }];
  await tab("library");
  const answer = leaveOpen("recording");
  $("#days .rc").click();
  await settled();
  Object.assign(answers, { recordings: [{ ...NEW, first_words: "Oi." }], recording: opened });
  await tell({ kind: "words", id: NEW.id, words: { is: "none" } });
  await answer({ ...opened, transcript: { lines: [] } });
  assert.equal(all("#lines .ln").length, 3);
});

it("says where a huddle is while its copy waits for the sound", async () => {
  const later = async (backup_folder) => {
    answers.settings = { ...settings, backup_folder };
    await tab("settings");
    await open(NEW, {});
    await tell({ kind: "completed", id: NEW.id, backup: "later", why: "" });
    return text("#rec-size");
  };
  assert.equal(await later(""), "Neste computador, 0 MB", "for who has no such folder there is no copy to wait for");
  assert.equal(await later("/drive"), "Neste computador, e no Drive assim que o som estiver pronto, 0 MB");
  $("#back").click();
  $("#days .rc").click();
  await settled();
  const waits = "Neste computador, e no Drive assim que o som estiver pronto, 0 MB";
  assert.equal(text("#rec-size"), waits, "and it still says so later");
  // The list was asked for when it ended, and does not have it yet.
  $("#back").click();
  const ended = { ...NEW, id: "20261223T210000Z-slack-huddle" }, answer = leaveOpen("recordings");
  await tab("library");
  await tell({ kind: "completed", id: ended.id, backup: "later", why: "" });
  await answer([ended]);
  $("#days .rc").click();
  await settled();
  assert.equal(text("#rec-size"), waits);
});

it("says that the copy to Drive failed, and why, and nothing of Drive to who has no folder there", async () => {
  const fails = async (backup_folder) => {
    answers.settings = { ...settings, backup_folder };
    await tab("settings");
    await tell({ kind: "saved", id: HUDDLE.id });
    await tell({ kind: "completed", id: HUDDLE.id, backup: "failed", why: "the disk is full" });
    return lamp().slice(0, 2);
  };
  assert.deepEqual([await fails("/drive"), await fails("")], [["A cópia no Drive falhou", "O disco está cheio."], ["Gravação salva", ""]]);
});

it("says that nothing is recorded when the disk was full before it began", async () => {
  await tell({ kind: "failed", id: null, what: "the disk is full" });
  assert.deepEqual(lamp().slice(0, 2), ["Não foi possível gravar", "O disco está cheio."]);
  await tell(on(HUDDLE));
  await tell({ kind: "failed", id: HUDDLE.id, what: "the disk is full" });
  assert.deepEqual(lamp().slice(0, 2), ["A gravação parou", "O disco está cheio. O que já foi gravado está salvo."]);
});

it("goes quiet when its window is closed, where the app goes on without it", async () => {
  await open(HUDDLE, { recording: { ...opened.recording, tracks: [track("sound", "sound")] }, files: ["a"] });
  player.play();
  assert.equal(player.paused, false);
  await tell({ kind: "hidden" });
  assert.equal(player.paused, true);
});

// ---- a huddle among the recordings
it("says in the lists that a recording is a huddle, and has its hour first when it has no name", async () => {
  answers.recordings = [HUDDLE, { ...HUDDLE, id: "20261222T143000Z-slack-huddle", title: "Deploy" }, CALL];
  const says = (list) => all(`${list} .l1`).map((line) => ["b", "span"].map((part) => words(line.querySelector(part))));
  const who = "Ana, você e Outros";
  await tab("library");
  assert.deepEqual(says("#days"), [["11:20", `Huddle do Slack · ${who}`], ["Deploy", `Huddle do Slack · 11:20 · ${who}`], ["Weekly", `10:30 · ${who}`]]);
  await tab("home");
  assert.deepEqual(says("#recent"), [["Hoje, 11:20", `Huddle do Slack · ${who}`], ["Deploy", `Huddle do Slack · Hoje, 11:20 · ${who}`], ["Weekly", `Hoje, 10:30 · ${who}`]]);
});

it("has the faces of who spoke where there is no camera, in a huddle and in a call", async () => {
  // jsdom reads no video: the picture of one with a camera does not come.
  answers.recordings = [HUDDLE, CALL, { ...item("20261221T103000Z-slack-huddle"), people: ["Caio Reis", "Davi", "Eva", "Fábio"] }, WITH_CAMERA];
  answers.recording = ({ id }) => ({ ...opened, transcript: { lines: id.startsWith("20261221") ? [] : LINES } });
  await tab("library");
  const faces = () => all("#days .rc").map((row) => [...row.querySelectorAll(".avs .av")]);
  assert.deepEqual(faces().map((some) => some.map((face) => face.title || words(face))), [["Ana Lima", "Você", "Outros"], ["Ana Lima", "Você", "Outros"], ["Caio Reis", "Davi", "+2"], []]);
  assert.equal(all("#days .rc .avs:not([aria-hidden=true])").length, 0, "whose names are said beside them");
  const before = faces().flat();
  await tell({ kind: "video", id: HUDDLE.id, video: { is: "making", share: 3 } });
  assert.ok(faces().flat().every((face, i) => face === before[i]), "and they stay under the pointer while something else changes");

  for (const one of [HUDDLE, CALL]) {
    await open(one, {});
    assert.deepEqual(all("#mosaic .none .av").map((face) => face.title), ["Ana Lima", "Você", "Outros"]);
    $("#back").click();
  }
});

it("says on its page that it is a huddle, and does not count the ones without a name as one person", async () => {
  const says = () => ["#rec-title", "#rec-kind", "#rec-when"].map(text);
  await open(HUDDLE, {});
  assert.deepEqual([says(), $("#rec-who .cnt"), all("#rec-who .av").length], [["Huddle do Slack", "", "Hoje, 11:20"], null, 3]);
  $("#back").click();
  await open({ ...HUDDLE, title: "Deploy" }, {});
  assert.deepEqual(says(), ["Deploy", "Huddle do Slack", "Hoje, 11:20"]);
  $("#back").click();
  await open(CALL, {});
  assert.deepEqual([says(), text("#rec-who .cnt")], [["Weekly", "", "Hoje, 10:30"], "3 pessoas falaram"]);
  $("#back").click();
  await open({ ...CALL, title: "" }, {});
  assert.match(says().join("|"), /^\D+, \d+ de \D+, 10:30\|\|$/, "and a call without a name is no huddle");
});

it("has the new name in the lists as soon as somebody gives it", async () => {
  const row = () => ["b", "span"].map((part) => words($(`#days .l1 ${part}`)));
  answers.rename = ({ title }) => { answers.recordings = answers.recordings.map((one) => ({ ...one, title })); };
  for (const [one, kind] of [[HUDDLE, "Huddle do Slack · 11:20"], [CALL, "10:30"]]) {
    await open({ ...one, title: "" }, {});
    const title = $("#rec-title");
    title.focus();
    title.textContent = "Deploy";
    title.blur();
    await settled();
    assert.deepEqual(asked.find(([what]) => what === "rename"), ["rename", { id: one.id, title: "Deploy" }]);
    await tell({ kind: "video", id: one.id, video: { is: "making", share: 3 } });
    assert.equal(text("#rec-title"), "Deploy", "its page stays open");
    $("#back").click();
    assert.deepEqual(row(), ["Deploy", `${kind} · Ana, você e Outros`]);
    asked.length = 0;
  }
});

it("keeps a new name in the lists, and off the page of another one, when the user leaves before the app answers", async () => {
  const title = $("#rec-title");
  const ways = {
    back: () => $("#back").click(),
    tab: () => $("[role=tab][data-tab=library]").click(),
    another: () => { $("#back").click(); all("#days .rc")[1].click(); },
  };
  for (const isKept of [true, false])
    for (const [way, leave] of Object.entries(ways)) {
      let answer;
      const answered = new Promise((done) => { answer = done; });
      answers.rename = async ({ id, title }) => {
        await answered;
        if (!isKept) throw "the disk is full";
        answers.recordings = answers.recordings.map((one) => (one.id === id ? { ...one, title } : one));
      };
      Object.assign(answers, { recordings: [HUDDLE, CALL], recording: opened });
      await tab("home");
      await tab("library");
      all("#days .rc")[0].click();
      await settled();
      title.focus();
      title.textContent = "Deploy";
      title.blur();
      leave();
      await settled();
      answer();
      await settled();
      if (way === "another") assert.equal(words(title), "Weekly", "the page of another one has its own name");
      assert.deepEqual(all("#days .l1 b").map(words), [isKept ? "Deploy" : "11:20", "Weekly"], way);
      if (way === "another") $("#back").click();
    }
});

it("has the old name back on the page when the app could not keep the new one", async () => {
  answers.rename = async () => { throw "the disk is full"; };
  await open(CALL, {});
  const title = $("#rec-title");
  title.focus();
  title.textContent = "Deploy";
  title.blur();
  await settled();
  assert.equal(words(title), "Weekly");
  $("#back").click();
});

it("invites to click on a person only where there is one to click on", async () => {
  const invites = () => all("#lib-rec [title^='Clique numa pessoa']").map((e) => e.className);
  await open(HUDDLE, { recording: { ...opened.recording, tracks: [track("sound", "sound")] }, files: ["a"] });
  assert.deepEqual(invites(), []);
  $("#back").click();
  await open(CALL, { recording: { ...opened.recording, tracks: [track("sound", "sound"), track("camera-00", "camera")] }, files: ["a", "b"] });
  assert.deepEqual(invites(), ["cell"]);
});

it("says in the user's language what went wrong in a huddle", async () => {
  const problems = [
    "Slack did not show the user as speaking in all they said.",
    "Nothing was heard of the others.",
    "Nothing was heard of the microphone.",
    "Slack's window could not be read, so nobody has a name here.",
    "What was said could not be written down.",
    "The two sides are not one sound yet: there is no ffmpeg on this computer.",
    "The two sides are not one sound yet: own.pcm is empty.",
  ];
  await open(HUDDLE, { recording: { ...opened.recording, problems } });
  const notes = all("#notes-list div").map(words);
  assert.match(notes[0], /fica fora do que você baixa, copia ou envia, porque você podia estar no mudo\. Aqui está tudo\..* deixe a janela do huddle aberta e confira em Ajustes/);
  assert.match(notes[1], /^Não se ouviu nada dos outros\. .* pode ouvir o Slack\.$/);
  assert.match(notes[2], /^Não se ouviu nada do seu microfone\. .* pode usar o microfone\.$/);
  assert.match(notes[3], /ninguém tem nome aqui\. .* pode ler essa janela\.$/);
  assert.equal(notes[4], "Não foi possível escrever o que foi dito. Ainda dá para ouvir.");
  assert.equal(notes[5], "O som deste huddle ainda não está pronto. Falta o ffmpeg. No Terminal: brew install ffmpeg. O app tenta de novo sozinho.");
  assert.equal(notes[6], "O som deste huddle ainda não está pronto. Own.pcm is empty. O app tenta de novo sozinho.");
  assert.equal(notes.length, 7);
});

it("offers to send a huddle, and not the next one by itself", async () => {
  await open(HUDDLE, {});
  $("#send").click();
  assert.deepEqual([isInSight($("#post-now")), isInSight($("#post-then"))], [true, false]);
  $("#back").click();
  await open(CALL, {});
  $("#send").click();
  assert.deepEqual([isInSight($("#post-now")), isInSight($("#post-then"))], [true, true]);
});

it("shows how a recording was sent as soon as its page is opened, and nothing of that on the next page", async () => {
  const sent = { channel: DAILY.id, name: "daily", transcript: false, asked_at: now, state: { is: "sent", at: now - 5 * MINUTE }, progress: { limit: 0, parts: 0, posted: 0, until: 0 }, tries: 0, doing: null };
  await open(HUDDLE, { deliveries: [sent] });
  assert.equal(isInSight($("#post")), true);
  await open(CALL, {});
  assert.equal(isInSight($("#post")), false);
});

it("does not take a huddle without a name for a meeting without one", async () => {
  const meeting = { title: "", start: now - 60 * MINUTE, end: now - 10 * MINUTE, code: null, people: [], ways: [] };
  const recorded = async (one, title) => {
    answers.recordings = [{ ...one, title }];
    answers.agenda = { ...first.agenda, meetings: [{ ...meeting, title }] };
    await tab("home");
    await tell({ kind: "agenda" });
    return $("#home .day .pill") !== null;
  };
  assert.equal(await recorded(HUDDLE, ""), false);
  assert.equal(await recorded(HUDDLE, "Deploy"), true, "but one that somebody named after it");
});
