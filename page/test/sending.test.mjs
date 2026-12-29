// What the screens say of channels and sendings, in jsdom, one state after another. The way through them, over the real
// core and servers that stand in for Discord and Slack, is in sim/screens.mjs.
import assert from "node:assert/strict";
import { beforeEach, it, mock } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const MB = 1024 * 1024;
const DAILY = { id: "discord-1", service: "discord", name: "daily", team: "", private: false, limit: 20 * MB };
const GERAL = { id: "slack-T-C", service: "slack", name: "#geral", team: "Time", private: true, limit: 1e9 };
const item = { id: "20261223T143000Z-abc-defg-hij", code: "abc-defg-hij", title: "Weekly" };
const series = (more) => ({ code: item.code, title: "Weekly", rhythm: { every: "day" }, minute: 690, days: 4, last: Date.now(), channel: null, transcript: false, ...more });

const answers = {};
const { window, document, asked } = openScreens("pt-BR", answers);
const screens = await import(new URL("sending.js", UI));

const $ = (selector) => document.querySelector(selector);
const buttons = (row) => [...document.querySelectorAll(`${row} button`)];
const text = (selector) => $(selector).textContent.replace(/\s+/g, " ").trim();
const settled = () => new Promise((done) => setTimeout(done, 5));
const choose = (select, value) => {
  select.value = value;
  select.dispatchEvent(new window.Event("change"));
};
const read = async (sending) => {
  answers.sending = { can_make: true, channels: [DAILY, GERAL], meetings: [], ...sending };
  await screens.readSending();
};
const count = (question) => asked.filter(([what]) => what === question).length;
const refuse = (question) => (answers[question] = () => Promise.reject("the disk is full"));
const submit = (form) => $(form).dispatchEvent(new window.Event("submit", { cancelable: true }));
/** A click as the engine tells it: `detail` counts the ones that were quick, and `at` is when, in thousandths. */
let clock = 0;
const click = (button, { detail = 1, after = 5000 } = {}) => {
  const event = new window.MouseEvent("click", { bubbles: true, cancelable: true, detail });
  Object.defineProperty(event, "timeStamp", { value: (clock += after) });
  return button.dispatchEvent(event);
};
const delivery = (state, more) => ({ channel: DAILY.id, name: "daily", transcript: true, asked_at: 0, state, progress: { limit: 0, parts: 0, posted: 0, until: 0 }, tries: 0, doing: null, ...more });

beforeEach(() => {
  screens.closePost();
  for (const what of Object.keys(answers)) delete answers[what];
  asked.length = 0;
});

it("says how often a meeting repeats", async () => {
  const says = async (more) => {
    await read({ meetings: [series(more)] });
    return text("#series .sr small").split(" · ")[0];
  };
  assert.equal(await says({}), "Todo dia útil, às 11:30");
  assert.equal(await says({ rhythm: { every: "week", days: [1] }, minute: 545 }), "Toda terça, às 09:05");
  assert.equal(await says({ rhythm: { every: "week", days: [0, 2, 4] } }), "Toda segunda, quarta e sexta, às 11:30");
  assert.equal(await says({ rhythm: { every: "week", days: [5] }, minute: null }), "Todo sábado");
  assert.equal(await says({ rhythm: { every: "unknown" }, days: 3 }), "Sem dia certo ainda");
  assert.equal(await says({ rhythm: { every: "unknown" }, days: 1 }), "Gravada uma vez");
  assert.equal(await says({ rhythm: { every: "unknown" }, days: 0, last: 0 }), "Ainda não foi gravada");
  await read({});
  assert.equal($("#no-series").hidden, false);
});

it("sends the transcript only when it is asked for", async () => {
  await read({ meetings: [series()] });
  const [channel, transcript] = [$("#series select"), () => $("#series [role=switch]")];
  assert.equal(transcript().hidden, true, "there is nothing to choose before there is a channel");
  answers.sending.meetings = [series({ channel: DAILY.id })];
  choose(channel, DAILY.id);
  await settled();
  assert.deepEqual(asked.find(([what]) => what === "choose-channel"), ["choose-channel", { code: item.code, channel: DAILY.id, transcript: false }]);
  assert.deepEqual([transcript().hidden, transcript().getAttribute("aria-checked")], [false, "false"]);
  transcript().click();
  assert.deepEqual(asked.at(-1), ["choose-channel", { code: item.code, channel: DAILY.id, transcript: true }]);
  choose($("#series select"), "");
  assert.deepEqual(asked.at(-1)[1].channel, null);
});

