// Words, dates, people and icons: what every screen draws with.
import { LOCALE, t } from './language.js';

export const $ = (id) => document.getElementById(id);
export const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };

const I = (d) => '<svg class="ic" viewBox="0 0 20 20" aria-hidden="true">' + d + '</svg>';
const F = (d) => '<svg class="ic fill" viewBox="0 0 20 20" aria-hidden="true">' + d + '</svg>';
export const ICON = {
  home: I('<path d="M3.5 9.2 10 3.5l6.5 5.7v6.3a1 1 0 0 1-1 1h-3.25v-4.75h-4.5v4.75H4.5a1 1 0 0 1-1-1z"/>'),
  call: I('<rect x="2.5" y="5.5" width="10.5" height="9" rx="2.2"/><path d="m13 9 4.5-2.6v7.2L13 11"/>'),
  recs: I('<path d="M3.5 8v4M6.75 5.5v9M10 7v6M13.25 4v12M16.5 8v4"/>'),
  cal: I('<rect x="3" y="4.5" width="14" height="12.5" rx="2.2"/><path d="M3 8.5h14M6.75 2.75v3M13.25 2.75v3"/>'),
  search: I('<circle cx="9" cy="9" r="5.25"/><path d="m13 13 3.75 3.75"/>'),
  user: I('<circle cx="10" cy="7" r="3.25"/><path d="M3.75 17c.6-3.2 3.1-5 6.25-5s5.65 1.8 6.25 5"/>'),
  play: F('<path d="M6.5 4.3v11.4a.6.6 0 0 0 .92.5l8.9-5.7a.6.6 0 0 0 0-1L7.42 3.8a.6.6 0 0 0-.92.5z"/>'),
  pause: F('<rect x="5" y="4" width="3.5" height="12" rx="1"/><rect x="11.5" y="4" width="3.5" height="12" rx="1"/>'),
  back: I('<path d="M5 6.4A6.5 6.5 0 1 1 3.5 10.5"/><path d="M5 3v3.6h3.6"/>'),
  fwd: I('<g transform="matrix(-1 0 0 1 20 0)"><path d="M5 6.4A6.5 6.5 0 1 1 3.5 10.5"/><path d="M5 3v3.6h3.6"/></g>'),
  folder: I('<path d="M2.75 6.25a1.5 1.5 0 0 1 1.5-1.5h3.1l1.65 1.9h6.75a1.5 1.5 0 0 1 1.5 1.5v6.1a1.5 1.5 0 0 1-1.5 1.5H4.25a1.5 1.5 0 0 1-1.5-1.5z"/>'),
  copy: I('<rect x="7" y="7" width="9.5" height="9.5" rx="2"/><path d="M13 4.5v-.1A1.4 1.4 0 0 0 11.6 3H4.9a1.4 1.4 0 0 0-1.4 1.4v6.7a1.4 1.4 0 0 0 1.4 1.4H5"/>'),
  down: I('<path d="M10 3.25v9.25M6 8.75l4 4 4-4M4 16.5h12"/>'),
  done: I('<path d="m4.25 10.5 3.75 3.75 7.75-8.5"/>'),
  send: I('<path d="M17.25 2.75 9.5 10.5M17.25 2.75 12.25 17l-2.75-6.5L3 7.75z"/>'),
  chevL: I('<path d="m12 4.5-5.5 5.5 5.5 5.5"/>'),
  vol: I('<path d="M3.5 8v4h2.75L10 15V5L6.25 8z"/><path d="M13 7.5a3.5 3.5 0 0 1 0 5M15.2 5.3a6.6 6.6 0 0 1 0 9.4"/>'),
  mute: I('<path d="M3.5 8v4h2.75L10 15V5L6.25 8z"/><path d="m13.25 7.75 4 4.5M17.25 7.75l-4 4.5"/>'),
  full: I('<path d="M3.5 7.5v-4h4M16.5 7.5v-4h-4M3.5 12.5v4h4M16.5 12.5v4h-4"/>'),
  gear: I('<circle cx="10" cy="10" r="2.6"/><path d="M10 2.75v2M10 15.25v2M2.75 10h2M15.25 10h2M4.9 4.9l1.4 1.4M13.7 13.7l1.4 1.4M15.1 4.9l-1.4 1.4M6.3 13.7l-1.4 1.4"/>'),
  trash: I('<path d="M4 6h12M8 6V4.25h4V6M5.5 6l.75 10.25h7.5L14.5 6M8.5 9v4.5M11.5 9v4.5"/>'),
  screen: I('<rect x="2.75" y="4" width="14.5" height="10" rx="1.8"/><path d="M7 17h6M10 14v3"/>'),
  plus: I('<path d="M10 4.5v11M4.5 10h11"/>'),
  close: I('<path d="m5.75 5.75 8.5 8.5M14.25 5.75l-8.5 8.5"/>'),
  huddle: I('<path d="M3.75 12.5V10a6.25 6.25 0 0 1 12.5 0v2.5"/><rect x="2.75" y="11" width="3.75" height="5.5" rx="1.5"/><rect x="13.5" y="11" width="3.75" height="5.5" rx="1.5"/>'),
};

