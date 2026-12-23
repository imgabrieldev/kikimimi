import assert from "node:assert/strict";
import { describe, it, type TestContext } from "node:test";
import { chooseLanguage } from "../src/meet/captionLanguage.ts";
import type { MeetOptions } from "../sim/meet.ts";
import { ANA, meet, named, PAGES } from "./helpers.ts";

function inCall(t: TestContext, options: MeetOptions = {}) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { fake, document } = meet({ captionsOn: true, ...options });
  fake.join();
  fake.addPerson(ANA);
  /** Chooses, and lets the time a page takes to draw go by. */
  const choose = async (language: string) => {
    let done = false;
    const state = chooseLanguage(document, language).finally(() => (done = true));
    for (let i = 0; i < 400 && !done; i += 1) {
      await new Promise((next) => setImmediate(next));
      t.mock.timers.tick(100);
    }
    return state;
  };
  const left = () => document.querySelectorAll('[role="dialog"], [role="menu"], [aria-expanded="true"]').length;
  return { fake, document, choose, left };
}

describe("the language of the captions", () => {
  for (const page of PAGES)
    it(`is chosen, and what was opened is put away: ${named(page)}`, async (t) => {
      const { fake, choose, left } = inCall(t, { ...page, dialogDelay: 700 });
      assert.equal(await choose("pt-BR"), "set");
      assert.deepEqual([fake.spoken, fake.translatedTo], ["pt-BR", ""], "and nothing is translated");
      assert.equal(left(), 0);
      assert.equal(fake.captionsOn, true);
    });

  for (const language of ["en", "pt"] as const)
    it(`is found by its words when no icon tells, and behind its tab: ${language}`, async (t) => {
      const { fake, choose, left } = inCall(t, { language, settingsIcons: false, lazyTab: true });
      assert.equal(await choose("pt-BR"), "set");
      assert.deepEqual([fake.spoken, left()], ["pt-BR", 0]);
    });

  it("is found behind its tab by the icon", async (t) => {
    const { fake, choose } = inCall(t, { lazyTab: true });
    assert.equal(await choose("es-ES"), "set");
    assert.equal(fake.spoken, "es-ES");
  });

  it("is said to have failed when Meet does not have it, with everything put away", async (t) => {
    const { fake, choose, left } = inCall(t);
    assert.equal(await choose("xx-XX"), "failed");
    assert.deepEqual([fake.spoken, left()], ["en-US", 0]);
  });

  it("is said to have failed when the list goes back to another one", async (t) => {
    const { fake, choose } = inCall(t);
    Object.defineProperty(fake, "spoken", { get: () => "en-US", set: () => {} });
    assert.equal(await choose("pt-BR"), "failed");
  });

  it("waits for a toolbar that is away, and never opens the menu of a tile", async (t) => {
    const { fake, document, choose } = inCall(t);
    let tiles = 0;
    for (const button of document.querySelectorAll("[data-participant-id] button")) button.addEventListener("click", () => (tiles += 1));
    fake.setToolbar(false);
    assert.equal(await choose("pt-BR"), "waiting");
    fake.setToolbar(true);
    document.querySelector('[data-sim="toolbar"] > button[aria-expanded]:last-child')!.remove();
    assert.equal(await choose("pt-BR"), "failed");
    assert.deepEqual([tiles, fake.settingsOpened], [0, 0]);
  });

  it("leaves the user's own dialog open, and the keyboard where it was", async (t) => {
    const { document, choose } = inCall(t);
    const mine = document.createElement("div");
    mine.setAttribute("role", "dialog");
    mine.innerHTML = '<input><button><i class="google-symbols">close</i></button>';
    mine.querySelector("button")!.addEventListener("click", () => mine.remove());
    document.body.append(mine);
    mine.querySelector("input")!.focus();
    assert.equal(await choose("pt-BR"), "set");
    assert.equal(mine.isConnected, true);
    assert.equal(document.activeElement, mine.querySelector("input"));
  });
});
