// The app's own screens in jsdom, opened in one language, with a stand-in for the app behind them. Once in a file of
// tests: they are a page's scripts, and take what they need from its globals.
import { readFileSync } from "node:fs";
import { JSDOM } from "jsdom";

export const UI = new URL("../../crates/app/ui/", import.meta.url);

/** `answers` has what the app says to each question, or a function that says it. Every question goes to `asked`. */
export function openScreens(language, answers) {
  const { window } = new JSDOM(readFileSync(new URL("index.html", UI), "utf8"), { url: `http://localhost/?lang=${language}`, pretendToBeVisual: true });
  const { document, Event, EventTarget, navigator, innerHeight } = window;
  const asked = [];
  window.__TAURI_INTERNALS__ = {
    convertFileSrc: (path) => `http://localhost/${path}`,
    invoke: async (_, { what, data }) => {
      asked.push([what, data]);
      const answer = answers[what];
      return structuredClone((typeof answer === "function" ? await answer(data) : answer) ?? null);
    },
  };
  window.HTMLElement.prototype.scrollIntoView = () => {};
  // Nor has it windows in front of others.
  Object.assign(window.HTMLDialogElement.prototype, { showModal() { this.open = true; }, close() { if (this.open) { this.open = false; this.dispatchEvent(new Event("close")); } } });
  // What the screens do again and again must not keep a test open that is over.
  const every = globalThis.setInterval;
  globalThis.setInterval = (act, ms) => every(act, ms).unref();
  // jsdom goes nowhere. Where the screens want to go stays in `search`.
  const location = { search: window.location.search };
  for (const [name, value] of Object.entries({ window, document, location, Event, EventTarget, navigator, innerHeight }))
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
  return { window, document, location, asked };
}
