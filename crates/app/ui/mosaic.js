// Plays the files of one call as one recording: the sound is the clock, and each camera is put in step
// with it. A tile's speed is never changed to catch up, because that makes it worse: a tile that is off is
// placed again and then left alone for a moment. Whoever has no camera on is there as a face, in the place their camera
// has when it is on.

import { isHuddle } from './huddles.js';
import { t } from './language.js';
import { av, el, ME } from './words.js';

const OFF_MS = 60;
const SETTLE_MS = 800;
const SYNC_MS = 200;
/** The page reads a name up to this long after its tile changed hands. By then whoever had the tile is gone too. */
const NAMED_LATE_MS = 500;
/** A camera gives many pictures a second. This long without one and it was turned off, though its file goes on. */
const STILL_S = 3;
/** So many pictures without a word of them, and the engine does not tell them all. */
const UNTOLD = 30;
/** How long after it was put somewhere a file has to show the picture that is there. */
const SHOWN_MS = 300;
/** The most tiles at once, and beside a large one. When there are more people the last one says how many. */
const MOST = 16, MOST_BESIDE = 6;

const isIn = (stretches, ms) => stretches.some(([from, to]) => from <= ms && ms < to);

/** Where a file is in the call, in seconds. */
class File {
  constructor(track, src, tag) {
    this.track = track;
    this.from = track.offset / 1000;
    this.until = Math.max(track.end, track.offset) / 1000;
    this.node = document.createElement(tag);
    this.node.preload = 'auto';
    this.node.playsInline = true;
    this.node.src = src;
    this.on = false;
    this.settled = 0;
    this.broken = false;
    /** When the picture in sight is of, in the file's own time. `null` where the engine does not tell. */
    this.shown = null;
    this.told = 0;
    this.placed = 0;
    this.still = false;
    this.node.requestVideoFrameCallback?.(this.#seen);
    this.node.addEventListener('error', () => { this.broken = true; this.leave(); });
    this.node.addEventListener('loadedmetadata', () => {
      const { duration } = this.node;
      if (isFinite(duration) && duration > 0) this.until = this.from + duration;
    });
  }

  #seen = (_, { mediaTime }) => {
    this.shown = mediaTime;
    this.told = this.#pictures;
    this.node.requestVideoFrameCallback(this.#seen);
  };

  /** How many it has had in all. */
  get #pictures() { return this.node.getVideoPlaybackQuality?.().totalVideoFrames ?? 0; }

  /** Whether it stays at an old picture. Until a new place has its own, what was so before is so. */
  get isStill() {
    if (this.shown === null || !this.on) return false;
    const isThere = !this.node.seeking && performance.now() >= this.placed + SHOWN_MS;
    if (isThere) this.still = this.node.currentTime - this.shown > STILL_S && this.#pictures - this.told < UNTOLD;
    return this.still;
  }

  covers(at) { return !this.broken && at >= this.from && at < this.until - 0.05; }

  leave() {
    this.on = false;
    this.node.classList.remove('on');
    if (!this.node.paused) this.node.pause();
  }

  /** Puts the file where the call is. */
  follow(at, playing, rate) {
    if (!this.covers(at)) { if (this.on) this.leave(); return; }
    const { node } = this, want = at - this.from;
    node.playbackRate = rate;
    if (!this.on) {
      this.on = true;
      node.classList.add('on');
      this.place(want);
    } else if (!node.seeking && performance.now() >= this.settled && Math.abs(node.currentTime - want) * 1000 > OFF_MS * rate) {
      this.place(want + (playing ? 0.05 * rate : 0));
    }
    if (playing && node.paused) node.play().catch(() => {});
    if (!playing && !node.paused) node.pause();
  }

  place(at) {
    this.node.currentTime = Math.max(0, at);
    this.placed = performance.now();
    this.settled = this.placed + SETTLE_MS;
  }
}

async function prime(file) {
  if (file.primed || file.broken) return;
  file.primed = true;
  const { muted } = file.node;
  file.node.muted = true;
  await file.node.play().catch(() => {});
  if (!file.on) file.node.pause();
  file.node.muted = muted;
}

/** Their picture, or their initials where there is none. */
function drawn({ name, picture }) {
  const letters = av(name);
  letters.setAttribute('aria-hidden', 'true');
  if (!picture) return letters;
  const image = el('img', 'av');
  image.alt = '';
  image.addEventListener('error', () => image.replaceWith(letters));
  image.src = picture;
  return image;
}

/**
 * One tile: every file of one camera, or nobody's file for a face alone. My own cameras share one, since only one is on at
 * a time. Whose it is lies under the camera, so it is seen where the camera has no picture.
 */
class Cell {
  constructor(key, own = false) {
    this.key = key;
    this.own = own;
    this.files = [];
    this.person = null;
    this.box = el('div', 'cell');
    this.face = el('div', 'face');
    this.label = el('span', 'nm');
    this.box.hidden = true;
    this.box.append(this.face, this.label);
  }

