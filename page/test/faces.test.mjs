// The player's tiles in jsdom: who has one at each moment, in which place, and who is marked. How they look is checked
// in a browser, by sim/screens.mjs.
import assert from "node:assert/strict";
import { beforeEach, it } from "node:test";
import { openScreens, UI } from "./ui.mjs";

const { window, document } = openScreens("pt-BR", {});
const media = window.HTMLMediaElement.prototype;
Object.assign(media, { play: async () => {}, pause: () => {}, load: () => {} });
const { Mosaic } = await import(new URL("mosaic.js", UI));

const MINUTE = 60_000;
const track = (name, media, offset = 0, end = MINUTE) => ({ name, media, offset, end });
const SOUND = track("sound", "sound");
const tile = (tile, name, at = 0) => ({ tile, name, at });
const face = (name, more = {}) => ({ name, is_user: false, here: [[0, MINUTE]], speaks: [], picture: null, ...more });
const ME = face("Davi Melo", { is_user: true });
const box = document.getElementById("mosaic");
let player;
const open = ({ tracks = [], tiles = [], cameras_off = [], window_gone, ...known }) => {
  const recording = { duration: MINUTE, code: "abc-defg-hij", tracks: [SOUND, ...tracks], tiles, cameras_off, window_gone };
  player.open(recording, recording.tracks.map(({ name }) => name), known);
};
beforeEach(() => {
  player?.close();
  player = new Mosaic(box, "Você");
});

/**
 * The tiles in sight, in the order of their places: `Ana` for a camera, `(Ana)` for a face, `!` for whoever is marked.
 */
function seen(at) {
  if (at !== undefined) player.currentTime = at;
  const boxes = [...box.querySelectorAll(".cell")].filter((one) => !one.hidden).sort((a, b) => a.style.order - b.style.order);
  return boxes.map((one) => {
    if (one.classList.contains("more")) return one.textContent;
    const name = one.querySelector(".nm").textContent, isCamera = one.querySelector("video.on") !== null;
    return (isCamera ? name : `(${name})`) + (one.classList.contains("speaks") ? "!" : "");
  });
}
const cellOf = (name) => [...box.querySelectorAll(".cell")].find((one) => !one.hidden && one.querySelector(".nm")?.textContent === name);

it("has a face for whoever is there without a camera, for as long as they are", () => {
  open({ faces: [ME, face("Ana Lima"), face("Bia", { here: [[10_000, 30_000], [40_000, MINUTE]] })] });
  assert.deepEqual(seen(59.9), ["(Você)", "(Ana Lima)", "(Bia)"], "to the very end");
  assert.deepEqual([seen(5), seen(20), seen(35), seen(59)], [["(Você)", "(Ana Lima)"], ["(Você)", "(Ana Lima)", "(Bia)"], ["(Você)", "(Ana Lima)"], ["(Você)", "(Ana Lima)", "(Bia)"]]);
  assert.equal(box.querySelector(".none"), null);
  assert.equal(cellOf("Ana Lima").classList.contains("alone"), true, "on a ground that is not the black around it");
  assert.deepEqual([cellOf("Ana Lima").querySelector(".av").textContent, cellOf("Você").querySelector(".av.me") !== null], ["AL", true]);
});

it("has the picture of who has one, and their initials when it is not there", () => {
  open({ faces: [face("Ana Lima", { picture: "face-00.jpg" })] });
  const image = cellOf("Ana Lima").querySelector("img");
  assert.match(image.src, /face-00\.jpg$/);
  image.dispatchEvent(new window.Event("error"));
  assert.equal(cellOf("Ana Lima").querySelector(".av").textContent, "AL");
});

it("gives a camera the place of whoever has it, when it comes and when it goes", () => {
  const tracks = [track("camera-00", "camera", 10_000, 20_000), track("camera-01", "own_camera", 15_000, 40_000), track("camera-02", "camera")];
  open({ tracks, tiles: [tile("camera-00", "Ana Lima"), tile("camera-02", "Guest")], faces: [ME, face("Ana Lima"), face("Bia")] });
  assert.deepEqual(seen(5), ["(Você)", "(Ana Lima)", "(Bia)", "Guest"], "a camera of nobody that is known comes last");
  assert.deepEqual(seen(12), ["(Você)", "Ana Lima", "(Bia)", "Guest"]);
  assert.deepEqual(seen(17), ["Você", "Ana Lima", "(Bia)", "Guest"]);
  assert.deepEqual(seen(30), ["Você", "(Ana Lima)", "(Bia)", "Guest"]);
});

it("moves no camera in the page, which would stop it", () => {
  const tracks = [track("camera-00", "camera", 10_000, 20_000), track("camera-01", "camera")];
  open({ tracks, tiles: [tile("camera-00", "Ana Lima"), tile("camera-01", "Bia")], faces: [face("Ana Lima"), face("Bia")] });
  const moved = [];
  new window.MutationObserver((all) => moved.push(...all)).observe(box, { childList: true });
  for (const at of [5, 15, 30, 15, 5]) seen(at);
  return Promise.resolve().then(() => assert.deepEqual(moved, []));
});

