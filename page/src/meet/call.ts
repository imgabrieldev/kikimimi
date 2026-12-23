import { buttonWith, clean, CONTROL, findIcon, ICON, ICONS, looksLikeIcon, PARTICIPANT } from "./dom.ts";

export function meetingCode(path: string): string | null {
  return /^\/([a-z]{3}-[a-z]{4}-[a-z]{3})\/?$/.exec(path)?.[1] ?? null;
}

/**
 * Whether the page is in the call and not in its lobby.
 *
 * The captions button is what only a call has. The toolbar leaves the page while the mouse rests, so
 * having seen it counts until the code changes. That alone would never end, because Meet keeps the
 * address after the user leaves: the call also needs a connection that is up.
 */
export class InCall {
  #code: string | null = null;
  #seen = false;

  read(document: Document, code: string | null, connected: boolean): boolean {
    if (code !== this.#code) {
      this.#code = code;
      this.#seen = false;
    }
    if (code === null) return false;
    this.#seen ||= findIcon(document, ICONS.captionsOff, ICONS.captionsOn, ICONS.captionsMenu) !== null;
    if (!connected) this.#seen = false;
    return this.#seen;
  }
}

export interface Tile {
  participant: string;
  name: string;
  /** The picture in the tile, if it shows one. */
  picture: MediaStreamTrack | null;
}

export function readTiles(document: Document): Tile[] {
  const tiles: Tile[] = [];
  for (const tile of document.querySelectorAll(`[${PARTICIPANT}]`)) {
    const participant = tile.getAttribute(PARTICIPANT) ?? "";
    if (participant === "") continue;
    tiles.push({ participant, name: nameOf(tile) ?? "", picture: pictureOf(tile) });
  }
  return tiles;
}

/** The first text of the tile that is a name: not a control's label ("Pin Ana to the screen"), nor an icon. */
function nameOf(tile: Element): string | null {
  for (const leaf of tile.querySelectorAll("span, div")) {
    if (leaf.children.length > 0 || leaf.closest(`[${PARTICIPANT}]`) !== tile) continue;
    const owner = leaf.closest(`${CONTROL}, ${ICON}`);
    if (owner !== null && tile.contains(owner)) continue;
    const text = clean(leaf.textContent);
    const isSentence = /[.!?]$/.test(text) && text.split(" ").length >= 4;
    if (text !== "" && text.length <= 100 && !isSentence && !looksLikeIcon(text)) return text;
  }
  return null;
}

function pictureOf(tile: Element): MediaStreamTrack | null {
  for (const video of tile.querySelectorAll("video")) {
    const track = (video.srcObject as MediaStream | null)?.getVideoTracks?.()[0];
    if (track !== undefined && video.closest(`[${PARTICIPANT}]`) === tile) return track;
  }
  return null;
}

/** Meet's microphone button. The camera's has the same attribute, and only the icon tells them apart. */
export function readMuted(document: Document): boolean | null {
  const button = buttonWith(document, ICONS.microphone, ICONS.microphoneOff);
  const holder = button?.closest("[data-is-muted]") ?? button?.querySelector("[data-is-muted]");
  const value = holder?.getAttribute("data-is-muted");
  return value === "true" ? true : value === "false" ? false : null;
}

/** The account's name, out of Google's own button: "Google Account: Ana Souza (ana@…)", in any language. */
export function readAccountName(document: Document): string | null {
  for (const button of document.querySelectorAll('[aria-label*="@"]')) {
    const name = /[:\uFF1A]\s*([^:\uFF1A()]+?)\s*\([^()\s]+@[^()\s]+\)/.exec(button.getAttribute("aria-label") ?? "")?.[1];
    if (name) return clean(name);
  }
  return null;
}
