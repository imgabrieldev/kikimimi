// The app's own page. The call's page is another web view: beside the sidebar in a wide window, under the bar of
// tabs in a narrow one. The app places both and says which of the two shapes the window has, since on the call's tab
// this page is only as wide as the sidebar.
import { ask, srcOf } from './bridge.js';
import { many, speak, t } from './language.js';
import { Mosaic } from './mosaic.js';
import { write } from './parts.js';
import { closePost, doingNow, goesTo, hearPost, openPost, readSending } from './sending.js';
import { drawFilm, fill, filming, hearVideo, paintTake, remember, take, tryAgain } from './video.js';
import { $, av, avs, cap, clock, dayName, dayOf, el, hour, hue, ICON, inWords, isMe, listNames, longDay, low, ME, number, paintText, segs, span, weight } from './words.js';

const state = {
  tab: 'home', view: 'list', wide: true, seq: 0,
  items: [], current: null, opened: null, lines: [], D: 1, now: -1,
  hits: null, fresh: '', rec: 'idle', since: 0, settings: null, agenda: null,
  /** The channel the call being recorded goes to, what is said of a recording on its way, and of one that stopped by itself. */
  goes: null, going: null, broke: null,
};
/** What was said in each recording, by its id. */
const said = new Map(), thumbs = new Map(), rows = new Map();
const itemOf = (id) => state.items.find((item) => item.id === id);
export const player = new Mosaic($('mosaic'), ME);

for (const e of document.querySelectorAll('[data-ic]')) e.insertAdjacentHTML('afterbegin', ICON[e.dataset.ic]);

const began = (item) => new Date(item.started_at);
const seconds = (item) => item.duration / 1000;
/** Lines as the screens use them: the user is one person, whatever name the transcript has. */
const linesOf = (transcript) => transcript.lines.map((l) => ({ t: l.start / 1000, e: l.end / 1000, who: l.is_self ? ME : l.speaker, text: l.text }));

/** Who spoke when, as fractions of the recording, and each person's share of the speech. */
function talk(item) {
  const lines = said.get(item.id) || [];
  const D = Math.max(seconds(item), lines.length ? lines[lines.length - 1].e : 0, 1);
  const seg = lines.map((l) => ({ p: l.who, a: Math.min(1, l.t / D), b: Math.min(1, Math.max(l.e, l.t + 1.2) / D) }));
  const sum = new Map();
  let total = 0;
  for (const s of seg) { const x = Math.max(0, s.b - s.a); sum.set(s.p, (sum.get(s.p) || 0) + x); total += x; }
  const people = [...sum].sort((x, y) => y[1] - x[1]).map(([name, x]) => ({ name, pct: total ? Math.round(x / total * 100) : 0 }));
  return { lines, seg, people, D };
}

// ---- tabs, and the window's shape as the app tells it
const SCREENS = ['home', 'library', 'agenda', 'settings'], TABS = ['home', 'call', 'library', 'agenda', 'settings'];
const tabs = Array.from(document.querySelectorAll('[role=tab]'));
function show(tab, fromApp) {
  if (!TABS.includes(tab)) return;
  state.tab = tab;
  document.body.dataset.tab = tab;
  for (const b of tabs) { const on = b.dataset.tab === tab; b.setAttribute('aria-selected', String(on)); b.tabIndex = on ? 0 : -1; }
  for (const t of SCREENS) $(t).hidden = t !== tab;
  if (tab !== 'library') player.pause();
  if (!fromApp) ask('tab', { tab }).catch(() => {});
  if (tab === 'home' || tab === 'library') refresh();
  if (tab === 'home' || tab === 'agenda' || tab === 'settings') readAgenda();
  if (tab === 'agenda' || tab === 'settings') readSending();
  if (tab === 'agenda') $('today-2').textContent = longDay(new Date());
  if (tab === 'settings') drawSettings();
}
for (const b of tabs) b.addEventListener('click', () => { if (b.dataset.tab === 'library' && state.tab === 'library') closeRec(); show(b.dataset.tab); });
document.querySelector('.shell nav').addEventListener('keydown', (e) => {
  const step = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
  if (!step) return;
  e.preventDefault();
  const next = tabs[(tabs.findIndex((b) => b.dataset.tab === state.tab) + step + tabs.length) % tabs.length];
  show(next.dataset.tab); next.focus();
});
for (const b of document.querySelectorAll('[data-go]')) b.addEventListener('click', () => { if (b.dataset.go === 'library') closeRec(); show(b.dataset.go); });
// The title bar lies over the top of the web view, and the engine takes that off the page's height. So the page
// says how tall it finds itself, once the size has settled, and the app works out how much is covered.
let settle = 0;
const report = () => { ask('viewport', { seq: state.seq, h: innerHeight }).catch(() => {}); };
function shape(wide, pad, seq) {
  const r = document.documentElement;
  r.classList.toggle('nw', !wide); r.style.setProperty('--tb', (pad || 0) + 'px');
  state.wide = wide; state.seq = seq;
  clearTimeout(settle); settle = setTimeout(report, 250);
}
window.addEventListener('resize', () => { clearTimeout(settle); settle = setTimeout(report, 250); });

