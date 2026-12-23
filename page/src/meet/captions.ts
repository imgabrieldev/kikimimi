import { clean, isFurniture, looksLikeIcon } from "./dom.ts";

export interface Row {
  row: number;
  speaker: string;
  text: string;
}

export interface Change {
  rows: Row[];
  gone: number[];
}

/** Meet shows a handful of rows. A list longer than this is the chat or the people panel. */
const MOST_ROWS = 12;

/** Where the captions are. The language is in the region's label, so the label is not looked at. */
export function findRegion(document: Document): HTMLElement | null {
  const regions = [...document.querySelectorAll<HTMLElement>('[role="region"]')];
  const meant = regions.filter((region) => region.matches('div[tabindex="0"]'));
  const withRows = (region: Element) => {
    const rows = rowElements(region);
    return rows.length > 0 && rows.length <= MOST_ROWS;
  };
  return meant.find(withRows) ?? meant[0] ?? regions.find(withRows) ?? rowsByClass(document);
}

function rowsByClass(document: Document): HTMLElement | null {
  const list = document.querySelector(".nMcdL")?.parentElement ?? null;
  return list !== null && rowElements(list).length > 0 ? list : null;
}

/** Reads every row, and says what changed since it was last asked. */
export class CaptionReader {
  #numbers = new WeakMap<Element, number>();
  #next = 1;
  #shown = new Map<number, string>();

  /** Everything on the page counts as new again. */
  forget(): void {
    this.#shown.clear();
  }

  read(region: Element | null): Change | null {
    const rows: Row[] = [];
    const here = new Set<number>();
    for (const element of region === null ? [] : rowElements(region)) {
      const { speaker, text } = fields(element)!;
      const row = this.#number(element);
      here.add(row);
      const now = `${speaker}\n${text}`;
      if (this.#shown.get(row) === now) continue;
      this.#shown.set(row, now);
      rows.push({ row, speaker, text });
    }
    const gone = [...this.#shown.keys()].filter((row) => !here.has(row));
    for (const row of gone) this.#shown.delete(row);
    return rows.length + gone.length > 0 ? { rows, gone } : null;
  }

  #number(element: Element): number {
    let number = this.#numbers.get(element);
    if (number === undefined) this.#numbers.set(element, (number = this.#next++));
    return number;
  }
}

/** The rows of the region: the children, one level down or more, that have a speaker and words. */
function rowElements(region: Element): Element[] {
  let list = region;
  while (list.children.length === 1) {
    const only = list.children[0]!;
    // With one person talking the only child can be the row itself. A row opens with the name alone, and a
    // list with a whole row. Its other children do not tell: words in pieces look like a name and words.
    const first = only.firstElementChild;
    if (fields(only) !== null && (first === null || fields(first) === null)) break;
    list = only;
  }
  return [...list.children].filter((child) => fields(child) !== null);
}

/** The first name-like text and the words after it. `null` for the spacers and buttons Meet puts there. */
function fields(row: Element): { speaker: string; text: string } | null {
  const name = speakerOf(row);
  if (name === null) return null;
  const words = [...row.querySelectorAll("div, span")].filter(
    (el) => el.querySelector("img") === null && !name.contains(el) && !el.contains(name) && !isFurniture(el, row),
  );
  // The outermost, so that words Meet breaks into several elements come whole.
  const block = words.filter((el) => !words.some((other) => other !== el && other.contains(el))).at(-1);
  const speaker = clean(name.textContent);
  const text = clean(block?.textContent);
  return text === "" ? null : { speaker, text };
}

function speakerOf(row: Element): Element | null {
  const known = row.querySelector(".NWpY1d");
  if (known !== null) return known;
  for (const el of row.querySelectorAll("span")) {
    const text = clean(el.textContent);
    if (text !== "" && !looksLikeIcon(text) && !isFurniture(el, row)) return el;
  }
  return null;
}

const HIDDEN: Record<string, string> = {
  position: "absolute",
  width: "1px",
  height: "1px",
  overflow: "hidden",
  "clip-path": "inset(50%)",
  opacity: "0",
  "pointer-events": "none",
};

const outOfSight = new WeakSet<HTMLElement>();

/** Puts the captions out of sight without taking them away, or back. Only ever the region Meet names. */
export function setHidden(region: HTMLElement, hidden: boolean): void {
  if (!region.matches('div[role="region"][tabindex="0"]') || outOfSight.has(region) === hidden) return;
  for (const [property, value] of Object.entries(HIDDEN)) {
    if (hidden) region.style.setProperty(property, value, "important");
    else region.style.removeProperty(property);
  }
  if (hidden) outOfSight.add(region);
  else outOfSight.delete(region);
}
