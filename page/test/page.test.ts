import assert from "node:assert/strict";
import { describe, it, type TestContext } from "node:test";
import { base64, tauri, type FeedEvent } from "../src/bridge.ts";
import { MeetPage, type Recorder } from "../src/page.ts";
import type { MeetOptions } from "../sim/meet.ts";
import { ANA, BIA, meet } from "./helpers.ts";

function bench(t: TestContext, options: MeetOptions = {}) {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 1_000_000 });
  const { fake, document, window } = meet(options);
  const told: FeedEvent[] = [];
  const call = { connected: false, broken: false, doubted: [] as string[], stopped: 0, scans: 0 };
  const recorder: Recorder = {
    scan: () => void (call.scans += 1),
    settleDoubts: async () => {},
    doubt: (track) => void call.doubted.push(track),
    fileOf: (track) => (track === null ? undefined : "camera-00"),
    stop: async () => void (call.stopped += 1),
  };
  const portraits: string[][] = [];
  const app = {
    tell: async (event: FeedEvent) => void told.push(event),
    piece: async () => {},
    portrait: async (...given: string[]) => void portraits.push(given),
  };
  const connections = { connected: () => call.connected, any: () => call.connected || call.broken };
  const page = new MeetPage(document, app, connections, () => recorder, window.MutationObserver, async (_, address) => {
    if (address.includes("broken")) throw new Error("no such picture");
    return `drawn ${address}`;
  });
  // Nothing has a size here. As far as it matters, each picture is in the middle of its tile.
  window.HTMLElement.prototype.getBoundingClientRect = function () {
    const [left, side] = this.tagName === "IMG" ? [40, 80] : [0, 160];
    return new window.DOMRect(left, left, side, side);
  };
  const seconds = (n: number) => {
    for (let i = 0; i < n; i += 1) {
      t.mock.timers.tick(1000);
      page.look();
    }
  };
  const take = (kind: FeedEvent["kind"]) => told.splice(0).filter((e) => e.kind === kind);
  /** In the call, and recorded. */
  const record = async () => {
    call.connected = true;
    fake.join();
    page.begin();
    await changes();
  };
  return { page, fake, document, call, told, portraits, seconds, take, record };
}

const changes = () => new Promise<void>((done) => setImmediate(done));