// ---- the recording control, in sight on every tab
let ticker = 0, asker = 0, sayTimer = 0;
/** What the app does by itself between calls: a recording on its way to a channel, or a video being made. */
function underWay() {
  const film = state.items.find((item) => item.video.is === 'making');
  return state.going ?? (film && filming(film.video));
}
const REST = {
  idle: () => state.broke ?? [t('Not recording'), underWay()?.says ?? (state.settings?.record_automatically === false ? t('Join a call and click Record.') : t('Join a call: it is recorded automatically.'))],
  recording: () => (state.goes ? [t('Recording'), t('Goes to {name} when it ends.', state.goes), state.wide ? t('Do not send this time') : t('Do not send'), keep] : [t('Recording'), t('It goes on recording in the other tabs.')]),
  saving: () => [t('Saving'), ''],
};
function lamp(b, s, link, act) {
  write($('lamp-b'), b); write($('lamp-s'), s || ''); fill($('lamp-bar'), null);
  const k = $('lamp-k'); k.hidden = !link; write(k, link || ''); k.onclick = act ?? null;
  // In a narrow window this is the only link that stays, and what it is about is said when the pointer rests on it.
  k.classList.toggle('keep', act === keep); k.title = act === keep ? s : '';
}
function rest() {
  clearTimeout(sayTimer); sayTimer = 0;
  const [b, ...more] = REST[state.rec]();
  lamp(state.rec === 'recording' ? b + ' ' + clock((Date.now() - state.since) / 1000).padStart(5, '0') : b, ...more);
  if (state.rec === 'idle' && !state.broke) fill($('lamp-bar'), underWay()?.share);
}
/** Says something for a while, with something to click. */
function say(b, s, link, act) {
  clearTimeout(sayTimer); sayTimer = setTimeout(rest, 12000);
  lamp(b, s, link, () => { rest(); act(); });
}
const seeing = (id) => [t('See in Recordings'), () => see(id)];
async function see(id) { state.broke = null; show('library'); await refresh(); const item = itemOf(id); if (item) openRec(item); }
$('series').addEventListener('click', (e) => { const link = e.target.closest('[data-rec]'); if (link) see(link.dataset.rec); });
/** Asked again and again while it records: the user may leave the call, and come back to it. */
const GOES_EVERY = 5000;
async function readGoes() {
  const { now, goes_to } = await ask('state');
  state.goes = now?.kind === 'recording' && goes_to ? { id: now.id, channel: goes_to.channel.id, name: goes_to.channel.name } : null;
  if (!sayTimer) rest();
}
async function keep() {
  const { id, channel, name } = state.goes;
  try { await ask('hold', { id, channel }); state.goes = null; say(t('Recording'), t('This one does not go to {name}. If you change your mind, send it later from its page.', { name })); } catch { readGoes(); }
}
function setRec(next, since) {
  state.rec = next;
  clearInterval(ticker); clearInterval(asker);
  $('lamp').classList.toggle('on', next === 'recording');
  const g = $('go'); g.disabled = next === 'saving'; g.textContent = next === 'recording' ? t('Stop') : t('Record');
  if (next === 'recording') { state.since = since; ticker = setInterval(() => { if (!sayTimer) rest(); }, 500); asker = setInterval(readGoes, GOES_EVERY); }
  rest();
}
$('go').addEventListener('click', () => { ask('record', { on: state.rec !== 'recording' }).catch(() => say(t('It could not record'), t('Try again inside the call.'))); });

