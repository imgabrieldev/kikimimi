import type { App, FeedEvent } from "./bridge.ts";
import type { Connections } from "./call/connections.ts";
import { cardOf, hasCards, isHome, readAgenda } from "./meet/agenda.ts";
import { CaptionReader, findRegion, setHidden } from "./meet/captions.ts";
import { chooseLanguage } from "./meet/captionLanguage.ts";
import { CaptionsSwitch } from "./meet/captionsSwitch.ts";
import { InCall, meetingCode, readAccount, readMuted, readTiles, type Tile } from "./meet/call.ts";
import { readPortrait } from "./meet/portrait.ts";

/** What the recorder of one call does for the page. */
export interface Recorder {
  scan(): void;
  settleDoubts(): Promise<void>;
  doubt(track: string): void;
  fileOf(track: MediaStreamTrack | null): string | undefined;
  stop(): Promise<void>;
}

/** The app hears that the call is on at least this often. */
const SIGN_OF_LIFE_MS = 5_000;
/** Reads of the captions are at least this far apart while somebody talks. */
const CAPTIONS_MS = 200;
/** Two clocks call for a look, the page's timer and the sound's pieces. One a second is enough. */
const LOOK_MS = 800;
/** Times the language of the captions is tried in one call before saying that it cannot be chosen. */
const LANGUAGE_TRIES = 3;
/** How long Meet's first page may stay without a meeting before the app hears that it shows none. */
const EMPTY_MS = 10_000;
/** How long the first page has to show the card of a meeting to join. */
const JOIN_MS = 30_000;
/** Meet takes tiles out of its page and puts them back. One that is away for longer than this is gone. */
const GONE_MS = 5_000;
const JOINING = "recorder-joining";

/** Meet's page: it looks once a second, tells the app what changed, and records when the app asks. */
export class MeetPage {
  readonly #document: Document;
  readonly #app: App;
  readonly #connections: Pick<Connections, "connected" | "any">;
  readonly #makeRecorder: (onBeat: () => void) => Recorder;
  readonly #readPortrait: typeof readPortrait;
  readonly #inCall = new InCall();
  readonly #captions = new CaptionReader();
  readonly #observer: MutationObserver;
  #captionsSwitch: CaptionsSwitch;
  #region: HTMLElement | null = null;
  #recorder: Recorder | null = null;
  #recorderWork: Promise<void> = Promise.resolve();
  /** What the app was last told of each thing, so that it hears only what changed. */
  #told = new Map<string, string>();
  /** When each tile that the app knows of was last in the page. */
  #lastSeen = new Map<string, number>();
  /** The picture that each name had at the last look. */
  #portraits = new Map<string, string>();
  #lastPresence = 0;
  #lastLook = 0;
  #lastCaptions = 0;
  #captionsDue = false;
  #isInCall = false;
  /** The language still to be chosen. Empty when there is nothing to do. */
  #language = "";
  #languageTries = 0;
  #choosing = false;
  #emptySince: number | null = null;

  constructor(
    document: Document,
    app: App,
    connections: Pick<Connections, "connected" | "any">,
    makeRecorder: (onBeat: () => void) => Recorder,
    Observer: typeof MutationObserver = MutationObserver,
    portrait: typeof readPortrait = readPortrait,
  ) {
    this.#document = document;
    this.#app = app;
    this.#connections = connections;
    this.#makeRecorder = makeRecorder;
    this.#readPortrait = portrait;
    this.#captionsSwitch = new CaptionsSwitch(document);
    this.#observer = new Observer(() => this.#onCaptions());
  }

