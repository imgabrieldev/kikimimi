// What the screens say of a newer version of the app, and what they ask for it, in jsdom. When it comes and when it takes
// this one's place is the core's: domain/update.rs and tests/updates.rs.
import assert from "node:assert/strict";
import { beforeEach, it } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const NONE = { mine: "0.2.0", can: true, newest: null, how: { is: "newest" }, window: false, asked: false, by_itself: false, only_tells: false, came: null };
const settings = { own_name: "", record_automatically: true, huddles: true, update_by_itself: true, backup_folder: "", caption_language: "pt-BR", look: "system", language: null };
const HOME = { id: 1, service: "google", name: "Bia Souza", address: "bia@example.com", is: "connected", read_at: 0 };
const book = (call = null) => ({ accounts: [HOME], signing_in: null, waits_for: null, call });
const answers = {
  state: { now: null, in_call: false, goes_to: null },
  window: { wide: true, pad: 0, seq: 1, tab: "home" },
  settings,
  "save-settings": (saved) => { answers.settings = saved; },
  recordings: [],
  sending: { can_make: true, channels: [], meetings: [] },
  drives: [],
  accounts: book(),
  agenda: { state: "read", from: "calendar", at: 0, meetings: [], can_connect: false },
  updates: { ...NONE, mine: "0.3.0", came: { is: "updated", version: "0.3.0" } },
};
const { window, document, asked } = openScreens("pt-BR", answers);
let isVisible = "hidden";
Object.defineProperty(document, "visibilityState", { get: () => isVisible });
window.HTMLCanvasElement.prototype.getContext = () => null;
window.HTMLMediaElement.prototype.load = window.HTMLMediaElement.prototype.pause = () => {};
const { player } = await import(new URL("app.js", UI));

const $ = (selector) => document.querySelector(selector);
const text = (selector) => $(selector).textContent.replace(/\s+/g, " ").trim();
const isInSight = (selector) => !$(selector).closest("[hidden]");
const settled = () => new Promise((done) => setTimeout(done, 20));
const count = (question) => asked.filter(([what]) => what === question).length;
const click = async (selector) => {
  $(selector).click();
  await settled();
};
const tab = (name) => click(`[role=tab][data-tab=${name}]`);
/** What the screens show when this is how it is. */
const shown = async (more) => {
  answers.updates = { ...NONE, ...more };
  window.__shell.on({ kind: "updates" });
  await settled();
};
const NEWER = { newest: "0.3.0", how: { is: "found" } };
/** The buttons of the window that can be clicked now. */
const buttons = () => [...document.querySelectorAll("#update button")].filter((b) => !b.closest("[hidden]")).map((b) => b.textContent);
const isOpen = () => $("#update").open === true;
const escape = async () => {
  $("#update").dispatchEvent(new window.Event("cancel", { cancelable: true }));
  await settled();
};
const failed = (at, kind, more) => ({ is: "failed", at, why: { kind, ...more } });

it("says what came of the last update to whoever sees it, once", async () => {
  await settled();
  assert.equal(count("seen-update"), 0, "the window is closed");
  assert.doesNotMatch(text("#lamp-b"), /atualizado/);
  isVisible = "visible";
  document.dispatchEvent(new window.Event("visibilitychange"));
  await settled();
  assert.equal(text("#lamp-b"), "O Kikimimi foi atualizado para 0.3.0.");
  assert.equal(count("seen-update"), 1);
  await click("#lamp-k");
  assert.equal(count("what-is-new"), 1);
  document.dispatchEvent(new window.Event("visibilitychange"));
  assert.doesNotMatch(text("#lamp-b"), /atualizado/, "it is not said again");
  await shown({ came: { is: "fell_back", version: "0.3.0" } });
  assert.equal(text("#lamp-b"), "O Kikimimi 0.3.0 não abriu, e este voltou.");
});

/** Nothing of an earlier test is in the way. What the app says when it opens is of the first one. */
beforeEach(async () => {
  if (count("seen-update") > 0) await shown({});
  asked.length = 0;
});

