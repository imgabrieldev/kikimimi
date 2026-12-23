import { meetingCode } from "./call.ts";
import { clean } from "./dom.ts";

export interface Meeting {
  title: string;
  start: number;
  end: number;
  code: string | null;
  /** The card to press when the page does not say the meeting's code. */
  card: string | null;
}

/** Meet's first page, where the day's meetings are. Its address is `/landing` or `/home`. */
export function isHome(path: string): boolean {
  return /^(\/u\/\d+)?\/(landing|home)?\/?$/.test(path);
}

/**
 * The meetings Meet shows for today, with the account the user signed in to for the calls. `null` when the page
 * has none, still draws itself, or shows another day: none of these is a free day.
 *
 * The cards of both layouts were read in the source of MeetCat, and adapted from it; see NOTICE.
 */
export function readAgenda(document: Document, now: number): Meeting[] | null {
  const meetings = [...coded(document), ...cards(document, now)];
  const today = meetings.filter((meeting) => sameDay(meeting.start, now));
  return today.length === 0 ? null : today.sort((a, b) => a.start - b.start);
}

export function hasCards(document: Document): boolean {
  return document.querySelector(CODED) !== null || cardElements(document).length > 0;
}

export function cardOf(document: Document, id: string): HTMLElement | null {
  return cardElements(document).find((card) => card.id === id) ?? null;
}

const CODED = "[data-call-id][data-begin-time]";

/** The older layout: everything is in attributes. */
function coded(document: Document): Meeting[] {
  return [...document.querySelectorAll(CODED)].flatMap((card) => {
    const number = (name: string) => Number.parseInt(card.getAttribute(name) ?? "", 10);
    const start = number("data-begin-time");
    const code = meetingCode(`/${card.getAttribute("data-call-id")}`);
    if (code === null || Number.isNaN(start)) return [];
    const label = card.getAttribute("data-aria-label-static") ?? card.getAttribute("aria-label") ?? "";
    // The words of the card that its label has too. The time is there as well, and is not a title.
    const words = [...card.querySelectorAll("*")].filter((el) => el.children.length === 0).map((el) => clean(el.textContent));
    const titles = words.filter((text) => text !== "" && label.includes(text) && clocks(text).length === 0);
    const title = titles.sort((a, b) => b.length - a.length)[0] ?? "";
    return [{ title, start, end: number("data-end-time") || start + USUAL_MS, code, card: null }];
  });
}

const USUAL_MS = 3_600_000;
const HALF_DAY = 720;
/** A calendar event, and when it was first set to start, in UTC. */
const INSTANCE = /^[A-Za-z0-9][\w-]*_(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)Z$/;
/** An event that uses the link of another one has no time in its id. */
const BARE = /^_?[a-z0-9][a-z0-9_-]{15,}$/;

function cardElements(document: Document): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('[role="button"][id][aria-labelledby]')].filter(
    (card) => (INSTANCE.test(card.id) || (BARE.test(card.id) && range(card) !== null)) && (card.checkVisibility?.() ?? true),
  );
}

/**
 * The newer layout: the code is nowhere, and the only date is in the card's id. A meeting that was moved keeps its first
 * date there, so the time on the card wins, on the day the other cards are of.
 */
function cards(document: Document, now: number): Meeting[] {
  const all = cardElements(document).map((card) => {
    const id = INSTANCE.exec(card.id)?.slice(1).map(Number);
    const first = id === undefined ? null : Date.UTC(id[0]!, id[1]! - 1, id[2]!, id[3]!, id[4]!, id[5]!);
    const shown = range(card);
    const agrees = first !== null && (shown === null || shown.start % HALF_DAY === minutes(first) % HALF_DAY);
    return { card, first, shown, agrees };
  });
  const day = all.find((one) => one.agrees)?.first ?? all.find((one) => one.first !== null)?.first ?? now;
  return all.map(({ card, first, shown, agrees }) => {
    const start = agrees ? first! : at(day, shown!.start);
    const length = shown === null ? USUAL_MS : shown.length * 60_000;
    return { title: titleOf(card), start, end: start + length, code: null, card: card.id };
  });
}

function labels(card: Element): string[] {
  const ids = (card.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter((id) => id !== "");
  return ids.map((id) => clean(card.ownerDocument.getElementById(id)?.textContent)).filter((text) => text !== "");
}

function titleOf(card: Element): string {
  return clean(card.getAttribute("aria-label")) || (labels(card).find((text) => clocks(text).length === 0) ?? "");
}

/** When a card says its meeting starts, in minutes of the day, and how many it takes. */
function range(card: Element): { start: number; length: number } | null {
  for (const text of labels(card)) {
    const [from, to] = clocks(text);
    if (from === undefined || to === undefined) continue;
    // "5:15 – 6:15 PM" says it once, for both.
    const start = inDay(from, from.half ?? to.half);
    let length = inDay(to, to.half) - start;
    while (length <= 0) length += to.half === null ? HALF_DAY : 2 * HALF_DAY;
    return { start, length };
  }
  return null;
}

interface Time {
  hour: number;
  minute: number;
  half: "a" | "p" | null;
}

function clocks(text: string): Time[] {
  return [...text.matchAll(/\b(\d{1,2}):(\d\d)\b(?:\s*([ap])\.?\s?m\b)?/gi)].map(([, hour, minute, half]) => ({
    hour: Number(hour),
    minute: Number(minute),
    half: (half?.toLowerCase() as "a" | "p" | undefined) ?? null,
  }));
}

function inDay({ hour, minute }: Time, half: Time["half"]): number {
  const hours = half === null ? hour : (hour % 12) + (half === "p" ? 12 : 0);
  return hours * 60 + minute;
}

function minutes(t: number): number {
  const date = new Date(t);
  return date.getHours() * 60 + date.getMinutes();
}

function at(day: number, minute: number): number {
  const date = new Date(day);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate(), 0, minute).getTime();
}

function sameDay(a: number, b: number): boolean {
  return new Date(a).toDateString() === new Date(b).toDateString();
}
