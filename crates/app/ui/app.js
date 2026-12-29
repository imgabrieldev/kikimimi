// The app's own page. The call's page is another web view: beside the sidebar in a wide window, under the bar of
// tabs in a narrow one. The app places both and says which of the two shapes the window has, since with a call in
// the call's tab this page is only as wide as the sidebar.
import { chosen, readAccounts } from './accounts.js';
import { ask, srcOf } from './bridge.js';
import { day, readDay } from './day.js';
import { huddles, isHuddle, isOfHuddle, readHuddles, showHuddles } from './huddles.js';
import { many, speak, t } from './language.js';
import { Mosaic } from './mosaic.js';
import { redraw, toSettings, write } from './parts.js';
import { closePost, doingNow, hearPost, openPost, readSending } from './sending.js';
import { readTranscription, transcription, writing } from './transcription.js';
import { tellUnsaved } from './unsaved.js';
import { readUpdates, showUpdates, updates, whatCame } from './updates.js';
import { drawFilm, fill, filming, hearVideo, paintTake, remember, take, tryAgain } from './video.js';
import { $, av, avs, cap, clock, dayName, dayOf, el, hour, hue, ICON, inWords, isMe, listNames, longDay, low, ME, number, paintText, segs, span, weight } from './words.js';

const state = {
  tab: 'home', view: 'list', wide: true, seq: 0,
  items: [], current: null, opened: null, lines: [], D: 1, now: -1,
  hits: null, fresh: '', rec: 'idle', since: 0, settings: null,
  /** The channel the call being recorded goes to, what is said of a recording on its way, and which one stopped by itself, with what is said of it. */
  goes: null, going: null, broke: null,
  /** What is being recorded, what is said of it when it is a huddle, and how often what is shown of it has changed. */
  on: '', huddle: '', changes: 0,
};
/** What was said in each recording, by its id, and which were written down since that was read. */
const said = new Map(), rewritten = new Set(), thumbs = new Map(), rows = new Map();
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
const SCREENS = ['home', 'call', 'library', 'agenda', 'settings'];
const tabs = Array.from(document.querySelectorAll('[role=tab]'));
function show(tab, fromApp) {
  if (!SCREENS.includes(tab)) return;
  state.tab = tab;
  document.body.dataset.tab = tab;
  for (const b of tabs) { const on = b.dataset.tab === tab; b.setAttribute('aria-selected', String(on)); b.tabIndex = on ? 0 : -1; }
  for (const t of SCREENS) $(t).hidden = t !== tab;
  if (tab !== 'library') player.pause();
  // Meet's page has the room of that tab.
  if (tab === 'call') $('connect').close();
  showUpdates();
  drawToday();
  if (!fromApp) ask('tab', { tab }).catch(() => {});
  if (tab === 'home' || tab === 'library') refresh();
  if (tab !== 'library') readDay();
  if (tab === 'agenda' || tab === 'settings') readSending();
  if (tab === 'settings') { drawSettings(); readScribes(); }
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
/** What the app is doing with a recording that is over, in words and in hundredths. One thing at a time is under way. */
const doing = ({ video, words }) => (words.is === 'writing' ? writing(words) : filming(video) ?? writing(words));
/** What it does by itself between calls: a recording on its way to a channel, a video being made, one written down. */
function underWay() {
  const item = state.items.find(({ video, words }) => video.is === 'making' || words.is === 'writing');
  return state.going ?? (item && doing(item));
}
const REST = {
  idle: () => state.broke?.says ?? [t('Not recording'), underWay()?.says ?? (state.settings?.record_automatically === false ? t('Join a call and click Record.') : t('Join a call: it is recorded automatically.'))],
  recording: () => (state.goes ? [t('Recording'), t('Goes to {name} when it ends.', state.goes), state.wide ? t('Do not send this time') : t('Do not send'), keep] : [t('Recording'), state.huddle || t('It goes on recording in the other tabs.')]),
  saving: () => [t('Saving'), ''],
};
function lamp(b, s, link, act) {
  write($('lamp-b'), b); write($('lamp-s'), s || ''); fill($('lamp-bar'), null);
  const k = $('lamp-k'); k.hidden = !link; write(k, link || ''); k.onclick = act ?? null;
  // In a narrow window this is the only link that stays, and what it is about is said when the pointer rests on it.
  k.classList.toggle('keep', act === keep); k.title = act === keep ? s : '';
}
/** Whatever is being said has been read. */
function hush() { clearTimeout(sayTimer); sayTimer = 0; }
function rest() {
  hush();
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
// A call and a huddle can go on together. Then the call is what is shown here, and what the button stops.
const isBehind = ({ id }) => state.rec !== 'idle' && isOfHuddle(id) && !isOfHuddle(state.on);
function goesOn({ id, title, since }) {
  Object.assign(state, { on: id, huddle: isOfHuddle(id) ? [t('Slack huddle'), title].filter(Boolean).join(' · ') : '' });
  setRec('recording', since);
  readGoes();
}
function drawNow(now) { if (now?.kind === 'recording') goesOn(now); else setRec(now ? 'saving' : 'idle'); }
/** Asks what is being recorded, and shows it unless something else was told meanwhile. */
async function readNow() {
  const { changes } = state, { now } = await ask('state');
  if (state.changes === changes) drawNow(now);
}
/** What was shown is over. The other one may still go on. */
function isOver() { setRec('idle'); readNow(); }
async function keep() {
  const { id, channel, name } = state.goes;
  try { await ask('hold', { id, channel }); state.goes = null; say(t('Recording'), t('This one does not go to {name}. If you change your mind, send it later from its page.', { name })); } catch { readGoes(); }
}
function setRec(next, since) {
  state.rec = next; state.changes++;
  clearInterval(ticker); clearInterval(asker);
  $('lamp').classList.toggle('on', next === 'recording');
  const g = $('go'); g.disabled = next === 'saving'; g.textContent = next === 'recording' ? t('Stop') : t('Record');
  if (next === 'recording') { state.since = since; ticker = setInterval(() => { if (!sayTimer) rest(); }, 500); asker = setInterval(readGoes, GOES_EVERY); }
  if (!sayTimer) rest();
}
$('go').addEventListener('click', () => { ask('record', { on: state.rec !== 'recording' }).catch(() => say(t('It could not record'), t('Try again inside the call.'))); });

// ---- what the app tells without being asked
const HEARD = {
  shape: (e) => shape(e.wide, e.pad, e.seq),
  tab: (e) => show(e.tab, true),
  // The window is closed, and the app goes on without it.
  hidden: () => player.pause(),
  recording: (e) => { if (!isBehind(e)) { state.goes = state.broke = null; hush(); goesOn(e); } },
  // A huddle has nothing to wait for when it ends.
  saving: () => { hush(); setRec('saving'); },
  saved: (e) => {
    state.fresh = e.id;
    // Of a huddle that ends behind a call only the lists tell. “Saved” would be taken for the call's.
    if (!isBehind(e)) {
      isOver();
      // What there is of one that stopped by itself is saved a moment later. That it stopped is the news.
      say(...(state.broke?.id === e.id ? state.broke.says : [t('Recording saved'), '']), ...seeing(e.id));
    }
    refresh();
    readSending();
  },
  // It stays said until there is another recording: whoever is in a call has other things to look at.
  failed: ({ id, what }) => {
    const why = inWords({ said: what }), isFull = /disk is full/.test(what);
    // Without an id there is nothing of it.
    if (!id) state.broke = { id, says: [t('It could not record'), why] };
    else state.broke = { id, says: [isBehind({ id }) ? t('The recording of the huddle stopped') : t('The recording stopped'), isFull ? t('The disk is full. What was recorded so far is saved.') : why] };
    if (id && id === state.on) isOver();
    say(...state.broke.says);
  },
  // Whoever listens to the call afterwards hears what was said, and not who said it.
  no_captions: () => say(transcription.calls ? t('Recording without names') : t('Recording without a transcript'), t('Meet’s captions could not be turned on. Turn them on in the call.')),
  agenda: () => readDay(),
  // Meet's page may have come, or gone, and a window of these screens has no room beside it.
  accounts: () => readAccounts().then(showUpdates),
  show_accounts: () => toSettings('accounts-card'),
  other_language: () => say(t('Captions in another language'), t('It could not be changed. In Meet: Settings, Captions, Language of the meeting.')),
  no_call: () => say(t('No call is open'), t('Join a call to record it.')),
  account_name: (e) => { if (state.settings) state.settings.own_name = e.name; if (state.tab === 'settings') drawSettings(); },
  completed: async ({ id, backup, why }) => {
    if (backup === 'failed' && state.settings?.backup_folder) say(t('The copy to Drive failed'), inWords({ said: why }));
    heard.set(id, { ...heard.get(id), backup });
    Object.assign(itemOf(id) ?? {}, { backup });
    const item = state.current;
    if (item?.id !== id) return;
    drawBackup();
    // The sound of a huddle is put together after it ends, and there was nothing to play here until then.
    if (state.opened?.files.length) return;
    const holds = await ask('recording', { id }).catch(() => null);
    if (state.current !== item) return;
    if (holds?.files.length) readRec(item); else if (holds && state.opened) { state.opened.recording = holds.recording; drawNotes(); }
  },
  deliveries: (e) => { hearPost(e); followSending(e); },
  transcription: () => readScribes(),
  updates: () => readUpdates().then(tellWhatCame),
  video: ({ id, video }) => { heard.set(id, { ...heard.get(id), video }); const item = itemOf(id); if (item) hearVideo(item, video); },
  words: ({ id, words }) => {
    heard.set(id, { ...heard.get(id), words });
    const item = itemOf(id);
    // The list that is being read has it from before.
    if (item) hearWords(item, words); else if (words.is === 'none') refresh();
  },
};
/** Who writes down what was said, and how that is for the huddles. */
const readScribes = () => { readTranscription(); readHuddles(); };
/** The app says how it is with the words of a recording. When they are there they are read, and whatever plays goes on. */
async function hearWords(item, words) {
  const { is } = item.words;
  item.words = words;
  repaint(item);
  if (!sayTimer) rest();
  if (words.is === 'failed') say(...unwritten(item), ...seeing(item.id));
  // Its page goes on saying how far it is until it has read what came of it.
  if (words.is !== 'none') { if (state.current === item) drawWords(); return; }
  // What was read of its words can be from before.
  rewritten.add(item.id);
  if (state.current === item) readRec(item);
  await refresh();
  // A call that goes back to Meet's captions has them without anybody writing.
  if (is !== 'none' && item.first_words) say(t('The transcript is ready'), '', ...seeing(item.id));
}
/** That a recording was not written down, and why. A call has what Meet wrote all the same. */
function unwritten(item) {
  const why = inWords(item.words.why);
  if (isHuddle(item)) return [t('The huddle was not written down'), why];
  return [t('The call was not written down'), item.by === 'captions' ? t('{why} Meet’s captions stay.', { why }) : why];
}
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
/** What came of an update is said where the recording is, and to somebody: the window may be closed. */
function tellWhatCame() {
  const says = whatCame();
  if (says) say(says, '', t('What is new'), () => ask('what-is-new').catch(() => {}));
}
document.addEventListener('visibilitychange', tellWhatCame);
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
/** What it is called on its page. A huddle without a title has the name of its kind, as it has where it is sent to. */
const called = (item) => item.title || (isHuddle(item) ? t('Slack huddle') : '');
const prune = () => { for (const [k, a] of rows) rows.set(k, a.filter((b) => b.isConnected)); };
function row(item, short) {
  const d = began(item), r = el('div', 'ri'), b = el('button', 'rc'), get = el('button', 'get'), th = el('canvas', 'th'), faces = el('span', 'avs'), mid = el('div'), l1 = el('div', 'l1'), bar = el('span', 'load');
  th.width = 224; th.height = 126;
  const when = short ? hour(d) : dayName(d) + ', ' + hour(d);
  l1.append(el('b', '', item.title || when), el('em', 'tag', t('New')), el('span'));
  bar.append(el('i'));
  mid.append(l1, el('p'), el('span', 'strip'), bar);
  b.append(th, faces, mid, el('span', 'dur'));
  r.append(b, get);
  // What was looked for stands in the list of all of them only.
  r.dataset.when = item.title ? when : ''; r.dataset.sought = short ? 'yes' : '';
  b.addEventListener('click', () => { if (state.tab !== 'library') show('library'); openRec(item, short && state.hits?.get(item.id)); });
  get.addEventListener('click', () => take(item));
  if (!rows.has(item.id)) rows.set(item.id, []);
  rows.get(item.id).push(r);
  paintRow(item, r);
  return r;
}
function paintRow(item, r) {
  const { people, seg } = talk(item), p = r.querySelector('p'), strip = r.querySelector('.strip'), hit = r.dataset.sought && state.hits?.get(item.id), now = doing(item);
  // The words that it has stay in sight while it is written down. Only a video takes their place.
  const instead = item.first_words && (item.words.is === 'writing' || !filming(item.video)) ? null : now;
  const names = people.length ? people.map((x) => x.name) : item.people;
  r.querySelector('.tag').hidden = item.id !== state.fresh;
  write(r.querySelector('.l1 span'), [isHuddle(item) ? t('Slack huddle') : '', r.dataset.when, names.length ? listNames(names) : ''].filter(Boolean).join(' · '));
  if (!hit) write(p, instead?.says ?? (item.first_words || t('No transcript')));
  else if (p.textContent !== hit.text) { p.textContent = ''; paintText(p, hit.text, low($('q-list').value.trim())); }
  p.classList.toggle('none', !item.first_words && !now);
  segs(strip, seg); strip.hidden = instead !== null;
  fill(r.querySelector('.load'), now?.share);
  paintTake(r.querySelector('.get'), item);
  write(r.querySelector('.dur'), span(seconds(item)));
  const c = thumbs.get(item.id), th = r.querySelector('.th');
  if (c) th.getContext('2d').drawImage(c, 0, 0, th.width, th.height);
  // Without a camera there is no picture, and who spoke is in its place. Their names are in the words beside it.
  const faces = avs(item.cover ? [] : names, 3);
  faces.setAttribute('aria-hidden', 'true');
  redraw(r.querySelector('.avs'), faces);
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
/** What was said in a recording, and who wrote it down. */
function keepWords(item, { transcript, by }) {
  rewritten.delete(item.id);
  said.set(item.id, linesOf(transcript));
  item.by = by;
}
let busy = false, again = false;
async function enrich() {
  if (busy) { again = true; return; }
  busy = true;
  do {
    again = false;
    for (const item of state.items.slice(0, 40)) {
      if (!said.has(item.id) || rewritten.has(item.id)) {
        const { words } = item;
        let opened;
        try { opened = await ask('recording', { id: item.id }); } catch { continue; }
        // Something was told of its words meanwhile, and this answer can be from before.
        if (item.words !== words) { again = true; continue; }
        keepWords(item, opened);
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
/** The day the lists were drawn on. The window can be closed in the evening and come back in the morning. */
let drawnOn = dayOf(new Date());
function drawToday() {
  const now = new Date(), h = now.getHours();
  write($('hello'), h < 5 || h >= 18 ? t('Good evening') : h < 12 ? t('Good morning') : t('Good afternoon'));
  write($('today'), longDay(now)); write($('today-2'), longDay(now));
  if (dayOf(now) === drawnOn) return;
  drawnOn = dayOf(now);
  if (state.current && state.opened) drawRec();
  refresh(); readDay(); readSending();
}
window.addEventListener('focus', drawToday);
setInterval(drawToday, 30_000);
function drawHome() {
  const box = $('recent');
  box.textContent = ''; prune();
  for (const item of state.items.slice(0, 6)) box.appendChild(row(item));
  $('no-recent').hidden = state.items.length > 0;
  drawWeek();
}

// ---- what the day's lists ask of these screens
Object.assign(day, {
  // A meeting without a name is not the huddle without a name that was held meanwhile.
  recordingOf: (meeting) => state.items.find((i) => (meeting.code ? i.code === meeting.code : i.title === meeting.title && (i.title || !isHuddle(i))) && i.started_at > meeting.start - 18e5 && i.started_at < meeting.end),
  records: () => state.settings?.record_automatically !== false,
  open: (item) => { show('library'); openRec(item); },
  toCall: () => show('call', true),
});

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
/** An app that closes for a newer version opens it again. */
const tellShown = () => { ask('showing', { id: state.current?.id ?? null }).catch(() => {}); };
async function openRec(item, hit) {
  state.current = item; tellShown(); state.view = 'rec'; state.opened = null;
  $('lib-list').hidden = true; $('lib-rec').hidden = false; $('main').scrollTop = $('lines').scrollTop = 0;
  $('find').value = ''; calm();
  drawFilm(item);
  player.close();
  if ((await readRec(item)) && hit) player.currentTime = hit.at;
}
let readings = 0;
/** Reads what a recording holds and draws it. `false` when the user is on another page by then, or it was read again. */
async function readRec(item) {
  const mine = ++readings, opened = await ask('recording', { id: item.id });
  if (state.current !== item || mine !== readings) return false;
  const faces = opened.faces.map((face) => ({ ...face, picture: face.picture && srcOf(face.picture) }));
  // Whatever plays goes on.
  if (state.opened?.files.length) player.meet(faces);
  else player.open(opened.recording, opened.files.map(srcOf), { ...opened, faces });
  const goBack = keepPlace();
  state.opened = opened;
  // The list may have it from before its two sides were one sound.
  if (opened.files.length) item.bytes = opened.recording.tracks.reduce((all, { bytes }) => all + bytes, 0);
  readText(item.id);
  keepWords(item, opened);
  drawRec();
  goBack();
  openPost(item, opened.deliveries, opened.transcript.lines.length > 0);
  drawFaces(item);
  return true;
}
/** Where a recording has no picture, who spoke is in its place. */
function drawFaces(item) {
  const none = $('mosaic').querySelector('.none');
  none?.querySelector('.avs')?.remove();
  none?.prepend(avs(talk(item).people.map((p) => p.name), 6));
}
function closeRec() { player.close(); closePost(); state.view = 'list'; state.current = null; tellShown(); $('lib-rec').hidden = true; $('lib-list').hidden = false; }
$('back').addEventListener('click', closeRec);
function drawBackup() {
  const { backup, bytes } = state.current, size = { size: weight(bytes) };
  $('rec-size').textContent = backup === 'done' ? t('On this computer and in Drive, {size}', size) : backup === 'waiting' ? t('On this computer, the Drive folder is not here now, {size}', size) : backup === 'later' && state.settings?.backup_folder ? t('On this computer, and in Drive once its sound is ready, {size}', size) : t('On this computer, {size}', size);
}
function drawRec() {
  const item = state.current, d = began(item), { lines, seg, people, D } = talk(item), names = people.map((p) => p.name), any = lines.length > 0;
  state.lines = lines; state.D = Math.max(1, seconds(item));
  // Somebody may be writing another one when its words come.
  if (document.activeElement !== title) title.textContent = called(item) || longDay(d) + ', ' + hour(d);
  $('rec-kind').textContent = item.title && isHuddle(item) ? t('Slack huddle') : '';
  $('rec-when').textContent = called(item) ? dayName(d) + ', ' + hour(d) : '';
  $('rec-len').textContent = span(seconds(item));
  const who = $('rec-who'); who.textContent = '';
  if (names.length) who.append(avs(names, 6));
  // Nobody saw the names of some in a huddle. They are all “Others” there, and can be many.
  if (names.length && !isHuddle(item)) who.append(el('span', 'cnt', many(names.length, '{n} person spoke', '{n} people spoke')));
  drawBackup();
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
  drawNotes();
  drawLines(); setAt();
}
function drawNotes() {
  const { problems } = state.opened.recording;
  $('notes').hidden = problems.length === 0;
  $('notes-list').replaceChildren(...problems.map((what) => el('div', '', note(what))));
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
  [/^Slack did not show/, t('What you said while Slack did not show you as speaking is left out of what you download, copy or send, because you may have been muted. Here it is all there. If you were not muted, leave the huddle’s window open, and see in Settings that Kikimimi may read it.')],
  [/^Nothing was heard of the others/, t('Nothing was heard of the others. If they did speak, see in Settings that Kikimimi may hear Slack.')],
  [/^Nothing was heard of the microphone/, t('Nothing was heard of your microphone. If you did speak, see in Settings that Kikimimi may use it.')],
  [/^Slack's window could not be read/, t('Slack’s window could not be read, so nobody has a name here. See in Settings that Kikimimi may read it.')],
  [/^What was said could not/, t('What was said could not be written down. It can still be heard.')],
  [/^Another engine had to/, t('Apple’s transcription did not work for this recording, so Kikimimi’s own wrote it down.')],
];
/** The sound of a huddle is made after it, and without `ffmpeg` it never is. */
const APART = /^The two sides [^:]+: /;
const note = (what) => (APART.test(what) ? t('The sound of this huddle is not ready yet. {why} The app tries again by itself.', { why: inWords({ said: what.replace(APART, '') }) }) : NOTES.find(([known]) => known.test(what))?.[1] ?? what);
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
  drawWords();
  $('no-match').hidden = !(any && drawn === 0);
  $('find').disabled = !any; $('copy').disabled = !any;
  state.now = -1;
  follow();
}
const BY = { apple: t('Written down by Apple’s transcription'), parakeet: t('Written down by Kikimimi’s own'), captions: t('Meet’s captions') };
const hasSound = () => state.opened.recording.tracks.some(({ media }) => media === 'sound');
/** Whether it would come out in another way than it is. A call that nobody listens to gets what Meet wrote, which can
 *  take the place of what somebody heard. The two sides of a huddle are not in the answer until they are one sound. */
const isWritable = (item) => isHuddle(item) || (hasSound() && (transcription.calls !== null || item.by === 'apple' || item.by === 'parakeet'));
/** What is said of its words: why there are none, or how far they are, and under a transcript who wrote it. */
function drawWords() {
  if (!state.current || !state.opened) return;
  const item = state.current, { words } = item, now = writing(words), failed = words.is === 'failed', any = state.lines.length > 0;
  const none = isHuddle(item) ? t('This huddle has no transcript.') : t('This recording has no transcript: none of Meet’s captions were read in this call.');
  const says = now?.says ?? (failed ? t('What was said could not be written down. {why}', { why: inWords(words.why) }) : any ? BY[item.by] : none);
  $('words').hidden = any && !(says && hasSound());
  $('words').classList.toggle('under', any);
  write($('words-t'), says ?? '');
  fill($('words-bar'), now?.share);
  $('write-down').className = any ? 'lk' : 'gbtn';
  write($('write-down'), any ? t('Write it down again') : failed ? t('Try again') : t('Write it down'));
  $('write-down').hidden = now !== null || !isWritable(item);
}
$('write-down').addEventListener('click', () => {
  const item = state.current;
  // How it goes on is told by itself. What the recording notes of an earlier try is gone at once.
  ask('write-down', { id: item.id }).then(() => { if (state.current === item) readRec(item); }, (e) => hearWords(item, { is: 'failed', why: { said: e } }));
});
// Who listens to calls was chosen in the settings meanwhile.
document.addEventListener('transcription', drawWords);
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
/** Goes back to where somebody was in the transcript once its lines are others: what was said at that moment stands where
 *  it stood. In a narrow window it is the screen that scrolls. */
function keepPlace() {
  const box = state.wide ? $('lines') : $('main'), { scrollTop } = box, edge = box.getBoundingClientRect().top;
  const lines = () => [...$('lines').children], topOf = (line) => line.getBoundingClientRect().top, saidAt = (line) => state.lines[line.dataset.i].t;
  // Whoever has not scrolled into it has no line above the edge, and stays where they are.
  const read = lines().findLast((line) => topOf(line) < edge), at = read && saidAt(read), top = read && topOf(read);
  return () => {
    box.scrollTop = scrollTop;
    const same = read && lines().findLast((line) => saidAt(line) <= at);
    if (same) box.scrollTop += topOf(same) - top;
  };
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
  const text = title.textContent.trim(), item = state.current, was = title.dataset.was;
  if (!item || !text || text === was) { title.textContent = was; return; }
  const kept = await ask('rename', { id: item.id, title: text }).then(() => true, () => false);
  if (kept) { item.title = text; refresh(); }
  // Whoever leaves the page with a click can be gone before the answer is here.
  if (state.current !== item) return;
  if (kept) { drawRec(); readText(item.id); } else title.textContent = was;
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
const setPlay = () => { $('pp').innerHTML = player.paused ? ICON.play : ICON.pause; $('pp').title = player.paused ? t('Play') : t('Pause'); $('pp').disabled = player.isEmpty; };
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
let plays = false;
player.addEventListener('change', () => {
  setPlay(); setAt(); follow();
  // Whoever listens touches nothing, and is there.
  if (plays !== !player.paused) { plays = !player.paused; ask('playing', { on: plays }).catch(() => {}); }
});
setPlay(); setMute();
document.addEventListener('keydown', (e) => {
  if (e.metaKey || e.ctrlKey || e.altKey || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName) || document.querySelector('dialog[open]')) return;
  if (state.tab === 'library' && state.view === 'rec') {
    if (e.key === ' ' && e.target.tagName !== 'BUTTON') { e.preventDefault(); toggle(); }
    if (e.key === 'Escape' && !document.fullscreenElement) closeRec();
    if (e.key === '/') { e.preventDefault(); $('find').focus(); }
  } else if (e.key === '/' && (state.tab === 'home' || state.tab === 'library')) { e.preventDefault(); $(state.tab === 'home' ? 'q-home' : 'q-list').focus(); }
});

// ---- a meeting opened by its link, a new one, and the service's own page
$('join').addEventListener('submit', async (e) => {
  e.preventDefault();
  try { await ask('open', { link: $('link').value, account: chosen() }); $('link-error').hidden = true; $('link').value = ''; } catch { $('link-error').hidden = false; }
});
for (const id of ['new-call', 'meet-page']) $(id).addEventListener('click', () => { ask(id, { account: chosen() }).catch(() => {}); });
$('link').addEventListener('input', () => { $('link-error').hidden = true; });

// ---- settings
async function save(change) {
  // All of them are saved at once, so whoever changes one before they are read waits for them.
  state.settings = { ...(state.settings ?? await ask('settings')), ...change };
  await ask('save-settings', state.settings);
  drawSettings();
  if (!sayTimer) rest();
}
async function drawSettings() {
  state.settings = await ask('settings');
  $('auto').setAttribute('aria-checked', String(state.settings.record_automatically));
  showHuddles(); showUpdates();
  $('scribe').value = state.settings.transcription;
  $('language').value = state.settings.caption_language;
  $('look').value = state.settings.look;
  $('tongue').value = state.settings.language ?? '';
  $('own-name').value = state.settings.own_name;
  $('backup').value = state.settings.backup_folder;
  tellUnsaved();
  const drives = await ask('drives').catch(() => []);
  $('drives').replaceChildren(...drives.filter((d) => d !== state.settings.backup_folder).map((folder) => {
    const b = el('button', 'gbtn', t('Use {folder}', { folder: folder.split('/').slice(-2).join(' › ') }));
    b.addEventListener('click', () => save({ backup_folder: folder }));
    return b;
  }));
}
const connected = () => day.agenda.from === 'calendar' || day.agenda.state === 'unreachable';
function drawAgendaSettings() {
  const on = connected();
  $('agenda-says').textContent = on ? t('Connected, only for reading. It stays when an account is removed, and goes with the last one.') : t('With it the meetings come with their guests, and do not depend on how Meet’s page looks.');
  // It takes a file that few people have.
  $('calendar-card').hidden = !on && day.agenda.state !== 'refused' && !day.agenda.can_connect;
  $('agenda-do').textContent = on ? t('Disconnect') : t('Connect');
}
$('agenda-do').addEventListener('click', async () => {
  const button = $('agenda-do'), on = connected();
  button.disabled = true;
  if (!on) $('agenda-says').textContent = t('Answer in the browser that has just opened.');
  try { day.agenda = await ask(on ? 'disconnect-agenda' : 'connect-agenda'); drawAgendaSettings(); } catch (e) {
    $('agenda-says').textContent = /no calendar/.test(String(e)) ? t('The file google-client.json is missing in the app’s folder. The guide says how to make it.') : t('It did not connect. Try again.');
  }
  button.disabled = false;
});
$('auto').addEventListener('click', () => save({ record_automatically: !state.settings.record_automatically }));
Object.assign(huddles, { wanted: () => state.settings?.huddles !== false });
$('huddles-on').addEventListener('click', () => save({ huddles: !huddles.wanted() }));
Object.assign(updates, { wanted: () => state.settings?.update_by_itself !== false });
$('updates-on').addEventListener('click', () => save({ update_by_itself: !updates.wanted() }));
Object.assign(transcription, { chosen: () => state.settings?.transcription ?? 'apple' });
// Who listens, and whether they can, goes by both.
for (const [menu, setting] of [['scribe', 'transcription'], ['language', 'caption_language']]) $(menu).addEventListener('change', async () => { await save({ [setting]: $(menu).value }); readScribes(); });
$('look').addEventListener('change', () => save({ look: $('look').value }));
$('tongue').addEventListener('change', async () => { await save({ language: $('tongue').value || null }); speak(await ask('language')); });
$('name-form').addEventListener('submit', (e) => { e.preventDefault(); save({ own_name: $('own-name').value.trim() }); });
$('backup-form').addEventListener('submit', (e) => { e.preventDefault(); save({ backup_folder: $('backup').value.trim() }); });

document.addEventListener('sending', () => { if (state.rec === 'recording') readGoes(); });
document.addEventListener('day', drawAgendaSettings);
document.addEventListener('trouble', ({ said: [b, s] }) => say(b, s));
const [desk, windowState, settings] = await Promise.all([ask('state'), ask('window'), ask('settings'), readAccounts()]);
state.settings = settings;
shape(windowState.wide, windowState.pad, windowState.seq);
drawNow(desk.now);
show(windowState.tab, true);
if (windowState.tab === 'library' && windowState.recording) see(windowState.recording);
readSending();
readScribes();
readUpdates().then(tellWhatCame);