it("shows a window when the app opens, which goes on by itself", async () => {
  await shown({ ...NEWER, window: true, by_itself: true, how: { is: "coming", share: 40 } });
  assert.ok(isOpen());
  assert.equal(text("#update-t"), "O Kikimimi 0.3.0 chegou");
  assert.equal(text("#update-says"), "Ele atualiza e abre de novo sozinho. Baixando, 40%.");
  assert.equal($("#update-bar").getAttribute("aria-valuenow"), "40");
  assert.deepEqual(buttons(), ["O que há de novo", "Agora não"]);
  assert.ok(!isInSight("#news"), "it is said in one place");
  await shown({ ...NEWER, window: true, by_itself: true, how: { is: "ready" } });
  assert.match(text("#update-says"), /já vai fechar e abrir de novo\.$/);
  assert.ok(!isInSight("#update-bar"));
  await shown({ ...NEWER, window: true, by_itself: true, how: { is: "waiting", for: "recordings" } });
  assert.match(text("#update-says"), /espera suas gravações ficarem prontas\.$/);
  await shown({ ...NEWER, window: true, by_itself: true, how: { is: "placing" } });
  assert.deepEqual(buttons(), ["O que há de novo"], "it is being done");
});

it("has no room beside Meet's page, and comes when the user is elsewhere", async () => {
  await shown({ ...NEWER, window: true });
  answers.accounts = book({ account: 1, shown: true });
  window.__shell.on({ kind: "accounts" });
  await settled();
  assert.ok(isOpen(), "the page is on another tab");
  await tab("call");
  assert.ok(!isOpen());
  await tab("home");
  assert.ok(isOpen());
  await tab("call");
  assert.ok(!isOpen());
  answers.accounts = book();
  window.__shell.on({ kind: "accounts" });
  await settled();
  assert.ok(isOpen(), "the page went, and nobody clicked on anything");
  await tab("home");
});

it("asks when the app may not do it by itself, and is told no", async () => {
  await shown({ ...NEWER, window: true });
  assert.equal(text("#update-says"), "Leva um instante, e o Kikimimi abre de novo sozinho.");
  assert.deepEqual(buttons(), ["O que há de novo", "Agora não", "Atualizar"]);
  answers.updates = { ...NONE, ...NEWER };
  await escape();
  assert.ok(!isOpen());
  assert.equal(count("not-now"), 1);
  assert.equal(text("#news"), "O Kikimimi 0.3.0 chegouAtualizar", "a line stays beside the screens");
  await shown({ ...NEWER, window: true });
  assert.ok(isOpen(), "and when the app is opened once more, it asks once more");
  const waiting = { ...NEWER, window: true, asked: true, how: { is: "waiting", for: "call" } };
  answers.updates = { ...NONE, ...waiting };
  await click("#update-do");
  await click("#update-ok");
  await shown(waiting);
  assert.ok(!isOpen(), "whoever said yes has read it, and the app only waits for its moment");
  await shown({});
});

it("does not cover what the user has just opened, and tells when it is seen", async () => {
  const seen = () => asked.filter(([what]) => what === "update-seen").map(([, { on }]) => on);
  $("#connect").showModal();
  await shown({ ...NEWER, window: true, by_itself: true });
  assert.ok(!isOpen());
  assert.deepEqual(seen(), []);
  $("#connect-no").click();
  assert.ok(isOpen());
  assert.deepEqual(seen(), [true]);
  await tab("call");
  answers.accounts = book({ account: 1, shown: true });
  window.__shell.on({ kind: "accounts" });
  await settled();
  assert.deepEqual(seen(), [true, false], "Meet's page is there");
  answers.accounts = book();
  window.__shell.on({ kind: "accounts" });
  await settled();
  await tab("home");
  assert.deepEqual(seen(), [true, false, true]);
  await shown({});
  await shown(NEWER);
  await click("#news-do");
  assert.deepEqual(seen(), [true, false, true, false], "one that the user opened is not the app's");
  await click("#update-no");
});

it("says what it waits for, and that whoever wants it now can have it", async () => {
  for (const [what, says] of [["text", /salvar o que digitou\.$/], ["meeting", /uma reunião está para começar\.$/]]) {
    await shown({ ...NEWER, window: true, by_itself: true, how: { is: "waiting", for: what } });
    assert.match(text("#update-says"), says);
    assert.deepEqual(buttons(), ["O que há de novo", "Agora não", "Atualizar"]);
  }
  await shown({});
});

