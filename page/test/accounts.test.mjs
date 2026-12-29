// What the screens show of the accounts, and what they ask with them, in jsdom. How an account is read, and with which
// one a call opens, is the core's: tests/accounts.rs.
import assert from "node:assert/strict";
import { beforeEach, it, mock } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const MINUTE = 60_000;
// Far from midnight, whenever this runs.
const now = new Date().setHours(12, 0, 0, 0);
mock.timers.enable({ apis: ["Date"], now });
const HOME = { id: 1, service: "google", name: "Bia Souza", address: "bia@example.com", is: "connected", read_at: now };
const WORK = { ...HOME, id: 2, address: "bia@example.org" };
const people = ["Ana Lima", "Caio Reis"];
const daily = { title: "Daily", start: now + 10 * MINUTE, end: now + 40 * MINUTE, code: "abc-defg-hij", people, ways: [{ account: 1, card: null }] };
const read = (...meetings) => ({ state: "read", from: "meet", at: now, meetings, can_connect: false });
const book = (accounts, more) => ({ accounts, signing_in: null, waits_for: null, call: null, ...more });

const answers = {
  state: { now: null, in_call: false, goes_to: null },
  window: { wide: true, pad: 0, seq: 1, tab: "home" },
  settings: { own_name: "", record_automatically: true, huddles: true, backup_folder: "", caption_language: "pt-BR", look: "system", language: null },
  "save-settings": (settings) => { answers.settings = settings; },
  recordings: [],
  recording: { recording: { duration: 25 * MINUTE, problems: [], tracks: [], tiles: [] }, transcript: { lines: [] }, files: [], faces: [], screens: [], deliveries: [] },
  sending: { can_make: true, channels: [], meetings: [] },
  drives: [],
  huddles: { can: true, slack: true, sound: "given", microphone: "given", names: "given", picture: "given", words: { is: "ready", megabytes: 0 } },
  accounts: book([HOME]),
  agenda: read(daily),
};
const { window, document, asked } = openScreens("pt-BR", answers);
window.HTMLMediaElement.prototype.load = window.HTMLMediaElement.prototype.pause = () => {};
const yesterday = now - 24 * 60 * MINUTE;
/** What the screens do again and again, without anybody saying anything. */
const again = [];
const every = globalThis.setInterval;
globalThis.setInterval = (act, ms) => { again.push(act); return every(act, ms); };

const $ = (selector) => document.querySelector(selector);
const words = (e) => e.textContent.replace(/\s+/g, " ").trim();
const text = (selector) => words($(selector));
const settled = () => new Promise((done) => setTimeout(done, 20));
const choose = (select, value) => {
  select.value = value;
  select.dispatchEvent(new window.Event("change"));
};
/** Before the app has said what the settings are: who stands beside the screens when it tells of huddles, and what is
 * saved when one of them is changed. */
let early, saved;
const { settings } = answers;
answers.settings = async () => {
  answers.settings = settings;
  window.__shell.on({ kind: "transcription" });
  await settled();
  early = [...document.querySelectorAll("#side b")].map(words);
  choose($("#look"), "light");
  await settled();
  saved = asked.findLast(([what]) => what === "save-settings")[1];
  answers.settings = settings;
  return settings;
};
await import(new URL("app.js", UI));

/** What can be seen of a tab when it is in front, whichever is. */
const inSight = (selector) => [...document.querySelectorAll(selector)].filter((e) => !e.closest("[hidden]:not(section)"));
const buttons = (selector) => inSight(`${selector} button`).map(words);
const button = (selector, says) => inSight(`${selector} button`).find((b) => words(b) === says);
/** What the screens show when the app says this of the accounts and of the day. */
const shown = async (accounts, agenda = answers.agenda) => {
  Object.assign(answers, { accounts, agenda });
  window.__shell.on({ kind: "accounts" });
  await settled();
};
await settled();

beforeEach(async () => {
  await shown(book([HOME]), read(daily));
  // What a calendar said is not asked for again when an account changes.
  window.__shell.on({ kind: "agenda" });
  await settled();
  asked.length = 0;
});

it("says nothing of whose a meeting is while there is one account", async () => {
  assert.match(text("#home .day"), /^12:10DailyEm 10 min, até 12:40Será gravada/);
  assert.equal($("#home .day select"), null);
  assert.equal($("#call-as").hidden, true);
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["open", { link: "abc-defg-hij", account: 1 }]], "with the account that has it");
  await settled();
  assert.equal(document.body.dataset.tab, "call");
});

