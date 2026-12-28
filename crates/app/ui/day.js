// The day's meetings: on the home screen, on their own, and the next one alone in the call's tab.
import { absent, accountOf, book, canEnter, canRead, connect, isUnread, readAgain, signInAgain, titleOf } from './accounts.js';
import { ask } from './bridge.js';
import { t } from './language.js';
import { each, inTurn, options, put, redraw, toSettings, write } from './parts.js';
import { goesTo } from './sending.js';
import { $, avs, el, hour, ICON, isToday, listNames, span } from './words.js';

/** What the app last said of the day, and what these lists ask of the other screens. */
export const day = { agenda: null, recordingOf: () => undefined, records: () => true, open: () => {}, toCall: () => {} };

/** Asks for it again, draws it, and lets the other screens know. */
export const readDay = inTurn(async () => {
  try { day.agenda = await ask('agenda'); } catch (e) { day.agenda = { state: 'unreachable', why: String(e) }; }
  drawDay();
  document.dispatchEvent(new Event('day'));
});

/** The account whose window to sign in is open already, or one that needs it. */
const toSignIn = () => book.accounts.find(({ is }) => is === 'signing_in') ?? book.accounts.find(({ is }) => is === 'signed_out') ?? book.accounts[0];
/** Why there are no meetings to show, and what the user can do about it. */
const NO_DAY = {
  not_connected: [t('Connect your Google account, and the meetings of the day show up here.'), t('Connect'), connect],
  reading: [t('Looking for today’s meetings…')],
  waiting: [t('Today’s meetings are read after the call.')],
  signed_out: [t('Your account is signed out. After you sign in again, the meetings of the day show up here.'), t('Sign in again'), () => signInAgain(toSignIn())],
  no_answer: [t('Meet’s page did not answer. That does not mean that the day is free.'), t('Try again'), readAgain],
  none: [t('No meetings for today were found on Meet’s page.'), t('Check in Meet'), () => ask('meet-page').catch(() => {})],
  refused: [t('Google asks you to connect the calendar again.'), t('Open Settings'), () => toSettings('calendar-card')],
  unreachable: [t('The calendar did not answer. That does not mean that the day is free.'), t('Try again'), readDay],
  free: [t('No meetings today.')],
  over: [t('No more meetings today.')],
};
function reason(why) {
  const [text, act, help] = NO_DAY[why], row = el('div');
  row.append(el('p', 'quiet', text));
  if (act) {
    const line = el('div', 'line'), go = el('button', 'gbtn', act);
    go.addEventListener('click', () => help());
    line.append(go); row.append(line);
  }
  return { row, show: () => {} };
}

// ---- whose a meeting is
/** The account the user chose for a meeting that more than one has. */
const joinsAs = new Map();
const called = (meeting) => meeting.code ?? `${meeting.start} ${meeting.title}`;
const accountsOf = ({ ways = [] }) => ways.map((w) => accountOf(w.account)).filter((account) => account && account.is !== 'leaving');
/** Of the accounts that have it, the one it opens with. The one that was chosen may be gone. */
function joiner(meeting) {
  const all = accountsOf(meeting);
  return all.find(({ id }) => id === joinsAs.get(called(meeting))) ?? all.find(canEnter) ?? all[0];
}
function join(meeting) {
  const { code, ways = [] } = meeting, account = joiner(meeting)?.id;
  // By its card a meeting opens only on the page of the account whose card it is.
  const way = ways.find((w) => w.account === account) ?? ways[0];
  (code ? ask('open', { link: code, account: way?.account }) : ask('join', way)).then(() => day.toCall(), () => {});
}
/** What stands beside a meeting: nothing with one account, whose it is, or a choice while it can still be joined. */
function owners() {
  const as = el('select'), of = el('span');
  let meeting;
  as.setAttribute('aria-label', t('Account to join with'));
  as.addEventListener('change', () => joinsAs.set(called(meeting), Number(as.value)));
  return (now) => {
    meeting = now;
    const all = book.accounts.length > 1 ? accountsOf(meeting) : [];
    if (all.length < 2 || meeting.end <= Date.now()) { write(of, all.map(titleOf).join(', ')); return all.length ? [of] : []; }
    options(as, all.map((account) => [account.id, titleOf(account)]), joiner(meeting).id);
    return [as];
  };
}

