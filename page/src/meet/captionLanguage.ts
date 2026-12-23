import { buttonWith, clean, findIcon, ICONS, PARTICIPANT } from "./dom.ts";

/** How often the page is looked at while a menu or a dialog draws itself, and for how long. */
const LOOK_MS = 100;
const DRAWS_MS = 3_000;

export type LanguageState = "set" | "failed" | "waiting";

/**
 * Tells Meet which language people speak, the way a person does it: More options, Settings, Captions, and the
 * language in the list. Each option carries its code, so the interface can be in any language.
 *
 * The path and the codes were read in the source of attendee, a bot that does the same.
 */
export async function chooseLanguage(document: Document, language: string): Promise<LanguageState> {
  const open = spokenLanguages(document);
  if (open !== null) return (await pick(open, language)) ? "set" : "failed";

  const leave = buttonWith(document, ICONS.leave);
  // The toolbar leaves the page while the mouse rests.
  if (leave === null) return "waiting";
  const more = moreOptions(leave);
  if (more === null) return "failed";

  const focused = document.activeElement as HTMLElement | null;
  const before = new Set(dialogs(document));
  const fresh = () => dialogs(document).filter((dialog) => !before.has(dialog));
  try {
    if (more.getAttribute("aria-expanded") !== "true") more.click();
    const settings = await appears(() => settingsItem(document));
    if (settings === null) return "failed";
    settings.click();
    const dialog = await appears(() => fresh().at(-1) ?? null);
    if (dialog === null) return "failed";
    // The list is on the page as soon as the dialog is. Should it wait for its tab, the tab is opened.
    let list = await appears(() => spokenLanguages(document), DRAWS_MS / 3);
    if (list === null) {
      labelled(dialog, "button, [role=tab]", [ICONS.captionsOn, ICONS.captionsOff], ["Captions", "Legendas"])?.click();
      list = await appears(() => spokenLanguages(document));
    }
    return list !== null && (await pick(list, language)) ? "set" : "failed";
  } finally {
    if (more.getAttribute("aria-expanded") === "true") more.click();
    for (const dialog of fresh()) close(dialog);
    focused?.focus?.();
  }
}

function dialogs(document: Document): Element[] {
  return [...document.querySelectorAll('[role="dialog"]')];
}

/**
 * The list of languages people speak. The one of languages to translate into looks the same and must never be
 * touched, or the transcript is of what nobody said. Only the first tells one English from another.
 */
function spokenLanguages(document: Document): Element | null {
  const lists = document.querySelectorAll('ul, [role="listbox"]');
  return [...lists].find((list) => options(list).filter((option) => code(option).startsWith("en-")).length > 1) ?? null;
}

function options(list: Element): HTMLElement[] {
  return [...list.querySelectorAll<HTMLElement>("[data-value]")];
}

function code(option: Element): string {
  return option.getAttribute("data-value") ?? "";
}

/** Chooses the language, and looks at whether it stayed when the list says which one is chosen. */
async function pick(list: Element, language: string): Promise<boolean> {
  const wanted = () => options(list).find((option) => code(option) === language) ?? null;
  const isChosen = () => wanted()?.getAttribute("aria-selected") === "true";
  if (isChosen()) return true;
  const option = wanted();
  if (option === null) return false;
  const tells = options(list).some((other) => other.getAttribute("aria-selected") === "true");
  option.click();
  return !tells || (await appears(() => (isChosen() ? option : null))) !== null;
}

/** The menu of the call. Every tile has a button that looks like it, so it is the one beside the way out. */
function moreOptions(leave: Element): HTMLElement | null {
  for (let around = leave.parentElement; around !== null; around = around.parentElement) {
    if (around.querySelector(`[${PARTICIPANT}]`) !== null) return null;
    const more = buttonWith(around, ICONS.more);
    if (more !== null) return more;
  }
  return null;
}

function settingsItem(document: Document): HTMLElement | null {
  return labelled(document, '[role="menuitem"], [role="menu"] li', [ICONS.settings], ["Settings", "Configurações"]);
}

/** By its icon, and by its words only when no icon tells. */
function labelled(root: ParentNode, selector: string, icons: string[], words: string[]): HTMLElement | null {
  const all = [...root.querySelectorAll<HTMLElement>(selector)];
  const says = (el: Element) =>
    words.includes(el.getAttribute("aria-label") ?? "") ||
    [...el.querySelectorAll("span")].some((span) => words.includes(clean(span.textContent)));
  return all.find((el) => findIcon(el, ...icons) !== null) ?? all.find(says) ?? null;
}

function close(dialog: Element): void {
  const button = buttonWith(dialog, ICONS.close);
  if (button !== null) return button.click();
  const { KeyboardEvent } = dialog.ownerDocument.defaultView!;
  dialog.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", keyCode: 27, bubbles: true }));
}

async function appears<T>(find: () => T | null, within = DRAWS_MS): Promise<T | null> {
  for (let waited = 0; ; waited += LOOK_MS) {
    const found = find();
    if (found !== null || waited >= within) return found;
    await new Promise((done) => setTimeout(done, LOOK_MS));
  }
}
