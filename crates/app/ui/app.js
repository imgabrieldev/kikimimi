// The app's own page. The call's page is another web view: beside the
// sidebar in a wide window, under the bar of tabs in a narrow one. The app places both and says which of the
// two shapes the window has, since on the call's tab this page is only as wide as the sidebar.
import { $, av, avs, cap, clock, dayName, dayOf, el, hour, hue, ICON, isMe, listNames, longDay, low, many, ME, paintText, segs, span, weight } from './words.js';
import { Mosaic } from './mosaic.js';

const T = window.__TAURI_INTERNALS__;
const ask = (what, data = null) => T.invoke('ui', { what, data });
const srcOf = (path) => T.convertFileSrc(path);

const state = {
  tab: 'home', view: 'list', wide: true, seq: 0,
  items: [], current: null, opened: null, lines: [], D: 1, now: -1,
  hits: null, fresh: '', rec: 'idle', since: 0, settings: null, agenda: null,
};
/** What was said in each recording, by its id. */
const said = new Map(), thumbs = new Map(), rows = new Map();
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
let ticker = 0, sayTimer = 0;
const REST = {
  idle: () => ['Não está gravando', state.settings?.record_automatically === false ? 'Entre numa chamada e clique em Gravar.' : 'Entre numa chamada: ela é gravada sozinha.'],
  recording: () => ['Gravando', 'Continua gravando nas outras abas.'],
  saving: () => ['Salvando', ''],
};
function lamp(b, s, link) { $('lamp-b').textContent = b; $('lamp-s').textContent = s || ''; const k = $('lamp-k'); k.hidden = !link; k.onclick = link ? () => { rest(); link(); } : null; }
function rest() { clearTimeout(sayTimer); sayTimer = 0; const [b, s] = REST[state.rec](); lamp(state.rec === 'recording' ? b + ' ' + clock((Date.now() - state.since) / 1000).padStart(5, '0') : b, s); }
function say(b, s, link) { clearTimeout(sayTimer); lamp(b, s, link); sayTimer = setTimeout(rest, 12000); }
function setRec(next, since) {
  state.rec = next;
  clearInterval(ticker);
  $('lamp').classList.toggle('on', next === 'recording');
  const g = $('go'); g.disabled = next === 'saving'; g.textContent = next === 'recording' ? 'Parar' : 'Gravar';
  if (next === 'recording') { state.since = since; ticker = setInterval(() => { if (!sayTimer) rest(); }, 500); }
  rest();
}
$('go').addEventListener('click', () => { ask('record', { on: state.rec !== 'recording' }).catch(() => say('Não foi possível gravar', 'Tente de novo dentro da chamada.')); });

// ---- what the app tells without being asked
const HEARD = {
  shape: (e) => shape(e.wide, e.pad, e.seq),
  tab: (e) => show(e.tab, true),
  recording: (e) => setRec('recording', e.since),
  saving: () => setRec('saving'),
  saved: (e) => {
    setRec('idle');
    state.fresh = e.id;
    say('Gravação salva', '', async () => { show('library'); await refresh(); const item = state.items.find((i) => i.id === e.id); if (item) openRec(item); });
    if (state.tab === 'library' || state.tab === 'home') refresh();
  },
  failed: (e) => { setRec('idle'); say('A gravação parou', /disk is full/.test(e.what) ? 'O disco está cheio. O que já foi gravado está salvo.' : e.what); },
  no_captions: () => say('Gravando sem transcrição', 'Não consegui ligar as legendas do Meet. Ligue na chamada.'),
  agenda: () => readAgenda(),
  other_language: () => say('Legendas em outro idioma', 'Não consegui trocar. No Meet: Configurações, Legendas, idioma da reunião.'),
  no_call: () => say('Sem chamada aberta', 'Entre numa chamada para gravar.'),
  account_name: (e) => { if (state.settings) state.settings.own_name = e.name; if (state.tab === 'settings') drawSettings(); },
  completed: (e) => {
    if (e.backup === 'failed') say('A cópia no Drive falhou', e.why);
    if (state.current?.id === e.id && state.view === 'rec') drawBackup(e.backup);
  },
};
window.__shell = { on: (e) => HEARD[e.kind]?.(e) };

