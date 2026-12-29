import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { portraitOf, readPortrait } from "../src/meet/portrait.ts";
import { ANA, meet } from "./helpers.ts";

const AVATAR = "https://lh3.googleusercontent.com/a/ana=s96-c";
type Box = [x: number, y: number, width: number, height: number];

/** A tile of 320 by 180 with these pictures in it, and what is found there. */
function found(images: { src?: string; box: Box }[], camera?: { track: object; box: Box }) {
  const { fake, document, window } = meet();
  fake.addPerson(ANA);
  const tile = document.querySelector(`[data-participant-id="${ANA.id}"]`)!;
  const place = (element: Element, [x, y, width, height]: Box) =>
    (element.getBoundingClientRect = () => new window.DOMRect(x, y, width, height));
  place(tile, [0, 0, 320, 180]);
  for (const { src = AVATAR, box } of images) {
    const image = document.createElement("img");
    image.src = src;
    place(image, box);
    tile.append(image);
  }
  if (camera !== undefined) {
    const video = tile.querySelector("video")!;
    Object.defineProperty(video, "srcObject", { value: { getVideoTracks: () => [camera.track] } });
    place(video, camera.box);
  }
  return portraitOf(tile);
}

describe("the picture that stands for a camera", () => {
  const middle: Box = [120, 50, 80, 80];

  it("is the largest square one in the middle of the tile", () => {
    const other = "https://lh3.googleusercontent.com/a/other";
    assert.equal(found([{ box: middle }]), AVATAR);
    assert.equal(found([{ src: other, box: [140, 70, 40, 40] }, { box: middle }, { src: other, box: [130, 60, 60, 60] }]), AVATAR);
    assert.equal(found([]), null);
    for (const box of [[8, 50, 80, 80], [120, 4, 80, 80], [0, 0, 320, 180], [150, 80, 20, 20], [0, 0, 0, 0]] satisfies Box[])
      assert.equal(found([{ box }]), null, String(box));
  });

  it("comes from where Google has everybody's, and not from any other place", () => {
    for (const src of ["https://example.com/ana.png", "http://lh3.googleusercontent.com/a", "https://googleusercontent.com.example.com/a", "data:image/png;base64,AA", ""])
      assert.equal(found([{ src, box: middle }]), null, src);
  });

  it("is looked for only where no camera is in sight", () => {
    const live = { muted: false, readyState: "live" }, whole: Box = [0, 0, 320, 180];
    assert.equal(found([{ box: middle }], { track: live, box: whole }), null);
    assert.equal(found([{ box: middle }], { track: live, box: [0, 0, 0, 0] }), AVATAR, "its player is hidden");
    assert.equal(found([{ box: middle }], { track: { ...live, muted: true }, box: whole }), AVATAR);
    assert.equal(found([{ box: middle }], { track: { ...live, readyState: "ended" }, box: whole }), AVATAR);
  });

  it("is asked for in a way that lets the page read it, and drawn small and square", async () => {
    const [drawn, image] = [[] as unknown[], { naturalWidth: 640, naturalHeight: 480, onload: () => {} } as Record<string, unknown>];
    const canvas = {
      getContext: () => ({ drawImage: (_: unknown, ...how: number[]) => drawn.push(how) }),
      toDataURL: (kind: string) => `data:${kind};base64,AQID`,
    } as Record<string, unknown>;
    Object.defineProperty(image, "src", { set: (src: string) => (drawn.push([src, image.crossOrigin]), setImmediate(image.onload as () => void)) });
    const document = { createElement: (tag: string) => (tag === "img" ? image : canvas) } as unknown as Document;
    assert.equal(await readPortrait(document, AVATAR), "AQID");
    assert.deepEqual(drawn, [["https://lh3.googleusercontent.com/a/ana=s256-c", "anonymous"], [80, 0, 480, 480, 0, 0, 256, 256]]);
    Object.assign(image, { naturalWidth: 64, naturalHeight: 64 });
    await readPortrait(document, AVATAR);
    assert.deepEqual([canvas.width, canvas.height], [64, 64], "and no larger than it is");
  });
});
