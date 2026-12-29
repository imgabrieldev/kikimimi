// Plays the files of one call as one recording: the sound is the clock, and each camera is put in step
// with it. A tile's speed is never changed to catch up, because that makes it worse: a tile that is off is
// placed again and then left alone for a moment. Whoever has no camera on is there as a face, in the place their camera
// has when it is on. A huddle has no files of its cameras, but a film of its window: everybody is in that already, so
// nothing stands beside it for as long as the window was in sight.

import { isHuddle } from './huddles.js';
import { t } from './language.js';
import { av, el, ME } from './words.js';

const OFF_MS = 60;
const SETTLE_MS = 800;
const SYNC_MS = 200;
/** The page may still have seen whoever left up to this long after another one had their picture. */
const LEFT_LATE_MS = 500;
/** The most tiles at once, and beside a large one. When there are more people the last one says how many. */
const MOST = 16, MOST_BESIDE = 6;

const isIn = (stretches, ms) => stretches.some(([from, to]) => from <= ms && ms < to);

/** Where a file is in the call, in seconds. */
class File {
  constructor(track, src, tag, off = []) {
    this.track = track;
    /** When it goes on without pictures, because the camera was turned off. */
    this.off = off.map(({ from, to }) => [from, to]);
    this.isOff = false;
    this.from = track.offset / 1000;
    this.until = Math.max(track.end, track.offset) / 1000;
    this.node = document.createElement(tag);
    this.node.preload = 'auto';
    this.node.playsInline = true;
    this.node.src = src;
    this.on = false;
    this.settled = 0;
    this.broken = false;
    this.node.addEventListener('error', () => { this.broken = true; this.leave(); });
    this.node.addEventListener('loadedmetadata', () => {
      const { duration } = this.node;
      if (isFinite(duration) && duration > 0) this.until = this.from + duration;
    });
  }

  covers(at) { return !this.broken && at >= this.from && at < this.until - 0.05; }

  leave() {
    this.on = false;
    this.node.classList.remove('on');
    if (!this.node.paused) this.node.pause();
  }