// ---- what the app tells without being asked
const HEARD = {
  shape: (e) => shape(e.wide, e.pad, e.seq),
  tab: (e) => show(e.tab, true),
  recording: (e) => { state.goes = state.broke = null; setRec('recording', e.since); readGoes(); },
  saving: () => setRec('saving'),
  saved: (e) => {
    setRec('idle');
    state.fresh = e.id;
    // What there is of one that stopped by itself is saved a moment later. That it stopped is the news.
    say(...(state.broke ?? [t('Recording saved'), '']), ...seeing(e.id));
    refresh();
    readSending();
  },
  // It stays said until there is another recording: whoever is in a call has other things to look at.
  failed: (e) => { state.broke = [t('The recording stopped'), /disk is full/.test(e.what) ? t('The disk is full. What was recorded so far is saved.') : inWords({ said: e.what })]; setRec('idle'); say(...state.broke); },
  no_captions: () => say(t('Recording without a transcript'), t('Meet’s captions could not be turned on. Turn them on in the call.')),
  agenda: () => readAgenda(),
  other_language: () => say(t('Captions in another language'), t('It could not be changed. In Meet: Settings, Captions, Language of the meeting.')),
  no_call: () => say(t('No call is open'), t('Join a call to record it.')),
  account_name: (e) => { if (state.settings) state.settings.own_name = e.name; if (state.tab === 'settings') drawSettings(); },
  completed: (e) => {
    if (e.backup === 'failed') say(t('The copy to Drive failed'), inWords({ said: e.why }));
    if (state.current?.id === e.id && state.view === 'rec') drawBackup(e.backup);
  },
  deliveries: (e) => { hearPost(e); followSending(e); },
  video: ({ id, video }) => { heard.set(id, { video }); const item = itemOf(id); if (item) hearVideo(item, video); },
};
/** Every sending that was seen waiting. What becomes of one is said once, whatever screen is in sight. */
const waited = new Set();
function followSending({ id, deliveries }) {
  const doing = deliveries.find((d) => doingNow(d)), now = doing && doingNow(doing);
  state.going = doing ? { ...now, says: t('To {name}: {doing}.', { name: doing.name, doing: now.says.toLowerCase() }) } : null;
  if (!sayTimer) rest();
  for (const d of deliveries) {
    const key = id + ' ' + d.channel;
    if (d.state.is === 'waiting') waited.add(key);
    else if (waited.delete(key)) {
      readSending();
      if (d.state.is === 'sent') say(t('Sent to {name}', d), '', ...seeing(id));
      if (d.state.is === 'failed') say(t('Not sent to {name}', d), inWords(d.state.why), ...seeing(id));
    }
  }
}
document.addEventListener('video', ({ item, said: [b, s] }) => {
  repaint(item);
  if (state.current === item) drawFilm(item);
  if (b) say(b, s, ...(item.copy?.is === 'there' ? [t('Show in Finder'), () => take(item)] : seeing(item.id))); else if (!sayTimer) rest();
});
window.__shell = { on: (e) => HEARD[e.kind]?.(e) };

// ---- recordings: the list from the app, then what each one holds, one at a time
/** What was told of a recording since the list was asked for, which may not know it yet. */
const heard = new Map();
let reading = null, stale = false;
/** Whoever asks for the list while it is being read gets one that was read after that. */
function refresh() { stale = true; return (reading ??= read().finally(() => { reading = null; })); }
async function read() {
  while (stale) {
    stale = false; heard.clear();
    const items = await ask('recordings').catch((e) => { console.error('recordings', e); return null; });
    if (stale || !items) continue;
    // A recording stays one and the same thing, whoever holds it.
    state.items = items.map((item) => Object.assign(itemOf(item.id) ?? {}, item, heard.get(item.id)));
    state.items.forEach(remember);
    drawHome(); drawList();
    if (state.view === 'rec' && !state.items.includes(state.current)) closeRec();
    if (!sayTimer) rest();
    enrich();
  }
}
const prune = () => { for (const [k, a] of rows) rows.set(k, a.filter((b) => b.isConnected)); };
function row(item, short) {
  const d = began(item), r = el('div', 'ri'), b = el('button', 'rc'), get = el('button', 'get'), th = el('canvas', 'th'), mid = el('div'), l1 = el('div', 'l1'), bar = el('span', 'load');
  th.width = 224; th.height = 126;
  const when = short ? hour(d) : dayName(d) + ', ' + hour(d);
  l1.append(el('b', '', item.title ? item.title : when), el('em', 'tag', t('New')), el('span'));
  bar.append(el('i'));
  mid.append(l1, el('p'), el('span', 'strip'), bar);
  b.append(th, mid, el('span', 'dur'));
  r.append(b, get);
  r.dataset.when = item.title ? when : '';
  b.addEventListener('click', () => { if (state.tab !== 'library') show('library'); openRec(item, state.hits?.get(item.id)); });
  get.addEventListener('click', () => take(item));
  if (!rows.has(item.id)) rows.set(item.id, []);
  rows.get(item.id).push(r);
  paintRow(item, r);
  return r;
}
function paintRow(item, r) {
  const { people, seg } = talk(item), p = r.querySelector('p'), strip = r.querySelector('.strip'), hit = state.hits?.get(item.id), film = filming(item.video);
  const names = people.length ? people.map((x) => x.name) : item.people;
  r.querySelector('.tag').hidden = item.id !== state.fresh;
  write(r.querySelector('.l1 span'), [r.dataset.when, names.length ? listNames(names) : ''].filter(Boolean).join(' · '));
  if (!hit) write(p, film?.says ?? (item.first_words || t('No transcript')));
  else if (p.textContent !== hit.text) { p.textContent = ''; paintText(p, hit.text, low($('q-list').value.trim())); }
  p.classList.toggle('none', !item.first_words && !film);
  segs(strip, seg); strip.hidden = film !== null;
  fill(r.querySelector('.load'), film?.share);
  paintTake(r.querySelector('.get'), item);
  write(r.querySelector('.dur'), span(seconds(item)));
  const c = thumbs.get(item.id), th = r.querySelector('.th');
  if (c) th.getContext('2d').drawImage(c, 0, 0, th.width, th.height);
}
const repaint = (item) => { for (const r of rows.get(item.id) || []) paintRow(item, r); };

