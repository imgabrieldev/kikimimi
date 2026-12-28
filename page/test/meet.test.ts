import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { InCall, meetingCode, readAccount, readMuted, readTiles } from "../src/meet/call.ts";
import { CaptionReader, findRegion, setHidden } from "../src/meet/captions.ts";
import { CaptionsSwitch } from "../src/meet/captionsSwitch.ts";
import { ANA, BIA, meet, named, PAGES } from "./helpers.ts";

const CODE = "abc-defg-hij";
/** The call's connections: one that is up, one that broke, and none. */
const UP = { connected: () => true, any: () => true };
const BROKEN = { connected: () => false, any: () => true };
const NONE = { connected: () => false, any: () => false };

for (const options of PAGES) {
  describe(`Meet in ${named(options)}`, () => {
    it("tells the call from the lobby, with captions on and off", () => {
      for (const captionsOn of [true, false]) {
        const { fake, document } = meet({ ...options, captionsOn });
        const inCall = new InCall();
        fake.lobby();
        assert.equal(inCall.read(document, CODE, UP, 0), false);
        fake.join();
        assert.equal(inCall.read(document, CODE, UP, 1), true);
      }
    });

    it("reads every row, and none of the region's own buttons", () => {
      const { fake, document } = meet({ ...options, captionsOn: true });
      fake.join();
      const reader = new CaptionReader();
      assert.equal(reader.read(findRegion(document)), null);
      fake.say(ANA, "So the budget");
      fake.say(BIA, "Wait");
      fake.say(fake.me, "arrow_downward is an icon");
      const change = reader.read(findRegion(document))!;
      assert.deepEqual(
        change.rows.map((r) => [r.speaker, r.text]),
        [["Ana Lima", "So the budget"], ["Bia", "Wait"], [fake.words.you, "arrow_downward is an icon"]],
      );
      assert.equal(reader.read(findRegion(document)), null, "nothing changed");
      fake.say(ANA, "So the budget is closed.");
      assert.deepEqual(reader.read(findRegion(document)), {
        rows: [{ row: change.rows[0]!.row, speaker: "Ana Lima", text: "So the budget is closed." }],
        gone: [],
      });
    });

    it("turns captions on, out of sight, and puts away the dialog it opened", () => {
      const { fake, document } = meet(options);
      fake.join();
      const captions = new CaptionsSwitch(document);
      const states = Array.from({ length: 5 }, () => captions.step());
      assert.equal(states.at(-1), "on");
      assert.equal(fake.captionsOn, true);
      assert.equal(fake.togglePresses, 1);
      assert.equal(captions.hidden, true);
      assert.equal(document.querySelector('[role="dialog"]'), null);
    });

    it("leaves captions the user already had where they are", () => {
      const { fake, document } = meet({ ...options, captionsOn: true });
      fake.join();
      const captions = new CaptionsSwitch(document);
      assert.equal(captions.step(), "on");
      assert.deepEqual([fake.togglePresses, fake.menuPresses, captions.hidden], [0, 0, false]);
    });
  });
}