it("joins what a calendar knows with the account that has it too, or lets the app pick one", async () => {
  await shown(book([HOME, WORK]));
  const joins = async (agenda) => {
    answers.agenda = agenda;
    window.__shell.on({ kind: "agenda" });
    await settled();
    asked.length = 0;
    button("#home .day", "Entrar").click();
    return [...asked];
  };
  assert.deepEqual(await joins({ ...read({ ...daily, ways: [{ account: 2, card: null }] }), from: "calendar" }), [["open", { link: "abc-defg-hij", account: 2 }]]);
  assert.deepEqual(await joins({ ...read({ ...daily, ways: [] }), from: "calendar" }), [["open", { link: "abc-defg-hij", account: undefined }]]);
  assert.deepEqual(await joins({ ...read({ ...daily, ways: [{ account: 3, card: null }] }), from: "calendar" }), [["open", { link: "abc-defg-hij", account: undefined }]], "nor with one that is gone");
  // It is of one of the accounts, and has nothing of the others.
  await shown(book([HOME, { ...WORK, is: "signed_out" }]));
  assert.match(text("#home .day"), /bia@example\.org está desconectada, e as reuniões dela podem faltar aqui/);
  await shown(book([{ ...HOME, is: "silent" }]));
  assert.equal($("#home .day .foot"), null, "of the only one it has them all");
  await joins(read(daily));
});

it("lets the user say with which account they join what more than one has", async () => {
  const both = { ...daily, ways: [{ account: 1, card: null }, { account: 2, card: null }] };
  const later = { ...daily, title: "Só do trabalho", code: null, start: now + 60 * MINUTE, end: now + 90 * MINUTE, ways: [{ account: 2, card: "card-2" }] };
  await shown(book([HOME, WORK]), read(both, later));
  const [pick, ...more] = document.querySelectorAll("#home .day select");
  assert.deepEqual([pick.value, more.length, pick.getAttribute("aria-label")], ["1", 0, "Conta para entrar"]);
  assert.match(words(document.querySelectorAll("#home .m")[1]), /Só do trabalhoAna e Caio · bia@example\.org/, "and says whose the others are");
  choose(pick, "2");
  await shown(book([HOME, WORK]), read(both, later));
  assert.equal($("#home .day select").value, "2", "which holds when the day is read again");
  asked.length = 0;
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["open", { link: "abc-defg-hij", account: 2 }]]);
  await shown(book([{ ...HOME, is: "leaving" }, WORK]), read({ ...both, title: "Outra" }));
  assert.equal($("#home .day select"), null);
  asked.length = 0;
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["open", { link: "abc-defg-hij", account: 2 }]], "not one that is being removed");

  // A card opens only on the page of the account that shows it.
  const byCard = { ...both, title: "Sem código", code: null, ways: [{ account: 1, card: "card-1" }, { account: 2, card: "card-2" }] };
  await shown(book([HOME, WORK]), read(byCard));
  asked.length = 0;
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["join", { account: 1, card: "card-1" }]]);
  await shown(book([{ ...HOME, is: "signed_out" }, WORK]), read(byCard));
  asked.length = 0;
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["join", { account: 2, card: "card-2" }]], "not the one that has to sign in first");
  await shown(book([{ ...HOME, is: "signing_in" }, WORK]), read(byCard));
  assert.equal($("#home .day select").value, "2", "nor the one that does it just now");
  await shown(book([HOME, WORK]), read(byCard));
  choose($("#home .day select"), "2");
  asked.length = 0;
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["join", { account: 2, card: "card-2" }]], "and the one that was chosen");

  // Who it is signed in again as somebody new, and has another number.
  const again = { ...WORK, id: 3 };
  await shown(book([HOME, again]), read({ ...byCard, ways: [byCard.ways[0], { account: 3, card: "card-3" }] }));
  assert.deepEqual([$("#home .day select").value, $("#home .day select").selectedOptions.length], ["1", 1], "and none that is gone");
  asked.length = 0;
  button("#home .day", "Entrar").click();
  assert.deepEqual(asked, [["join", { account: 1, card: "card-1" }]], "it opens with the one that is shown");

  await shown(book([HOME, WORK]), read({ ...both, start: now - 60 * MINUTE, end: now - 30 * MINUTE }));
  assert.equal($("#home .day select"), null, "nobody joins one that is over");
  assert.match(text("#home .m small"), /^Ana e Caio · bia@example\.com, bia@example\.org$/);
});