export const two = (n) => String(n).padStart(2, '0');
export const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);
/** Without case or accents, and letter for letter, so a place found in it is the place in the text. */
export const low = (s) => Array.from(s, (c) => { const plain = c.normalize('NFD').charAt(0).toLowerCase(); return plain.length === c.length ? plain : c; }).join('');
export const clock = (s) => { s = Math.max(0, Math.floor(s + 0.001)); const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60); return (h ? h + ':' + two(m) : String(m)) + ':' + two(s % 60); };
export const span = (s) => { s = Math.round(s); if (s < 60) return s + ' s'; const m = Math.round(s / 60); return m < 60 ? m + ' min' : Math.floor(m / 60) + ' h' + (m % 60 ? ' ' + two(m % 60) + ' min' : ''); };
export const number = (n, digits = 2) => n.toLocaleString(LOCALE, { maximumFractionDigits: digits });
export const weight = (b) => (b >= 1e9 ? number(b / 1e9, 1) + ' GB' : number(b / 1e6, 1) + ' MB');
export const dayOf = (d) => d.getFullYear() + '-' + d.getMonth() + '-' + d.getDate();
const isAgo = (d, days) => dayOf(d) === dayOf(new Date(Date.now() - days * 864e5));
const dateOf = (d) => d.toLocaleDateString(LOCALE, { day: 'numeric', month: 'long', year: d.getFullYear() === new Date().getFullYear() ? undefined : 'numeric' });
export const isToday = (ms) => isAgo(new Date(ms), 0);
export const dayName = (d) => (isAgo(d, 0) ? t('Today') : isAgo(d, 1) ? t('Yesterday') : dateOf(d));
/** The same inside a sentence. */
export const onDay = (d) => (isAgo(d, 0) ? t('today') : isAgo(d, 1) ? t('yesterday') : t('on {day}', { day: dateOf(d) }));
export const hour = (d) => d.toLocaleTimeString(LOCALE, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });
export const moment = (ms) => { const d = new Date(ms); return t('{day} at {hour}', { day: onDay(d), hour: hour(d) }); };
export const longDay = (d) => cap(d.toLocaleDateString(LOCALE, { weekday: 'long', day: 'numeric', month: 'long' }).replace('-feira', ''));