describe("the captions switch", () => {
  const settle = (captions: CaptionsSwitch) => Array.from({ length: 6 }, () => captions.step()).at(-1);
  const userPresses = (document: Document) => {
    const icon = (name: string) => [...document.querySelectorAll("i")].find((i) => i.textContent === name)?.closest("button");
    if (icon("closed_caption")) return icon("closed_caption")!.click();
    icon("translate_cc")!.click();
    icon("check")!.click();
    icon("translate_cc")!.click();
  };

  for (const toolbar of ["switch", "dialog"] as const)
    it(`shows them to a user who presses the button, and hides them at the next press (${toolbar})`, () => {
      const { fake, document } = meet({ toolbar });
      fake.join();
      const captions = new CaptionsSwitch(document);
      settle(captions);
      userPresses(document);
      assert.equal(fake.captionsOn, false);
      assert.equal(settle(captions), "on");
      assert.deepEqual([fake.captionsOn, captions.hidden], [true, false]);
      userPresses(document);
      settle(captions);
      assert.deepEqual([fake.captionsOn, captions.hidden], [true, true]);
    });

  it("does not press again while the dialog draws itself", async () => {
    const { fake, document } = meet({ dialogDelay: 20 });
    fake.join();
    const captions = new CaptionsSwitch(document);
    for (let i = 0; i < 5; i += 1) assert.equal(captions.step(), "waiting");
    assert.equal(fake.menuPresses, 1);
    await new Promise((done) => setTimeout(done, 40));
    assert.equal(settle(captions), "on");
  });

  it("waits for a toolbar that is away, and does not take its absence for captions off", () => {
    const { fake, document } = meet();
    fake.join();
    fake.setToolbar(false);
    const captions = new CaptionsSwitch(document);
    assert.equal(captions.step(), "waiting");
    fake.setToolbar(true);
    settle(captions);
    fake.setToolbar(false);
    assert.equal(captions.step(), "on");
  });

  it("gives up on a button that does nothing", () => {
    const { document } = meet();
    document.body.innerHTML = '<button><i class="google-symbols">closed_caption_off</i></button>';
    let presses = 0;
    document.querySelector("button")!.addEventListener("click", () => (presses += 1));
    const captions = new CaptionsSwitch(document);
    const states = Array.from({ length: 30 }, () => captions.step());
    assert.equal(states.at(-1), "failed");
    assert.equal(presses, 4);
  });
});

describe("the captions", () => {
  it("say which rows went away, and give a redrawn row another number", () => {
    const { fake, document } = meet({ captionsOn: true });
    fake.join();
    const reader = new CaptionReader();
    fake.say(ANA, "One");
    fake.say(BIA, "Two");
    const [ana, bia] = reader.read(findRegion(document))!.rows;
    fake.dropRow(ANA.id);
    assert.deepEqual(reader.read(findRegion(document)), { rows: [], gone: [ana!.row] });
    fake.redraw();
    const redrawn = reader.read(findRegion(document))!;
    assert.deepEqual(redrawn.gone, [bia!.row]);
    assert.equal(redrawn.rows[0]!.text, "Two");
    assert.notEqual(redrawn.rows[0]!.row, bia!.row);
    assert.deepEqual(reader.read(null), { rows: [], gone: [redrawn.rows[0]!.row] });
  });

  it("are read whole when one person's row is alone, and when its words are in pieces", () => {
    const { document } = meet();
    document.body.innerHTML = `<div role="region" tabindex="0"><div><div>
      <div><img><span>Ana</span></div><div><span>Two </span><span>parts</span></div></div></div></div>`;
    assert.deepEqual(new CaptionReader().read(findRegion(document))!.rows, [{ row: 1, speaker: "Ana", text: "Two parts" }]);
  });

  it("are read row by row when nothing but rows is there, without the buttons a row may have", () => {
    const { document } = meet();
    const row = (name: string, text: string) =>
      `<div><div><img><span>${name}</span></div><div>${text}</div><button><span>Translate</span></button></div>`;
    document.body.innerHTML = `<div role="region" tabindex="0"><div>${row("Ana", "One")}${row("Bia", "Two")}</div></div>`;
    assert.deepEqual(
      new CaptionReader().read(findRegion(document))!.rows.map((r) => [r.speaker, r.text]),
      [["Ana", "One"], ["Bia", "Two"]],
    );
  });

  it("are found when Meet drops the region's tabindex, and a long list is not them", () => {
    const { fake, document } = meet({ captionsOn: true });
    fake.join();
    fake.say(ANA, "One");
    fake.region!.removeAttribute("tabindex");
    assert.equal(findRegion(document), fake.region);
    for (let i = 0; i < 12; i += 1) fake.say(ANA, `Message ${i}`, `m${i}`);
    assert.equal(findRegion(document), null);
  });

  it("go out of sight without leaving the page, and come back as they were", () => {
    const { fake } = meet({ captionsOn: true });
    fake.join();
    fake.region!.style.position = "fixed";
    setHidden(fake.region!, false);
    assert.equal(fake.region!.style.position, "fixed", "Meet's own style is not touched");
    setHidden(fake.region!, true);
    assert.equal(fake.region!.style.opacity, "0");
    setHidden(fake.region!, false);
    assert.equal(fake.region!.style.opacity, "");
  });
});