  /** Puts the file where the call is. */
  follow(at, playing, rate) {
    this.isOff = isIn(this.off, at * 1000);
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
    this.settled = performance.now() + SETTLE_MS;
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
 * One tile: every file of one camera, or nobody's file for a face alone. My own cameras share one, since only one is on
 * at a time. Whose it is lies under the camera, so it is seen where the camera has no picture yet.
 */
class Cell {
  constructor(key, { own = false, isWindow = false } = {}) {
    this.key = key;
    this.own = own;
    this.isWindow = isWindow;
    this.files = [];
    this.person = null;
    this.box = el('div', 'cell');
    this.face = el('div', 'face');
    this.label = el('span', 'nm');
    this.box.hidden = true;
    this.box.append(this.face, this.label);
  }

  get on() { return this.files.some((file) => file.on && !file.isOff); }
  get isScreen() { return this.files.some((file) => file.on && file.isScreen); }
  /** What it is known by while it changes from a camera to a face and back. */
  get who() { return this.person?.key ?? this.key; }

  wear(person, name) {
    this.label.textContent = name;
    if (this.person === person) return;
    this.person = person;
    this.face.replaceChildren(...(person ? [drawn(person)] : []));
  }
}

export class Mosaic extends EventTarget {
  #box; #ownName; #sounds = []; #cells = []; #names = []; #ownNames = []; #gone = []; #people = []; #main = null;
  #at = 0; #since = 0; #playing = false; #rate = 1; #muted = false; #timer = 0; #shape = '';

  constructor(box, ownName) {
    super();
    this.#box = box;
    this.#ownName = ownName;
  }

  /**
   * `srcs` are the addresses of the recording's tracks, in their order, `faces` everybody who was in it, `screens` the
   * names of the tracks that have a shared screen, and `own_names` what I am called on another device of mine.
   */
  open(recording, srcs, { faces = [], screens = [], own_names = [] } = {}) {
    this.close();
    this.duration = recording.duration / 1000;
    this.#names = recording.tiles;
    this.#ownNames = own_names;
    this.#gone = (recording.window_gone ?? []).map(({ from, to }) => [from, to]);
    recording.tracks.forEach((track, i) => {
      if (track.media === 'sound') { this.#sounds.push(new File(track, srcs[i], 'audio')); return; }
      const isScreen = screens.includes(track.name), isWindow = track.media === 'window';
      const own = track.media === 'own_camera', key = own ? (isScreen ? 'own screen' : 'own') : track.name.split('.')[0];
      let cell = this.#cells.find((c) => c.key === key);
      if (!cell) { cell = this.#place(new Cell(key, { own, isWindow })); this.#cells.push(cell); }
      const off = (recording.cameras_off ?? []).filter((one) => one.track === track.name);
      const file = new File(track, srcs[i], 'video', off);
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

  /**
   * Everybody who is in it. They can be told again while it plays, since the words of a huddle come later than its
   * sound. Somebody else can have the name that I go by here, so a name alone does not say who it is.
   */
  meet(faces) {
    const before = this.#people, last = this.duration * 1000;
    this.#people = faces.map((face) => {
      const key = face.is_user ? 'me' : 'face ' + face.name, name = face.is_user ? this.#ownName : face.name;
      const known = before.find((one) => one.key === key);
      const person = known ?? { key, name, picture: face.picture, cell: this.#place(new Cell(key)) };
      person.cell.box.classList.add('alone');
      const here = face.here.map(([from, to]) => [from, to < last ? to - LEFT_LATE_MS : to]);
      const said = face.speaks.reduce((all, [from, to]) => all + to - from, 0);
      return Object.assign(person, { here, speaks: face.speaks, said });
    });
    for (const person of before) if (!this.#people.includes(person)) person.cell.box.remove();
    for (const person of this.#people) person.cell.wear(person, person.name);
    if (this.#people.length) this.#box.querySelector('.none')?.remove();
  }

  #place(cell) {
    this.#box.append(cell.box);
    if (cell.isWindow) return cell;
    cell.box.title = t('Click on a person to see them larger');
    cell.box.addEventListener('click', () => {
      const isLarge = this.#main !== null && cell.box.classList.contains('main');
      this.#main = isLarge ? null : { key: cell.key, who: cell.who };
      this.#sync();
    });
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
      const { person, name } = this.#whose(cell, at * 1000);
      cell.wear(person, name);
    }
    this.#arrange(at * 1000);
    if (this.#playing) this.#say('time');
  }

  /** Whose picture a camera or a screen has, and what is written on it. I can be in the call with a phone too. */
  #whose(cell, ms) {
    const label = this.#names.filter((one) => one.tile === cell.key && one.at <= ms).at(-1)?.name ?? '';
    const isMine = cell.own || this.#ownNames.includes(label), key = isMine ? 'me' : 'face ' + label;
    const person = cell.isScreen ? null : this.#people.find((one) => one.key === key) ?? null;
    return { person, name: isMine ? this.#ownName : label };
  }

  /**
   * The tiles of a moment: the film of a huddle's window alone, or everybody at their own place, by their camera or else
   * their face.
   */
  #due(ms) {
    const on = this.#cells.filter((cell) => cell.on), film = on.find((cell) => cell.isWindow);
    if (film && !isIn(this.#gone, ms)) return [film];
    const theirs = this.#people.flatMap((person) => {
      const cameras = on.filter((cell) => cell.person === person);
      return cameras.length || !isIn(person.here, ms) ? cameras : [person.cell];
    });
    return [...theirs, ...on.filter((cell) => !cell.person && !cell.isWindow)];
  }

  /** Shows who is there now. The others leave the grid, so it never has holes. */
  #arrange(ms) {
    const due = this.#due(ms);
    const main = this.#chosen(due) ?? due.findLast((cell) => cell.isScreen) ?? null;
    const others = due.filter((cell) => cell !== main), room = main ? MOST_BESIDE : MOST;
    const beside = withRoom(others, room), more = others.length - beside.length;
    for (const cell of due) cell.box.classList.toggle('speaks', cell.person !== null && isIn(cell.person.speaks, ms));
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

  /** What was clicked, or whatever the same person has in sight by now. */
  #chosen(due) {
    const theirs = due.filter((cell) => cell.who === this.#main?.who);
    return theirs.find((cell) => cell.key === this.#main.key) ?? theirs[0];
  }

  /** How far each camera in sight is from the sound, in milliseconds. */
  drift() {
    const at = this.currentTime;
    return this.#cells.flatMap((cell) => cell.files.filter((file) => file.on).map((file) => [file.track.name, Math.round((file.node.currentTime - (at - file.from)) * 1000)]));
  }
}

/**
 * Those that have a tile when there is room for so many, in their order. A camera comes before a face, and then whoever
 * speaks more in the whole call.
 */
function withRoom(cells, room) {
  if (cells.length <= room) return cells;
  const weight = (cell) => (cell.isScreen ? 2 : cell.on ? 1 : 0), said = (cell) => cell.person?.said ?? 0;
  const first = [...cells].sort((a, b) => weight(b) - weight(a) || said(b) - said(a)).slice(0, room - 1);
  return cells.filter((cell) => first.includes(cell));
}