  get on() { return this.files.some((file) => file.on); }
  get isScreen() { return this.files.some((file) => file.on && file.isScreen); }
  /** Their camera gives no pictures, and there is a face for that. */
  get isOff() { return this.person !== null && this.files.every((file) => !file.on || file.isStill); }
  /** What it is known by while it changes from a camera to a face and back. */
  get who() { return this.person?.name ?? this.key; }

  wear(person, name) {
    this.label.textContent = name;
    if (this.person === person) return;
    this.person = person;
    this.face.replaceChildren(...(person ? [drawn(person)] : []));
  }
}

export class Mosaic extends EventTarget {
  #box; #ownName; #sounds = []; #cells = []; #names = []; #people = []; #main = null;
  #at = 0; #since = 0; #playing = false; #rate = 1; #muted = false; #timer = 0; #shape = '';

  constructor(box, ownName) {
    super();
    this.#box = box;
    this.#ownName = ownName;
  }

  /**
   * `srcs` are the addresses of the recording's tracks, in their order, `faces` everybody who was in it, and `screens` the
   * names of the tracks that have a shared screen.
   */
  open(recording, srcs, faces = [], screens = []) {
    this.close();
    this.duration = recording.duration / 1000;
    this.#names = recording.tiles;
    recording.tracks.forEach((track, i) => {
      if (track.media === 'sound') { this.#sounds.push(new File(track, srcs[i], 'audio')); return; }
      const isScreen = screens.includes(track.name);
      const own = track.media === 'own_camera', key = own ? (isScreen ? 'own screen' : 'own') : track.name.split('.')[0];
      let cell = this.#cells.find((c) => c.key === key);
      if (!cell) { cell = this.#place(new Cell(key, own)); this.#cells.push(cell); }
      const file = new File(track, srcs[i], 'video');
      file.node.muted = true;
      file.isScreen = isScreen;
      cell.files.push(file);
      cell.label.before(file.node);
    });
    this.meet(this.isEmpty ? [] : faces);
    if (this.#cells.length === 0 && this.#people.length === 0) {
      const none = document.createElement('p');
      none.className = 'none';
      none.textContent = this.isEmpty && isHuddle(recording) ? t('The sound of this huddle is not ready yet.') : t('No camera in this recording, only the sound.');
      this.#box.append(none);
    }
    // The first pictures come some milliseconds after the sound. It opens where all of them are there.
    this.#at = Math.max(0, ...recording.tracks.map((track) => track.offset / 1000).filter((from) => from < 1)) + 0.01;
    // While it is paused files still load and are placed, so the picture is there before the first play.
    this.#timer = setInterval(() => this.#sync(), SYNC_MS);
    this.#sync();
    this.#say('change');
  }

  /** Everybody who is in it. They can be told again while it plays, since the words of a huddle come later than its sound. */
  meet(faces) {
    const before = this.#people, last = this.duration * 1000;
    this.#people = faces.map((face) => {
      const name = face.is_user ? this.#ownName : face.name;
      const person = before.find((one) => one.name === name) ?? { name, picture: face.picture, cell: this.#place(new Cell('face ' + name)) };
      const here = face.here.map(([from, to]) => [from, to < last ? to - NAMED_LATE_MS : to]);
      return Object.assign(person, { here, speaks: face.speaks, said: face.speaks.reduce((all, [from, to]) => all + to - from, 0) });
    });
    for (const person of before) if (!this.#people.includes(person)) person.cell.box.remove();
    for (const person of this.#people) person.cell.wear(person, person.name);
    if (this.#people.length) this.#box.querySelector('.none')?.remove();
  }

  #place(cell) {
    cell.box.title = t('Click on a person to see them larger');
    cell.box.addEventListener('click', () => { this.#main = this.#main === cell.who ? null : cell.who; this.#sync(); });
    this.#box.append(cell.box);
    return cell;
  }

  close() {
    clearInterval(this.#timer);
    this.#playing = false;
    for (const { node } of this.#files()) { node.pause(); node.removeAttribute('src'); node.load(); }
    this.#sounds = []; this.#cells = []; this.#people = []; this.#main = null; this.#shape = ''; this.#at = 0;
    this.#box.replaceChildren();
    this.#box.classList.remove('solo', 'beside');
  }

  #files() { return [...this.#sounds, ...this.#cells.flatMap((cell) => cell.files)]; }

  get #voice() { return this.#sounds.find((file) => file.on); }

  /** The moment of the call, in seconds. */
  get currentTime() {
    if (!this.#playing) return this.#at;
    const voice = this.#voice;
    if (voice && !voice.node.paused && !voice.node.seeking) return voice.from + voice.node.currentTime;
    // Where there is no sound file, time passes by the wall clock.
    return this.#at + ((performance.now() - this.#since) / 1000) * this.#rate;
  }

  set currentTime(at) {
    this.#at = Math.min(Math.max(0, at), Math.max(0, this.duration - 0.05));
    this.#since = performance.now();
    for (const file of this.#files()) file.on = false;
    this.#sync();
    this.#say('time');
  }

  get paused() { return !this.#playing; }

  /** There is nothing to play. */
  get isEmpty() { return this.#files().length === 0; }

  /** To be called in a click. Everything starts before it returns, since WebKit may refuse a start that comes later. */
  play() {
    if (this.#playing || this.isEmpty) return;
    if (this.#at >= this.duration - 0.1) this.currentTime = 0;
    this.#playing = true;
    this.#since = performance.now();
    this.#sync();
    // What is not due yet starts too, unheard, and stops at once: a file that the engine saw start in a click
    // may start again later without one.
    for (const file of this.#files()) if (!file.on) prime(file);
    this.#say('change');
  }

  pause() {
    if (!this.#playing) return;
    // The sound's file is a little longer than the call.
    this.#at = Math.min(this.currentTime, this.duration);
    this.#playing = false;
    this.#sync();
    this.#say('change');
  }

  get playbackRate() { return this.#rate; }
  set playbackRate(rate) { this.#hold(); this.#rate = rate; this.#sync(); }

  get muted() { return this.#muted; }
  set muted(muted) { this.#muted = muted; for (const { node } of this.#sounds) node.muted = muted; }

  #hold() { this.#at = this.currentTime; this.#since = performance.now(); }

  #say(name) { this.dispatchEvent(new Event(name)); }

  #sync() {
    const at = this.currentTime;
    if (this.#playing) {
      this.#hold();
      if (at >= this.duration) { this.pause(); return; }
    }
    const voice = this.#voice;
    for (const file of this.#sounds) {
      // The clock is never put in step with itself.
      if (file === voice && this.#playing && file.covers(at)) { file.node.playbackRate = this.#rate; if (file.node.paused) file.node.play().catch(() => {}); }
      else file.follow(at, this.#playing, this.#rate);
    }
    for (const cell of this.#cells) {
      for (const file of cell.files) file.follow(at, this.#playing, this.#rate);
      const name = cell.own ? this.#ownName : this.#names.filter((n) => n.tile === cell.key && n.at <= at * 1000 + NAMED_LATE_MS).at(-1)?.name ?? '';
      cell.wear((!cell.isScreen && this.#people.find((person) => person.name === name)) || null, name);
    }
    this.#arrange(at * 1000);
    if (this.#playing) this.#say('time');
  }

  /** The tiles of a moment, everybody at their own place: their camera, or else their face. */
  #due(ms) {
    const on = this.#cells.filter((cell) => cell.on);
    const theirs = this.#people.flatMap((person) => {
      const cameras = on.filter((cell) => cell.person === person);
      if (!isIn(person.here, ms)) return cameras.filter((cell) => !cell.isOff);
      return cameras.length ? cameras : [person.cell];
    });
    return [...theirs, ...on.filter((cell) => !cell.person)];
  }

  /** Shows who is there now. The others leave the grid, so it never has holes. */
  #arrange(ms) {
    const due = this.#due(ms);
    const main = due.find((cell) => cell.who === this.#main) ?? due.findLast((cell) => cell.isScreen) ?? null;
    const others = due.filter((cell) => cell !== main), room = main ? MOST_BESIDE : MOST;
    const beside = withRoom(others, room), more = others.length - beside.length;
    for (const cell of due) {
      cell.box.classList.toggle('speaks', cell.person !== null && isIn(cell.person.speaks, ms));
      cell.box.classList.toggle('off', cell.isOff);
    }
    const shape = beside.map((cell) => cell.key).join() + '|' + (main?.key ?? '') + '|' + more;
    if (shape === this.#shape) return;
    this.#shape = shape;
    const shown = main ? [main, ...beside] : beside;
    for (const { box } of [...this.#cells, ...this.#people.map((person) => person.cell)]) {
      box.hidden = true;
      box.classList.toggle('main', box === main?.box);
    }
    this.#box.querySelector('.more')?.remove();
    const boxes = shown.map((cell) => cell.box);
    if (more) { boxes.push(el('div', 'cell more', '+' + more)); this.#box.append(boxes.at(-1)); }
    // A camera that is moved in the page stops, so each stays where it is and only its place is told.
    boxes.forEach((box, i) => { box.hidden = false; box.style.order = i; box.style.setProperty('--i', main ? i - 1 : i); });
    this.#box.classList.toggle('solo', main !== null);
    // A person who is large has the others over them, and a screen is seen whole.
    this.#box.classList.toggle('beside', main?.isScreen === true && boxes.length > 1);
    this.#box.style.setProperty('--n', boxes.length - 1);
    const columns = main ? 1 : Math.ceil(Math.sqrt(boxes.length || 1));
    this.#box.style.gridTemplateColumns = 'repeat(' + columns + ', minmax(0, 1fr))';
    this.#box.style.gridAutoRows = 'minmax(0, 1fr)';
  }

  /** How far each camera in sight is from the sound, in milliseconds. */
  drift() {
    const at = this.currentTime;
    return this.#cells.flatMap((cell) => cell.files.filter((file) => file.on).map((file) => [file.track.name, Math.round((file.node.currentTime - (at - file.from)) * 1000)]));
  }
}

/** Those that have a tile when there is room for so many, in their order. A camera comes before a face, and then whoever
 * speaks more in the whole call. */
function withRoom(cells, room) {
  if (cells.length <= room) return cells;
  const weight = (cell) => (cell.isScreen ? 2 : cell.on && !cell.isOff ? 1 : 0), said = (cell) => cell.person?.said ?? 0;
  const first = [...cells].sort((a, b) => weight(b) - weight(a) || said(b) - said(a)).slice(0, room - 1);
  return cells.filter((cell) => first.includes(cell));
}
