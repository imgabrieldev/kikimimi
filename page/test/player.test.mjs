// The player in jsdom: what is in sight at each moment of a huddle. How a recording plays is checked in a browser, by
// sim/screens.mjs.
import assert from "node:assert/strict";
import { it } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const { window, document } = openScreens("pt-BR", {});
const media = window.HTMLMediaElement.prototype;
Object.assign(media, { play: async () => {}, pause: () => {}, load: () => {} });
const { Mosaic } = await import(new URL("mosaic.js", UI));

const MINUTE = 60_000;
const track = (name, media, offset = 0, end = MINUTE) => ({ name, media, offset, end });
const box = document.getElementById("mosaic");

it("has the film of a huddle's window for as long as that was in sight", () => {
  const player = new Mosaic(box, "Você");
  const tracks = [track("sound", "sound"), track("window", "window", 2000, 35_000), track("window.2", "window", 40_000)];
  const window_gone = [{ from: 20_000, to: 30_000 }, { from: 50_000, to: Number.MAX_SAFE_INTEGER }];
  player.open({ duration: MINUTE, code: "slack-huddle", tracks, tiles: [], window_gone }, tracks.map(({ name }) => name));
  const cells = [...box.querySelectorAll(".cell")];
  const isSeen = (at) => { player.currentTime = at; return !cells[0].hidden; };
  assert.equal(cells.length, 1, "its two files are one picture");
  assert.deepEqual([1, 10, 25, 32, 37, 45, 55].map(isSeen), [false, true, false, true, false, true, false]);
  isSeen(10);
  cells[0].click();
  assert.deepEqual([cells[0].title, box.classList.contains("solo")], ["", false], "it is nobody who could be larger");
  player.close();
});
