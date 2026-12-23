import { tauri } from "./bridge.ts";
import { Connections } from "./call/connections.ts";
import { CallRecorder } from "./call/recorder.ts";
import { MeetPage } from "./page.ts";

declare global {
  interface Window {
    /** What the app calls. */
    __recorder?: Pick<MeetPage, "begin" | "end" | "check" | "captionLanguage" | "join">;
  }
}

function start(): void {
  if (location.hostname !== "meet.google.com" || window.top !== window || window.__recorder !== undefined) return;
  const connections = new Connections();
  connections.install(window);
  const app = tauri(window as Parameters<typeof tauri>[0]);
  const page = new MeetPage(document, app, connections, (onBeat) => new CallRecorder(app, connections, onBeat));
  connections.onTrack = () => page.trackArrived();
  Object.defineProperty(window, "__recorder", { value: page });
  setInterval(() => page.look(), 1000);
}

start();