it("says beside a meeting that its last recording did not arrive, and which one it is", async () => {
  const says = async (state, to = DAILY.id) => {
    await read({ meetings: [series({ channel: DAILY.id, last_sent: { id: item.id, deliveries: [delivery(state, { channel: to })] } })] });
    return $("#series .bad") && [text("#series .bad"), $("#series .bad button").dataset.rec];
  };
  const gone = { is: "failed", why: { kind: "gone" } };
  const [words, id] = await says(gone);
  assert.match(words, /^A última não foi enviada\. O canal não existe mais.* Ver gravação$/);
  assert.equal(id, item.id);
  assert.match((await says({ is: "held", why: "alone" }))[0], /^A última não foi enviada: só você estava na chamada\./);
  for (const state of [{ is: "held", why: "cancelled" }, { is: "sent", at: 0 }, { is: "waiting", from: 0, why: null }]) assert.equal(await says(state), null, state.is);
  assert.equal(await says(gone, GERAL.id), null, "another channel's trouble is not this one's");
  await read({ meetings: [series({ channel: DAILY.id, last_sent: null })] });
  assert.equal($("#series .bad"), null);
});

it("goes to where channels are added, and changes nothing", async () => {
  await read({ meetings: [series({ channel: DAILY.id })] });
  let went = false;
  $("[role=tab][data-tab=settings]").addEventListener("click", () => (went = true), { once: true });
  choose($("#series select"), "+");
  assert.deepEqual([went, $("#series select").value, asked.some(([what]) => what === "choose-channel")], [true, DAILY.id, false]);
});

it("says how each sending is, and what can be done", async () => {
  await read({});
  const shown = (state, more) => {
    screens.openPost(item, [delivery(state, more)], true);
    return [text("#post-list small"), ...[...document.querySelectorAll("#post-list button")].map((b) => b.textContent)];
  };
  const waiting = { is: "waiting", from: 0, why: null };
  const three = { limit: 0, parts: 3, posted: 1, until: 0 };
  assert.deepEqual(shown(waiting), ["Na fila.", "Não enviar"]);
  assert.deepEqual(shown(waiting, { doing: { making: 42 } }), ["Gerando o vídeo, 42%.", "Não enviar"]);
  assert.deepEqual(shown(waiting, { doing: { after_the_call: 42 } }), ["O vídeo espera a chamada ou o huddle acabar.", "Não enviar"]);
  assert.deepEqual(shown(waiting, { doing: { posting: 7 } }), ["Enviando, 7%.", "Não enviar"]);
  assert.deepEqual(shown(waiting, { doing: { posting: 7 }, progress: three }), ["Enviando o arquivo 2 de 3, 7%.", "Não enviar"]);
  const at = new Date();
  at.setHours(11, 48);
  const [offline, ...actions] = shown({ is: "waiting", from: at.getTime(), why: { kind: "offline" } });
  assert.deepEqual([offline, actions], ["Sem conexão. O app tenta de novo hoje às 11:48.", ["Tentar agora", "Não enviar"]]);
  assert.deepEqual(shown({ is: "sent", at: at.getTime() }, { progress: { ...three, posted: 3 } }), ["Enviada hoje às 11:48, em 3 arquivos.", "Enviar de novo"]);
  assert.deepEqual(shown({ is: "held", why: "alone" }), ["Não foi enviada automaticamente: só você estava na chamada.", "Enviar"]);
  const there = (posted) => ({ progress: { ...three, posted } });
  assert.deepEqual(shown({ is: "held", why: "cancelled" }, there(1)), ["Você escolheu não enviar. 1 de 3 arquivos já está no canal. Para tirar, apague lá.", "Enviar o resto"]);
  assert.deepEqual(shown({ is: "failed", why: { kind: "refused" } }, there(2)).slice(-1), ["Enviar o resto"]);
  assert.match(text("#post-list small"), /2 de 3 arquivos já estão no canal/);
  for (const [why, words] of [
    [{ kind: "gone" }, /não existe mais/],
    [{ kind: "refused" }, /não funciona mais/],
    [{ kind: "not_invited" }, /\/invite @Kikimimi/],
    [{ kind: "too_big" }, /desse tamanho/],
    [{ kind: "no_tool" }, /brew install ffmpeg/],
    [{ kind: "disk_full" }, /disco está cheio/],
    [{ kind: "other", said: "Something of theirs." }, /^Não foi enviada\. Something of theirs\.$/],
  ]) {
    const [says, again] = shown({ is: "failed", why });
    assert.match(says, words);
    assert.equal(again, "Tentar de novo");
  }
  screens.openPost(item, [delivery({ is: "sent", at: 0 }, { channel: "discord-gone" })], true);
  assert.equal($("#post-list button"), null, "a channel that was removed takes nothing");
  assert.equal($("#post-stay").hidden, true);
});

