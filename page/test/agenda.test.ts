import assert from "node:assert/strict";
import { describe, it, type TestContext } from "node:test";
import { JSDOM } from "jsdom";
import type { FeedEvent } from "../src/bridge.ts";
import { isHome, readAgenda } from "../src/meet/agenda.ts";
import { MeetPage, type Recorder } from "../src/page.ts";

const time = (hour: number, minute = 0, day = 23) => new Date(2026, 11, day, hour, minute).getTime();
const NOW = time(9);
const stamp = (t: number) => new Date(t).toISOString().replace(/[-:]|\.\d+/g, "");
const instance = (name: string, t: number) => `${name}_${stamp(t)}`;

let labels = 0;
/** A card as Meet draws it on the newer layout. */
function card(id: string, title: string, shown: string, ariaLabel = true): string {
  const n = (labels += 1);
  return `<li><div role="button" tabindex="0" id="${id}" ${ariaLabel ? `aria-label="${title}"` : ""} aria-labelledby="t${n} w${n}">
    <span id="w${n}">${shown}</span><span id="t${n}">${title}</span></div></li>`;
}

function home(body: string, path = "/home") {
  const { window } = new JSDOM(`<!doctype html><title>Google Meet</title><body><ul>${body}</ul></body>`, {
    url: `https://meet.google.com${path}`,
  });
  return { window, document: window.document };
}

const brief = (body: string, now = NOW) =>
  readAgenda(home(body).document, now)?.map((m) => [m.title, m.start, m.end] as const) ?? null;

describe("the day's meetings on Meet's first page", () => {
  it("are read from the cards, in the order they start", () => {
    const { document } = home(
      card(instance("bbbb", time(14)), "Planning", "14:00 – 14:30") + card(instance("aaaa", time(10)), "Weekly", "10:00 – 11:30", false),
    );
    assert.deepEqual(readAgenda(document, NOW), [
      { title: "Weekly", start: time(10), end: time(11, 30), code: null, card: instance("aaaa", time(10)) },
      { title: "Planning", start: time(14), end: time(14, 30), code: null, card: instance("bbbb", time(14)) },
    ]);
  });

  it("are read with the hours of half a day", () => {
    assert.deepEqual(brief(card(instance("a", time(17, 15)), "One", "5:15 – 6:15\u202fPM")), [["One", time(17, 15), time(18, 15)]]);
    assert.deepEqual(brief(card(instance("a", time(11, 30)), "Two", "11:30 AM – 1:00 PM")), [["Two", time(11, 30), time(13)]]);
    assert.deepEqual(brief(card(instance("a", time(23)), "Late", "11:00 PM – 12:30 AM")), [["Late", time(23), time(0, 30, 24)]]);
  });

  it("that were moved are at the time shown, on the day of the others", () => {
    const moved = card(instance("a", time(8, 0, 21)), "Moved", "15:00 – 16:00");
    assert.deepEqual(brief(moved + card(instance("b", time(10)), "Weekly", "10:00 – 11:00")), [
      ["Weekly", time(10), time(11)],
      ["Moved", time(15), time(16)],
    ]);
  });

  it("without a time in their id take the one shown, and another button is not a meeting", () => {
    const body = card("aaaabbbbccccddddeeeeffff00", "Shared link", "16:00 – 17:00") + card("some-other-button-of-meet", "New meeting", "Start now");
    assert.deepEqual(brief(body), [["Shared link", time(16), time(17)]]);
  });

  it("of another day are not today's", () => {
    assert.equal(brief(card(instance("a", time(10, 0, 24)), "Tomorrow", "10:00 – 11:00")), null);
  });

  it("are read from the older layout too, with their code", () => {
    const old = `<div data-call-id="abc-defg-hij" data-begin-time="${time(10)}" data-end-time="${time(11)}"
      aria-label="10:00 AM. Weekly sync. abc-defg-hij"><div>10:00 AM</div><div>Weekly sync</div></div>`;
    assert.deepEqual(readAgenda(home(old, "/landing").document, NOW), [
      { title: "Weekly sync", start: time(10), end: time(11), code: "abc-defg-hij", card: null },
    ]);
  });

  it("are looked for on the first page alone", () => {
    for (const path of ["/", "/landing", "/home", "/u/1/home"]) assert.equal(isHome(path), true, path);
    for (const path of ["/abc-defg-hij", "/new", "/home/x"]) assert.equal(isHome(path), false, path);
  });
});

describe("the page, before a call", () => {
  function bench(t: TestContext, body: string) {
    t.mock.timers.enable({ apis: ["Date"], now: NOW });
    const { window, document } = home(body);
    const told: FeedEvent[] = [];
    const app = { tell: async (event: FeedEvent) => void told.push(event), piece: async () => {}, portrait: async () => {} };
    const page = new MeetPage(document, app, { connected: () => false, any: () => false }, () => ({}) as Recorder, window.MutationObserver);
    const seconds = (n: number) => {
      for (let i = 0; i < n; i += 1) (t.mock.timers.tick(1000), page.look());
    };
    const agendas = () => told.splice(0).flatMap((e) => (e.kind === "agenda" ? [e.meetings.map((m) => m.title)] : []));
    return { window, document, page, seconds, agendas };
  }
  const weekly = instance("a", time(10));

  it("tells the meetings once, and again when they change", (t) => {
    const b = bench(t, card(weekly, "Weekly", "10:00 – 11:00"));
    b.seconds(5);
    assert.deepEqual(b.agendas(), [["Weekly"]]);
    b.document.querySelector("ul")!.insertAdjacentHTML("beforeend", card(instance("b", time(12)), "Lunch", "12:00 – 13:00"));
    b.seconds(5);
    assert.deepEqual(b.agendas(), [["Weekly", "Lunch"]]);
  });

  it("says that there are none once more when it is known whose page it is", (t) => {
    const b = bench(t, "");
    b.seconds(14);
    assert.deepEqual(b.agendas(), [[]]);
    b.document.body.insertAdjacentHTML("beforeend", '<a aria-label="Google Account: Davi Melo (davi@example.com)"></a>');
    b.seconds(3);
    assert.deepEqual(b.agendas(), [[]], "and once");
  });

  it("says there are none only after the page had time to draw them", (t) => {
    const b = bench(t, "");
    b.seconds(9);
    assert.deepEqual(b.agendas(), []);
    b.seconds(5);
    assert.deepEqual(b.agendas(), [[]]);
  });

  it("does not take another day, which the user is looking at, for a free one", (t) => {
    const b = bench(t, card(instance("a", time(10, 0, 24)), "Tomorrow", "10:00 – 11:00"));
    b.seconds(30);
    assert.deepEqual(b.agendas(), []);
  });

  it("joins by pressing the card, once, as soon as it is drawn", (t) => {
    const b = bench(t, "");
    let presses = 0;
    b.document.addEventListener("click", (event) => (presses += (event.target as Element).id === weekly ? 1 : 0));
    b.page.join(weekly);
    b.seconds(3);
    b.document.querySelector("ul")!.innerHTML = card(weekly, "Weekly", "10:00 – 11:00");
    b.seconds(3);
    assert.equal(presses, 1);
  });

  it("forgets a meeting whose card does not come", (t) => {
    const b = bench(t, "");
    b.page.join(weekly);
    b.seconds(31);
    assert.equal(b.window.sessionStorage.length, 0);
  });
});