it("does not show the face of who left for the moment in which their seat has another name", () => {
  const faces = [face("Bia", { here: [[0, 30_000]] }), face("Caio", { here: [[30_000, MINUTE]] })];
  open({ tracks: [track("camera-00", "camera")], tiles: [tile("camera-00", "Bia"), tile("camera-00", "Caio", 29_500)], faces });
  assert.deepEqual([seen(29.4), seen(29.6), seen(30.1)], [["Bia"], ["Caio"], ["Caio"]]);
});

it("marks whoever speaks, by their face or their camera", () => {
  const faces = [face("Ana Lima", { speaks: [[1000, 2000], [5000, 6000]] }), face("Bia", { speaks: [[1500, 3000]] })];
  open({ tracks: [track("camera-00", "camera")], tiles: [tile("camera-00", "Ana Lima")], faces });
  assert.deepEqual([0.5, 1, 1.6, 2, 3, 5.5].map(seen), [
    ["Ana Lima", "(Bia)"], ["Ana Lima!", "(Bia)"], ["Ana Lima!", "(Bia)!"], ["Ana Lima", "(Bia)!"], ["Ana Lima", "(Bia)"], ["Ana Lima!", "(Bia)"],
  ]);
});

it("puts whoever is clicked in front, and keeps them there when their camera comes", () => {
  open({ tracks: [track("camera-00", "camera", 10_000)], tiles: [tile("camera-00", "Ana Lima")], faces: [ME, face("Ana Lima")] });
  seen(5);
  assert.equal(cellOf("Ana Lima").title, "Clique numa pessoa para ver só ela em destaque");
  cellOf("Ana Lima").click();
  const inFront = () => [box.classList.contains("solo"), box.querySelector(".main .nm")?.textContent];
  assert.deepEqual([inFront(), seen()], [[true, "Ana Lima"], ["(Ana Lima)", "(Você)"]]);
  assert.deepEqual([seen(20), inFront()], [["Ana Lima", "(Você)"], [true, "Ana Lima"]]);
  cellOf("Ana Lima").click();
  assert.deepEqual([inFront(), seen()], [[false, undefined], ["(Você)", "Ana Lima"]]);
});

it("makes the camera large that is clicked, of two that one person has", () => {
  const tracks = [track("camera-00", "camera"), track("camera-01", "camera", 0, 30_000)];
  open({ tracks, tiles: [tile("camera-00", "Ana Lima"), tile("camera-01", "Ana Lima")], faces: [face("Ana Lima"), face("Bia")] });
  assert.deepEqual(seen(5), ["Ana Lima", "Ana Lima", "(Bia)"]);
  const main = () => box.querySelector(".main video")?.getAttribute("src");
  const click = (name) => box.querySelector(`video[src="${name}"]`).closest(".cell").click();
  click("camera-01");
  assert.equal(main(), "camera-01");
  click("camera-00");
  assert.equal(main(), "camera-00");
  click("camera-01");
  seen(40);
  assert.equal(main(), "camera-00", "and the other one when it goes");
  click("camera-00");
  assert.equal(main(), undefined);
});

it("knows my other device by my name, and nobody else by the name I have here", () => {
  const tracks = [track("camera-00", "camera"), track("camera-01", "camera")];
  const tiles = [tile("camera-00", "Davi Melo"), tile("camera-01", "Você")];
  const faces = [{ ...ME, speaks: [[1000, 9000]] }, face("Você")];
  open({ tracks, tiles, faces, own_names: ["Davi", "Davi Melo"] });
  assert.deepEqual(seen(5), ["Você!", "Você"]);
  open({ tracks: tracks.slice(1), tiles, faces, own_names: ["Davi", "Davi Melo"] });
  assert.deepEqual(seen(5), ["(Você)!", "Você"]);
});

const crowd = (count) => Array.from({ length: count }, (_, i) => face(`G${i}`, { speaks: [[0, i * 100]] }));
it("has sixteen tiles at the most, and says how many more there are", () => {
  open({ faces: crowd(16) });
  assert.equal(seen(30).length, 16);
  open({ tracks: [track("camera-00", "camera")], tiles: [tile("camera-00", "G1")], faces: [...crowd(19), face("G19", { here: [[0, 40_000]], speaks: [[0, 1900]] })] });
  const spoke = Array.from({ length: 14 }, (_, i) => `(G${i + 6})`);
  assert.deepEqual(seen(30), ["G1", ...spoke, "+5"], "a camera first, and then who speaks the most, each in their place");
  assert.equal(seen(30).length, 16);
  assert.deepEqual([seen(50).at(-1), box.querySelectorAll(".more").length], ["+4", 1]);
});