it("follows the sending of the recording in sight, and of no other", async () => {
  await read({});
  screens.openPost(item, [], true);
  assert.equal($("#post").hidden, true);
  const event = { id: item.id, deliveries: [delivery({ is: "waiting", from: 0, why: null }, { doing: { making: 5 } })] };
  screens.hearPost({ ...event, id: "20261224T143000Z-abc-defg-hij" });
  assert.equal($("#post").hidden, true);
  screens.hearPost(event);
  assert.deepEqual([$("#post").hidden, text("#post-list small"), $("#post-stay").hidden], [false, "Gerando o vídeo, 5%.", false]);
  screens.closePost();
  screens.hearPost({ ...event, deliveries: [] });
});

it("changes only the words of a row while its sending goes on", async () => {
  await read({});
  const on = (state, doing) => screens.hearPost({ id: item.id, deliveries: [delivery(state, { doing })] });
  const waiting = { is: "waiting", from: 0, why: null };
  screens.openPost(item, [delivery(waiting, { doing: { posting: 7 } })], true);
  const stop = $("#post-list button");
  on(waiting, { posting: 8 });
  assert.equal(text("#post-list small"), "Enviando, 8%.");
  assert.equal($("#post-list button"), stop, "the button under the pointer is still there");
  on({ is: "held", why: "cancelled" }, null);
  assert.equal(text("#post-list button"), "Enviar");
  await read({ channels: [GERAL] });
  assert.equal($("#post-list button"), null, "a channel that was taken away takes nothing");
});

it("keeps what the user picked for a recording when the screens are read again", async () => {
  const meetings = [series({ channel: GERAL.id, transcript: true })];
  await read({ meetings });
  screens.openPost(item, [], true);
  const sent = () => {
    $("#post-now .btn").click();
    const { channel, transcript } = asked.at(-1)[1];
    return [channel, transcript];
  };
  choose($("#post-now select"), DAILY.id);
  $("#post-now [role=switch]").click();
  await screens.readSending();
  assert.deepEqual([$("#post-now select").value, ...sent()], [DAILY.id, DAILY.id, false]);
  screens.openPost({ ...item }, [], true);
  assert.deepEqual(sent(), [GERAL.id, true], "the next one opened starts from its meeting's choice");
  await read({ meetings: [series({ channel: DAILY.id })] });
  assert.deepEqual(sent(), [GERAL.id, true], "and that is sent which was in sight");
  await read({ channels: [DAILY] });
  assert.deepEqual(sent(), [DAILY.id, true], "a channel that is gone is not");
});

it("sends a recording to the channel its meeting has, unless another is chosen", async () => {
  await read({ meetings: [series({ channel: GERAL.id, transcript: true })] });
  screens.openPost(item, [], true);
  $("#post-now .btn").click();
  assert.deepEqual(asked.at(-1), ["send", { id: item.id, channel: GERAL.id, transcript: true }]);
  choose($("#post-now select"), DAILY.id);
  $("#post-now [role=switch]").click();
  $("#post-now .btn").click();
  assert.deepEqual(asked.at(-1), ["send", { id: item.id, channel: DAILY.id, transcript: false }]);
  screens.openPost({ ...item }, [], false);
  assert.deepEqual([$("#post-now [role=switch]").disabled, $("#post-now [role=switch]").getAttribute("aria-checked")], [true, "false"], "there is no transcript to send");
});

it("keeps what the user picked while the words of the recording in sight arrive", async () => {
  await read({});
  screens.openPost(item, [], false);
  $("#post").hidden = false;
  const [channel, transcript] = ["#post-now select", "#post-now [role=switch]"].map($);
  choose(channel, GERAL.id);
  channel.focus();
  screens.openPost(item, [], true);
  assert.deepEqual([$("#post").hidden, $("#post-now select") === channel, channel.value, document.activeElement === channel], [false, true, GERAL.id, true]);
  assert.deepEqual([transcript.disabled, transcript.title, transcript.getAttribute("aria-checked")], [false, "", "false"], "it can go along now, and does when it is asked for");
});

