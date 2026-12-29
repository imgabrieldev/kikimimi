/**
 * The simulated call in a browser: `FakeMeet` in front, and behind it a real WebRTC connection to a far
 * side in a frame of its own, where the recorder's script does not run. Nothing leaves the computer.
 */
import { FakeMeet, type Language } from "./meet.ts";
import { ANA, BIA, CAIO, DUDA, FLASH_EVERY_MS, FLASH_MS, LOOKS, ME, STEPS, type Step } from "./script.ts";

interface Far {
  answer(offer: RTCSessionDescriptionInit): Promise<{ answer: RTCSessionDescriptionInit; mids: Record<string, string> }>;
  candidate(candidate: RTCIceCandidateInit | null): void;
  onCandidate: (candidate: RTCIceCandidateInit | null) => void;
  wear(seat: string, who: string): void;
  close(): void;
}

declare global {
  interface Window {
    far?: Far;
    simJoinedAt?: number;
    /** The language the captions ended up listening for, and the one they are translated into. */
    simLanguages?: () => [string, string];
  }
}

/** A camera and a voice: one colour and one tone, with the flash and the beep at the same moment. */
class Puppet {
  who: string;
  readonly #context: AudioContext;
  readonly #voice: OscillatorNode;
  readonly #canvas = document.createElement("canvas");
  readonly sound: MediaStreamTrack;