describe("the page", () => {
  it("says when the call starts and ends, and gives signs of life in between", (t) => {
    const b = bench(t);
    b.fake.lobby();
    b.seconds(2);
    assert.deepEqual(b.take("presence").map((e) => e.kind === "presence" && [e.code, e.title, e.in_call]), [
      ["abc-defg-hij", "Meet - Weekly", false],
    ]);
    b.call.connected = true;
    b.fake.join();
    b.seconds(11);
    assert.equal(b.take("presence").length, 3, "at once and every five seconds");
    b.fake.leave();
    b.call.connected = false;
    b.seconds(1);
    const [left] = b.take("presence");
    assert.equal(left?.kind === "presence" && left.in_call, false);
  });

  it("is back in the call when the connection is, with the toolbar still away", (t) => {
    const b = bench(t);
    b.call.connected = true;
    b.fake.join();
    b.seconds(1);
    b.fake.setToolbar(false);
    Object.assign(b.call, { connected: false, broken: true });
    b.seconds(60);
    b.call.connected = true;
    b.seconds(1);
    const states = b.take("presence").map((e) => e.kind === "presence" && e.in_call);
    assert.deepEqual([states[0], states[1], states.at(-1)], [true, false, true]);
  });

  it("records nothing and reads no captions until the app asks", async (t) => {
    const b = bench(t, { captionsOn: true });
    b.call.connected = true;
    b.fake.join();
    b.fake.say(ANA, "Private");
    b.seconds(3);
    await changes();
    assert.equal(b.call.scans, 0);
    assert.equal(b.told.some((e) => e.kind === "captions" || e.kind === "tile"), false);
  });

  it("tells captions as they change, the last words included", async (t) => {
    const b = bench(t);
    b.call.connected = true;
    b.fake.join();
    b.page.begin();
    await changes();
    b.seconds(5);
    assert.deepEqual(b.take("captions_state").map((e) => e.kind === "captions_state" && e.on), [true]);
    assert.equal(b.fake.region!.style.opacity, "0");
    t.mock.timers.tick(300);
    b.fake.say(ANA, "So");
    await changes();
    b.fake.say(ANA, "So the budget");
    b.fake.say(BIA, "Wait");
    await changes();
    t.mock.timers.tick(200);
    b.fake.say(BIA, "Wait, what?");
    await b.page.end();
    const texts = b.take("captions").map((e) => (e.kind === "captions" ? e.rows.map((r) => r.text) : []));
    assert.deepEqual(texts, [["So"], ["So the budget", "Wait"], ["Wait, what?"]]);
    assert.equal(b.call.stopped, 1);
  });

  it("tells everything again to a second recording", async (t) => {
    const b = bench(t, { captionsOn: true });
    b.call.connected = true;
    b.fake.join();
    b.fake.addPerson(ANA);
    b.fake.say(ANA, "One");
    for (let recording = 0; recording < 2; recording += 1) {
      b.page.begin();
      await changes();
      b.seconds(2);
      const all = b.told.splice(0);
      assert.equal(all.filter((e) => e.kind === "tile" && e.name === "Ana Lima").length, 1);
      assert.equal(all.filter((e) => e.kind === "captions").length, 1);
      assert.equal(all.filter((e) => e.kind === "microphone").length, 1);
      await b.page.end();
    }
  });

  it("tells of a tile that went, once, and of who comes back", async (t) => {
    const b = bench(t);
    b.fake.addPerson(ANA);
    b.fake.addPerson(BIA);
    await b.record();
    b.seconds(2);
    b.take("tile");
    const last = Date.now();
    b.fake.removePerson(ANA.id);
    b.seconds(4);
    assert.deepEqual(b.take("tile_gone"), [], "Meet can be moving it");
    b.seconds(20);
    assert.deepEqual(b.take("tile_gone"), [{ kind: "tile_gone", t: last, participant: ANA.id }], "and it went when it was last seen");
    b.fake.addPerson(ANA);
    b.seconds(1);
    assert.deepEqual(b.take("tile").map((e) => e.kind === "tile" && e.name), ["Ana Lima"]);
    b.fake.removePerson(ANA.id);
    b.seconds(3);
    b.fake.addPerson(ANA);
    b.seconds(20);
    assert.deepEqual(b.told.filter((e) => e.kind.startsWith("tile")), [], "it was only moved");
  });

  it("says of nobody that they left when all the tiles are gone at once", async (t) => {
    const b = bench(t);
    b.fake.addPerson(ANA);
    await b.record();
    b.seconds(2);
    const tiles = b.document.querySelector("main")!;
    const all = [...tiles.children];
    tiles.replaceChildren();
    b.seconds(30);
    tiles.append(all[0]!);
    b.seconds(2);
    tiles.append(...all);
    b.seconds(10);
    assert.deepEqual(b.take("tile_gone"), []);
  });

  it("gives the picture of who has no camera, once in each recording", async (t) => {
    const b = bench(t);
    const at = (name: string) => `https://lh3.googleusercontent.com/a/${name}=s96-c`;
    b.fake.addPerson({ ...ANA, portrait: at("ana") });
    b.fake.addPerson({ ...BIA, portrait: at("broken") });
    for (let recording = 0; recording < 2; recording += 1) {
      await b.record();
      assert.deepEqual(b.portraits, [], "it can still be of who sat there before");
      b.seconds(5);
      await changes();
      assert.deepEqual(b.portraits.splice(0), [["Ana Lima", `drawn ${at("ana")}`]]);
      assert.equal(b.told.splice(0).some((e) => e.kind === "problem"), false, "nothing is said of the other one");
      await b.page.end();
    }
  });

  it("does not give one's picture under the name of whoever sat there before", async (t) => {
    const b = bench(t);
    const at = (name: string) => `https://lh3.googleusercontent.com/a/${name}`;
    b.fake.addPerson({ ...ANA, portrait: at("bia") });
    await b.record();
    b.document.querySelector("img")!.src = at("ana");
    b.seconds(3);
    await changes();
    assert.deepEqual(b.portraits, [["Ana Lima", `drawn ${at("ana")}`]]);
  });

  it("says that it cannot see the microphone's button while Meet hides its toolbar", async (t) => {
    const b = bench(t, { captionsOn: true });
    b.call.connected = true;
    b.fake.join();
    b.page.begin();
    await changes();
    b.seconds(3);
    b.fake.setToolbar(false);
    b.seconds(3);
    // Muted with the keyboard, before the toolbar is back.
    b.fake.setToolbar(true);
    b.fake.setMuted(true);
    b.seconds(3);
    assert.deepEqual(b.take("microphone").map((e) => e.kind === "microphone" && e.muted), [false, null, true]);
  });

  it("chooses the language once the captions are on, once in each call it is asked for", async (t) => {
    const b = bench(t);
    const pass = async (n: number) => {
      for (let i = 0; i < n; i += 1) (b.seconds(1), await changes());
    };
    b.call.connected = true;
    b.fake.join();
    b.page.captionLanguage("pt-BR");
    await pass(3);
    assert.equal(b.fake.settingsOpened, 0, "nothing is touched before the recording");
    b.page.begin();
    await pass(1);
    assert.equal(b.fake.settingsOpened, 0, "one dialog at a time: the captions come first");
    await pass(12);
    assert.deepEqual([b.fake.spoken, b.fake.captionsOn, b.fake.settingsOpened], ["pt-BR", true, 1]);
    assert.deepEqual(b.take("caption_language").map((e) => e.kind === "caption_language" && [e.language, e.set]), [["pt-BR", true]]);
    b.page.captionLanguage("");
    await pass(6);
    assert.equal(b.fake.settingsOpened, 1, "no language leaves Meet's own");
  });

  it("gives up on a language after three tries, and says it once", async (t) => {
    const b = bench(t, { captionsOn: true });
    b.call.connected = true;
    b.fake.join();
    b.page.captionLanguage("xx-XX");
    b.page.begin();
    for (let i = 0; i < 40; i += 1) (b.seconds(1), await changes());
    assert.equal(b.fake.settingsOpened, 3);
    assert.deepEqual(b.take("caption_language").map((e) => e.kind === "caption_language" && e.set), [false]);
  });

  it("passes a doubt on to the recorder", async (t) => {
    const b = bench(t);
    b.page.check("camera-00");
    b.page.begin();
    await changes();
    b.page.check("camera-00");
    assert.deepEqual(b.call.doubted, ["camera-00"]);
  });
});