it("says why there are no meetings to show, and what helps", async () => {
  const says = async (accounts, agenda) => {
    await shown(book(accounts), agenda);
    asked.length = 0;
    $("#home .day .gbtn")?.click();
    return [text("#home .day .quiet"), ...buttons("#home .day"), asked[0]];
  };
  assert.deepEqual(await says([], { state: "not_connected" }), ["Conecte sua conta do Google e as reuniões do dia aparecem aqui.", "Conectar", ["connect-account", null]]);
  assert.deepEqual(await says([{ ...HOME, is: "reading" }], { state: "reading" }), ["Procurando as reuniões de hoje…", undefined]);
  assert.deepEqual(await says([{ ...HOME, is: "waiting" }], { state: "waiting" }), ["As reuniões de hoje são lidas depois da chamada.", undefined]);
  const out = await says([HOME, { ...WORK, is: "signed_out" }], { state: "signed_out" });
  assert.deepEqual(out.slice(1), ["Entrar de novo", ["sign-in", { account: 2 }]]);
  const opened = await says([{ ...HOME, is: "signed_out" }, { ...WORK, is: "signing_in" }], { state: "signed_out" });
  assert.deepEqual(opened.slice(1), ["Entrar de novo", ["sign-in", { account: 2 }]], "the window that is there comes to the front");
  assert.deepEqual((await says([{ ...HOME, is: "silent" }], { state: "no_answer" })).slice(1), ["Tentar de novo", ["read-accounts", null]]);
  assert.deepEqual(await says([HOME], read()), ["Não encontrei reuniões de hoje na página do Meet.", "Conferir no Meet", ["meet-page", null]]);
  assert.deepEqual(await says([HOME], { ...read(daily), at: yesterday }), ["Procurando as reuniões de hoje…", undefined], "what a page showed yesterday is not today's");
  assert.deepEqual(await says([HOME, { ...WORK, is: "reading", read_at: yesterday }], read()), ["Procurando as reuniões de hoje…", undefined], "nor is it all that one of two shows");
  assert.equal($("#home .day .foot"), null, "which is said once");
  assert.deepEqual((await says([HOME, { ...WORK, is: "reading" }], read())).slice(1, 2), ["Conferir no Meet"], "which both did earlier today");
  // A calendar's own.
  assert.deepEqual(await says([HOME], { state: "refused" }), ["O Google pediu para você conectar a agenda de novo.", "Ver ajustes", ["tab", { tab: "settings" }]]);
  assert.equal(document.body.dataset.tab, "settings");
  assert.deepEqual((await says([HOME], { state: "unreachable" })).slice(1), ["Tentar de novo", ["agenda", null]]);
  assert.deepEqual(await says([HOME], { ...read(), from: "calendar" }), ["Nenhuma reunião hoje.", undefined]);
});

it("says under the day whose meetings may be missing from it", async () => {
  await shown(book([HOME, { ...WORK, is: "signed_out" }, { ...WORK, id: 3, address: "bia@example.net", is: "silent" }]));
  const lines = [...document.querySelectorAll("#agenda .day .foot")].map(words);
  assert.deepEqual(lines, ["bia@example.org está desconectada, e as reuniões dela podem faltar aqui. Entrar de novo", "bia@example.net não respondeu, e as reuniões dela podem faltar aqui. Tentar de novo"]);
  assert.equal($("#call .foot"), null, "the call's tab has only the next meeting");
  const past = { ...daily, start: now - 60 * MINUTE, end: now - 30 * MINUTE };
  await shown(book([HOME, { ...WORK, is: "signed_out" }]), read(past));
  assert.match(text("#call .day"), /^Nenhuma outra reunião hoje\.bia@example\.org está desconectada/, "and when there is none, why there may be one");
  await shown(book([HOME, { ...WORK, is: "silent" }]), read());
  assert.match(text("#call .day"), /^Não encontrei reuniões de hoje na página do Meet\.Conferir no Meetbia@example\.org não respondeu/);
  const missing = async (account, ...meetings) => {
    await shown(book([HOME, { ...WORK, ...account }]), read(...meetings));
    return [...document.querySelectorAll("#home .day .foot")].map(words);
  };
  assert.deepEqual(await missing({ is: "reading", read_at: null }, daily), ["bia@example.org ainda não foi lida, e as reuniões dela podem faltar aqui."]);
  assert.equal(text("#home .day b"), "Daily", "what the others have is there by then");
  assert.deepEqual(await missing({ is: "connected", read_at: yesterday }, daily), ["bia@example.org ainda não foi lida, e as reuniões dela podem faltar aqui."]);
  assert.deepEqual(await missing({ is: "waiting", read_at: yesterday }, daily), ["As reuniões de bia@example.org são lidas depois da chamada e podem faltar aqui."]);
  assert.deepEqual(await missing({ is: "signing_in" }, daily), ["bia@example.org está esperando você entrar, e as reuniões dela podem faltar aqui. Mostrar a janela"]);
  assert.deepEqual(await missing({ is: "leaving", read_at: null }, daily), []);
  assert.deepEqual(await missing({ is: "reading" }, daily), [], "it was read today already");
  assert.deepEqual(await missing({ is: "silent", reading: true }, daily), ["bia@example.org não respondeu, e as reuniões dela podem faltar aqui. Tentar de novo"]);
  assert.equal($("#home .day .foot button").disabled, true, "which the app is doing");
  const waits = { ...WORK, is: "waiting" };
  await shown(book([{ ...HOME, is: "waiting" }, { ...waits, read_at: null }]));
  assert.deepEqual([...document.querySelectorAll("#agenda .day .foot")].map(words), ["As reuniões de bia@example.org são lidas depois da chamada e podem faltar aqui."]);
  assert.deepEqual([text("#read-at"), $("#read-now").hidden], ["lidas às 12:00, e de novo depois da chamada", true], "nobody can be read now");
  await shown(book([HOME, waits]));
  assert.equal($("#read-now").hidden, false, "but for one that has no call");
  asked.length = 0;
  $("#read-now").click();
  assert.deepEqual(asked, [["read-accounts", null]]);
  await shown(book([HOME, { ...WORK, is: "reading", reading: true }]));
  assert.deepEqual([text("#read-at"), $("#read-now").hidden, $("#read-now").disabled], ["procurando reuniões…", false, true]);
  await shown(book([HOME, { ...WORK, is: "signed_out" }]));
  asked.length = 0;
  button("#agenda .foot", "Entrar de novo").click();
  assert.deepEqual(asked, [["sign-in", { account: 2 }]]);
});

