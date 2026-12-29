// Plays the files of one call as one recording: the sound is the clock, and each camera is put in step
// with it. A tile's speed is never changed to catch up, because that makes it worse: a tile that is off is
// placed again and then left alone for a moment. A huddle has no files of its cameras, but a film of its window. That
// goes on while the window is out of sight, with the picture that was the last one, and is not shown for as long.

import { isHuddle } from './huddles.js';
import { t } from './language.js';

const OFF_MS = 60;
const SETTLE_MS = 800;
const SYNC_MS = 200;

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

/** One tile: every file of one camera. My own cameras share one, since only one is on at a time. */
class Cell {
  constructor(key, own, isWindow) {
    this.key = key;
    this.own = own;
    this.isWindow = isWindow;
    this.files = [];
    this.box = document.createElement('div');
    this.box.className = 'cell';
    this.label = document.createElement('span');
  }

  get on() { return this.files.some((file) => file.on); }
}

export class Mosaic extends EventTarget {
  #box; #ownName; #sounds = []; #cells = []; #names = []; #gone = []; #main = null;
  #at = 0; #since = 0; #playing = false; #rate = 1; #muted = false; #timer = 0; #shape = '';

  constructor(box, ownName) {
    super();
    this.#box = box;
    this.#ownName = ownName;
  }

  /** `srcs` are the addresses of the recording's tracks, in their order. */
  open(recording, srcs) {
    this.close();
    this.duration = recording.duration / 1000;
    this.#names = recording.tiles;
    this.#gone = recording.window_gone ?? [];
    recording.tracks.forEach((track, i) => {
      if (track.media === 'sound') { this.#sounds.push(new File(track, srcs[i], 'audio')); return; }
      const own = track.media === 'own_camera', key = own ? 'own' : track.name.split('.')[0];
      let cell = this.#cells.find((c) => c.key === key);
      if (!cell) { cell = new Cell(key, own, track.media === 'window'); this.#cells.push(cell); }
      const file = new File(track, srcs[i], 'video');
      file.node.muted = true;
      cell.files.push(file);
      cell.box.append(file.node);
    });
    for (const cell of this.#cells) {
      cell.box.append(cell.label);
      if (cell.isWindow) continue;
      cell.box.title = t('Click on a person to see them larger');
      cell.box.addEventListener('click', () => { this.#main = this.#main === cell ? null : cell; this.#shape = ''; this.#sync(); });
    }
    if (this.#cells.length === 0) {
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

  close() {
    clearInterval(this.#timer);
    this.#playing = false;
    for (const { node } of this.#files()) { node.pause(); node.removeAttribute('src'); node.load(); }
    this.#sounds = []; this.#cells = []; this.#main = null; this.#shape = ''; this.#at = 0;
    this.#box.replaceChildren();
    this.#box.classList.remove('solo');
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
      cell.label.textContent = cell.own ? this.#ownName : this.#names.filter((n) => n.tile === cell.key && n.at <= at * 1000 + 500).at(-1)?.name ?? '';
    }
    this.#arrange(at * 1000);
    if (this.#playing) this.#say('time');
  }

  /** Shows who is on now. The others leave the grid, so it never has holes. */
  #arrange(ms) {
    const isGone = this.#gone.some(({ from, to }) => ms >= from && ms < to);
    const shown = this.#cells.filter((cell) => cell.on && !(cell.isWindow && isGone)), main = shown.includes(this.#main) ? this.#main : null;
    const shape = shown.map((cell) => cell.key).join() + '|' + (main?.key ?? '');
    if (shape === this.#shape) return;
    this.#shape = shape;
    for (const cell of this.#cells) {
      const inside = cell.box.parentNode === this.#box;
      if (!inside && (shown.includes(cell) || !cell.placed)) { cell.placed = true; this.#box.append(cell.box); }
      cell.box.hidden = !shown.includes(cell);
      cell.box.classList.toggle('main', cell === main);
      cell.box.style.removeProperty('bottom');
    }
    this.#box.classList.toggle('solo', main !== null);
    const columns = main ? 1 : Math.ceil(Math.sqrt(shown.length || 1));
    this.#box.style.gridTemplateColumns = 'repeat(' + columns + ', minmax(0, 1fr))';
    this.#box.style.gridAutoRows = 'minmax(0, 1fr)';
    if (main) shown.filter((cell) => cell !== main).forEach((cell, i) => { cell.box.style.bottom = 'calc(12px + ' + i + ' * (18% + 6px))'; });
  }

  /** How far each camera in sight is from the sound, in milliseconds. */
  drift() {
    const at = this.currentTime;
    return this.#cells.flatMap((cell) => cell.files.filter((file) => file.on).map((file) => [file.track.name, Math.round((file.node.currentTime - (at - file.from)) * 1000)]));
  }
}