  constructor(who: string, width: number, height: number, context: AudioContext) {
    this.who = who;
    this.#context = context;
    this.#canvas.width = width;
    this.#canvas.height = height;
    this.#draw();
    setInterval(() => this.#draw(), 1000 / 30);
    this.#voice = new OscillatorNode(context, { frequency: LOOKS[who]!.tone });
    const gain = new GainNode(context, { gain: 0 });
    const out = context.createMediaStreamDestination();
    this.#voice.connect(gain).connect(out);
    this.#voice.start();
    this.sound = out.stream.getAudioTracks()[0]!;
    this.#beep(gain);
    setInterval(() => this.#beep(gain), FLASH_EVERY_MS);
  }

  /** Puts the next beep on the sound's own clock, at the wall-clock moment of the next flash. */
  #beep(gain: GainNode): void {
    const wait = FLASH_EVERY_MS - (Date.now() % FLASH_EVERY_MS);
    const start = this.#context.currentTime + wait / 1000;
    this.#voice.frequency.value = LOOKS[this.who]!.tone;
    gain.gain.setValueAtTime(0.4, start);
    gain.gain.setValueAtTime(0, start + FLASH_MS / 1000);
  }

  #draw(): void {
    const ink = this.#canvas.getContext("2d")!;
    const [r, g, b] = LOOKS[this.who]!.color;
    ink.fillStyle = Date.now() % FLASH_EVERY_MS < FLASH_MS ? "white" : `rgb(${r} ${g} ${b})`;
    ink.fillRect(0, 0, this.#canvas.width, this.#canvas.height);
    ink.fillStyle = "black";
    ink.fillText(String(Date.now() % 100_000), 10, 20);
  }

  camera(): MediaStreamTrack {
    return this.#canvas.captureStream(30).getVideoTracks()[0]!;
  }
}

function farSide(): void {
  const connection = new RTCPeerConnection();
  const context = new AudioContext();
  const seats: Record<string, Puppet> = {
    [ANA.id]: new Puppet(ANA.id, 640, 360, context),
    [BIA.id]: new Puppet(BIA.id, 320, 180, context),
  };
  const far: Far = {
    async answer(offer) {
      await connection.setRemoteDescription(offer);
      const mids: Record<string, string> = {};
      // The seats are the lines the near side only receives on. The others carry my camera and voice.
      const sections = offer.sdp!.split("\r\nm=");
      const isSeat = (mid: string) => sections.some((s) => s.includes(`\na=mid:${mid}\r`) && s.includes("\na=recvonly"));
      const free = { audio: [] as RTCRtpTransceiver[], video: [] as RTCRtpTransceiver[] };
      for (const t of connection.getTransceivers()) if (isSeat(t.mid!)) free[t.receiver.track.kind as "audio" | "video"].push(t);
      for (const [id, puppet] of Object.entries(seats))
        for (const track of [puppet.sound, puppet.camera()]) {
          const t = free[track.kind as "audio" | "video"].shift()!;
          t.direction = "sendonly";
          await t.sender.replaceTrack(track);
          mids[t.mid!] = id;
        }
      const answer = await connection.createAnswer();
      await connection.setLocalDescription(answer);
      return { answer, mids };
    },
    candidate: (candidate) => void connection.addIceCandidate(candidate ?? undefined).catch(() => {}),
    onCandidate: () => {},
    wear: (seat, who) => void (seats[seat]!.who = who),
    close: () => connection.close(),
  };
  connection.onicecandidate = ({ candidate }) => far.onCandidate(candidate?.toJSON() ?? null);
  window.far = far;
}

async function nearSide(query: URLSearchParams): Promise<void> {
  const fake = new FakeMeet(document, {
    language: (query.get("hl") ?? "en") as Language,
    toolbar: query.get("toolbar") === "switch" ? "switch" : "dialog",
    knownClasses: query.get("classes") === "known",
    dialogDelay: 700,
  });
  fake.lobby();
  window.simLanguages = () => [fake.spoken, fake.translatedTo];

  const frame = document.createElement("iframe");
  frame.src = "/sim-far";
  frame.allow = "autoplay";
  document.body.append(frame);
  while (frame.contentWindow?.far === undefined) await sleep(50);
  const far = frame.contentWindow.far;
  await sleep(2000);

  const context = new AudioContext();
  const me = new Puppet(ME, 640, 360, context);
  const connection = new RTCPeerConnection();
  far.onCandidate = (candidate) => void connection.addIceCandidate(candidate ?? undefined).catch(() => {});
  connection.onicecandidate = ({ candidate }) => far.candidate(candidate?.toJSON() ?? null);
  connection.addTransceiver(me.sound, { direction: "sendonly" });
  let mine = me.camera();
  const camera = connection.addTransceiver(mine, { direction: "sendonly" }).sender;
  // Meet holds more seats than people. The ones nobody sits in stay muted.
  for (const kind of ["audio", "audio", "video", "video", "video"]) connection.addTransceiver(kind, { direction: "recvonly" });
  await connection.setLocalDescription(await connection.createOffer());
  const { answer, mids } = await far.answer(connection.localDescription!.toJSON());
  await connection.setRemoteDescription(answer);
  const pictures = new Map<string, MediaStream>();
  for (const t of connection.getTransceivers()) {
    const id = mids[t.mid ?? ""];
    if (id === undefined) continue;
    const stream = new MediaStream([t.receiver.track]);
    if (t.receiver.track.kind === "video") pictures.set(id, stream);
    else {
      const player = new Audio();
      player.srcObject = stream;
      void player.play().catch(() => {});
    }
  }
  while (connection.connectionState !== "connected") await sleep(50);
  fake.addPerson(ANA, pictures.get(ANA.id));
  fake.addPerson(BIA, pictures.get(BIA.id));
  fake.addPerson(DUDA);
  fake.setPicture(fake.me.id, new MediaStream([mine]));
  fake.join();
  window.simJoinedAt = Date.now();

  const act = async (step: Step): Promise<void> => {
    if (step.do === "say") fake.say(step.who === ME ? fake.me : step.who, step.text, step.row);
    else if (step.do === "drop") fake.dropRow(step.row);
    else if (step.do === "redraw") fake.redraw();
    else if (step.do === "toolbar") fake.setToolbar(step.shown);
    else if (step.do === "gone") fake.removePerson(step.who.id);
    else if (step.do === "seat") {
      far.wear(BIA.id, CAIO.id);
      fake.removePerson(BIA.id);
      fake.addPerson(CAIO, pictures.get(BIA.id));
    } else if (step.do === "camera" && !step.on) {
      mine.stop();
      await camera.replaceTrack(null);
      fake.setPicture(fake.me.id, null);
    } else if (step.do === "camera") {
      mine = me.camera();
      await camera.replaceTrack(mine);
      fake.setPicture(fake.me.id, new MediaStream([mine]));
    } else if (step.do === "leave") {
      connection.close();
      far.close();
      fake.leave();
    }
  };
  for (const step of STEPS) {
    await sleep(window.simJoinedAt + step.at - Date.now());
    await act(step);
  }
}

const sleep = (ms: number) => new Promise<void>((done) => setTimeout(done, Math.max(0, ms)));

if (location.pathname === "/sim-far") farSide();
else void nearSide(new URLSearchParams(location.search));