it("asks twice before a channel is removed, and says what is missing to send at all", async (t) => {
  await read({ can_make: false });
  for (const says of ["#no-tool", "#no-sound"]) assert.match(text(says), /brew install ffmpeg/);
  assert.deepEqual([$("#no-tool").hidden, $("#no-sound").hidden], [false, false], "a huddle has no sound without it either");
  const remove = buttons("#channels .ch:last-child").at(-1);
  assert.equal(document.querySelectorAll("#channels .ch").length, 2);
  mock.timers.enable({ apis: ["setTimeout"] });
  t.after(() => mock.timers.reset());
  remove.click();
  assert.deepEqual([remove.textContent, count("remove-channel")], ["Remover mesmo?", 0]);
  mock.timers.tick(4000);
  assert.equal(remove.textContent, "Remover", "a question that nobody answered goes away");
  mock.timers.reset();
  remove.click();
  answers.sending.channels = [DAILY];
  remove.click();
  assert.deepEqual([asked.at(-1), remove.disabled], [["remove-channel", { id: GERAL.id }], true]);
  await settled();
  assert.equal(document.querySelectorAll("#channels .ch").length, 1);
});

it("takes a double click for one click, and a key that is held for one press", async () => {
  await read({});
  const [, remove] = buttons("#channels .ch:last-child");
  click(remove);
  assert.equal(click(remove, { detail: 2, after: 180 }), false, "a form is not sent by it either");
  click(remove, { detail: 3, after: 180 });
  assert.deepEqual([remove.textContent, count("remove-channel")], ["Remover mesmo?", 0]);
  click(remove, { detail: 2, after: 700 });
  assert.equal(count("remove-channel"), 1, "there was time to read the question");
  await settled();
  // Two people cannot click faster than one, but the pointer can go from one button to the other.
  click(remove);
  click(remove, { after: 100 });
  assert.equal(count("remove-channel"), 2);
  await settled();

  const back = $("#rw");
  let jumps = 0;
  back.addEventListener("click", () => (jumps += 1));
  click(back);
  click(back, { detail: 2, after: 100 });
  assert.equal(jumps, 2, "the player's buttons are for clicking again and again");

  const press = (button, repeat) => !button.dispatchEvent(new window.KeyboardEvent("keydown", { key: "Enter", repeat, bubbles: true, cancelable: true }));
  assert.deepEqual([press(remove, false), press(remove, true), press(back, true), press($("#webhook"), true)], [false, true, false, false]);
});

it("keeps what the user has under the pointer and the keyboard when it is read again", async () => {
  const weekly = series({ channel: DAILY.id }), monthly = { ...weekly, code: "xyz-abcd-efg", title: "Monthly", channel: null };
  const event = [delivery({ is: "failed", why: { kind: "gone" } })];
  await read({ meetings: [weekly] });
  screens.openPost(item, event, true);
  for (const place of ["#series select", "#series [role=switch]", "#channels input", "#channels select", "#channels button", "#post-list button", "#post-now select", "#post-now [role=switch]", "#post-now .btn", "#post-then select"]) {
    await read({ meetings: [weekly] });
    const one = $(place);
    one.focus();
    await read({ meetings: [monthly, weekly], channels: [GERAL, DAILY] });
    assert.deepEqual([one.isConnected, document.activeElement === one], [true, true], place);
  }
  await read({ meetings: [weekly] });
  const [name] = $("#series b").childNodes, [first] = $("#series select").options, put = [];
  const look = new window.MutationObserver((changes) => put.push(...changes.flatMap(({ addedNodes }) => [...addedNodes])));
  look.observe(document.body, { childList: true, subtree: true });
  await read({ meetings: [weekly] });
  look.disconnect();
  assert.deepEqual([$("#series b").firstChild === name, $("#series select").options[0] === first], [true, true], "nothing is made anew for nothing");
  assert.equal(put.length, 0, "nor taken out and put in again, which closes a menu and loses a click");
  await read({ meetings: [{ ...weekly, title: "Every week" }] });
  assert.equal($("#series b").textContent, "Every week");
  await read({ meetings: [monthly] });
  assert.deepEqual([...document.querySelectorAll("#series b")].map((b) => b.textContent), ["Monthly"]);

  // One that comes back starts from what is so then.
  await read({ meetings: [monthly, weekly] });
  assert.equal($("#series .sr:last-child select").value, DAILY.id);
});

