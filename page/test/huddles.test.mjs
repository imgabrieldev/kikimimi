// What the screens say of Slack's huddles, and what they ask for them, in jsdom. How one comes in from hex's folder is
// the core's: tests/huddles.rs.
import assert from "node:assert/strict";
import { beforeEach, it, mock } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const MINUTE = 60_000;
// Far from midnight, whenever this runs.
const now = new Date().setHours(12, 0, 0, 0);
mock.timers.enable({ apis: ["Date"], now });
const HOME = { id: 1, service: "google", name: "Bia Souza", address: "bia@example.com", is: "connected", read_at: now };
const book = (...accounts) => ({ accounts, signing_in: null, waits_for: null, call: null });
const NOT_SET_UP = { there: false, open: false, records: false, ends: false, stuck: 0, failed: 0, why: null };
const SET_UP = { ...NOT_SET_UP, there: true, open: true, records: true, ends: true };
const settings = { own_name: "", record_automatically: true, huddles: true, backup_folder: "", caption_language: "pt-BR", look: "system", language: null };

const line = (speaker, start, end, text) => ({ speaker, is_self: speaker === "Bia", start, end, text });
const LINES = [line("Ana Lima", 1000, 9000, "Oi."), line("Bia", 10_000, 14_000, "Oi, Ana."), line("Outros", 15_000, 17_000, "Bom dia.")];
const item = (id, more) => ({ id, code: "slack-huddle", title: "", started_at: now - 40 * MINUTE, duration: 25 * MINUTE, people: [], first_words: "Oi.", bytes: 30, cover: null, video: { is: "none" }, ...more });
const HUDDLE = item("20261223T143000Z-slack-huddle");
const CALL = item("20261223T103000Z-abc-defg-hij", { code: "abc-defg-hij", title: "Weekly", started_at: now - 90 * MINUTE });
const WITH_CAMERA = { ...CALL, id: "20261222T103000Z-abc-defg-hij", cover: "cover" };
const DAILY = { id: "discord-1", service: "discord", name: "daily", team: "", private: false, limit: 1e7 };
const track = (name, media) => ({ name, media, mime: "video/mp4", offset: 0, end: 25 * MINUTE, bytes: 10 });
const opened = { recording: { duration: 25 * MINUTE, problems: [], tracks: [], tiles: [] }, transcript: { lines: LINES }, files: [], deliveries: [] };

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
/** Where the screens went last. */
let at = "";
window.HTMLElement.prototype.scrollIntoView = function () { at = this.id; };
await import(new URL("app.js", UI));

const $ = (selector) => document.querySelector(selector);
const all = (selector) => [...document.querySelectorAll(selector)];
const words = (e) => e.textContent.replace(/\s+/g, " ").trim();
const text = (selector) => words($(selector));
const isInSight = (e) => !e.closest("[hidden]");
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
/** What the screens show when hex is like this. */
const shown = async (huddles) => {
  answers.huddles = huddles;
  await tell({ kind: "huddles" });
};
/** Opens a recording that has these too. */
const open = async (one, more) => {
  Object.assign(answers, { recordings: [one], recording: { ...opened, ...more } });
  await tab("home");
  await tab("library");
  $("#days .rc").click();
  await settled();
};
await settled();
const before = text("#side .slack");
tellFirst(SET_UP);
await settled();
const after = text("#side .slack");

beforeEach(async () => {
  Object.assign(answers, first);
  if (!$("#lamp-k").hidden) $("#lamp-k").click();
  if (!$("#lib-rec").hidden) $("#back").click();
  await tab("settings");
  await tab("home");
  await tell({ kind: "accounts" });
  asked.length = 0;
});

// ---- Slack among the accounts
it("does not say that huddles are not recorded before it knows how that is", () => {
  assert.deepEqual([before, after], ["Slack", "SlackHuddles são gravados"]);
});

