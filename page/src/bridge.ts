/** How the page talks to the app: Tauri's commands. Text only, since Meet's page blocks the fast channel. */

import type { Meeting } from "./meet/agenda.ts";

export type Media = "sound" | "camera" | "own_camera";

export type FeedEvent =
  | { kind: "presence"; t: number; code: string | null; title: string; in_call: boolean }
  | { kind: "captions"; t: number; rows: { row: number; speaker: string; text: string }[]; gone: number[] }
  | { kind: "captions_state"; t: number; on: boolean }
  | { kind: "caption_language"; t: number; language: string; set: boolean }
  | { kind: "tile"; t: number; participant: string; name: string; track?: string }
  /** A tile that was told is not in the page any more. `t` is when it was last seen there. */
  | { kind: "tile_gone"; t: number; participant: string }
  /** `null` when Meet's button is not in the page. */
  | { kind: "microphone"; t: number; muted: boolean | null }
  | { kind: "track_started"; t: number; track: string; media: Media; mime: string; width: number; height: number }
  | { kind: "track_ended"; t: number; track: string }
  | { kind: "agenda"; t: number; meetings: Meeting[] }
  | { kind: "account"; t: number; name: string; address: string }
  | { kind: "problem"; t: number; what: string };

export interface App {
  tell(event: FeedEvent): Promise<void>;
  piece(track: string, seq: number, bytes: Uint8Array): Promise<void>;
  /**
   * The picture of somebody without a camera, in base64. It is no event: what is told of a call is written in its log.
   */
  portrait(name: string, data: string): Promise<void>;
}

type Invoke = (command: string, payload: unknown) => Promise<unknown>;

const TRIES = 3;

export function tauri(window: { __TAURI_INTERNALS__?: { invoke: Invoke } }): App {
  const invoke: Invoke = async (command, payload) => {
    for (let tries = 1; ; tries += 1) {
      try {
        // Looked up at each call: the bridge can be put in place after this script.
        if (window.__TAURI_INTERNALS__ === undefined) throw new Error("the app is not there");
        return await window.__TAURI_INTERNALS__.invoke(command, payload);
      } catch (error) {
        // A piece carries its number, so the app can tell one that arrived twice.
        if (tries >= TRIES) throw error;
      }
    }
  };
  return {
    async tell(event) {
      await invoke("feed_event", { event });
    },
    async piece(track, seq, bytes) {
      await invoke("feed_piece", { track, seq, data: base64(bytes) });
    },
    async portrait(name, data) {
      await invoke("feed_portrait", { name, data });
    },
  };
}

export function base64(bytes: Uint8Array): string {
  let text = "";
  for (let at = 0; at < bytes.length; at += 0x8000)
    text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(text);
}