it("has the next meeting in the call's tab, and no other", async () => {
  const past = { ...daily, title: "Já foi", start: now - 60 * MINUTE, end: now - 30 * MINUTE };
  await shown(book([HOME]), read(past, daily, { ...daily, title: "Depois", start: now + 60 * MINUTE, end: now + 90 * MINUTE }));
  assert.equal(document.querySelectorAll("#home .m").length, 3);
  assert.deepEqual([...document.querySelectorAll("#call .m b")].map(words), ["Daily"]);
  await shown(book([HOME]), read(past));
  assert.equal(text("#call .day"), "Nenhuma outra reunião hoje.");
});

it("has the way into each of two meetings that are held at the same time", async () => {
  const at = (title, from, to) => ({ ...daily, title, code: null, start: now + from * MINUTE, end: now + to * MINUTE, ways: [{ account: 1, card: title }] });
  await shown(book([HOME, WORK]), read(at("Oficina", -60, 240), at("Cliente", 15, 45), at("Mais tarde", 16, 60)));
  for (const list of ["#home", "#agenda"]) assert.deepEqual([...document.querySelectorAll(`${list} .nx b`)].map(words), ["Oficina", "Cliente"], list);
  assert.deepEqual([...document.querySelectorAll("#call .m b")].map(words), ["Oficina", "Cliente"]);
  asked.length = 0;
  document.querySelectorAll("#call .day .btn")[1].click();
  assert.deepEqual(asked, [["join", { account: 1, card: "Cliente" }]]);
  await shown(book([HOME, WORK]), read(at("Cliente", 15, 45), at("Mais tarde", 16, 60)));
  assert.deepEqual([...document.querySelectorAll("#home .nx b")].map(words), ["Cliente"], "and into the next one alone before that");
});

it("has a meeting as many times as it is held", async () => {
  const again = (hours) => ({ ...daily, start: daily.start + hours * 60 * MINUTE, end: daily.end + hours * 60 * MINUTE });
  await shown(book([HOME]), read(daily, again(2), again(4)));
  assert.deepEqual([...document.querySelectorAll("#home .m time")].map(words), ["12:10", "14:10", "16:10"]);
});

