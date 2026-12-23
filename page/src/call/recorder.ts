import type { App, Media } from "../bridge.ts";
import type { Connections } from "./connections.ts";

const PIECE_MS = 1000;
/** Meet sends a bigger picture when a tile grows, so a camera that starts small gets room for that. */
const LEAST_BITS = 1_000_000;
const SOUND_BITS = 128_000;
const PICTURES = ["video/mp4;codecs=avc1.42E01E", "video/mp4", "video/webm;codecs=vp8", "video/webm"];
const SOUNDS = ["audio/mp4;codecs=mp4a.40.2", "audio/mp4", "audio/webm;codecs=opus", "audio/webm"];

export function bitsFor(width: number, height: number): number {
  const area = width * height;
  return Math.max(LEAST_BITS, area >= 900_000 ? 2_500_000 : 0);
}

/** One file: a stream and the engine's recorder on it. */
class Writer {
  readonly name: string;
  readonly #recorder: MediaRecorder;
  readonly #ended: Promise<void>;
  #queue: Promise<void>;
  #next = 0;
  pieces = 0;

  constructor(app: App, name: string, media: Media, stream: MediaStream, onPiece: () => void) {
    this.name = name;
    const sound = media === "sound";
    const mime = (sound ? SOUNDS : PICTURES).find((type) => MediaRecorder.isTypeSupported(type)) ?? "";
    const { width = 0, height = 0 } = sound ? {} : (stream.getVideoTracks()[0]?.getSettings() ?? {});
    this.#recorder = new MediaRecorder(stream, {
      ...(mime === "" ? {} : { mimeType: mime }),
      ...(sound ? { audioBitsPerSecond: SOUND_BITS } : { videoBitsPerSecond: bitsFor(width, height) }),
    });
    const t = Date.now();
    this.#recorder.start(PIECE_MS);
    this.#queue = app.tell({ kind: "track_started", t, track: name, media, mime: this.#recorder.mimeType || mime, width, height });
    this.#recorder.addEventListener("dataavailable", ({ data }) => {
      if (data.size > 0) {
        const seq = this.#next++;
        this.pieces += 1;
        this.#enqueue(async () => app.piece(name, seq, new Uint8Array(await data.arrayBuffer())));
      }
      onPiece();
    });
    this.#ended = new Promise((done) => {
      this.#recorder.addEventListener("stop", () => {
        this.#enqueue(() => app.tell({ kind: "track_ended", t: Date.now(), track: name }));
        void this.#queue.then(done);
      });
    });
  }

  /** One thing at a time, in order. One that fails does not hold the ones after it. */
  #enqueue(job: () => Promise<void>): void {
    this.#queue = this.#queue.catch(() => {}).then(job).catch(() => {});
  }

  get recording(): boolean {
    return this.#recorder.state !== "inactive";
  }

  stop(): Promise<void> {
    if (this.#recorder.state !== "inactive") this.#recorder.stop();
    return this.#ended;
  }
}

interface Camera {
  base: string;
  media: Media;
  track: MediaStreamTrack;
  writer: Writer | null;
  generation: number;
  /** Recorders in a row that ended without giving anything. */
  failures: number;
  /** Pieces and pictures when the app said the file was silent. */
  doubt: { pieces: number; decoded: number | null; looks: number } | null;
}

/** Looks, a second apart, in which pictures arrive and no piece does, before a recorder is given up. */
const DOUBTS = 3;
const MOST_FAILURES = 3;

/** Records one call: a file for the sound, and one for each camera. */
export class CallRecorder {
  readonly #app: App;
  readonly #connections: Connections;
  readonly #onBeat: () => void;
  readonly #cameras = new Map<MediaStreamTrack, Camera>();
  readonly #mixed = new WeakSet<MediaStreamTrack>();
  readonly #context: AudioContext;
  readonly #theirs: GainNode;
  readonly #mine: GainNode;
  readonly #mix: MediaStream;
  #sound: Writer;
  #soundGeneration = 1;
  #stopped = false;

  /** `onBeat` runs with every piece of sound: a clock that still runs when the page is out of sight. */
  constructor(app: App, connections: Connections, onBeat: () => void) {
    this.#app = app;
    this.#connections = connections;
    this.#onBeat = onBeat;
    // Not the output device's own rate, which can be 96 kHz.
    this.#context = new AudioContext({ sampleRate: 48_000 });
    const sides = this.#context.createChannelMerger(2);
    this.#theirs = this.#side(sides, 0);
    this.#mine = this.#side(sides, 1);
    const out = this.#context.createMediaStreamDestination();
    sides.connect(out);
    this.#mix = out.stream;
    this.scan();
    this.#sound = this.#recordSound("sound");
  }