it("says why a choice was not taken, and nothing of it when the next one is", async () => {
  await read({ meetings: [series()] });
  refuse("choose-channel");
  choose($("#series select"), DAILY.id);
  await settled();
  assert.deepEqual([text("#series .bad"), $("#series select").value], ["Não foi salvo. O disco está cheio.", ""]);
  answers["choose-channel"] = null;
  answers.sending.meetings = [series({ channel: DAILY.id })];
  choose($("#series select"), DAILY.id);
  await settled();
  assert.deepEqual([$("#series .bad"), $("#series select").value], [null, DAILY.id]);

  screens.openPost(item, [], true);
  refuse("choose-channel");
  choose($("#post-then select"), GERAL.id);
  await settled();
  assert.deepEqual([$("#post-error").hidden, text("#post-error"), $("#post-then select").value], [false, "Não foi salvo. O disco está cheio.", DAILY.id]);
  screens.openPost({ ...item }, [], true);
  assert.equal($("#post-error").hidden, true, "another recording has nothing to do with that");
  refuse("choose-channel");
  $("#post-then [role=switch]").click();
  await settled();
  assert.equal($("#post-error").hidden, false);
  answers["choose-channel"] = null;
  $("#post-then [role=switch]").click();
  await settled();
  assert.equal($("#post-error").hidden, true);
});

it("says beside a channel what came of a change, and leaves what a test said there", async () => {
  await read({});
  const says = "#channels .ch .says", name = $("#channels input");
  const rename = async (to) => {
    name.value = to;
    name.dispatchEvent(new window.Event("change"));
    await settled();
  };
  buttons("#channels .ch:first-child")[0].click();
  await settled();
  assert.equal(text(says), "A mensagem de teste chegou no canal.");
  await rename("O time");
  assert.equal(text(says), "A mensagem de teste chegou no canal.");
  refuse("describe-channel");
  await rename("O outro time");
  assert.deepEqual([text(says), $(says).classList.contains("bad"), name.value], ["Não foi salvo. O disco está cheio.", true, DAILY.name]);
  answers["describe-channel"] = null;
  await rename("O time");
  assert.deepEqual([text(says), $(says).classList.contains("bad")], ["", false]);

  refuse("remove-channel");
  const [test, remove] = buttons("#channels .ch:first-child");
  remove.click();
  remove.click();
  await settled();
  assert.deepEqual([text(says), remove.disabled, remove.textContent], ["Não foi salvo. O disco está cheio.", false, "Remover"]);
  answers["test-channel"] = { trouble: { kind: "gone" } };
  test.click();
  await settled();
  assert.match(text(says), /não existe mais/);
});

it("says nothing of before beside a channel that was removed and comes back", async () => {
  await read({});
  buttons("#channels .ch:first-child")[0].click();
  await settled();
  assert.equal(text("#channels .says"), "A mensagem de teste chegou no canal.");
  await read({ channels: [GERAL] });
  await read({});
  assert.equal(text("#channels .says"), "");
});

it("keeps the size that the user chose when the same webhook is added again", async () => {
  const add = async (name) => {
    asked.length = 0;
    answers["open-channels"] = { channels: [{ id: DAILY.id, limit: 20 * MB }] };
    $("#webhook").value = "https://discord.com/api/webhooks/1/x";
    $("#webhook-name").value = name;
    $("#discord-form").dispatchEvent(new window.Event("submit", { cancelable: true }));
    await settled();
    return asked.find(([what]) => what === "describe-channel")?.[1];
  };
  await read({ channels: [{ ...DAILY, limit: 100 * MB }] });
  assert.deepEqual(await add("daily"), { id: DAILY.id, name: "daily", limit: 100 * MB });
  assert.equal(await add(""), undefined);
  await read({ channels: [] });
  assert.deepEqual(await add("daily"), { id: DAILY.id, name: "daily", limit: 20 * MB }, "a new one has the usual size");
});

