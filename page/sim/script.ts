/** The call the simulator plays: who is in it, what they say, and what Meet does meanwhile. */
import type { Person } from "./meet.ts";

export const ANA: Person = { id: "spaces/sim/devices/2", name: "Ana Lima" };
export const BIA: Person = { id: "spaces/sim/devices/3", name: "Bia" };
export const CAIO: Person = { id: "spaces/sim/devices/4", name: "Caio Reis" };
/** Has no camera, and a picture on another server. */
export const DUDA: Person = { id: "spaces/sim/devices/5", name: "Duda Ramos", portrait: "https://lh3.googleusercontent.com/a/duda=s96-c" };
/** The one colour of that picture. */
export const PORTRAIT: [number, number, number] = [150, 80, 170];
export const ME = "me";

export interface Look {
  color: [number, number, number];
  tone: number;
}

/** Each camera is one colour and each voice one tone, so that a file tells whose it is. */
export const LOOKS: Record<string, Look> = {
  [ANA.id]: { color: [200, 30, 30], tone: 440 },
  [BIA.id]: { color: [30, 160, 30], tone: 660 },
  [CAIO.id]: { color: [30, 60, 200], tone: 660 },
  [ME]: { color: [190, 160, 20], tone: 880 },
};

/** Everybody's picture turns white and their tone sounds at the same moment, this often and this long. */
export const FLASH_EVERY_MS = 4000;
export const FLASH_MS = 400;

export type Step =
  | { at: number; do: "say"; who: Person | typeof ME; text: string; row?: string }
  | { at: number; do: "drop"; row: string }
  | { at: number; do: "redraw" }
  | { at: number; do: "toolbar"; shown: boolean }
  /** Bia leaves and Caio takes the seat: the same track, somebody else's picture. */
  | { at: number; do: "seat" }
  | { at: number; do: "gone"; who: Person }
  /** I turn my camera off and on: another track. */
  | { at: number; do: "camera"; on: boolean }
  | { at: number; do: "leave" };

/** Milliseconds after joining. */
export const STEPS: Step[] = [
  { at: 4000, do: "say", who: ANA, text: "so the budget" },
  { at: 4800, do: "say", who: ANA, text: "So the budget for March" },
  { at: 5200, do: "say", who: BIA, text: "wait" },
  { at: 5600, do: "say", who: ANA, text: "So the budget for March is closed." },
  { at: 6200, do: "say", who: BIA, text: "Wait, which one?" },
  { at: 7000, do: "say", who: ANA, text: "So the budget for March is closed. The second one." },
  { at: 8000, do: "toolbar", shown: false },
  { at: 9000, do: "say", who: ME, text: "Certo, eu vejo com a Bia." },
  { at: 10000, do: "redraw" },
  { at: 11000, do: "say", who: ME, text: "Certo, eu vejo com a Bia. Até amanhã." },
  { at: 12000, do: "seat" },
  { at: 13000, do: "drop", row: ANA.id },
  { at: 14000, do: "say", who: CAIO, text: "Oi, cheguei agora." },
  { at: 15000, do: "camera", on: false },
  { at: 16500, do: "say", who: DUDA, text: "Hoje eu estou sem câmera." },
  { at: 18000, do: "camera", on: true },
  { at: 19000, do: "gone", who: DUDA },
  { at: 20000, do: "say", who: ANA, text: "Yes.", row: "ana-2" },
  { at: 23000, do: "toolbar", shown: true },
  { at: 26000, do: "leave" },
];

/** What the transcript has to be, in the order it was said. */
export const SAID: [string, string][] = [
  ["Ana Lima", "So the budget for March is closed."],
  ["Bia", "Wait, which one?"],
  ["Ana Lima", "The second one."],
  [ME, "Certo, eu vejo com a Bia."],
  [ME, "Até amanhã."],
  ["Caio Reis", "Oi, cheguei agora."],
  ["Duda Ramos", "Hoje eu estou sem câmera."],
  ["Ana Lima", "Yes."],
];