it("has Slack beside the accounts, and says whether its huddles are recorded", async () => {
  const slack = () => all("#side .ac, #accounts .acc").filter((row) => words(row.querySelector("b")) === "Slack").map((row) => words(row.querySelector("small")));
  const yet = "Huddles ainda não são gravados";
  assert.deepEqual(slack(), [yet, yet]);
  for (const missing of ["there", "records"]) {
    await shown({ ...SET_UP, [missing]: false });
    assert.deepEqual(slack(), [yet, yet], `while only "${missing}" is missing`);
  }
  await shown(SET_UP);
  assert.deepEqual(slack(), ["Huddles são gravados", "Huddles são gravados"]);
  answers.settings = { ...settings, huddles: false };
  await tab("settings");
  assert.deepEqual(slack(), ["Huddles ficam no hex"], "in the settings alone for who wants none here");
  await shown(NOT_SET_UP);
  assert.deepEqual(slack(), [yet], "there is no hex for them to stay in");
  answers.settings = settings;
  await tab("settings");
  assert.equal(slack().length, 2);
});

it("says in red what keeps huddles out or lets them go on for hours", async () => {
  const says = () => all("#side .slack small, #accounts .slack small").map((is) => [words(is), is.classList.contains("bad")]);
  const both = (...one) => [one, one];
  await shown({ ...SET_UP, open: false });
  assert.deepEqual(says(), both("Huddles não são gravados: o hex está fechado", true));
  await shown({ ...SET_UP, ends: false });
  assert.deepEqual(says(), both("Huddles são gravados, mas o hex não para sozinho", true));
  await shown({ ...SET_UP, stuck: 1 });
  assert.deepEqual(says(), both("1 huddle não chegou", true));
  await shown({ ...SET_UP, stuck: 1, failed: 2, why: { kind: "disk_full" } });
  assert.deepEqual(says(), both("3 huddles não chegaram", true));
  await tab("settings");
  assert.equal(isInSight($("#huddles-ready")), false, "nothing promises them beside that");
  await shown(SET_UP);
  assert.deepEqual([says(), isInSight($("#huddles-ready"))], [both("Huddles são gravados", false), true]);
  await shown({ ...SET_UP, records: false, failed: 1, why: { kind: "no_tool" } });
  assert.deepEqual(says(), both("1 huddle não chegou", true), "hex asked, and the user said yes");
  await shown(NOT_SET_UP);
  assert.deepEqual(says(), both("Huddles ainda não são gravados", false), "nobody has to want them");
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
  await shown(SET_UP);
  assert.equal(words(setUp), "Ver como está", "when nothing is left to do");
});

// ---- what is left to do
it("shows which steps are done, to the eyes and to the ears, and no steps when all are", async () => {
  const done = () => all("#huddles-steps li").map((step) => step.classList.contains("done") && isInSight(step.querySelector("[role=img][aria-label=Feito]")));
  const seen = () => ["#huddles-steps", "#get-hex", "#huddles-ready"].map((part) => isInSight($(part)));
  await tab("settings");
  assert.deepEqual([done(), seen()], [[false, false, false], [true, true, false]]);
  await shown({ ...NOT_SET_UP, there: true });
  assert.deepEqual([done(), seen()], [[true, false, false], [true, false, false]], "hex is here, and is not to be got again");
  await shown({ ...SET_UP, records: false });
  assert.deepEqual(done(), [true, false, true]);
  await shown({ ...SET_UP, ends: false });
  assert.deepEqual([done(), seen()], [[true, true, false], [true, false, false]], "and one that goes on for hours is not set up");
  await shown(SET_UP);
  assert.deepEqual(seen(), [false, false, true]);
  assert.match(text("#huddles-ready"), /^Cada huddle é gravado e aparece em Gravações .* o hex precisa estar aberto\. .* abrir junto com o Mac\.$/);
  for (const unseen of [/Parakeet v3/, /Acessibilidade/]) {
    const hint = all("#huddles-card p, #huddles-card li").filter((e) => unseen.test(e.textContent));
    assert.deepEqual(hint.map((e) => [e.localName, isInSight(e)]), [["p", true]], "what nobody can see done is not a step");
  }
});

it("says that no huddle is recorded while hex is closed, and what to do", async () => {
  await tab("settings");
  await shown({ ...SET_UP, open: false });
  assert.equal(text("#huddles-ready"), "O hex está fechado, então nenhum huddle é gravado agora. Abra o hex. Nos ajustes dele dá para abrir junto com o Mac.");
  assert.deepEqual([isInSight($("#huddles-ready")), isInSight($("#huddles-steps"))], [true, false], "nothing is to be set up again");
  await shown({ ...SET_UP, open: false, stuck: 1 });
  assert.equal(isInSight($("#huddles-ready")), true, "whatever else went wrong");
  const inSight = () => [isInSight($("#huddles-ready")), isInSight($("#huddles-steps"))];
  await shown({ ...SET_UP, open: false, ends: false });
  assert.deepEqual([inSight(), text("#huddles-ready").slice(0, 20)], [[true, true], "O hex está fechado, "], "beside what is left to do");
  await shown({ ...SET_UP, open: false, records: false });
  assert.deepEqual([inSight(), text("#side .slack small")], [[false, true], "Huddles ainda não são gravados"], "opening it is not enough");
  answers.settings = { ...settings, huddles: false };
  await tab("settings");
  await shown({ ...SET_UP, open: false, ends: false });
  assert.deepEqual(inSight(), [false, true], "who wants none here loses none");
});

