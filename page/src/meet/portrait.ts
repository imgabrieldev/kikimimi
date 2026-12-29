/** The picture somebody has in Meet, which its page shows where there is no camera. */
import { PARTICIPANT } from "./dom.ts";

/** No more than this many pixels a side: it is shown small, and kept with the recording. */
const SIDE = 256;
/** A picture smaller than this on the page is an icon. */
const LEAST_SIDE = 28;

/**
 * Where the picture in a tile comes from: the largest square one with the middle of the tile inside it, of the server that
 * has everybody's. `null` while a camera is on.
 */
export function portraitOf(tile: Element): string | null {
  if (hasCamera(tile)) return null;
  const { left, top, width, height } = tile.getBoundingClientRect();
  const [x, y] = [left + width / 2, top + height / 2];
  let [found, largest] = [null as string | null, 0];
  for (const image of tile.querySelectorAll("img")) {
    const box = image.getBoundingClientRect();
    const isSquare = Math.abs(box.width - box.height) <= box.width / 10;
    const isInMiddle = box.left < x && x < box.right && box.top < y && y < box.bottom;
    const isTheirs = image.closest(`[${PARTICIPANT}]`) === tile && isOfGoogle(image.src);
    if (!isSquare || !isInMiddle || !isTheirs || box.width < LEAST_SIDE || box.width <= largest) continue;
    [found, largest] = [image.src, box.width];
  }
  return found;
}

/** Whether the tile shows a camera. Meet can leave the player of one that went off in the page, out of sight. */
function hasCamera(tile: Element): boolean {
  for (const video of tile.querySelectorAll("video")) {
    const track = (video.srcObject as MediaStream | null)?.getVideoTracks?.()[0];
    const isOn = track !== undefined && !track.muted && track.readyState === "live";
    if (isOn && video.getBoundingClientRect().width > 0) return true;
  }
  return false;
}

function isOfGoogle(address: string): boolean {
  if (!URL.canParse(address)) return false;
  const { protocol, hostname } = new URL(address);
  return protocol === "https:" && hostname.endsWith(".googleusercontent.com");
}

/** The picture as a small JPEG, in base64. It fails when it cannot be had. */
export async function readPortrait(document: Document, address: string): Promise<string> {
  const image = document.createElement("img");
  // The server lets Meet's page read it, but only when it is asked like this.
  image.crossOrigin = "anonymous";
  const isHere = new Promise((done, failed) => {
    image.onload = done;
    image.onerror = failed;
  });
  // Its size stands at the end. Another one is another address, so the browser has no copy of it that nobody may read.
  image.src = address.replace(/=s\d+(?=[^/]*$)/, `=s${SIDE}`);
  await isHere;
  const [width, height] = [image.naturalWidth, image.naturalHeight];
  const side = Math.min(width, height);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = Math.min(side, SIDE);
  const ink = canvas.getContext("2d")!;
  ink.drawImage(image, (width - side) / 2, (height - side) / 2, side, side, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/jpeg", 0.9).split(",")[1]!;
}