it("tells the app of a text that is not saved", async () => {
  const told = () => asked.filter(([what]) => what === "typing").map(([, { on }]) => on);
  const write = (selector, value) => {
    const field = $(selector);
    field.focus();
    if (field.value === undefined) field.textContent = value;
    else field.value = value;
    field.dispatchEvent(new window.Event("input", { bubbles: true }));
  };
  await tab("settings");
  write("#q-list", "deploy");
  assert.deepEqual(told(), [], "what is looked for is not kept");
  write("#own-name", "Bia");
  write("#own-name", "Bia S");
  write("#webhook", "https");
  assert.deepEqual(told(), [true]);
  $("#name-form").dispatchEvent(new window.Event("submit", { bubbles: true, cancelable: true }));
  await settled();
  assert.deepEqual(told(), [true], "the other one is still there");
  write("#webhook", "");
  assert.deepEqual(told(), [true, false]);
  write("#own-name", "Bia Souza");
  answers.settings = { ...settings, own_name: "Ana Lima" };
  await tab("home");
  await tab("settings");
  assert.deepEqual(told(), [true, false, true, false], "the app wrote its own over it");
  asked.length = 0;
  $("#own-name").blur();
  write("#own-name", "Bia S");
  assert.deepEqual(told(), [true], "what was there before the app wrote over it is not saved any more");
  $("#own-name").blur();
  write("#own-name", "Ana Lima");
  assert.deepEqual(told(), [true, false], "it is again as it was");
  write("#own-name", "Bia S");
  write("#own-name", "");
  assert.deepEqual(told(), [true, false, true, false], "what is empty has nothing to lose");
  asked.length = 0;
  write("#rec-title", "Weekly");
  $("#link").focus();
  assert.deepEqual(told(), [true, false], "a title is saved when somebody leaves it");
  answers.settings = settings;
  await tab("home");
});

it("says that there is a newer one where only somebody else can put it in place", async () => {
  await shown({ ...NEWER, only_tells: true });
  assert.ok(!isOpen() && isInSight("#news-do"));
  await click("#news-do");
  assert.match(text("#update-bad"), /^O Kikimimi não pode mudar o que está em Aplicativos\./);
  assert.deepEqual(buttons(), ["O que há de novo", "OK"]);
  await click("#update-ok");
  await tab("settings");
  assert.equal(text("#updates-bad"), text("#update-bad"));
  assert.ok(!isInSight("#updates-do") && !isInSight("#updates-on") && !isInSight("#updates-when") && isInSight("#updates-look"));
  await shown({ only_tells: true });
  assert.ok(!isInSight("#updates-bad"), "there is none");
  await shown({ only_tells: true, how: failed("looking", "offline") });
  assert.equal(text("#updates-bad"), "Sem conexão. O app tenta de novo sozinho.");
  await tab("home");
});

it("follows what the user asked for, and waits for the call with them", async () => {
  await shown(NEWER);
  assert.ok(!isOpen() && isInSight("#news-do"));
  answers.updates = { ...NONE, ...NEWER, asked: true, how: { is: "waiting", for: "call" } };
  await click("#news-do");
  assert.equal(count("update-now"), 1);
  assert.ok(isOpen());
  assert.equal(text("#update-says"), "Ele espera a chamada ou o huddle acabar.");
  assert.deepEqual(buttons(), ["O que há de novo", "Agora não", "OK"]);
  await click("#update-ok");
  assert.ok(!isOpen());
  assert.equal(count("not-now"), 0, "it is still wanted");
  assert.ok(isInSight("#news") && !isInSight("#news-do") && $("#updates-do").hidden);
  assert.equal(text("#news-s"), "Ele espera a chamada ou o huddle acabar.");
  await shown({ ...NEWER, asked: true, how: { is: "coming", share: 7 } });
  assert.equal(text("#news-t"), "Kikimimi 0.3.0: 7%");
  assert.ok(!isOpen());
});