  /** Records the call from now on. What the page already told is told again, for the new recording. */
  begin(): void {
    this.#recorderWork = this.#recorderWork.then(() => {
      if (this.#recorder !== null) return;
      this.#told.clear();
      this.#lastSeen.clear();
      this.#portraits.clear();
      this.#captions.forget();
      this.#captionsSwitch = new CaptionsSwitch(this.#document);
      try {
        this.#recorder = this.#makeRecorder(() => this.look());
      } catch (error) {
        this.#tell({ kind: "problem", t: Date.now(), what: `The recorder did not start: ${String(error)}.` });
      }
      this.#lastLook = 0;
      this.look();
    });
  }

  end(): Promise<void> {
    this.#recorderWork = this.#recorderWork.then(async () => {
      this.#readCaptions();
      const recorder = this.#recorder;
      this.#recorder = null;
      this.#watch(null);
      await recorder?.stop();
    });
    return this.#recorderWork;
  }

  /** The language people speak. It is chosen once the captions are on, in this call only. */
  captionLanguage(language: string): void {
    this.#language = language;
    this.#languageTries = 0;
  }

  /** Opens a meeting that has no code, by its card on Meet's first page. The page may have to be loaded for it. */
  join(card: string): void {
    const { sessionStorage, location } = this.#document.defaultView!;
    sessionStorage.setItem(JOINING, JSON.stringify({ card, until: Date.now() + JOIN_MS }));
    if (isHome(location.pathname)) this.#joinIfAsked(Date.now());
    else location.assign("/landing");
  }

  check(track: string): void {
    this.#recorder?.doubt(track);
  }

  /** A camera's file starts with its first picture, and not at the next look. */
  trackArrived(): void {
    this.#recorder?.scan();
  }

  look(): void {
    const now = Date.now();
    if (now - this.#lastLook < LOOK_MS) return;
    this.#lastLook = now;
    this.#readPresence(now);
    const account = readAccount(this.#document);
    // A day without meetings counts only once it is known whose it is, so it is told again after that.
    if (account !== null && this.#tellOnce("account", { kind: "account", t: now, ...account })) this.#told.delete("agenda");
    if (isHome(this.#document.location.pathname)) {
      this.#joinIfAsked(now);
      this.#readAgenda(now);
    }
    if (this.#recorder === null) return;
    this.#recorder.scan();
    void this.#recorder.settleDoubts();
    if (this.#isInCall) this.#keepCaptionsOn(now);
    this.#readCaptions();
    this.#readPeople(now, this.#recorder);
  }

  #readPresence(now: number): void {
    const { location, title } = this.#document;
    const code = meetingCode(location.pathname);
    const in_call = this.#inCall.read(this.#document, code, this.#connections, now);
    this.#isInCall = in_call;
    const changed = this.#changed("presence", JSON.stringify([code, title, in_call]));
    if (!changed && now - this.#lastPresence < SIGN_OF_LIFE_MS) return;
    this.#lastPresence = now;
    this.#tell({ kind: "presence", t: now, code, title, in_call });
  }

  #joinIfAsked(now: number): void {
    const { sessionStorage } = this.#document.defaultView!;
    const asked = sessionStorage.getItem(JOINING);
    if (asked === null) return;
    const { card, until } = JSON.parse(asked) as { card: string; until: number };
    const found = cardOf(this.#document, card);
    if (found === null && now < until) return;
    sessionStorage.removeItem(JOINING);
    found?.click();
  }

  #readAgenda(now: number): void {
    const meetings = readAgenda(this.#document, now);
    if (meetings !== null || hasCards(this.#document)) this.#emptySince = null;
    else this.#emptySince ??= now;
    const empty = this.#emptySince !== null && now - this.#emptySince >= EMPTY_MS;
    if (meetings === null && !empty) return;
    const told = JSON.stringify([new Date(now).toDateString(), meetings]);
    if (this.#changed("agenda", told)) this.#tell({ kind: "agenda", t: now, meetings: meetings ?? [] });
  }

  #keepCaptionsOn(now: number): void {
    // Meet's settings have the icon of the switch in them, and two hands on one page get in each other's way.
    if (this.#choosing) return;
    const state = this.#captionsSwitch.step();
    if (state !== "waiting") this.#tellOnce("captions_state", { kind: "captions_state", t: now, on: state === "on" });
    const region = findRegion(this.#document);
    if (region !== null) setHidden(region, this.#captionsSwitch.hidden);
    this.#watch(region);
    if (state === "on" && this.#language !== "") void this.#chooseLanguage(this.#language);
  }

  async #chooseLanguage(language: string): Promise<void> {
    this.#choosing = true;
    const state = await chooseLanguage(this.#document, language).catch(() => "failed" as const);
    this.#choosing = false;
    // Another one was asked for meanwhile.
    if (state === "waiting" || language !== this.#language) return;
    if (state === "failed" && ++this.#languageTries < LANGUAGE_TRIES) return;
    this.#language = "";
    this.#tell({ kind: "caption_language", t: Date.now(), language, set: state === "set" });
  }

  /** Captions are read when they change and not on a timer, which slows down out of sight. */
  #watch(region: HTMLElement | null): void {
    if (region === this.#region) return;
    this.#observer.disconnect();
    this.#region = region;
    if (region !== null) this.#observer.observe(region, { subtree: true, childList: true, characterData: true });
  }

  #onCaptions(): void {
    const wait = this.#lastCaptions + CAPTIONS_MS - Date.now();
    if (wait <= 0) this.#readCaptions();
    else if (!this.#captionsDue) {
      this.#captionsDue = true;
      setTimeout(() => {
        this.#captionsDue = false;
        this.#readCaptions();
      }, wait);
    }
  }

  #readCaptions(): void {
    if (this.#recorder === null) return;
    const now = Date.now();
    this.#lastCaptions = now;
    const change = this.#captions.read(this.#region?.isConnected ? this.#region : null);
    if (change !== null) this.#tell({ kind: "captions", t: now, ...change });
  }

  #readPeople(now: number, recorder: Recorder): void {
    const tiles = readTiles(this.#document);
    for (const { participant, name, picture } of tiles) {
      this.#lastSeen.set(participant, now);
      const track = recorder.fileOf(picture);
      if (name === "" && track === undefined) continue;
      this.#tellOnce(`tile ${participant}`, { kind: "tile", t: now, participant, name, ...(track === undefined ? {} : { track }) });
    }
    this.#tellGone(now, tiles.length === 0);
    this.#keepPortraits(tiles);
    // Unknown is told too. The toolbar hides, the user mutes with the keyboard, and what was read last is not so any more.
    this.#tellOnce("microphone", { kind: "microphone", t: now, muted: readMuted(this.#document) });
  }

  /**
   * A page without a single tile shows something else, or the user is on the way out. Nobody left for that, and they
   * need not come back all at once.
   */
  #tellGone(now: number, hasNone: boolean): void {
    for (const [participant, seen] of this.#lastSeen) {
      if (hasNone) this.#lastSeen.set(participant, now);
      else if (now - seen < GONE_MS) continue;
      // Whoever comes back is told again.
      else if (this.#told.delete(`tile ${participant}`)) this.#tell({ kind: "tile_gone", t: seen, participant });
    }
  }

  /**
   * Once for each name, and only a picture that stays with it: a tile that changes hands has one's name over another's.
   */
  #keepPortraits(tiles: Tile[]): void {
    const before = this.#portraits;
    this.#portraits = new Map();
    for (const { name, portrait } of tiles) {
      if (name === "" || portrait === null) continue;
      this.#portraits.set(name, portrait);
      if (before.get(name) === portrait && this.#changed(`portrait ${name}`, "asked")) void this.#keepPortrait(name, portrait);
    }
  }

  /** Whoever has none has their initials, so nobody hears of one that could not be had. */
  async #keepPortrait(name: string, address: string): Promise<void> {
    try {
      await this.#app.portrait(name, await this.#readPortrait(this.#document, address));
    } catch {}
  }

  /** `true` when it was news. */
  #tellOnce(about: string, event: FeedEvent): boolean {
    const isNew = this.#changed(about, JSON.stringify({ ...event, t: 0 }));
    if (isNew) this.#tell(event);
    return isNew;
  }

  #changed(about: string, now: string): boolean {
    if (this.#told.get(about) === now) return false;
    this.#told.set(about, now);
    return true;
  }

  #tell(event: FeedEvent): void {
    void this.#app.tell(event).catch(() => {});
  }
}