describe("the call", () => {
  it("goes on while the toolbar is away, and ends with its connection", () => {
    const { fake, document } = meet();
    const inCall = new InCall();
    fake.join();
    assert.equal(inCall.read(document, CODE, UP, 1_000), true);
    fake.setToolbar(false);
    assert.equal(inCall.read(document, CODE, UP, 2_000), true);
    assert.equal(inCall.read(document, "zzz-zzzz-zzz", UP, 3_000), false, "another call was not seen yet");
    fake.setToolbar(true);
    inCall.read(document, CODE, UP, 4_000);
    fake.leave();
    assert.equal(inCall.read(document, CODE, NONE, 5_000), false);
    assert.equal(inCall.read(document, CODE, NONE, 24_000), false);
    assert.equal(inCall.read(document, CODE, UP, 25_000), false, "the address alone does not bring it back");
  });

  it("is still the same one when a connection that broke is back, while the toolbar is away", () => {
    const { fake, document } = meet();
    const inCall = new InCall();
    fake.join();
    inCall.read(document, CODE, UP, 1_000);
    fake.setToolbar(false);
    assert.equal(inCall.read(document, CODE, BROKEN, 2_000), false);
    assert.equal(inCall.read(document, CODE, BROKEN, 300_000), false, "however long that takes");
    assert.equal(inCall.read(document, CODE, UP, 301_000), true);
    // The broken one is closed before the next is made.
    assert.equal(inCall.read(document, CODE, NONE, 302_000), false);
    assert.equal(inCall.read(document, CODE, NONE, 320_999), false);
    assert.equal(inCall.read(document, CODE, UP, 320_999), true);
  });

  it("has its code in the address, and other pages have none", () => {
    assert.equal(meetingCode("/abc-defg-hij"), CODE);
    for (const path of ["/", "/landing", "/abc-defg-hij/more", "/new"]) assert.equal(meetingCode(path), null);
  });

  it("names people by their name, not by the label of the button that pins them", () => {
    for (const language of ["en", "pt"] as const) {
      const { fake, document } = meet({ language });
      fake.addPerson(ANA);
      fake.addPerson(fake.me);
      assert.deepEqual(readTiles(document).map((t) => t.name), ["Ana Lima", fake.words.you]);
    }
  });

  it("reads the microphone, and not the camera's button beside it", () => {
    const { fake, document } = meet();
    assert.equal(readMuted(document), null);
    fake.lobby();
    assert.equal(readMuted(document), false);
    fake.setMuted(true);
    assert.equal(readMuted(document), true);
  });

  it("learns whose account it is in either language, and nothing from another label", () => {
    for (const language of ["en", "pt"] as const)
      assert.deepEqual(readAccount(meet({ language }).document), { name: "Davi Melo", address: "davi@example.com" });
    assert.deepEqual(
      readAccount(meet({ me: "Bia (RH) Reis", address: "Bia.Reis@Example.com" }).document),
      { name: "Bia (RH) Reis", address: "bia.reis@example.com" },
    );
    const wide = meet().document;
    wide.body.innerHTML = '<a aria-label="Google 账号\uFF1ACaio Lima (caio@example.com)"></a>';
    assert.deepEqual(readAccount(wide), { name: "Caio Lima", address: "caio@example.com" }, "some languages have a wide colon");
    const { document } = meet();
    document.body.innerHTML = '<a aria-label="Write to help@example.com"></a>';
    assert.equal(readAccount(document), null);
  });
});