/** A picture from a little into the call, drawn once. */
function look(item) {
  return new Promise((done) => {
    const probe = el('video');
    probe.preload = 'auto'; probe.muted = true; probe.playsInline = true;
    const fin = (canvas) => { clearTimeout(timer); probe.removeAttribute('src'); probe.load(); thumbs.set(item.id, canvas); done(); };
    const timer = setTimeout(() => fin(null), 15000);
    probe.onerror = () => fin(null);
    probe.onloadedmetadata = () => { probe.currentTime = Math.min(isFinite(probe.duration) ? probe.duration / 2 : 1, 8); };
    probe.onseeked = () => setTimeout(() => {
      const c = el('canvas'), g = c.getContext('2d'), vw = probe.videoWidth, vh = probe.videoHeight;
      c.width = 224; c.height = 126;
      if (!vw) return fin(null);
      const k = Math.max(c.width / vw, c.height / vh);
      g.drawImage(probe, (c.width - vw * k) / 2, (c.height - vh * k) / 2, vw * k, vh * k);
      fin(c);
    }, 120);
    probe.src = srcOf(item.cover);
  });
}
let busy = false, again = false;
async function enrich() {
  if (busy) { again = true; return; }
  busy = true;
  do {
    again = false;
    for (const item of state.items.slice(0, 40)) {
      if (!said.has(item.id)) {
        try { said.set(item.id, linesOf((await ask('recording', { id: item.id })).transcript)); } catch { continue; }
        repaint(item);
      }
      if (item.cover && !thumbs.has(item.id)) { await look(item); repaint(item); }
    }
  } while (again);
  busy = false;
}

// ---- the home screen
function drawWeek() {
  const now = new Date(), mon = new Date(now.getFullYear(), now.getMonth(), now.getDate() - (now.getDay() + 6) % 7);
  const days = [t('Mon'), t('Tue'), t('Wed'), t('Thu'), t('Fri'), t('Sat'), t('Sun')].map((n) => ({ n, s: 0, c: 0 }));
  let count = 0, total = 0;
  for (const item of state.items) {
    const b = began(item), k = Math.round((new Date(b.getFullYear(), b.getMonth(), b.getDate()) - mon) / 864e5);
    if (k < 0 || k > 6) continue;
    days[k].s += seconds(item); days[k].c++; count++; total += seconds(item);
  }
  const max = Math.max(1, ...days.map((x) => x.s)), today = (now.getDay() + 6) % 7, box = $('week');
  box.textContent = '';
  days.forEach((x, i) => {
    if (i > 4 && !x.c && i !== today) return;
    const r = el('div', i === today ? 'now' : ''), bar = el('span', 'bar'), fill = el('i');
    fill.style.width = (x.s / max * 100).toFixed(1) + '%'; bar.appendChild(fill);
    r.append(el('em', '', x.n), bar, el('span', '', x.s ? span(x.s) : ''));
    box.appendChild(r);
  });
  $('week-sum').textContent = count ? howMany(count) + ', ' + span(total) : t('no recordings yet');
}
const howMany = (n) => many(n, '{n} recording', '{n} recordings');
function drawHome() {
  const now = new Date(), h = now.getHours(), box = $('recent');
  $('hello').textContent = h < 5 || h >= 18 ? t('Good evening') : h < 12 ? t('Good morning') : t('Good afternoon');
  $('today').textContent = longDay(now);
  box.textContent = ''; prune();
  for (const item of state.items.slice(0, 6)) box.appendChild(row(item));
  $('no-recent').hidden = state.items.length > 0;
  drawWeek();
}