it("says which meetings were recorded and which will be, and has no way into one that Meet gave none for", async () => {
  const past = { ...daily, title: "Já foi", start: now - 60 * MINUTE, end: now - 30 * MINUTE };
  const missed = { ...past, title: "Ninguém gravou", start: now - 3 * 60 * MINUTE, end: now - 2 * 60 * MINUTE };
  answers.recordings = [{ id: "20261223T143000Z-abc-defg-hij", title: "Já foi", code: daily.code, started_at: past.start + MINUTE, duration: 25 * MINUTE, people, first_words: "Oi.", bytes: 30, cover: null, video: { is: "none" }, words: { is: "none" } }];
  $("[role=tab][data-tab=home]").click();
  await settled();
  await shown(book([HOME]), read(missed, past, daily));
  const rows = () => [...document.querySelectorAll("#home .m")].map(words);
  assert.deepEqual(rows(), ["09:00Ninguém gravouAna e CaioALCR", "11:00Já foiAna e CaioGravada, 25 min", "12:10DailyEm 10 min, até 12:40Será gravadaALCREntrar"]);
  asked.length = 0;
  button("#home .day", "Gravada, 25 min").click();
  assert.equal(document.body.dataset.tab, "library");
  assert.deepEqual(asked.find(([what]) => what === "recording"), ["recording", { id: answers.recordings[0].id }]);
  await settled();

  $("#auto").click();
  await settled();
  await shown(book([HOME]), read({ ...daily, code: null }));
  assert.deepEqual(rows(), ["12:10DailyEm 10 min, até 12:40ALCR"]);
  await shown(book([HOME]), read(daily));
  assert.deepEqual(rows(), ["12:10DailyEm 10 min, até 12:40ALCREntrar"], "whoever records by hand is promised nothing");
  $("#auto").click();
  answers.recordings = [];
  await settled();
});

it("gives the call's tab to the call's page only while that is there", async () => {
  const on = () => document.body.classList.contains("onpage");
  assert.deepEqual([on(), $("#call-now").hidden], [false, true]);
  await shown(book([HOME], { call: { account: 1, shown: false } }));
  assert.deepEqual([on(), text("#call-says"), $("#call-now").hidden, $("#call-in").hidden], [false, "Abrindo a reunião…", false, true]);
  await shown(book([HOME], { call: { account: 1, shown: true } }));
  assert.equal(on(), true);
});

it("has the way to open another meeting where the user can reach it, whatever has the call's tab", async () => {
  const at = () => $("#join").closest("section[id]").id;
  assert.equal(at(), "call");
  await shown(book([HOME], { call: { account: 1, shown: false } }));
  assert.equal(at(), "call");
  $("#link").value = "https://meet.google.com/abc";
  await shown(book([HOME], { call: { account: 1, shown: true } }));
  assert.deepEqual([at(), $("#link").value], ["agenda", "https://meet.google.com/abc"], "the wrong one is there");
  await shown(book([HOME]));
  assert.equal(at(), "call");
  $("#link").value = "";
});

it("leads whoever has to sign in for a call back to where they do", async () => {
  await shown(book([HOME], { waits_for: 1, signing_in: 1 }));
  assert.deepEqual([text("#call-says"), $("#call-in").hidden], ["O que você abriu aparece sozinho assim que você entrar na conta.", false]);
  asked.length = 0;
  $("#call-in").click();
  await shown(book([], { waits_for: 1 }));
  $("#call-in").click();
  assert.deepEqual(asked.filter(([what]) => /account|sign/.test(what) && what !== "accounts"), [["sign-in", { account: 1 }], ["connect-account", null]]);
});

it("goes to the call that waited for a sign-in when it opens, wherever the user is by then", async () => {
  const tab = () => document.body.dataset.tab;
  const goes = async (then) => {
    await shown(book([HOME], { waits_for: 1, signing_in: 1 }));
    $("[role=tab][data-tab=home]").click();
    asked.length = 0;
    await shown(book([HOME], then));
    return [tab(), asked.some(([what, data]) => what === "tab" && data.tab === "call")];
  };
  assert.deepEqual(await goes({}), ["home", false], "the user gave it up");
  assert.deepEqual(await goes({ call: { account: 1, shown: true } }), ["call", true], "and the app is told, which puts its page there");
  $("[role=tab][data-tab=home]").click();
  await shown(book([HOME], { call: { account: 1, shown: true } }));
  assert.equal(tab(), "home", "once");
});

it("says with which account a link opens, and lets the user pick another", async () => {
  const open = async () => {
    $("#link").value = "https://meet.google.com/abc-defg-hij";
    asked.length = 0;
    $("#join").dispatchEvent(new window.Event("submit", { cancelable: true }));
    $("#new-call").click();
    $("#meet-page").click();
    await settled();
    return asked.map(([what, { account }]) => [what, account]);
  };
  await shown(book([HOME, WORK]));
  assert.deepEqual([...$("#call-as").options].map(words), ["Com bia@example.com", "Com bia@example.org"]);
  assert.deepEqual(await open(), [["open", 1], ["new-call", 1], ["meet-page", 1]]);
  await shown(book([{ ...HOME, is: "signed_out" }, WORK]));
  assert.deepEqual((await open())[0], ["open", 2], "the first that can enter, while nobody picked");
  choose($("#call-as"), "1");
  await shown(book([{ ...HOME, is: "signed_out" }, { ...WORK, is: "reading" }]));
  assert.deepEqual((await open())[0], ["open", 1], "and what was picked holds");
  await shown(book([{ ...HOME, is: "leaving" }, WORK]));
  assert.deepEqual([$("#call-as").options.length, (await open())[0]], [1, ["open", 2]], "but not with one that is being removed");
  await shown(book([]));
  assert.deepEqual((await open())[0], ["open", null], "a guest");
  await shown(book([HOME, WORK]));
  choose($("#call-as"), "2");
});