it("says that a channel was added in its row alone, or beside the form why it was not", async () => {
  await read({ channels: [] });
  answers["open-channels"] = { channels: [{ id: DAILY.id, limit: 20 * MB }] };
  refuse("add-channel");
  $("#add-discord").click();
  $("#webhook").value = "https://discord.com/api/webhooks/1/x";
  submit("#discord-form");
  await settled();
  assert.deepEqual([$("#discord-form").hidden, text("#discord-error"), $("#webhook").value], [false, "Não foi salvo. O disco está cheio.", "https://discord.com/api/webhooks/1/x"]);
  answers["add-channel"] = null;
  answers.sending.channels = [DAILY];
  submit("#discord-form");
  await settled();
  assert.deepEqual([$("#discord-form").hidden, $("#webhook").value, text("#channels .says")], [true, "", "Adicionado. Em Agenda, escolha quais reuniões vão para ele."]);

  answers["open-channels"] = { channels: [GERAL] };
  $("#add-slack").click();
  $("#token").value = "xoxb-1";
  submit("#slack-form");
  await settled();
  refuse("add-channel");
  $("#pick-list button").click();
  await settled();
  assert.deepEqual([$("#pick").hidden, $("#pick-error").hidden, text("#pick-error")], [false, false, "Não foi salvo. O disco está cheio."]);
  answers["add-channel"] = null;
  answers.sending.channels = [DAILY, GERAL];
  $("#pick-list button").click();
  await settled();
  assert.deepEqual([...document.querySelectorAll("#channels .says")].map((says) => says.textContent), ["", "Adicionado. Em Agenda, escolha quais reuniões vão para ele."]);
});

it("goes on with what a service answers only while the user waits for it", async () => {
  await read({ channels: [GERAL] });
  let answer;
  answers["open-channels"] = () => new Promise((done) => (answer = done));
  const inSight = () => ["#discord-form", "#slack-form", "#pick"].filter((form) => !$(form).hidden).join();
  const answered = async (it) => {
    answer(it);
    await settled();
    return inSight();
  };
  $("#add-slack").click();
  await settled();
  assert.deepEqual([inSight(), text("#pick-more"), text("#pick-list")], ["#pick", "Lendo os canais…", ""], "what is being waited for");
  $("#add-discord").click();
  assert.equal(await answered({ channels: [GERAL] }), "#discord-form", "the user is somewhere else by now");
  $("#add-slack").click();
  await settled();
  assert.equal(await answered({ trouble: { kind: "refused" } }), "#slack-form", "the key is not good any more, and another one is asked for");
  assert.deepEqual([$("#slack-error").hidden, document.activeElement === $("#token")], [false, true]);
  assert.match(text("#slack-error"), /^O Slack não aceitou esse token\./);

  $("#token").value = "xoxb-2";
  submit("#slack-form");
  await settled();
  $("#add-discord").click();
  assert.equal(await answered({ channels: [GERAL] }), "#discord-form");
  $("#webhook").value = "https://discord.com/api/webhooks/1/x";
  submit("#discord-form");
  await settled();
  $("#other-slack").click();
  assert.equal(await answered({ channels: [{ id: DAILY.id, limit: 20 * MB }] }), "#slack-form", "nor is another form put away");
});

it("leads from the button on top to the choice of a channel, and to none of what is above it", async () => {
  await read({});
  screens.openPost(item, [delivery({ is: "sent", at: 0 })], true);
  $("#send").click();
  assert.equal(document.activeElement, $("#post-now select"), "a space there sends nothing");
  await read({ channels: [] });
  $("#send").click();
  assert.equal(document.activeElement, $("#post-none button"));
});

it("keeps the keyboard in the row of a sending when what can be done with it changes", async () => {
  await read({});
  const all = (state) => [delivery({ is: "sent", at: 0 }, { channel: GERAL.id, name: "#geral" }), delivery(state)];
  screens.openPost(item, all({ is: "held", why: "alone" }), true);
  $("#post-list .dl:last-child button").focus();
  screens.hearPost({ id: item.id, deliveries: all({ is: "waiting", from: 0, why: null }) });
  assert.equal(document.activeElement, $("#post-list .dl:last-child button"));
  $("#post-now select").focus();
  screens.hearPost({ id: item.id, deliveries: all({ is: "sent", at: 0 }) });
  assert.equal(document.activeElement, $("#post-now select"), "and lets it be anywhere else");
});

it("calls a recording without a title by no name", async () => {
  await read({ meetings: [series({ channel: DAILY.id })] });
  screens.openPost({ ...item, title: "" }, [], true);
  assert.deepEqual([$("#post-then select").getAttribute("aria-label"), text("#post-then span")], ["Canal desta reunião", "Quando esta reunião for gravada de novo:"]);
  screens.openPost(item, [], true);
  assert.deepEqual([$("#post-then select").getAttribute("aria-label"), text("#post-then span")], ["Canal de Weekly", "Quando Weekly for gravada de novo:"]);
});