// ---- the agenda, on the home screen and on its own
async function readAgenda() {
  try { state.agenda = await ask('agenda'); } catch (e) { state.agenda = { state: 'unreachable', why: String(e) }; }
  for (const box of document.querySelectorAll('.day')) drawDay(box);
  if (state.tab === 'settings') drawAgendaSettings();
}
const AGENDA_SAYS = {
  not_connected: [t('Today’s meetings come from Meet’s first page. If you have not signed in to your Google account yet, do it in the Call tab.'), t('Open Meet')],
  none: [t('No meetings for today were found on Meet’s page.'), t('Check in Meet')],
  refused: [t('Google asks you to connect the calendar again.'), t('Open Settings')],
  unreachable: [t('The calendar did not answer. That does not mean that the day is free.'), t('Try again')],
};
function drawDay(box) {
  const { agenda } = state, now = Date.now(), today = dayOf(new Date());
  box.textContent = '';
  // What Meet showed on another day says nothing of this one.
  const ofMeet = agenda.from === 'meet', old = ofMeet && dayOf(new Date(agenda.at)) !== today;
  const says = old ? 'not_connected' : ofMeet && !agenda.meetings.length ? 'none' : agenda.state;
  if (says !== 'read') {
    const [text, act] = AGENDA_SAYS[says], line = el('div', 'line'), go = el('button', 'gbtn', act);
    go.addEventListener('click', () => (says === 'unreachable' ? readAgenda() : says === 'refused' ? show('settings') : ask('home').catch(() => {})));
    line.style.padding = '0 0 16px'; line.appendChild(go);
    box.append(el('p', 'quiet', text), line);
    return;
  }
  const day = agenda.meetings.filter((m) => dayOf(new Date(m.start)) === today);
  const next = day.find((m) => m.end > now);
  if (!day.length) box.append(el('p', 'quiet', t('No meetings today.')));
  for (const meeting of day) {
    const m = el('div', 'm' + (meeting === next ? ' nx' : meeting.end <= now ? ' past' : '')), mid = el('div');
    m.appendChild(el('time', '', hour(new Date(meeting.start))));
    mid.appendChild(el('b', '', meeting.title || t('Untitled')));
    const joins = meeting.code || meeting.card;
    const open = () => { (meeting.code ? ask('open', { link: meeting.code }) : ask('join', { card: meeting.card })).then(() => show('call', true)).catch(() => {}); };
    if (meeting === next) {
      const minutes = Math.ceil((meeting.start - now) / 60000), wait = span(minutes * 60), end = hour(new Date(meeting.end));
      mid.appendChild(el('small', '', minutes > 0 ? t('In {wait}, until {end}', { wait, end }) : t('Now, until {end}', { end })));
      const to = meeting.code && goesTo(meeting.code);
      if (joins && state.settings?.record_automatically !== false) { const rec = el('small'); rec.append(el('i', 'ring'), to ? t('Goes to {name}', to) : t('Will be recorded')); mid.appendChild(rec); }
      m.append(mid, avs(meeting.people, 4));
      if (joins) { const go = el('button', 'btn'); go.innerHTML = ICON.call; go.append(t('Join')); go.addEventListener('click', open); m.append(go); }
    } else {
      mid.appendChild(el('small', '', meeting.people.length ? listNames(meeting.people) : t('Until {end}', { end: hour(new Date(meeting.end)) })));
      const done = state.items.find((i) => (meeting.code ? i.code === meeting.code : i.title === meeting.title) && i.started_at > meeting.start - 18e5 && i.started_at < meeting.end);
      if (done) {
        const p = el('button', 'pill'); p.innerHTML = ICON.play; p.append(t('Recorded, {length}', { length: span(seconds(done)) }));
        p.addEventListener('click', () => { show('library'); openRec(done); });
        m.append(mid, p);
      } else m.append(mid, avs(meeting.people, 3));
    }
    box.appendChild(m);
  }
}

// ---- search across everything that was said
let searching = 0;
async function search(text) {
  const mine = ++searching;
  const hits = text ? await ask('search', { text }).catch(() => []) : null;
  if (mine !== searching) return;
  state.hits = hits && new Map();
  for (const { id, line } of hits ?? []) if (!state.hits.has(id)) state.hits.set(id, { text: line.text, at: line.start / 1000 });
  drawList();
}
$('seek').addEventListener('submit', (e) => { e.preventDefault(); $('q-list').value = $('q-home').value.trim(); $('q-home').value = ''; closeRec(); show('library'); search($('q-list').value); $('q-list').focus(); });
$('q-list').addEventListener('input', () => search($('q-list').value.trim()));
$('seek-list').addEventListener('submit', (e) => e.preventDefault());