it("does not take back what the user asked for when they close the window with a key", async () => {
  answers.updates = { ...NONE, ...NEWER, asked: true, how: { is: "coming", share: 7 } };
  await click("#updates-do");
  assert.ok(isOpen());
  await escape();
  assert.ok(!isOpen());
  assert.equal(count("not-now"), 0);
  await click("#updates-do");
  await click("#update-no");
  assert.equal(count("not-now"), 1, "the button does");
});

it("says why it did not work and what to do", async () => {
  await tab("settings");
  const says = async (how, more) => {
    await shown({ ...NEWER, how, ...more });
    assert.ok(isInSight("#updates-bad"));
    return text("#updates-bad");
  };
  assert.equal(await says(failed("looking", "offline"), { newest: null }), "Sem conexão. O app tenta de novo sozinho.");
  assert.equal(await says(failed("fetching", "disk_full")), "Não há espaço no disco para a versão nova. Clique em Atualizar para tentar de novo.");
  assert.equal(await says(failed("fetching", "busy"), { by_itself: true }), "O GitHub pediu para esperar. O app tenta de novo sozinho.");
  assert.equal(await says(failed("fetching", "wrong_file"), { by_itself: true }), "O que chegou não é a versão nova. O app tenta de novo sozinho.");
  assert.equal(await says(failed("placing", "other", { said: "it broke" })), "It broke. Clique em Atualizar para tentar de novo.");
  assert.match(await says(failed("fetching", "not_signed")), /^Não foi possível assinar .* como o guia explica\.$/);
  assert.ok(!isInSight("#updates-allow"));
  assert.match(await says(failed("placing", "not_allowed")), /Gerenciamento de Apps, e clique em Atualizar\.$/);
  assert.ok(isInSight("#updates-allow"));
  await click("#updates-allow");
  assert.equal(count("allow-updates"), 1);
  await click("#updates-do");
  assert.deepEqual(buttons(), ["O que há de novo", "Agora não", "Abrir Ajustes do Sistema", "Atualizar"], "and in the window");
  assert.ok(isInSight("#update-bad"));
  assert.equal(text("#update-bad"), text("#updates-bad"));
  await shown({ ...NEWER, by_itself: true, how: failed("fetching", "offline") });
  assert.deepEqual(buttons(), ["O que há de novo", "Agora não", "Atualizar"], "whoever does not want to wait can try it now");
  await click("#update-no");
  await tab("home");
});

it("has a card with the version, what came of looking, and the switch", async () => {
  await shown({});
  await tab("settings");
  assert.equal(text("#updates-mine"), "Este é o Kikimimi 0.2.0.");
  assert.equal(text("#updates-says"), "Esta é a versão mais nova.");
  assert.ok(!isInSight("#updates-do") && !isInSight("#updates-bad"));
  answers.updates = { ...NONE, how: { is: "looking" } };
  await click("#updates-look");
  assert.equal(count("look-for-updates"), 1);
  assert.equal(text("#updates-says"), "Procurando uma mais nova…");
  assert.ok($("#updates-look").disabled);
  await shown({ ...NEWER, by_itself: true, how: { is: "ready" } });
  assert.match(text("#updates-says"), /quando ninguém estiver usando o Mac/);
  await shown({ ...NEWER, by_itself: true, how: { is: "coming", share: 12 } });
  assert.equal(text("#updates-says"), "Baixando o Kikimimi 0.3.0, 12%.");
  assert.equal($("#updates-on").getAttribute("aria-checked"), "true");
  await click("#updates-on");
  assert.equal(answers.settings.update_by_itself, false);
  assert.equal($("#updates-on").getAttribute("aria-checked"), "false");
  await click("#updates-on");
  await shown({ can: false, how: { is: "unknown" } });
  assert.ok(isInSight("#updates-mine") && !isInSight("#updates-look"), "one that cannot be replaced has its version alone");
  await tab("home");
});

it("tells the app when a recording plays, and once", async () => {
  Object.defineProperty(player, "paused", { value: false, configurable: true });
  for (let i = 0; i < 2; i += 1) player.dispatchEvent(new window.Event("change"));
  Object.defineProperty(player, "paused", { value: true, configurable: true });
  player.dispatchEvent(new window.Event("change"));
  assert.deepEqual(asked.filter(([what]) => what === "playing").map(([, { on }]) => on), [true, false]);
});