it("opens hex's page", async () => {
  $("#get-hex").click();
  assert.deepEqual(asked, [["get-hex", null]]);
});

it("lets the user keep the huddles out, and says that they are", async () => {
  answers.huddles = { ...SET_UP, stuck: 1, failed: 1, why: { kind: "disk_full" } };
  await tab("settings");
  const on = () => $("#huddles-on").getAttribute("aria-checked");
  assert.deepEqual([on(), isInSight($("#huddles-stuck")), isInSight($("#huddles-failed"))], ["true", true, true]);
  $("#huddles-on").click();
  await settled();
  assert.deepEqual(asked.find(([what]) => what === "save-settings"), ["save-settings", { ...settings, huddles: false }]);
  assert.deepEqual([on(), text("#accounts .slack small"), $("#side .slack")], ["false", "Huddles ficam no hex", null]);
  assert.equal(text("#huddles-ready"), "Enquanto a opção abaixo estiver desligada, os huddles que o hex grava ficam só lá.");
  assert.deepEqual([isInSight($("#huddles-stuck")), isInSight($("#huddles-failed"))], [false, false], "nobody waits for them");
  $("#huddles-on").click();
  await settled();
  assert.deepEqual([on(), answers.settings.huddles, text("#side .slack small")], ["true", true, "2 huddles não chegaram"]);
});

it("says how many huddles did not come in and why, and tries them again", async () => {
  const says = () => ["#huddles-stuck", "#huddles-why"].map((line) => isInSight($(line)) && text(line));
  await tab("settings");
  assert.deepEqual(says(), [false, false]);
  await shown({ ...SET_UP, stuck: 1, failed: 1, why: { kind: "no_tool" } });
  const later = " O que ele não terminou chega depois de um dia, do jeito que está, se tiver algum som e o hex estiver aberto. O resto fica no hex, que joga fora depois de uma semana, se você não mudar isso nos ajustes dele.";
  assert.deepEqual(says(), ["O hex não terminou 1 huddle, ou escreveu de um jeito que o Kikimimi não entende." + later, "Não foi possível trazer 1 huddle. Falta o ffmpeg. No Terminal: brew install ffmpeg."]);
  await shown({ ...SET_UP, stuck: 2, failed: 3, why: { kind: "other", said: "hex wrote its text in a way that is not known here" } });
  assert.deepEqual(says(), ["O hex não terminou 2 huddles, ou escreveu de um jeito que o Kikimimi não entende." + later, "Não foi possível trazer 3 huddles. O hex escreveu o texto de um jeito que o Kikimimi não entende."]);
  asked.length = 0;
  answers["bring-huddles"] = () => { answers.huddles = SET_UP; };
  $("#huddles-again").click();
  assert.equal($("#huddles-again").disabled, true, "once");
  await settled();
  assert.deepEqual(asked, [["bring-huddles", null], ["huddles", null]]);
  assert.deepEqual([says(), $("#huddles-again").disabled], [[false, false], false]);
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
    assert.equal(text("#side .slack small"), answers.huddles === SET_UP ? "Huddles são gravados" : "Huddles ainda não são gravados");
    return count("huddles") - before;
  };
  assert.equal(await reads(() => window.dispatchEvent(new window.Event("focus"))), 1, "the user comes back from hex");
  assert.equal(await reads(() => tell({ kind: "huddles" })), 1);
  assert.equal(await reads(() => tell({ kind: "huddle", id: HUDDLE.id })), 1);
  assert.deepEqual([$("#side .slack") === row, row.querySelector("b").firstChild === name, document.activeElement === row], [true, true, true]);
  assert.equal(await reads(() => tab("settings")), 1);
});