// ---- the recordings screen: every recording by day, or one of them
function drawList() {
  const box = $('days');
  box.textContent = ''; prune();
  let day = '', card = null, drawn = 0, total = 0;
  for (const item of state.items) {
    total += seconds(item);
    if (state.hits && !state.hits.has(item.id)) continue;
    const d = began(item);
    if (dayOf(d) !== day) { day = dayOf(d); card = el('section', 'card'); const h = el('h2', '', cap(dayName(d))); h.appendChild(el('span')); card.appendChild(h); box.appendChild(card); }
    card.appendChild(row(item, true)); drawn++;
    card.querySelector('h2 span').textContent = howMany(card.querySelectorAll('.rc').length);
  }
  $('no-list').hidden = state.items.length > 0;
  $('no-hit').hidden = !(state.items.length > 0 && drawn === 0);
  $('lib-sum').textContent = state.items.length ? t('{recordings}, {length} in all', { recordings: howMany(state.items.length), length: span(total) }) : t('Nothing recorded yet');
}
async function openRec(item, hit) {
  state.current = item; state.view = 'rec'; state.opened = null;
  $('lib-list').hidden = true; $('lib-rec').hidden = false; $('main').scrollTop = 0;
  $('find').value = ''; calm();
  drawFilm(item);
  player.close();
  const opened = await ask('recording', { id: item.id });
  if (state.current !== item) return;
  state.opened = opened;
  readText(item.id);
  said.set(item.id, linesOf(opened.transcript));
  drawRec();
  openPost(item, opened.deliveries, opened.transcript.lines.length > 0);
  player.open(opened.recording, opened.files.map(srcOf));
  if (hit) player.currentTime = hit.at;
}
function closeRec() { player.close(); closePost(); state.view = 'list'; state.current = null; $('lib-rec').hidden = true; $('lib-list').hidden = false; }
$('back').addEventListener('click', closeRec);
function drawBackup(backup) {
  const size = { size: weight(state.current.bytes) };
  $('rec-size').textContent = backup === 'done' ? t('On this computer and in Drive, {size}', size) : backup === 'waiting' ? t('On this computer, the Drive folder is not here now, {size}', size) : t('On this computer, {size}', size);
}
function drawRec() {
  const item = state.current, d = began(item), { lines, seg, people, D } = talk(item), names = people.map((p) => p.name), any = lines.length > 0;
  state.lines = lines; state.D = Math.max(1, seconds(item));
  $('rec-title').textContent = item.title || longDay(d) + ', ' + hour(d);
  $('rec-when').textContent = item.title ? dayName(d) + ', ' + hour(d) : '';
  $('rec-len').textContent = span(seconds(item));
  const who = $('rec-who'); who.textContent = '';
  if (names.length) who.append(avs(names, 6), el('span', 'cnt', many(names.length, '{n} person spoke', '{n} people spoke')));
  drawBackup('');
  $('who').hidden = $('whoc').hidden = !any;
  segs($('whoc-trk'), seg);
  const lg = $('legend'), box = $('who-rows'), rl = $('ruler');
  lg.textContent = ''; box.textContent = ''; rl.textContent = '';
  for (const p of people) {
    const me = isMe(p.name), sp = el('span'), dot = el('i', me ? 'me' : ''), r = el('div', 'wr'), n = el('span', 'n'), trk = el('span', 'trk');
    if (!me) dot.style.setProperty('--h', hue(p.name));
    sp.append(dot, p.name.split(' ')[0] + ' ' + p.pct + '%'); lg.appendChild(sp);
    n.append(av(p.name), p.name); segs(trk, seg, p.name);
    r.append(n, el('span', 'p', p.pct + '%'), trk); box.appendChild(r);
  }
  const step = [5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600].find((x) => D / x <= 5) || 7200;
  for (let x = 0; x < D; x += step) { const sp = el('span', '', clock(x)); sp.style.left = (x / D * 100).toFixed(2) + '%'; rl.appendChild(sp); }
  const { problems } = state.opened.recording;
  $('notes').hidden = problems.length === 0;
  $('notes-list').replaceChildren(...problems.map((what) => el('div', '', note(what))));
  drawLines(); setAt();
}
/** What the recorder notes in a recording, in the words of whoever wrote it, and what that is to a user. */
const NOTES = [
  [/^sound.* stopped giving pieces/, t('The sound stopped coming for a few seconds, and went on being recorded after that.')],
  [/stopped giving pieces/, t('A camera stopped coming for a few seconds, and went on being recorded after that.')],
  [/^sound.* lost pieces/, t('A short stretch of the sound was lost.')],
  [/lost pieces/, t('A short stretch of a camera was lost.')],
  [/app closed/, t('The app was closed during the recording. It is saved up to that moment.')],
  [/disk is full/, t('The disk was full, and the recording stopped there.')],
  [/left as recorded/, t('One file stayed as it was recorded: it plays the same, but takes longer to open.')],
  [/could not be recorded/, t('A camera could not be recorded.')],
  [/recorder did not start/, t('The call’s page did not let the recording start.')],
  [/^Recording stopped/, t('The recording stopped, because the app could not write in its folder any more.')],
];
const note = (what) => NOTES.find(([known]) => known.test(what))?.[1] ?? what;
function drawLines() {
  const box = $('lines'), q = low($('find').value.trim());
  box.textContent = '';
  let drawn = 0;
  state.lines.forEach((line, i) => {
    if (q && !low(line.text).includes(q) && !low(line.who).includes(q)) return;
    const b = el('button', 'ln'), d = el('div'), n = el('b', isMe(line.who) ? 'me' : '', line.who), p = el('p');
    b.dataset.i = String(i);
    if (!isMe(line.who)) n.style.setProperty('--h', hue(line.who));
    paintText(p, line.text, q);
    d.append(n, p); b.append(el('time', '', clock(line.t)), av(line.who), d); box.appendChild(b);
    drawn++;
  });
  const any = state.lines.length > 0;
  $('no-lines').hidden = any;
  $('no-match').hidden = !(any && drawn === 0);
  $('find').disabled = !any; $('copy').disabled = !any;
  state.now = -1;
  follow();
}
$('find').addEventListener('input', drawLines);
$('lines').addEventListener('click', (e) => {
  const b = e.target.closest('.ln');
  if (!b) return;
  player.currentTime = state.lines[+b.dataset.i].t;
  player.play();
});
/** The end of the transcript, where its lines fade away. */
const FADED = 44;
/** Moves the transcript to one of its lines when that is out of sight, and never the screen, which has the pictures. */
function bring(box, line) {
  const { top, bottom } = line.getBoundingClientRect(), sight = box.getBoundingClientRect();
  if (top < sight.top || bottom > sight.bottom - FADED) box.scrollTop += top - sight.top - sight.height / 3;
}
/** The line being said is marked and in sight, while the recording plays and when the user goes to another moment. */
function follow() {
  const at = player.currentTime + 0.2;
  let i = -1;
  for (let k = 0; k < state.lines.length && state.lines[k].t <= at; k++) i = k;
  if (i === state.now) return;
  const box = $('lines'), old = box.querySelector('.ln.cur');
  if (old) old.classList.remove('cur');
  state.now = i;
  const b = i >= 0 ? box.querySelector('.ln[data-i="' + i + '"]') : null;
  if (!b) return;
  b.classList.add('cur');
  if (!$('find').value) bring(box, b);
}

