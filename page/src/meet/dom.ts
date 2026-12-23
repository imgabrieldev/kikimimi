/**
 * What Meet's page looks like, as far as the app depends on it.
 *
 * Nothing here reads a word of the interface, so it is the same in every language: icons are fonts whose
 * text is the icon's name, and the rest are roles and data attributes. Class names are the last resort,
 * because Meet's build renames them.
 *
 * Measured by meeting-assistant on real calls, and adapted from it; see NOTICE.
 */
export const ICON = ".google-symbols";
export const PARTICIPANT = "data-participant-id";
export const CONTROL = 'button, [role="button"], [role="tooltip"], [role="menuitem"]';

export const ICONS = {
  captionsOff: "closed_caption_off",
  captionsOn: "closed_caption",
  /** On the newer toolbar the button opens a dialog, and the switch is inside it. */
  captionsMenu: "translate_cc",
  leave: "call_end",
  more: "more_vert",
  settings: "settings",
  close: "close",
  microphone: "mic",
  microphoneOff: "mic_off",
} as const;

export function clean(text: string | null | undefined): string {
  return (text ?? "").replace(/[\u200b-\u200d\ufeff]/g, "").replace(/\s+/g, " ").trim();
}

export function findIcon(root: ParentNode, ...names: string[]): Element | null {
  for (const icon of root.querySelectorAll(ICON)) if (names.includes(clean(icon.textContent))) return icon;
  // Meet has drawn icons without the class. Only a leaf can be one.
  for (const leaf of root.querySelectorAll("i, span"))
    if (leaf.children.length === 0 && names.includes(clean(leaf.textContent))) return leaf;
  return null;
}

/** The button an icon is drawn on. */
export function buttonWith(root: ParentNode, ...names: string[]): HTMLElement | null {
  return findIcon(root, ...names)?.closest<HTMLElement>('button, [role="button"], [jsaction]') ?? null;
}

/** `front_hand`, `arrow_downward`: an icon's name that lost its class. */
export function looksLikeIcon(text: string): boolean {
  return /^[a-z0-9]+(?:_[a-z0-9]+)+$/.test(text) || (Object.values(ICONS) as string[]).includes(text);
}

/** Whether an element is, holds or sits in one of Meet's own controls or icons, inside `boundary`. */
export function isFurniture(element: Element, boundary: Element): boolean {
  const owner = element.closest(`${CONTROL}, ${ICON}`);
  return (owner !== null && boundary.contains(owner)) || element.querySelector(ICON) !== null;
}