it("has all its other screens in front of an app that knows nothing of huddles", async () => {
  answers.huddles = () => Promise.reject("there is no answer to huddles");
  answers.settings = { ...settings, huddles: undefined };
  await tell({ kind: "huddles" });
  await tab("settings");
  assert.deepEqual([$("#huddles-on").getAttribute("aria-checked"), $("#auto").getAttribute("aria-checked")], ["true", "true"]);
  await tab("home");
  assert.deepEqual([text("#side .slack small"), all("#recent .rc").length], ["Huddles ainda não são gravados", 2]);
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

  await open(HUDDLE, {});
  assert.deepEqual(all("#mosaic .none .av").map((face) => face.title), ["Ana Lima", "Você", "Outros"]);
  assert.match(text("#mosaic .none"), /Nenhuma câmera nesta gravação, só o som\.$/);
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

it("says that a huddle has no transcript in words that are true of one", async () => {
  await open(HUDDLE, { transcript: { lines: [] } });
  assert.deepEqual([isInSight($("#no-lines")), text("#no-lines")], [true, "Este huddle não tem transcrição: o hex não escreveu nada do que foi dito."]);
  $("#back").click();
  await open(CALL, { transcript: { lines: [] } });
  assert.deepEqual([isInSight($("#no-lines")), text("#no-lines")], [true, "Esta gravação não tem transcrição: nenhuma legenda do Meet foi lida nesta chamada."]);
});

it("says in the user's language what went wrong in a huddle", async () => {
  const problems = [
    "Slack did not show the user as speaking in all they said.",
    "hex heard nothing of the others for a while.",
    "hex heard nothing of the microphone for a while.",
    "hex did not finish this huddle.",
    "Another call was recorded at the same time, and can be in this sound.",
    "hex could not turn all of the sound into text.",
  ];
  await open(HUDDLE, { recording: { ...opened.recording, problems } });
  const notes = all("#notes-list div").map(words);
  assert.match(notes[0], /fica fora do que você baixa, copia ou envia, porque você podia estar no mudo\. Aqui está tudo\..* a janela do huddle à vista .* Acessibilidade\.$/);
  assert.match(notes[1], /nada dos outros\. Se eles falaram, libere a gravação do som do Mac para o hex em Ajustes do Sistema\.$/);
  assert.match(notes[2], /nada do seu microfone\. Se você falou, libere o microfone para o hex em Ajustes do Sistema\.$/);
  assert.match(notes[3], /^O hex não terminou este huddle\./);
  assert.match(notes[4], /^Outra chamada foi gravada ao mesmo tempo/);
  assert.match(notes[5], /^O hex não conseguiu passar todo o som para texto\./);
  assert.equal(notes.length, 6);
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

// ---- one that comes in
it("says that a huddle came in, with the way to it, and marks it as new", async () => {
  answers.recordings = [CALL];
  await tab("home");
  assert.equal(all("#recent .rc").length, 1);
  answers.recordings = [HUDDLE, CALL];
  await tell({ kind: "huddle", id: HUDDLE.id });
  assert.deepEqual([text("#lamp-b"), text("#lamp-k")], ["Chegou um huddle", "Ver em Gravações"]);
  assert.deepEqual(all("#recent .tag").map(isInSight), [true, false]);
  $("#lamp-k").click();
  await settled();
  assert.deepEqual([document.body.dataset.tab, text("#rec-title"), text("#lamp-b")], ["library", "Huddle do Slack", "Não está gravando"]);
});

it("has a huddle that comes in during a call in the list, and says nothing of it", async () => {
  const [before, after] = [{ ...HUDDLE, id: "20261224T143000Z-slack-huddle" }, { ...HUDDLE, id: "20261225T143000Z-slack-huddle" }];
  await tell({ kind: "recording", id: CALL.id, since: now, title: "" });
  answers.recordings = [before, HUDDLE, CALL];
  await tell({ kind: "huddle", id: before.id });
  assert.match(text("#lamp-b"), /^Gravando/);
  assert.deepEqual([all("#recent .rc").length, isInSight($("#recent .tag"))], [3, false]);
  await tell({ kind: "saving" });
  answers.recordings = [after, before, HUDDLE, CALL];
  await tell({ kind: "huddle", id: after.id });
  assert.deepEqual([text("#lamp-b"), all("#recent .rc").length], ["Salvando", 4], "nor while the call is saved");
  await tell({ kind: "saved", id: CALL.id });
});