  #side(sides: ChannelMergerNode, channel: number): GainNode {
    // Down to one channel, or a stereo source would lose its right half on the way in.
    const gain = new GainNode(this.#context, { channelCount: 1, channelCountMode: "explicit" });
    gain.connect(sides, 0, channel);
    return gain;
  }

  #recordSound(name: string): Writer {
    return new Writer(this.#app, name, "sound", this.#mix, this.#onBeat);
  }

  /** Takes in what is new in the call: sound that joins the mix, cameras that get a file. */
  scan(): void {
    if (this.#stopped) return;
    if (this.#context.state !== "running") void this.#context.resume().catch(() => {});
    const live = this.#connections.live();
    this.#mixIn(live.theirSound, this.#theirs);
    this.#mixIn(live.mySound, this.#mine);
    // A track Meet holds ready for somebody is muted until there is a picture in it.
    for (const track of live.theirPictures) if (!track.muted) this.#see(track, "camera");
    for (const track of live.myPictures) this.#see(track, "own_camera");
    for (const camera of this.#cameras.values()) if (camera.writer?.recording !== true) this.#recordCamera(camera);
  }

  #mixIn(tracks: MediaStreamTrack[], side: GainNode): void {
    for (const track of tracks) {
      if (this.#mixed.has(track)) continue;
      this.#mixed.add(track);
      this.#context.createMediaStreamSource(new MediaStream([track])).connect(side);
    }
  }

  #see(track: MediaStreamTrack, media: Media): void {
    if (this.#cameras.has(track)) return;
    const base = `camera-${String(this.#cameras.size).padStart(2, "0")}`;
    this.#cameras.set(track, { base, media, track, writer: null, generation: 1, failures: 0, doubt: null });
  }

  /** Starts the camera's file, or the next one when its recorder ended and the camera did not. */
  #recordCamera(camera: Camera): void {
    if (camera.track.readyState !== "live" || camera.failures >= MOST_FAILURES) return;
    if (camera.writer !== null) {
      camera.failures = camera.writer.pieces === 0 ? camera.failures + 1 : 0;
      camera.generation += 1;
      camera.writer = null;
    }
    const name = nameFor(camera.base, camera.generation);
    try {
      camera.writer = new Writer(this.#app, name, camera.media, new MediaStream([camera.track]), () => {});
    } catch (error) {
      camera.failures += 1;
      this.#problem(`${name} could not be recorded: ${describe(error)}.`);
    }
  }

  /** The tile's file, without the part that counts its recorders. */
  fileOf(track: MediaStreamTrack | null): string | undefined {
    return track === null ? undefined : this.#cameras.get(track)?.base;
  }

  /** The app heard nothing from a file for a while. */
  doubt(name: string): void {
    if (name === this.#sound.name) {
      // The mix never pauses, so its silence is always the recorder's.
      const old = this.#sound;
      this.#soundGeneration += 1;
      this.#sound = this.#recordSound(nameFor("sound", this.#soundGeneration));
      void old.stop();
      this.#problem(`${name} stopped giving pieces. Its recorder was started again.`);
      return;
    }
    for (const camera of this.#cameras.values())
      if (camera.writer?.name === name) camera.doubt = { pieces: camera.writer.pieces, decoded: null, looks: 0 };
  }

  /** Once a second: a doubted recorder is replaced when pictures arrive and it still gives nothing. */
  async settleDoubts(): Promise<void> {
    for (const camera of this.#cameras.values()) {
      const { doubt, writer } = camera;
      if (doubt === null || writer === null) continue;
      if (writer.pieces > doubt.pieces || camera.track.readyState !== "live") {
        camera.doubt = null;
        continue;
      }
      const decoded = await this.#connections.decoded(camera.track);
      const moving = decoded === null ? !camera.track.muted : doubt.decoded !== null && decoded > doubt.decoded;
      doubt.decoded = decoded;
      doubt.looks = moving ? doubt.looks + 1 : 0;
      if (doubt.looks < DOUBTS || this.#stopped || camera.writer !== writer) continue;
      camera.doubt = null;
      void writer.stop();
      this.#problem(`${writer.name} stopped giving pieces. Its recorder was started again.`);
      this.#recordCamera(camera);
    }
  }

  #problem(what: string): void {
    void this.#app.tell({ kind: "problem", t: Date.now(), what }).catch(() => {});
  }

  /** Ends every file, and resolves when the app has them whole. */
  async stop(): Promise<void> {
    this.#stopped = true;
    const writers = [this.#sound, ...[...this.#cameras.values()].map((camera) => camera.writer)];
    await Promise.all(writers.map((writer) => writer?.stop()));
    await this.#context.close().catch(() => {});
  }
}

function nameFor(base: string, generation: number): string {
  return generation === 1 ? base : `${base}.${generation}`;
}

function describe(error: unknown): string {
  return error instanceof Error ? `${error.name} ${error.message}`.trim() : String(error);
}