it("lists the accounts beside the screens, and goes to where they are changed", async () => {
  const row = (e) => [...e.querySelectorAll("b, small")].map(words);
  await shown(book([HOME, { ...WORK, is: "signed_out" }, { ...HOME, id: 3, name: "", address: "", is: "reading" }]));
  assert.deepEqual([...document.querySelectorAll("#side .ac")].map(row), [["Bia Souza", "bia@example.com"], ["Bia Souza", "Desconectada"], ["Conta do Google", "Google"], ["Slack", "Huddles são gravados"]]);
  $("#side .ac").click();
  assert.equal(document.body.dataset.tab, "settings");
});

it("has Slack beside the accounts before it knows the settings, since huddles are recorded unless somebody says no", () => {
  assert.deepEqual(early, ["Bia Souza", "Slack"]);
});

it("keeps the other settings when one is changed before it knows them", () => {
  assert.deepEqual(saved, { ...settings, look: "light" });
});

it("says how each account is, and what can be done", async () => {
  const says = async (is, more) => {
    await shown(book([{ ...HOME, is, ...more }]));
    return [text("#accounts .acc small"), ...buttons("#accounts .acc:first-child")];
  };
  const helps = async (is, more) => {
    await says(is, more);
    asked.length = 0;
    inSight("#accounts .acc button")[0].click();
    return asked[0];
  };
  assert.deepEqual(await helps("signed_out"), ["sign-in", { account: 1 }]);
  assert.deepEqual(await helps("signing_in"), ["sign-in", { account: 1 }], "which brings the window to the front");
  assert.deepEqual(await helps("silent"), ["read-accounts", null]);
  assert.equal(await helps("silent", { reading: true }), undefined, "it is being read");
  assert.equal(text("#accounts .acc small"), "bia@example.com · procurando reuniões…");
  assert.deepEqual(await says("signed_out", { reading: true }), ["bia@example.com · Desconectada · reuniões lidas hoje às 12:00", "Entrar de novo", "Remover"]);
  assert.deepEqual(await says("connected"), ["bia@example.com · reuniões lidas hoje às 12:00", "Remover"]);
  assert.deepEqual(await says("connected", { read_at: null, name: "" }), ["", "Remover"]);
  assert.deepEqual(await says("reading"), ["bia@example.com · procurando reuniões…", "Remover"]);
  assert.deepEqual(await says("waiting"), ["bia@example.com · reuniões lidas hoje às 12:00", "Remover"]);
  assert.deepEqual(await says("waiting", { read_at: null }), ["bia@example.com · as reuniões são lidas depois da chamada", "Remover"]);
  assert.deepEqual(await says("signed_out", { read_at: null }), ["bia@example.com · Desconectada", "Entrar de novo", "Remover"]);
  assert.deepEqual(await says("silent"), ["bia@example.com · Não respondeu · reuniões lidas hoje às 12:00", "Tentar de novo", "Remover"], "how old what is shown of it is");
  assert.deepEqual(await says("signing_in"), ["bia@example.com · Esperando você entrar…", "Mostrar a janela", "Remover"]);
  assert.deepEqual(await says("leaving"), ["bia@example.com · Saindo…"]);
});

it("asks twice before an account is removed, and says why it was not", async () => {
  answers["remove-account"] = () => { throw "the call has to end first"; };
  await shown(book([HOME, WORK]));
  const gone = () => inSight("#accounts .acc .line button").at(-1);
  gone().click();
  assert.equal(words(gone()), "Remover mesmo?");
  await shown(book([{ ...HOME, is: "reading" }, WORK]));
  assert.equal(words(gone()), "Remover mesmo?", "nobody begins again because an account was read");
  assert.equal(asked.some(([what]) => what === "remove-account"), false);
  gone().click();
  assert.deepEqual(asked.at(-1), ["remove-account", { account: 2 }]);
  await settled();
  assert.deepEqual([text("#lamp-b"), text("#lamp-s")], ["Não foi removida", "Saia da chamada antes, ou espere a gravação dela ser salva."]);
  assert.deepEqual([words(gone()), gone().disabled], ["Remover", false], "and it can be asked again");
});