// ---- what can be done with a recording
const title = $('rec-title');
title.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); title.blur(); } if (e.key === 'Escape') { title.textContent = title.dataset.was; title.blur(); } e.stopPropagation(); });
title.addEventListener('focus', () => { title.dataset.was = title.textContent; });
title.addEventListener('blur', async () => {
  const text = title.textContent.trim(), item = state.current;
  if (!item || !text || text === title.dataset.was) { title.textContent = title.dataset.was; return; }
  try { await ask('rename', { id: item.id, title: text }); item.title = text; drawRec(); readText(item.id); } catch { title.textContent = title.dataset.was; }
});
$('reveal').addEventListener('click', () => { ask('reveal', { id: state.current.id }).catch(() => {}); });
// Read before the click: WebKit lets a page write the clipboard only in the click itself.
let copied = '';
function readText(id) { copied = ''; ask('text', { id }).then((text) => { if (state.current?.id === id) copied = text; }).catch(() => {}); }
$('copy').addEventListener('click', async () => {
  let done = false;
  try { if (copied) { await navigator.clipboard.writeText(copied); done = true; } } catch { /* said below */ }
  $('copy-t').textContent = done ? t('Copied') : t('It could not be copied');
  // Where the button is only its icon, the words come out for as long as they say something.
  $('copy').classList.add('says');
  setTimeout(() => { $('copy-t').textContent = t('Copy the transcript'); $('copy').classList.remove('says'); }, 2200);
});
$('download').addEventListener('click', () => take(state.current));
$('film-again').addEventListener('click', () => tryAgain(state.current));
let sure = 0;
function calm() { clearTimeout(sure); sure = 0; $('erase').classList.remove('danger'); $('erase-t').textContent = t('Delete'); }
$('erase').addEventListener('click', async () => {
  if (!sure) { $('erase').classList.add('danger'); $('erase-t').textContent = t('Delete for good?'); sure = setTimeout(calm, 4000); return; }
  calm();
  const { id } = state.current;
  try { player.close(); await ask('delete', { id }); closeRec(); } catch (e) { say(t('It could not be deleted'), inWords({ said: e })); }
  refresh();
});

// ---- the player's own controls
function setAt() {
  const d = player.duration || 0, now = player.currentTime, box = $('lib-rec'), at = (d ? Math.min(100, now / d * 100) : 0).toFixed(2) + '%';
  box.style.setProperty('--at', at); box.style.setProperty('--atw', at);
  $('t-now').textContent = clock(now); $('t-all').textContent = clock(d);
  $('scrub').setAttribute('aria-valuenow', String(Math.round(now))); $('scrub').setAttribute('aria-valuemax', String(Math.round(d)));
}
const setPlay = () => { $('pp').innerHTML = player.paused ? ICON.play : ICON.pause; $('pp').title = player.paused ? t('Play') : t('Pause'); };
const setMute = () => { $('mute').innerHTML = player.muted ? ICON.mute : ICON.vol; $('mute').title = player.muted ? t('Turn the sound on') : t('Turn the sound off'); };
const toggle = () => { if (player.paused) player.play(); else player.pause(); };
const jump = (by) => { player.currentTime += by; };
function seekIn(box, e) { const r = box.getBoundingClientRect(); if (r.width) player.currentTime = (e.clientX - r.left) / r.width * player.duration; }
$('pp').addEventListener('click', toggle);
$('rw').addEventListener('click', () => jump(-15)); $('ff').addEventListener('click', () => jump(15));
const SPEEDS = [1, 1.25, 1.5, 2];
$('speed').addEventListener('click', () => { player.playbackRate = SPEEDS[(SPEEDS.indexOf(player.playbackRate) + 1) % SPEEDS.length]; $('speed').textContent = number(player.playbackRate) + '×'; });
$('mute').addEventListener('click', () => { player.muted = !player.muted; setMute(); });
const box = $('mosaic'), goFull = box.requestFullscreen || box.webkitRequestFullscreen;
if (!goFull) $('full').hidden = true; else $('full').addEventListener('click', () => { goFull.call(box)?.catch?.(() => {}); });
const scrub = $('scrub');
scrub.addEventListener('pointerdown', (e) => {
  scrub.setPointerCapture(e.pointerId); seekIn(scrub, e);
  const move = (x) => seekIn(scrub, x);
  scrub.addEventListener('pointermove', move);
  scrub.addEventListener('pointerup', () => scrub.removeEventListener('pointermove', move), { once: true });
});
scrub.addEventListener('keydown', (e) => { if (e.key === 'ArrowRight') jump(5); if (e.key === 'ArrowLeft') jump(-5); });
$('whoc-trk').addEventListener('click', (e) => seekIn($('whoc-trk'), e));
$('who-rows').addEventListener('click', (e) => { const trk = e.target.closest('.trk'); if (trk) seekIn(trk, e); });
player.addEventListener('time', () => { setAt(); follow(); });
player.addEventListener('change', () => { setPlay(); setAt(); follow(); });
setPlay(); setMute();
document.addEventListener('keydown', (e) => {
  if (e.metaKey || e.ctrlKey || e.altKey || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName)) return;
  if (state.tab === 'library' && state.view === 'rec') {
    if (e.key === ' ' && e.target.tagName !== 'BUTTON') { e.preventDefault(); toggle(); }
    if (e.key === 'Escape' && !document.fullscreenElement) closeRec();
    if (e.key === '/') { e.preventDefault(); $('find').focus(); }
  } else if (e.key === '/' && (state.tab === 'home' || state.tab === 'library')) { e.preventDefault(); $(state.tab === 'home' ? 'q-home' : 'q-list').focus(); }
});