describe("the bridge", () => {
  it("tries a piece again, under the same number", async () => {
    const asked: unknown[] = [];
    let failures = 2;
    const window = {
      __TAURI_INTERNALS__: {
        invoke: async (command: string, payload: unknown) => {
          asked.push([command, payload]);
          if (failures-- > 0) throw new Error("busy");
        },
      },
    };
    await tauri(window).piece("sound", 7, new Uint8Array([1, 2, 3]));
    assert.equal(asked.length, 3);
    assert.deepEqual(asked[2], ["feed_piece", { track: "sound", seq: 7, data: "AQID" }]);
    await assert.rejects(tauri({}).piece("sound", 0, new Uint8Array()));
  });

  it("gives a picture by itself, and not as an event", async () => {
    const asked: unknown[] = [];
    const invoke = async (...given: unknown[]) => void asked.push(given);
    await tauri({ __TAURI_INTERNALS__: { invoke } }).portrait("Ana", "AQID");
    assert.deepEqual(asked, [["feed_portrait", { name: "Ana", data: "AQID" }]]);
  });

  it("writes base64 for pieces longer than one call can spread", () => {
    const bytes = Uint8Array.from({ length: 100_000 }, (_, i) => i % 251);
    assert.deepEqual(new Uint8Array(Buffer.from(base64(bytes), "base64")), bytes);
  });
});