it("says that it waits for a new account, and how it is not to be had", async () => {
  const connect = () => [...document.querySelectorAll("[data-connect]")];
  assert.deepEqual(connect().map(words), ["Conectar uma conta", "Conectar uma conta"]);
  await shown(book([HOME], { signing_in: 2 }));
  assert.deepEqual(connect().map(words), ["Esperando você entrar…", "Esperando você entrar…"]);
  await shown(book([{ ...HOME, is: "signing_in" }], { signing_in: 1 }));
  assert.equal(words(connect()[0]), "Conectar uma conta", "somebody who signs in again is not a new account");
  answers["connect-account"] = () => { throw "the window of the sign-in did not open"; };
  connect()[0].click();
  $("#connect [data-kind=google]").click();
  await settled();
  assert.deepEqual([text("#lamp-b"), text("#lamp-s")], ["A janela para entrar não abriu", "Tente de novo."]);
});

it("lets the user pick what to connect, and says what cannot be connected yet", async () => {
  delete answers["connect-account"];
  await shown(book([HOME]));
  const picker = $("#connect"), kinds = [...picker.querySelectorAll(".kind")], [google, slack, discord] = kinds;
  const open = () => { asked.length = 0; $("[data-connect]").click(); assert.equal(picker.open, true); };
  open();
  assert.deepEqual(kinds.map((kind) => [...["b", "small"].map((part) => words(kind.querySelector(part))), kind.disabled]), [
    ["Google", "Chamadas no Meet e as reuniões do seu dia", false],
    ["Slack", "Huddles são gravados", false],
    ...["Discord", "Microsoft Teams", "Zoom"].map((name) => [name, "Ainda não suportado", true]),
  ]);
  assert.equal(kinds.some((kind) => kind.querySelector(".av").style.getPropertyValue("--h")), false, "no colour is taken from the people");
  discord.click();
  assert.deepEqual([picker.open, asked], [true, []]);
  google.click();
  assert.deepEqual([picker.open, asked], [false, [["connect-account", null]]]);
  $("[role=tab][data-tab=home]").click();
  open();
  slack.click();
  assert.deepEqual([picker.open, document.body.dataset.tab], [false, "settings"], "Slack is set up there");
  assert.equal(asked.some(([what]) => what === "connect-account"), false);
  for (const [beside, leaves] of [[picker.firstElementChild, true], [picker, false], [$("#connect-no"), false]]) {
    open();
    beside.click();
    assert.equal(picker.open, leaves);
  }
  open();
  picker.dispatchEvent(new window.MouseEvent("click", { bubbles: true, detail: 2 }));
  assert.equal(picker.open, true, "a double click on the button is one click");
  picker.close();
});

it("does not ask what to connect while somebody signs in, nor behind Meet's page", async () => {
  const picker = $("#connect");
  await shown(book([HOME], { signing_in: 2 }));
  asked.length = 0;
  $("[data-connect]").click();
  assert.deepEqual([picker.open, asked], [false, [["connect-account", null]]], "they get the window in which they do");
  $("[role=tab][data-tab=call]").click();
  await shown(book([HOME], { call: { account: 1, shown: true } }));
  $("[data-connect]").click();
  assert.deepEqual([picker.open, document.body.dataset.tab], [true, "settings"]);
  await shown(book([HOME, WORK], { call: { account: 1, shown: true } }));
  assert.equal(picker.open, true, "it is in nobody's way there");
  $("[role=tab][data-tab=call]").click();
  assert.equal(picker.open, false, "whoever goes back to the call leaves it");
  await shown(book([HOME], { call: { account: 1, shown: false } }));
  $("[data-connect]").click();
  assert.deepEqual([picker.open, document.body.dataset.tab], [true, "call"]);
  await shown(book([HOME], { call: { account: 1, shown: true } }));
  assert.equal(picker.open, false, "the page takes its place");
  await shown(book([HOME]));
});

it("says of Slack that its app is missing where it is", async () => {
  const { huddles } = answers;
  answers.huddles = { ...huddles, slack: false };
  window.__shell.on({ kind: "transcription" });
  await settled();
  assert.equal(text("#connect-slack"), "O app dele não está neste computador");
  answers.huddles = { ...huddles, can: false, slack: false };
  window.__shell.on({ kind: "transcription" });
  await settled();
  assert.equal(text("#connect-slack"), "Para isso o Mac precisa do macOS 14.2 ou de um mais novo.");
  answers.huddles = huddles;
  window.__shell.on({ kind: "transcription" });
  await settled();
});