// ---- recordings: the list from the app, then what each one holds, one at a time
async function refresh() {
  try { state.items = await ask('recordings'); } catch (e) { console.error('recordings', e); return; }
  drawHome(); drawList();
  if (state.view === 'rec' && !state.items.some((i) => i.id === state.current?.id)) closeRec();
  enrich();
}
const prune = () => { for (const [k, a] of rows) rows.set(k, a.filter((b) => b.isConnected)); };
function row(item, short) {
  const d = began(item), b = el('button', 'rc'), th = el('canvas', 'th'), mid = el('div'), l1 = el('div', 'l1');
  th.width = 224; th.height = 126;
  const when = short ? hour(d) : dayName(d) + ', ' + hour(d);
  l1.append(el('b', '', item.title ? item.title : when), el('em', 'tag', 'Nova'), el('span'));
  mid.append(l1, el('p'), el('span', 'strip'));
  b.append(th, mid, el('span', 'dur'));
  b.dataset.when = item.title ? when : '';
  b.addEventListener('click', () => { if (state.tab !== 'library') show('library'); openRec(item, state.hits?.get(item.id)); });
  if (!rows.has(item.id)) rows.set(item.id, []);
  rows.get(item.id).push(b);
  paintRow(item, b);
  return b;
}
function paintRow(item, b) {
  const t = talk(item), p = b.querySelector('p'), hit = state.hits?.get(item.id);
  const names = t.people.length ? t.people.map((x) => x.name) : item.people;
  b.querySelector('.tag').hidden = item.id !== state.fresh;
  b.querySelector('.l1 span').textContent = [b.dataset.when, names.length ? listNames(names) : ''].filter(Boolean).join(' · ');
  p.textContent = '';
  if (hit) paintText(p, hit.text, low($('q-list').value.trim())); else p.textContent = item.first_words || 'Sem transcrição';
  p.classList.toggle('none', !item.first_words);
  segs(b.querySelector('.strip'), t.seg);
  b.querySelector('.dur').textContent = span(seconds(item));
  const c = thumbs.get(item.id), th = b.querySelector('.th');
  if (c) th.getContext('2d').drawImage(c, 0, 0, th.width, th.height);
}
const repaint = (item) => { for (const b of rows.get(item.id) || []) paintRow(item, b); };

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
  const days = ['Seg', 'Ter', 'Qua', 'Qui', 'Sex', 'Sáb', 'Dom'].map((n) => ({ n, s: 0, c: 0 }));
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
  $('week-sum').textContent = count ? many(count, 'gravação', 'gravações') + ', ' + span(total) : 'nenhuma gravação ainda';
}
function drawHome() {
  const now = new Date(), h = now.getHours(), box = $('recent');
  $('hello').textContent = h < 5 ? 'Boa noite' : h < 12 ? 'Bom dia' : h < 18 ? 'Boa tarde' : 'Boa noite';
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
  not_connected: ['As reuniões de hoje vêm da página inicial do Meet. Se ainda não entrou na sua conta do Google, entre na aba Chamada.', 'Abrir o Meet'],
  none: ['Não encontrei reuniões de hoje na página do Meet.', 'Conferir no Meet'],
  refused: ['O Google pediu para você conectar a agenda de novo.', 'Ver ajustes'],
  unreachable: ['A agenda não respondeu. Isso não quer dizer que o dia está livre.', 'Tentar de novo'],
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
  if (!day.length) box.append(el('p', 'quiet', 'Nenhuma reunião hoje.'));
  for (const meeting of day) {
    const m = el('div', 'm' + (meeting === next ? ' nx' : meeting.end <= now ? ' past' : '')), mid = el('div');
    m.appendChild(el('time', '', hour(new Date(meeting.start))));
    mid.appendChild(el('b', '', meeting.title || 'Sem título'));
    const joins = meeting.code || meeting.card;
    const open = () => { (meeting.code ? ask('open', { link: meeting.code }) : ask('join', { card: meeting.card })).then(() => show('call', true)).catch(() => {}); };
    if (meeting === next) {
      const wait = Math.ceil((meeting.start - now) / 60000);
      mid.appendChild(el('small', '', (wait > 0 ? 'Em ' + span(wait * 60) + ', até ' : 'Agora, até ') + hour(new Date(meeting.end))));
      if (joins && state.settings?.record_automatically !== false) { const rec = el('small'); rec.append(el('i', 'ring'), 'Será gravada'); mid.appendChild(rec); }
      m.append(mid, avs(meeting.people, 4));
      if (joins) { const go = el('button', 'btn'); go.innerHTML = ICON.call; go.append('Entrar'); go.addEventListener('click', open); m.append(go); }
    } else {
      mid.appendChild(el('small', '', meeting.people.length ? listNames(meeting.people) : 'Até ' + hour(new Date(meeting.end))));
      const done = state.items.find((i) => (meeting.code ? i.code === meeting.code : i.title === meeting.title) && i.started_at > meeting.start - 18e5 && i.started_at < meeting.end);
      if (done) {
        const p = el('button', 'pill'); p.innerHTML = ICON.play; p.append('Gravada, ' + span(seconds(done)));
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
    card.querySelector('h2 span').textContent = many(card.querySelectorAll('.rc').length, 'gravação', 'gravações');
  }
  $('no-list').hidden = state.items.length > 0;
  $('no-hit').hidden = !(state.items.length > 0 && drawn === 0);
  $('lib-sum').textContent = state.items.length ? many(state.items.length, 'gravação', 'gravações') + ', ' + span(total) + ' no total' : 'Nada gravado ainda';
}
async function openRec(item, hit) {
  state.current = item; state.view = 'rec'; state.opened = null;
  $('lib-list').hidden = true; $('lib-rec').hidden = false; $('main').scrollTop = 0;
  $('find').value = ''; calm();
  player.close();
  const opened = await ask('recording', { id: item.id });
  if (state.current !== item) return;
  state.opened = opened;
  readText(item.id);
  said.set(item.id, linesOf(opened.transcript));
  drawRec();
  player.open(opened.recording, opened.files.map(srcOf));
  if (hit) player.currentTime = hit.at;
}
function closeRec() { player.close(); state.view = 'list'; state.current = null; $('lib-rec').hidden = true; $('lib-list').hidden = false; }
$('back').addEventListener('click', closeRec);
function drawBackup(backup) {
  const where = { done: 'Neste computador e no Drive, ', waiting: 'Neste computador, a pasta do Drive não está aqui agora, ' }[backup] ?? 'Neste computador, ';
  $('rec-size').textContent = where + weight(state.current.bytes);
}
function drawRec() {
  const item = state.current, d = began(item), t = talk(item), names = t.people.map((p) => p.name), any = t.lines.length > 0;
  state.lines = t.lines; state.D = Math.max(1, seconds(item));
  $('rec-title').textContent = item.title || longDay(d) + ', ' + hour(d);
  $('rec-when').textContent = item.title ? dayName(d) + ', ' + hour(d) : '';
  $('rec-len').textContent = span(seconds(item));
  const who = $('rec-who'); who.textContent = '';
  if (names.length) who.append(avs(names, 6), el('span', 'cnt', names.length === 1 ? '1 pessoa falou' : names.length + ' pessoas falaram'));
  drawBackup('');
  $('who').hidden = $('whoc').hidden = !any;
  segs($('whoc-trk'), t.seg);
  const lg = $('legend'), box = $('who-rows'), rl = $('ruler');
  lg.textContent = ''; box.textContent = ''; rl.textContent = '';
  for (const p of t.people) {
    const me = isMe(p.name), sp = el('span'), dot = el('i', me ? 'me' : ''), r = el('div', 'wr'), n = el('span', 'n'), trk = el('span', 'trk');
    if (!me) dot.style.setProperty('--h', hue(p.name));
    sp.append(dot, p.name.split(' ')[0] + ' ' + p.pct + '%'); lg.appendChild(sp);
    n.append(av(p.name), p.name); segs(trk, t.seg, p.name);
    r.append(n, el('span', 'p', p.pct + '%'), trk); box.appendChild(r);
  }
  const step = [5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600].find((x) => t.D / x <= 5) || 7200;
  for (let x = 0; x < t.D; x += step) { const sp = el('span', '', clock(x)); sp.style.left = (x / t.D * 100).toFixed(2) + '%'; rl.appendChild(sp); }
  const { problems } = state.opened.recording;
  $('notes').hidden = problems.length === 0;
  $('notes-list').replaceChildren(...problems.map((what) => el('div', '', inPortuguese(what))));
  drawLines(); setAt();
}
/** The recorder writes its notes in English, like everything it keeps. */
function inPortuguese(what) {
  const track = what.split(' ')[0];
  const of = track.startsWith('sound') ? 'O som' : 'Uma câmera';
  if (/stopped giving pieces/.test(what)) return of + ' parou de chegar por alguns segundos, e a gravação dele foi retomada.'.replace('dele', track.startsWith('sound') ? 'dele' : 'dela');
  if (/lost pieces/.test(what)) return of + ' perdeu um trecho curto.';
  if (/app closed/.test(what)) return 'O app fechou durante a gravação. Ficou salvo até ali.';
  if (/disk is full/.test(what)) return 'O disco encheu e a gravação parou ali.';
  if (/left as recorded/.test(what)) return 'Um arquivo ficou no formato bruto: toca igual, mas demora mais para abrir.';
  return what;
}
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
// the line being spoken is marked, and kept in sight while the recording plays
function follow() {
  const t = player.currentTime + 0.2;
  let i = -1;
  for (let k = 0; k < state.lines.length && state.lines[k].t <= t; k++) i = k;
  if (i === state.now) return;
  const box = $('lines'), old = box.querySelector('.ln.cur');
  if (old) old.classList.remove('cur');
  state.now = i;
  const b = i >= 0 ? box.querySelector('.ln[data-i="' + i + '"]') : null;
  if (!b) return;
  b.classList.add('cur');
  if (!player.paused && !$('find').value) b.scrollIntoView({ block: 'nearest' });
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
  $('copy-t').textContent = done ? 'Copiada' : 'Não foi possível copiar';
  setTimeout(() => { $('copy-t').textContent = 'Copiar transcrição'; }, 2200);
});
let sure = 0;
function calm() { clearTimeout(sure); sure = 0; $('erase').classList.remove('danger'); $('erase-t').textContent = 'Apagar'; }
$('erase').addEventListener('click', async () => {
  if (!sure) { $('erase').classList.add('danger'); $('erase-t').textContent = 'Apagar de vez?'; sure = setTimeout(calm, 4000); return; }
  calm();
  const { id } = state.current;
  try { player.close(); await ask('delete', { id }); closeRec(); } catch (e) { say('Não foi possível apagar', String(e)); }
  refresh();
});

// ---- the player's own controls
function setAt() {
  const d = player.duration || 0, t = player.currentTime, box = $('lib-rec'), at = (d ? Math.min(100, t / d * 100) : 0).toFixed(2) + '%';
  box.style.setProperty('--at', at); box.style.setProperty('--atw', at);
  $('t-now').textContent = clock(t); $('t-all').textContent = clock(d);
  $('scrub').setAttribute('aria-valuenow', String(Math.round(t))); $('scrub').setAttribute('aria-valuemax', String(Math.round(d)));
}
const setPlay = () => { $('pp').innerHTML = player.paused ? ICON.play : ICON.pause; $('pp').title = player.paused ? 'Tocar' : 'Pausar'; };
const setMute = () => { $('mute').innerHTML = player.muted ? ICON.mute : ICON.vol; $('mute').title = player.muted ? 'Ligar o som' : 'Tirar o som'; };
const toggle = () => { if (player.paused) player.play(); else player.pause(); };
const jump = (by) => { player.currentTime += by; };
function seekIn(box, e) { const r = box.getBoundingClientRect(); if (r.width) player.currentTime = (e.clientX - r.left) / r.width * player.duration; }
$('pp').addEventListener('click', toggle);
$('rw').addEventListener('click', () => jump(-15)); $('ff').addEventListener('click', () => jump(15));
const SPEEDS = [1, 1.25, 1.5, 2];
$('speed').addEventListener('click', () => { player.playbackRate = SPEEDS[(SPEEDS.indexOf(player.playbackRate) + 1) % SPEEDS.length]; $('speed').textContent = String(player.playbackRate).replace('.', ',') + '×'; });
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
  if (e.metaKey || e.ctrlKey || e.altKey || /^(INPUT|TEXTAREA)$/.test(e.target.tagName)) return;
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
  $('own-name').value = state.settings.own_name;
  $('backup').value = state.settings.backup_folder;
  const drives = await ask('drives').catch(() => []);
  $('drives').replaceChildren(...drives.filter((d) => d !== state.settings.backup_folder).map((folder) => {
    const b = el('button', 'gbtn', 'Usar ' + folder.split('/').slice(-2).join(' › '));
    b.addEventListener('click', () => save({ backup_folder: folder }));
    return b;
  }));
}
function drawAgendaSettings() {
  const { state: is, from, can_connect: can } = state.agenda, on = from === 'calendar' || is === 'unreachable';
  $('agenda-says').textContent = on ? 'Conectada, só para leitura.' : 'As reuniões de hoje vêm da página inicial do Meet, com a conta em que você entrou na aba Chamada. Não precisa configurar nada.';
  $('agenda-do').hidden = !on && is !== 'refused' && !can;
  $('agenda-do').textContent = on ? 'Desconectar' : 'Conectar';
}
$('agenda-do').addEventListener('click', async () => {
  const button = $('agenda-do'), on = button.textContent === 'Desconectar';
  button.disabled = true;
  if (!on) $('agenda-says').textContent = 'Responda no navegador que acabou de abrir.';
  try { state.agenda = await ask(on ? 'disconnect-agenda' : 'connect-agenda'); drawAgendaSettings(); } catch (e) {
    $('agenda-says').textContent = /no calendar/.test(String(e)) ? 'Falta o arquivo google-client.json na pasta do app. O README explica como criar.' : 'Não conectou. Tente de novo.';
  }
  button.disabled = false;
});
$('auto').addEventListener('click', () => save({ record_automatically: !state.settings.record_automatically }));
$('language').addEventListener('change', () => save({ caption_language: $('language').value }));
$('name-form').addEventListener('submit', (e) => { e.preventDefault(); save({ own_name: $('own-name').value.trim() }); });
$('backup-form').addEventListener('submit', (e) => { e.preventDefault(); save({ backup_folder: $('backup').value.trim() }); });
$('sign-out').addEventListener('click', async () => {
  $('sign-out').disabled = true;
  try { await ask('sign-out'); show('call', true); } catch (e) { say('Não saiu da conta', String(e)); }
  $('sign-out').disabled = false;
});

const [desk, windowState, settings] = await Promise.all([ask('state'), ask('window'), ask('settings')]);
state.settings = settings;
shape(windowState.wide, windowState.pad, windowState.seq);
if (desk.now?.kind === 'recording') setRec('recording', desk.now.since); else setRec(desk.now ? 'saving' : 'idle');
show(windowState.tab, true);