// ---- the rows. Each is made once, and `show` puts in it what is so now.
const until = (meeting) => ({ end: hour(new Date(meeting.end)) });
/** One that is on or about to be, with the way in. */
function next() {
  const row = el('div', 'm nx'), time = el('time'), mid = el('div'), title = el('b'), wait = el('small'), whose = el('small'), goes = el('small'), to = el('span'), go = el('button', 'btn'), now = owners();
  let meeting, faces = el('span');
  go.innerHTML = ICON.call; go.append(t('Join'));
  go.addEventListener('click', () => join(meeting));
  goes.append(el('i', 'ring'), to);
  const show = (it) => {
    meeting = it;
    const minutes = Math.ceil((it.start - Date.now()) / 60000), opens = Boolean(it.code || it.ways?.some((w) => w.card)), channel = it.code && goesTo(it.code), of = now(it);
    write(time, hour(new Date(it.start))); write(title, it.title || t('Untitled'));
    write(wait, minutes > 0 ? t('In {wait}, until {end}', { wait: span(minutes * 60), ...until(it) }) : t('Now, until {end}', until(it)));
    write(to, channel ? t('Goes to {name}', channel) : t('Will be recorded'));
    faces = redraw(faces, avs(it.people, 4));
    put(whose, of);
    put(mid, [title, wait, ...(of.length ? [whose] : []), ...(opens && day.records() ? [goes] : [])]);
    put(row, [time, mid, faces, ...(opens ? [go] : [])]);
  };
  return { row, show };
}
/** One that is over, or later than the next. */
function another() {
  const row = el('div'), time = el('time'), mid = el('div'), title = el('b'), about = el('small'), who = el('span'), done = el('button', 'pill'), length = el('span'), now = owners();
  let recording, faces = el('span');
  done.innerHTML = ICON.play; done.append(length);
  done.addEventListener('click', () => day.open(recording));
  mid.append(title, about);
  const show = (it) => {
    recording = day.recordingOf(it);
    const of = now(it), people = it.people.length ? listNames(it.people) : t('Until {end}', until(it));
    row.className = it.end <= Date.now() ? 'm past' : 'm';
    write(time, hour(new Date(it.start))); write(title, it.title || t('Untitled'));
    write(who, of.some((one) => one.matches('span')) ? people + ' · ' : people);
    put(about, [who, ...of]);
    if (recording) write(length, t('Recorded, {length}', { length: span(recording.duration / 1000) }));
    else faces = redraw(faces, avs(it.people, 3));
    put(row, [time, mid, recording ? done : faces]);
  };
  return { row, show };
}

// ---- the lists
/** How long before it begins a meeting has its way in while another is on. Two accounts have them at the same time. */
const SOON_MS = 15 * 60_000;
const LISTS = [...document.querySelectorAll('.day')].map((box) => ({ box, rows: new Map(), under: new Map() }));
export function drawDay() {
  const { agenda } = day, now = Date.now(), ofMeet = agenda.from === 'meet';
  const meetings = (agenda.meetings ?? []).filter((m) => isToday(m.start)), left = meetings.filter((m) => m.end > now);
  const coming = left.filter((m) => m === left[0] || m.start <= now + SOON_MS);
  // What Meet showed on another day says nothing of this one.
  const why = ofMeet && !isToday(agenda.at) ? 'reading' : agenda.state === 'read' ? null : agenda.state;
  const key = (m) => JSON.stringify([coming.includes(m), m.start, m.code, m.title, m.ways?.[0]?.card]);
  // A calendar has all of one account, and nothing of the others.
  const mayMiss = agenda.state === 'read' && (ofMeet || book.accounts.length > 1);
  // While one is read for the first time today, an empty list says nothing.
  const looking = mayMiss && book.accounts.some((account) => account.is === 'reading' && isUnread(account));
  const nothing = looking ? 'reading' : meetings.length ? 'over' : ofMeet ? 'none' : 'free';
  for (const { box, rows, under } of LISTS) {
    const only = box.dataset.only === 'next', shown = only ? coming : meetings;
    const none = why ?? (shown.length ? null : nothing);
    const all = none ? each(rows, [none], (said) => said, reason) : each(rows, shown, key, (m) => (coming.includes(m) ? next() : another()));
    put(box, mayMiss && none !== 'reading' && (none || !only) ? [...all, ...absent(under)] : all);
  }
  const reading = book.accounts.some((account) => account.reading), later = book.accounts.some(({ is }) => is === 'waiting');
  const at = ofMeet && { hour: hour(new Date(agenda.at)) };
  write($('read-at'), reading ? t('looking for meetings…') : !at ? '' : later ? t('read at {hour}, and again after the call', at) : t('read at {hour}', at));
  $('read-now').disabled = reading;
  $('read-now').hidden = !reading && !book.accounts.some(canRead);
}
$('read-now').addEventListener('click', () => { readAgain(); if (day.agenda.from !== 'meet') readDay(); });
// A meeting comes nearer, and is over, without anybody saying so.
setInterval(() => { if (day.agenda) drawDay(); }, 30_000);
document.addEventListener('sending', () => { if (day.agenda) drawDay(); });
// What a list says goes with how the accounts are. A calendar is asked over the network, and does not change with them.
document.addEventListener('accounts', () => { if (day.agenda?.from === 'calendar') drawDay(); else if (day.agenda) readDay(); });
