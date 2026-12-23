import { findRegion } from "./captions.ts";
import { buttonWith, ICONS } from "./dom.ts";

/** Presses that did nothing, before saying that captions cannot be turned on. */
const PRESSES = 4;
/** Looks to wait after a press: the dialog takes most of a second to draw itself. */
const SETTLE = 2;

export type CaptionsState = "on" | "failed" | "waiting";

/**
 * Turns Meet's captions on and keeps them on, on the toolbar with a switch and on the one with a dialog.
 * It is asked once a second and does one thing each time.
 *
 * Captions it turned on are out of the user's sight. A user who then presses the button wants to see
 * them, not to lose the transcript: they come back on, in sight. The next press hides them again.
 */
export class CaptionsSwitch {
  readonly #document: Document;
  #presses = 0;
  #settle = 0;
  #openedMenu = false;
  #wasOn = false;
  /** What `hidden` becomes when captions come on. `null` when they were on without us. */
  #hideNext: boolean | null = null;
  hidden = false;

  constructor(document: Document) {
    this.#document = document;
  }

  step(): CaptionsState {
    const on = this.#isOn();
    // The toolbar leaves the page while the mouse rests. That says nothing about the captions.
    if (on === null) return this.#wasOn ? "on" : "waiting";
    if (on) {
      this.hidden = this.#hideNext ?? this.hidden;
      this.#hideNext = null;
      this.#wasOn = true;
      this.#presses = 0;
      this.#settle = 0;
      this.#closeMenu();
      return "on";
    }
    if (this.#wasOn) {
      this.#wasOn = false;
      this.#hideNext = !this.hidden;
    }
    if (this.#settle > 0) {
      this.#settle -= 1;
      return "waiting";
    }
    if (this.#presses >= PRESSES) return "failed";
    this.#press();
    return "waiting";
  }

  #isOn(): boolean | null {
    const menu = buttonWith(this.#document, ICONS.captionsMenu);
    if (menu?.hasAttribute("aria-pressed")) return menu.getAttribute("aria-pressed") === "true";
    if (findRegion(this.#document)?.matches('[tabindex="0"]')) return true;
    if (buttonWith(this.#document, ICONS.captionsOff) !== null) return false;
    if (buttonWith(this.#document, ICONS.captionsOn) !== null) return true;
    return menu === null ? null : false;
  }

  #press(): void {
    const toggle = buttonWith(this.#document, ICONS.captionsOff);
    const menu = buttonWith(this.#document, ICONS.captionsMenu);
    const target = toggle ?? menu;
    // An open dialog without its switch is still drawing itself. Pressing again would close it.
    if (target === null || (target === menu && menu.getAttribute("aria-expanded") === "true")) return;
    this.#hideNext ??= true;
    this.#presses += 1;
    if (target === menu) this.#openedMenu = true;
    else this.#settle = SETTLE;
    target.click();
  }

  #closeMenu(): void {
    if (!this.#openedMenu) return;
    const menu = buttonWith(this.#document, ICONS.captionsMenu);
    if (menu === null) return;
    this.#openedMenu = false;
    if (menu.getAttribute("aria-expanded") === "true") menu.click();
  }
}