it("reads again what changed while it was being read, and once for everybody who asked", async () => {
  await read({});
  const replies = [], before = count("sending");
  answers.sending = () => new Promise((done, fail) => replies.push([done, fail]));
  const [one, two, three] = [screens.readSending(), screens.readSending(), screens.readSending()];
  await settled();
  assert.equal(count("sending"), before + 1);
  replies[0][1]("the first answer was lost");
  await settled();
  assert.equal(count("sending"), before + 2);
  replies[1][0]({ can_make: true, channels: [GERAL], meetings: [] });
  await Promise.all([one, two, three]);
  assert.equal(document.querySelectorAll("#channels .ch").length, 1);
  const last = screens.readSending();
  await settled();
  replies[2][1]("nor is anybody told that all is well when it is not");
  await assert.rejects(last);
});

it("lets the user name a Discord channel and say how large its files may be", async () => {
  await read({ channels: [{ ...DAILY, limit: 10 * MB }] });
  const size = $("#channels .ch select");
  assert.deepEqual([...size.options].map((o) => o.textContent), ["10 MB", "20 MB", "50 MB", "100 MB"], "with what the app found out");
  answers.sending.channels = [{ ...DAILY, limit: 50 * MB }];
  choose(size, String(50 * MB));
  assert.deepEqual(asked.at(-1), ["describe-channel", { id: DAILY.id, name: "daily", limit: 50 * MB }]);
  await settled();
  assert.deepEqual([...size.options].map((o) => o.textContent), ["20 MB", "50 MB", "100 MB"]);
  const name = $("#channels .ch input");
  name.value = "O time";
  name.dispatchEvent(new window.Event("change"));
  assert.deepEqual(asked.at(-1), ["describe-channel", { id: DAILY.id, name: "O time", limit: 50 * MB }]);
});

it("does not throw away a name that is being typed", async () => {
  await read({});
  const name = $("#channels input");
  name.focus();
  name.value = "O ti";
  await screens.readSending();
  assert.equal(name.value, "O ti");
  name.blur();
  await screens.readSending();
  assert.equal(name.value, DAILY.name, "nothing is being typed any more");
});

it("says what is wrong with an address that opens nothing", async () => {
  await read({ channels: [] });
  answers["open-channels"] = { trouble: { kind: "refused" } };
  $("#add-discord").click();
  $("#webhook").value = "https://discord.com/api/webhooks/123";
  $("#discord-form").dispatchEvent(new window.Event("submit", { cancelable: true }));
  await settled();
  assert.match(text("#discord-error"), /precisa vir inteiro/);
  assert.deepEqual([$("#discord-error").hidden, $("#webhook").value], [false, "https://discord.com/api/webhooks/123"], "and it is still there to be corrected");
});

it("says that a key just pasted is the new key of the channels that were here", async () => {
  await read({ channels: [GERAL] });
  answers["open-channels"] = { channels: [GERAL] };
  $("#add-slack").click();
  await settled();
  assert.equal(text("#pick-list small"), "privado · já adicionado");
  $("#other-slack").click();
  $("#token").value = "xoxb-2";
  $("#slack-form").dispatchEvent(new window.Event("submit", { cancelable: true }));
  await settled();
  assert.equal(text("#pick-list small"), "privado · já adicionado, chave renovada");
});

it("does not keep a key in the form once it opened something", async () => {
  await read({ channels: [] });
  $("#add-slack").click();
  await settled();
  $("#token").value = "xoxb-1";
  answers["open-channels"] = { channels: Array.from({ length: 30 }, (_, i) => ({ ...GERAL, id: `slack-T-${i}`, name: `#canal-${i}` })) };
  $("#slack-form").dispatchEvent(new window.Event("submit", { cancelable: true }));
  await settled();
  assert.equal($("#token").value, "");
  assert.deepEqual([document.querySelectorAll("#pick-list button").length, text("#pick-more")], [8, "E mais 22. Digite o nome para achar."]);
  $("#pick-q").value = "#CANAL-29";
  $("#pick-q").dispatchEvent(new window.Event("input"));
  $("#pick-list button").click();
  assert.deepEqual(asked.at(-1), ["add-channel", { id: "slack-T-29" }]);
});
