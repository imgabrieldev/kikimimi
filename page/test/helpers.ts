import { JSDOM } from "jsdom";
import { FakeMeet, type MeetOptions } from "../sim/meet.ts";

export const ANA = { id: "spaces/sim/devices/2", name: "Ana Lima" };
export const BIA = { id: "spaces/sim/devices/3", name: "Bia" };

export function meet(options: MeetOptions = {}): { fake: FakeMeet; document: Document; window: JSDOM["window"] } {
  const { window } = new JSDOM("<!doctype html><title>Meet - Weekly</title><body></body>", {
    url: "https://meet.google.com/abc-defg-hij?authuser=0",
  });
  return { fake: new FakeMeet(window.document, options), document: window.document, window };
}

/** Every page the reader has to be the same on. */
export const PAGES: MeetOptions[] = (["en", "pt"] as const).flatMap((language) =>
  (["switch", "dialog"] as const).flatMap((toolbar) =>
    [true, false].map((knownClasses) => ({ language, toolbar, knownClasses })),
  ),
);

export function named(options: MeetOptions): string {
  return `${options.language}, ${options.toolbar}, ${options.knownClasses ? "known" : "unknown"} classes`;
}