it("gives a shared screen the room, with six beside it at the most", () => {
  const tracks = [track("camera-00", "camera"), track("camera-01", "camera", 10_000, 40_000)];
  const tiles = [tile("camera-00", "G0"), tile("camera-01", "G0")];
  open({ tracks, tiles, faces: crowd(4), screens: ["camera-01"] });
  const isBeside = () => [box.classList.contains("solo"), box.classList.contains("beside")];
  assert.deepEqual([seen(5), isBeside()], [["G0", "(G1)", "(G2)", "(G3)"], [false, false]]);
  assert.deepEqual([seen(20), isBeside()], [["G0", "G0", "(G1)", "(G2)", "(G3)"], [true, true]]);
  const screen = box.querySelector(".main");
  assert.equal(screen.classList.contains("speaks") || screen.querySelector(".av") !== null, false, "it is nobody");
  cellOf("G1").click();
  assert.deepEqual([box.querySelector(".main .nm").textContent, isBeside()], ["G1", [true, false]], "whoever is clicked comes before it");
  cellOf("G1").click();
  assert.equal(box.querySelector(".main"), screen);
  open({ tracks, tiles, faces: crowd(9), screens: ["camera-01"] });
  assert.deepEqual(seen(20), ["G0", "G0", "(G5)", "(G6)", "(G7)", "(G8)", "+4"]);
  open({ tracks: [tracks[1]], tiles, faces: [], screens: ["camera-01"] });
  assert.deepEqual([seen(20), isBeside()], [["G0"], [true, false]], "alone it has all of it");
});

it("keeps the user's screen apart from their camera", () => {
  const tracks = [track("camera-00", "own_camera"), track("camera-01", "own_camera", 10_000)];
  open({ tracks, faces: [ME], screens: ["camera-01"] });
  assert.deepEqual([seen(5), seen(20)], [["Você"], ["Você", "Você"]]);
});

it("has nothing but the film of a huddle's window, for as long as that was in sight", () => {
  const window_gone = [{ from: 20_000, to: 30_000 }, { from: 50_000, to: Number.MAX_SAFE_INTEGER }];
  const tracks = [track("window", "window", 2000, 35_000), track("window.2", "window", 40_000)];
  open({ tracks, window_gone, faces: [ME, face("Ana Lima", { speaks: [[0, MINUTE]] })] });
  const film = [""], faces = ["(Você)", "(Ana Lima)!"], isSolo = () => box.classList.contains("solo");
  assert.deepEqual([1, 10, 25, 32, 37, 45, 55].map(seen), [faces, film, faces, film, faces, film, faces]);
  seen(10);
  cellOf("").click();
  assert.deepEqual([cellOf("").title, seen(), isSolo(), seen(25)], ["", film, false, faces], "it is nobody who could be larger");
  cellOf("Ana Lima").click();
  const larger = ["(Ana Lima)!", "(Você)"];
  assert.deepEqual([seen(), isSolo(), seen(32), isSolo(), seen(37)], [larger, true, film, false, larger]);
});

it("shows the face of who turned the camera off, when its file goes on", () => {
  const cameras_off = [{ track: "camera-00", from: 10_000, to: 25_000 }, { track: "camera-00", from: 40_000, to: MINUTE }, { track: "camera-01", from: 0, to: 9000 }];
  const tracks = [track("camera-00", "camera"), track("camera-01", "camera")];
  open({ tracks, tiles: [tile("camera-00", "Ana Lima")], cameras_off, faces: [face("Ana Lima", { here: [[0, 50_000]] }), face("Bia")] });
  assert.deepEqual([seen(9.9), seen(10), seen(25)], [["Ana Lima", "(Bia)", ""], ["(Ana Lima)", "(Bia)", ""], ["Ana Lima", "(Bia)", ""]]);
  assert.deepEqual(seen(5), ["Ana Lima", "(Bia)"], "nor is there a tile for the camera of nobody that is off");
  assert.deepEqual(seen(55), ["(Bia)", ""], "or of who left with it");
});

it("says what it does today where there is nothing to show", () => {
  open({});
  assert.equal(box.querySelector(".none").textContent, "Nenhuma câmera nesta gravação, só o som.");
  player.meet([face("Ana Lima")]);
  assert.deepEqual([box.querySelector(".none"), seen(5)], [null, ["(Ana Lima)"]], "until somebody is known");
  player.open({ duration: MINUTE, code: "slack-huddle", tracks: [], tiles: [] }, [], { faces: [face("Ana Lima")] });
  assert.match(box.querySelector(".none").textContent, /ainda não está pronto/);
  assert.deepEqual(seen(), []);
});

it("knows more of who is there without anybody's tile being drawn again", () => {
  open({ faces: [face("Ana Lima")] });
  seen(5);
  const before = cellOf("Ana Lima");
  player.meet([face("Ana Lima", { speaks: [[4000, 6000]] }), face("Bia")]);
  assert.deepEqual(seen(5), ["(Ana Lima)!", "(Bia)"]);
  assert.equal(cellOf("Ana Lima"), before);
  player.meet([face("Bia")]);
  assert.deepEqual([seen(5), box.querySelectorAll(".cell").length], [["(Bia)"], 1]);
});