// ---- what went wrong
const WAYS = {
  offline: t('There is no connection.'),
  busy: t('The service asked to wait.'),
  gone: t('The channel is not there any more, or its webhook was deleted. Add it again in Settings.'),
  refused: t('The channel’s key no longer works. Add it again in Settings.'),
  not_invited: t('The app is not in the channel. Write /invite @Kikimimi in it and try again.'),
  too_big: t('The channel does not take a video of that size, not even in parts.'),
  no_tool: t('ffmpeg is missing. In Terminal: brew install ffmpeg.'),
  disk_full: t('The disk is full.'),
};
/** What the app says in its own words where somebody may meet it. */
const SAID = [
  [/disk is full/, WAYS.disk_full],
  [/no ffmpeg/, WAYS.no_tool],
  [/still being recorded/, t('It is still being recorded.')],
  [/has to end first/, t('Leave the call first, or wait until its recording is saved.')],
  [/is not there/, t('It is not in the app’s folder any more.')],
  [/not permitted|permission denied/i, t('macOS did not allow it. Allow Kikimimi in System Settings, Privacy & Security, Files and Folders.')],
];
/** Why something did not work, whole sentences: of a kind that the app knows, or as somebody else `said` it. */
export function inWords({ kind, said }) {
  const text = String(said ?? kind);
  return WAYS[kind] ?? SAID.find(([known]) => known.test(text))?.[1] ?? cap(text.replace(/\.$/, '')) + '.';
}

/** The user, in every recording, whatever the account's name is. */
export const ME = t('You');
// A colour for each name, the same in every recording.
const HUES = [5, 250, 75, 150, 305, 200, 30, 280, 110, 340], hueOf = new Map();
export const isMe = (n) => n === ME;
export function hue(name) {
  if (!hueOf.has(name)) {
    let x = 7; for (const c of name) x = (x * 31 + c.codePointAt(0)) >>> 0;
    const used = new Set(hueOf.values()); let i = x % HUES.length;
    for (let k = 0; k < HUES.length && used.has(HUES[i]); k++) i = (i + 1) % HUES.length;
    hueOf.set(name, HUES[i]);
  }
  return hueOf.get(name);
}
const initials = (n) => { const w = n.trim().split(/\s+/).filter(Boolean); return ((w[0] || '?').charAt(0) + (w.length > 1 ? w[w.length - 1].charAt(0) : '')).toUpperCase(); };
export function av(name) {
  const e = el('span', 'av' + (isMe(name) ? ' me' : '')); e.title = name;
  if (isMe(name)) e.innerHTML = ICON.user; else { e.style.setProperty('--h', hue(name)); e.textContent = initials(name); }
  return e;
}
export function avs(names, max) {
  const box = el('span', 'avs'), cut = names.length > max;
  for (const n of names.slice(0, cut ? max - 1 : max)) box.appendChild(av(n));
  if (cut) box.appendChild(el('span', 'av more', '+' + (names.length - max + 1)));
  return box;
}
export function segs(box, list, only) {
  box.textContent = '';
  for (const s of list) {
    if (only != null && s.p !== only) continue;
    const i = el('i', isMe(s.p) ? 'me' : '');
    i.style.left = (s.a * 100).toFixed(2) + '%'; i.style.width = Math.max(0.4, (s.b - s.a) * 100).toFixed(2) + '%';
    if (!isMe(s.p)) i.style.setProperty('--h', hue(s.p));
    box.appendChild(i);
  }
}
export const together = (names) => (names.length > 1 ? t('{names} and {last}', { names: names.slice(0, -1).join(', '), last: names.at(-1) }) : names[0] ?? '');
export function listNames(names) {
  const short = names.map((n) => (isMe(n) ? t('you') : n.split(' ')[0]));
  return cap(short.length > 3 ? t('{names} and {n} more', { names: short.slice(0, 3).join(', '), n: short.length - 3 }) : together(short));
}

export function paintText(box, text, q) {
  if (!q) { box.textContent = text; return; }
  const plain = low(text);
  let from = 0;
  for (;;) {
    const at = plain.indexOf(q, from);
    if (at < 0) break;
    box.append(text.slice(from, at));
    box.append(el('mark', '', text.slice(at, at + q.length)));
    from = at + q.length;
  }
  box.append(text.slice(from));
}