// ---- a meeting opened by its link, in the call's tab
$('join').addEventListener('submit', async (e) => {
  e.preventDefault();
  try { await ask('open', { link: $('link').value }); $('link-error').hidden = true; $('link').value = ''; show('call', true); } catch { $('link-error').hidden = false; }
});
$('link').addEventListener('input', () => { $('link-error').hidden = true; });

// ---- settings
async function save(change) { state.settings = { ...state.settings, ...change }; await ask('save-settings', state.settings); drawSettings(); if (!sayTimer) rest(); }
async function drawSettings() {
  state.settings = await ask('settings');
  $('auto').setAttribute('aria-checked', String(state.settings.record_automatically));
  $('language').value = state.settings.caption_language;
  $('look').value = state.settings.look;
  $('tongue').value = state.settings.language ?? '';
  $('own-name').value = state.settings.own_name;
  $('backup').value = state.settings.backup_folder;
  const drives = await ask('drives').catch(() => []);
  $('drives').replaceChildren(...drives.filter((d) => d !== state.settings.backup_folder).map((folder) => {
    const b = el('button', 'gbtn', t('Use {folder}', { folder: folder.split('/').slice(-2).join(' › ') }));
    b.addEventListener('click', () => save({ backup_folder: folder }));
    return b;
  }));
}
const connected = () => state.agenda.from === 'calendar' || state.agenda.state === 'unreachable';
function drawAgendaSettings() {
  const on = connected();
  $('agenda-says').textContent = on ? t('Connected, only for reading.') : t('Today’s meetings come from Meet’s first page, with the account you signed in to in the Call tab. There is nothing to set up.');
  $('agenda-do').hidden = !on && state.agenda.state !== 'refused' && !state.agenda.can_connect;
  $('agenda-do').textContent = on ? t('Disconnect') : t('Connect');
}
$('agenda-do').addEventListener('click', async () => {
  const button = $('agenda-do'), on = connected();
  button.disabled = true;
  if (!on) $('agenda-says').textContent = t('Answer in the browser that has just opened.');
  try { state.agenda = await ask(on ? 'disconnect-agenda' : 'connect-agenda'); drawAgendaSettings(); } catch (e) {
    $('agenda-says').textContent = /no calendar/.test(String(e)) ? t('The file google-client.json is missing in the app’s folder. The README says how to make it.') : t('It did not connect. Try again.');
  }
  button.disabled = false;
});
$('auto').addEventListener('click', () => save({ record_automatically: !state.settings.record_automatically }));
$('language').addEventListener('change', () => save({ caption_language: $('language').value }));
$('look').addEventListener('change', () => save({ look: $('look').value }));
$('tongue').addEventListener('change', async () => { await save({ language: $('tongue').value || null }); speak(await ask('language')); });
$('name-form').addEventListener('submit', (e) => { e.preventDefault(); save({ own_name: $('own-name').value.trim() }); });
$('backup-form').addEventListener('submit', (e) => { e.preventDefault(); save({ backup_folder: $('backup').value.trim() }); });
$('sign-out').addEventListener('click', async () => {
  $('sign-out').disabled = true;
  try { await ask('sign-out'); show('call', true); } catch (e) { say(t('It did not sign out'), inWords({ said: e })); }
  $('sign-out').disabled = false;
});

document.addEventListener('sending', () => { if (state.agenda) for (const box of document.querySelectorAll('.day')) drawDay(box); if (state.rec === 'recording') readGoes(); });
const [desk, windowState, settings] = await Promise.all([ask('state'), ask('window'), ask('settings')]);
state.settings = settings;
shape(windowState.wide, windowState.pad, windowState.seq);
if (desk.now?.kind === 'recording') setRec('recording', desk.now.since); else setRec(desk.now ? 'saving' : 'idle');
show(windowState.tab, true);
readSending();