it("has the workspaces that recordings are sent to beside the accounts, apart from Slack itself", async () => {
  const channel = (id, name) => ({ id, service: "slack", name, team: "Time", private: false, limit: 1e9 });
  answers.sending = { can_make: true, channels: [channel("a", "#geral"), channel("b", "#daily"), { ...channel("c", "avisos"), service: "discord" }], meetings: [] };
  $("[role=tab][data-tab=settings]").click();
  await settled();
  const rows = [...document.querySelectorAll("#accounts .acc")].map((row) => ["b", "small"].map((part) => words(row.querySelector(part))));
  assert.deepEqual(rows.slice(1), [["Slack", "Huddles são gravados"], ["Time", "Slack · #geral, #daily · para enviar gravações"]]);
});

it("keeps what the user has under the pointer and the keyboard when an account was read again", async () => {
  const both = { ...daily, ways: [{ account: 1, card: null }, { account: 2, card: null }] };
  const later = { ...both, title: "Depois", start: now + 60 * MINUTE, end: now + 90 * MINUTE };
  const accounts = [HOME, { ...WORK, is: "signed_out" }];
  await shown(book(accounts), read(both, later));
  const all = () => [".day .btn", ".day select", ".day .foot button", "#side .ac", "#accounts button", "#call-as"].flatMap((selector) => [...document.querySelectorAll(selector)]);
  const before = all();
  assert.equal(before.length, 3 + 5 + 2 + 3 + 6 + 1);
  let moved = 0;
  const look = new window.MutationObserver((changes) => { moved += changes.filter(({ addedNodes }) => [...addedNodes].some((e) => e.querySelector?.("button, select") || e.matches?.("button, select"))).length; });
  look.observe(document.body, { subtree: true, childList: true });
  button("#home .day", "Entrar").focus();
  await shown(book([{ ...HOME, is: "reading" }, accounts[1]]), read({ ...both, people: ["Ana Lima"] }, later));
  await shown(book(accounts), read(both, later));
  // A line under the day comes and goes, and nothing above it moves.
  const third = { ...WORK, id: 3, address: "bia@example.net", is: "connected" };
  await shown(book([...accounts, third]), read(both, later));
  moved = 0;
  look.takeRecords();
  await shown(book([...accounts, { ...third, read_at: null }]), read(both, later));
  assert.equal(document.querySelectorAll("#home .day .foot").length, 2);
  assert.equal(moved, 2, "that line alone, on both screens");
  moved = 0;
  await shown(book([...accounts, third]), read(both, later));
  await shown(book(accounts), read(both, later));
  look.disconnect();
  assert.ok(all().every((e, i) => e === before[i]));
  assert.equal(moved, 0, "nor was any of it taken out and put in again");
  assert.equal(document.activeElement, before[0]);
});

it("keeps the keyboard on what has to change its place", async () => {
  const { put } = await import(new URL("parts.js", UI));
  const box = document.createElement("div"), [one, two] = [1, 2].map(() => document.createElement("button"));
  document.body.append(box);
  put(box, [one, two]);
  two.focus();
  put(box, [two, one]);
  assert.deepEqual([[...box.children].indexOf(two), document.activeElement === two], [0, true]);
  box.remove();
});

it("counts down to the next meeting, and goes on to the one after it, by itself", async () => {
  const later = { ...daily, title: "Depois", start: now + 60 * MINUTE, end: now + 90 * MINUTE };
  await shown(book([HOME]), read(daily, later));
  const at = (minutes) => {
    mock.timers.setTime(now + minutes * MINUTE);
    for (const act of again) act();
    return [text("#home .nx b"), text("#home .nx small"), document.querySelectorAll("#home .past").length, text("#call .day b"), buttons("#home .day").length];
  };
  assert.deepEqual(at(4), ["Daily", "Em 6 min, até 12:40", 0, "Daily", 1]);
  assert.deepEqual(at(10), ["Daily", "Agora, até 12:40", 0, "Daily", 1]);
  assert.deepEqual(at(41), ["Depois", "Em 19 min, até 13:30", 1, "Depois", 1]);
  mock.timers.setTime(now + 95 * MINUTE);
  for (const act of again) act();
  assert.deepEqual([text("#call .day"), document.querySelectorAll("#home .past").length], ["Nenhuma outra reunião hoje.", 2]);
  mock.timers.setTime(now);
});

it("does not take an older answer for the newest", async () => {
  const waiting = [];
  answers.accounts = () => new Promise((done) => waiting.push(done));
  window.__shell.on({ kind: "accounts" });
  window.__shell.on({ kind: "accounts" });
  await settled();
  assert.equal(waiting.length, 1, "one question at a time");
  waiting[0](book([{ ...HOME, is: "reading" }]));
  await settled();
  assert.equal(waiting.length, 2, "and one more, for what changed while it was answered");
  waiting[1](book([HOME, WORK]));
  await settled();
  assert.equal(document.querySelectorAll("#side .ac").length, 2 + 1);
});
