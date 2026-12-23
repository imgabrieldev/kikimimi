// Words, dates, people and icons: what every screen draws with.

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
  chevL: I('<path d="m12 4.5-5.5 5.5 5.5 5.5"/>'),
  vol: I('<path d="M3.5 8v4h2.75L10 15V5L6.25 8z"/><path d="M13 7.5a3.5 3.5 0 0 1 0 5M15.2 5.3a6.6 6.6 0 0 1 0 9.4"/>'),
  mute: I('<path d="M3.5 8v4h2.75L10 15V5L6.25 8z"/><path d="m13.25 7.75 4 4.5M17.25 7.75l-4 4.5"/>'),
  full: I('<path d="M3.5 7.5v-4h4M16.5 7.5v-4h-4M3.5 12.5v4h4M16.5 12.5v4h-4"/>'),
  gear: I('<circle cx="10" cy="10" r="2.6"/><path d="M10 2.75v2M10 15.25v2M2.75 10h2M15.25 10h2M4.9 4.9l1.4 1.4M13.7 13.7l1.4 1.4M15.1 4.9l-1.4 1.4M6.3 13.7l-1.4 1.4"/>'),
  trash: I('<path d="M4 6h12M8 6V4.25h4V6M5.5 6l.75 10.25h7.5L14.5 6M8.5 9v4.5M11.5 9v4.5"/>'),
  screen: I('<rect x="2.75" y="4" width="14.5" height="10" rx="1.8"/><path d="M7 17h6M10 14v3"/>'),
};

export const two = (n) => String(n).padStart(2, '0');
export const cap = (s) => s.charAt(0).toUpperCase() + s.slice(1);
/** Without case or accents, and letter for letter, so a place found in it is the place in the text. */
export const low = (s) => Array.from(s, (c) => { const plain = c.normalize('NFD').charAt(0).toLocaleLowerCase('pt-BR'); return plain.length === c.length ? plain : c; }).join('');
export const clock = (s) => { s = Math.max(0, Math.floor(s + 0.001)); const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60); return (h ? h + ':' + two(m) : String(m)) + ':' + two(s % 60); };
export const span = (s) => { s = Math.round(s); if (s < 60) return s + ' s'; const m = Math.round(s / 60); return m < 60 ? m + ' min' : Math.floor(m / 60) + ' h' + (m % 60 ? ' ' + two(m % 60) + ' min' : ''); };
export const weight = (b) => (b >= 1e9 ? (b / 1e9).toLocaleString('pt-BR', { maximumFractionDigits: 1 }) + ' GB' : (b / 1e6).toLocaleString('pt-BR', { maximumFractionDigits: 1 }) + ' MB');
export const many = (n, one, more) => n + ' ' + (n === 1 ? one : more);
export const dayOf = (d) => d.getFullYear() + '-' + d.getMonth() + '-' + d.getDate();
export const dayName = (d) => {
  const today = new Date();
  if (dayOf(d) === dayOf(today)) return 'Hoje';
  if (dayOf(d) === dayOf(new Date(today.getTime() - 864e5))) return 'Ontem';
  return d.toLocaleDateString('pt-BR', Object.assign({ day: 'numeric', month: 'long' }, d.getFullYear() === today.getFullYear() ? {} : { year: 'numeric' }));
};
export const hour = (d) => d.toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
export const longDay = (d) => cap(d.toLocaleDateString('pt-BR', { weekday: 'long', day: 'numeric', month: 'long' }).replace('-feira', ''));


/** The user, in every recording, whatever the account's name is. */
export const ME = 'Você';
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
export const listNames = (ns) => { const a = ns.map((n) => (isMe(n) ? 'você' : n.split(' ')[0])); return cap(a.length > 3 ? a.slice(0, 3).join(', ') + ' e mais ' + (a.length - 3) : a.length > 1 ? a.slice(0, -1).join(', ') + ' e ' + a[a.length - 1] : a[0] || ''); };

export function paintText(box, text, q) {
  if (!q) { box.textContent = text; return; }
  const t = low(text);
  let from = 0;
  for (;;) {
    const at = t.indexOf(q, from);
    if (at < 0) break;
    box.append(text.slice(from, at));
    box.append(el('mark', '', text.slice(at, at + q.length)));
    from = at + q.length;
  }
  box.append(text.slice(from));
}

