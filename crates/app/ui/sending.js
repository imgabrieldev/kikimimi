// Where recordings go: the channels, the meetings that repeat, and how each sending went.
import { ask } from './bridge.js';
import { isHuddle } from './huddles.js';
import { t } from './language.js';
import { each, inTurn, options, put, redraw, toSettings, twice, write } from './parts.js';
import { $, el, inWords, low, moment, onDay, together, two } from './words.js';

/** What the app last said of it. */
export const sending = { can_make: true, channels: [], meetings: [] };

/** Reads it again, draws it, and lets the other screens know. */
export const readSending = inTurn(async () => {
  Object.assign(sending, await ask('sending'));
  drawMeetings(); drawChannels(); drawForm(); drawDeliveries();
  document.dispatchEvent(new Event('sending'));
});

// ---- words
const SERVICE = { discord: 'Discord', slack: 'Slack' };
const nameOf = (c) => c.name + ' · ' + (c.team || SERVICE[c.service]);
const HELD = {
  too_short: t('Not sent automatically: the call lasted less than a minute.'),
  alone: t('Not sent automatically: only you were in the call.'),
  cancelled: t('You chose not to send it.'),
};
/** What is being done with a recording now, in words and in hundredths. Nothing, when it waits. */
export function doingNow({ doing, progress: { parts, posted } }) {
  if (doing?.making != null) return { says: t('Making the video, {n}%', { n: doing.making }), share: doing.making };
  if (doing?.after_the_call != null) return { says: t('The video waits for the call or huddle to end'), share: doing.after_the_call };
  if (doing?.posting == null) return null;
  const n = doing.posting, part = Math.min(posted + 1, parts);
  return { says: parts > 1 ? t('Sending file {part} of {parts}, {n}%', { part, parts, n }) : t('Sending, {n}%', { n }), share: n };
}
/** What arrived before it stopped stays in the channel, and only a person can take it out of there. */
function left({ parts, posted: n }) {
  if (!n) return '';
  return ' ' + (n > 1 ? t('{n} of {parts} files are already in the channel. To take them out, delete them there.', { n, parts }) : t('{n} of {parts} files is already in the channel. To take it out, delete it there.', { n, parts }));
}
/** How a sending is, and what the user can ask of it. */
function told(d) {
  const { state, progress } = d, there = left(progress);
  if (state.is === 'sent') {
    const when = moment(state.at), n = progress.parts;
    return [n > 1 ? t('Sent {when}, in {n} files.', { when, n }) : t('Sent {when}.', { when }), t('Send again')];
  }
  if (state.is === 'failed') return [t('Not sent. {why}', { why: inWords(state.why) }) + there, there ? t('Send the rest') : t('Try again')];
  if (state.is === 'held') return [HELD[state.why] + there, there ? t('Send the rest') : t('Send')];
  if (doingNow(d)) return [doingNow(d).says + '.', ''];
  return state.why ? [t('{why} The app tries again {when}.', { why: inWords(state.why), when: moment(state.from) }), t('Try now')] : [t('In line.'), ''];
}
const DAYS = [t('Monday'), t('Tuesday'), t('Wednesday'), t('Thursday'), t('Friday'), t('Saturday'), t('Sunday')];
function often({ rhythm: { every, days }, minute, days: held }) {
  const time = minute == null ? '' : two(Math.floor(minute / 60)) + ':' + two(minute % 60);
  if (every === 'day') return time ? t('Every weekday at {time}', { time }) : t('Every weekday');
  if (every === 'week') {
    const names = { days: together(days.map((d) => DAYS[d])), time };
    // In Portuguese the days of the week are feminine, and those of the weekend masculine.
    if (days[0] > 4) return time ? t('Every {days} at {time}|of the weekend', names) : t('Every {days}|of the weekend', names);
    return time ? t('Every {days} at {time}', names) : t('Every {days}', names);
  }
  return held > 1 ? t('No fixed day yet') : held ? t('Recorded once') : t('Not recorded yet');
}
const rhythm = (m) => often(m) + (m.days ? ' · ' + t('last one {day}', { day: onDay(new Date(m.last)) }) : '');

// ---- parts of a screen. Each is made once, and `show` puts in it what is so now.
/** Whether the transcript goes along. */
function words(change) {
  const box = el('button', 'switch'), isOn = () => box.getAttribute('aria-checked') === 'true', show = (on) => box.setAttribute('aria-checked', String(on));
  box.type = 'button'; box.setAttribute('role', 'switch');
  box.append(el('i'), t('With the transcript'));
  box.addEventListener('click', () => { show(!isOn()); change(isOn()); });
  return { box, isOn, show };
}
/** The channels to choose from. The last line goes where they are added. */
function picker(none, change) {
  const box = el('select');
  let chosen = '';
  box.addEventListener('change', () => {
    if (box.value === '+') { box.value = chosen; toSettings('channels-card'); return; }
    chosen = box.value;
    change(chosen);
  });
  const show = (label, to) => {
    chosen = to;
    box.setAttribute('aria-label', label);
    options(box, [...(none ? [['', none]] : []), ...sending.channels.map((c) => [c.id, nameOf(c)]), ['+', t('Add a channel…')]], to);
  };
  return { box, show };
}
const unsaved = (e) => t('That was not saved. {why}', { why: inWords({ said: e }) });
/** Where a meeting goes by itself. `tell` hears why a choice was not taken, and an empty text when it was. */
function rule(code, tell) {
  const choose = (channel, transcript) => ask('choose-channel', { code, channel: channel || null, transcript }).then(() => tell(''), (e) => tell(unsaved(e))).finally(readSending);
  const to = picker(t('Do not send'), (channel) => choose(channel, text.isOn())), text = words((on) => choose(to.box.value, on));
  const show = (title) => {
    const { channel, transcript } = sending.meetings.find((m) => m.code === code) ?? {};
    to.show(title ? t('Channel of {title}', { title }) : t('Channel of this meeting'), channel ?? '');
    text.show(transcript === true); text.box.hidden = !channel;
  };
  return { boxes: [to.box, text.box], show };
}

// ---- Meetings: the ones that repeat
const MISSED = {
  too_short: t('The last one was not sent: the call lasted less than a minute.'),
  alone: t('The last one was not sent: only you were in the call.'),
};
/** Why the last recording of a meeting is not in the channel the meeting goes to, when it is not the user who chose so. */
function missed({ channel, last_sent: last }) {
  const d = last?.deliveries.find((one) => one.channel === channel), { is, why } = d?.state ?? {};
  const says = is === 'failed' ? t('The last one was not sent. {why}', { why: inWords(why) }) : is === 'held' ? MISSED[why] : '';
  if (!says) return [];
  const line = el('small', 'bad', says + left(d.progress) + ' '), see = el('button', 'lk', t('See the recording'));
  see.dataset.rec = last.id;
  line.append(see);
  return [line];
}
const series = new Map();
function meeting({ code }) {
  const row = el('div', 'sr');
  let who = el('div'), refused = '';
  const goes = rule(code, (why) => { refused = why; });
  row.append(who, ...goes.boxes);
  const show = (m) => {
    const title = m.title || m.code, now = el('div');
    now.append(el('b', '', title), el('small', '', rhythm(m)), ...missed(m));
    if (refused) { const line = el('small', 'bad', refused); line.setAttribute('role', 'alert'); now.append(line); }
    who = redraw(who, now);
    goes.show(title);
  };
  return { row, show };
}
function drawMeetings() {
  put($('series'), each(series, sending.meetings, (m) => m.code, meeting));
  $('no-series').hidden = sending.meetings.length > 0;
}

// ---- Settings: the channels
const MB = 1024 * 1024;
const channels = new Map();
function drawChannels() {
  $('no-tool').hidden = $('no-sound').hidden = sending.can_make;
  put($('channels'), each(channels, sending.channels, (c) => c.id, channel));
}
function channel({ id, service }) {
  const row = el('div', 'ch'), who = el('div'), says = el('p', 'says'), test = el('button', 'gbtn', t('Test')), gone = el('button', 'gbtn', t('Remove'));
  let refused = false;
  const say = (text, bad) => { says.textContent = text; says.classList.toggle('bad', Boolean(bad)); refused = false; };
  /** What came of a change: why it was not taken, and nothing more of that when the next one is. */
  const tell = (why) => { if (why) { say(why, true); refused = true; } else if (refused) say(''); };
  says.setAttribute('role', 'status');
  test.addEventListener('click', async () => {
    test.disabled = true; say(t('Sending a test message…'));
    const why = await ask('test-channel', { id }).then((a) => a?.trouble, (e) => ({ said: e }));
    say(why ? inWords(why) : t('The test message is in the channel.'), why); test.disabled = false;
  });
  twice(gone, t('Remove it?'), () => ask('remove-channel', { id }).catch((e) => tell(unsaved(e))).finally(readSending));
  row.append(who, test, gone, says);
  return { row, say, show: service === 'slack' ? named(who) : described(who, id, tell) };
}
/** Slack says what a channel is called, and whose it is. */
function named(who) {
  const name = el('b'), about = el('small');
  who.append(name, about);
  return (c) => { write(name, c.name); write(about, ['Slack', c.team, c.private ? t('private') : ''].filter(Boolean).join(' · ')); };
}
/** Discord does not say the channel's name, nor what a boosted server takes. The user does. */
function described(who, id, tell) {
  const name = el('input'), size = el('select'), line = el('small', '', 'Discord · ' + t('files up to') + ' ');
  name.spellcheck = false; name.setAttribute('aria-label', t('Name of the channel'));
  size.title = t('A server with level 2 boosts takes 50 MB, and one with level 3 takes 100 MB');
  size.setAttribute('aria-label', t('Size of each file'));
  const describe = () => ask('describe-channel', { id, name: name.value, limit: Number(size.value) }).then(() => tell(''), (e) => tell(unsaved(e))).finally(readSending);
  name.addEventListener('change', describe); size.addEventListener('change', describe);
  line.append(size); who.append(name, line);
  return (c) => {
    // One that is being typed is not thrown away because something was read again.
    if (document.activeElement !== name) name.value = c.name;
    const sizes = [...new Set([20 * MB, 50 * MB, 100 * MB, c.limit])].sort((a, b) => a - b);
    options(size, sizes.map((limit) => [limit, Math.round(limit / MB) + ' MB']), c.limit);
  };
}

// ---- Settings: adding one
let offered = [], renewed = false;
const REFUSED = {
  discord: t('That address does not open a Discord webhook. It starts with https://discord.com/api/webhooks/ and has to be whole. Copy it again with Copy Webhook URL.'),
  slack: t('Slack did not take that token. Copy the Bot User OAuth Token, which starts with xoxb-.'),
};
function way(which) {
  $('discord-form').hidden = which !== 'discord'; $('slack-form').hidden = which !== 'slack'; $('pick').hidden = which !== 'pick';
  for (const e of document.querySelectorAll('.way .error')) e.hidden = true;
}
function wrong(form, text) { $(form + '-error').textContent = text; $(form + '-error').hidden = false; }
/** The channels a key opens, or what is wrong in its form. */
async function open(service, key) {
  const button = document.querySelector('#' + service + '-form [type=submit]');
  $(service + '-error').hidden = true; button.disabled = true;
  const { channels: opened, trouble } = await ask('open-channels', key ? { service, key } : { service }).catch((e) => ({ trouble: { said: e } }));
  button.disabled = false;
  if (!trouble) return opened;
  wrong(service, trouble.kind === 'refused' ? REFUSED[service] : trouble.kind === 'gone' ? t('That webhook is not there any more. Create another one in Discord.') : inWords(trouble));
  return null;
}
/** Adds a channel out of the `form` it was opened in, and what the user said of it. */
async function add(form, id, about) {
  try {
    await ask('add-channel', { id });
    if (about) await ask('describe-channel', { id, ...about });
  } catch (e) { wrong(form, unsaved(e)); return false; }
  // The user may have gone on to another form while the service answered.
  if (!$(form === 'pick' ? form : form + '-form').hidden) way('');
  await readSending();
  for (const [one, { say }] of channels) say(one === id ? t('Added. In Meetings, choose which meetings go to it.') : '');
  return true;
}
$('add-discord').addEventListener('click', () => { way('discord'); $('webhook').focus(); });
$('add-slack').addEventListener('click', async () => {
  if (!sending.channels.some((c) => c.service === 'slack')) { way('slack'); $('token').focus(); return; }
  // A workspace that is here already needs no other token.
  way('pick'); offered = []; $('pick-q').value = ''; $('pick-list').replaceChildren(); $('pick-more').textContent = t('Reading the channels…');
  const opened = await open('slack');
  if ($('pick').hidden) return;
  if (opened) { offer(opened, false); return; }
  way('slack'); $('slack-error').hidden = false; $('token').focus();
});
$('other-slack').addEventListener('click', () => { way('slack'); $('token').focus(); });
for (const b of document.querySelectorAll('[data-page]')) b.addEventListener('click', () => { ask('page-for-key', { service: b.dataset.page }).catch(() => {}); });
$('discord-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const opened = await open('discord', $('webhook').value.trim() || '-'), name = $('webhook-name').value.trim();
  if (!opened) return;
  const [{ id, limit }] = opened;
  // One that is here already keeps the size that the user chose for it.
  const about = name && { name, limit: sending.channels.find((c) => c.id === id)?.limit ?? limit };
  if (await add('discord', id, about)) $('webhook').value = $('webhook-name').value = '';
});
$('slack-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const opened = await open('slack', $('token').value.trim() || '-');
  if (!opened) return;
  $('token').value = '';
  if (!$('slack-form').hidden) offer(opened, true);
});
/** Shows the channels a key opened. A key just pasted is from now on the key of the ones that were here already. */
function offer(opened, pasted) { offered = opened; renewed = pasted; way('pick'); $('pick-q').value = ''; drawOffered(); $('pick-q').focus(); }
const MOST = 8;
function drawOffered() {
  const q = low($('pick-q').value.trim().replace(/^#/, '')), hits = offered.filter((c) => low(c.name).includes(q));
  $('pick-list').replaceChildren(...hits.slice(0, MOST).map((c) => {
    const b = el('button', 'pk'), here = sending.channels.some((one) => one.id === c.id);
    b.type = 'button'; b.disabled = here;
    const known = !here ? '' : renewed ? t('already added, with its new key') : t('already added');
    b.append(el('b', '', c.name), el('small', '', [c.private ? t('private') : '', known].filter(Boolean).join(' · ')));
    b.addEventListener('click', () => add('pick', c.id));
    return b;
  }));
  $('pick-more').textContent = hits.length > MOST ? t('And {n} more. Type the name to find it.', { n: hits.length - MOST }) : hits.length ? '' : t('No channel by that name.');
}
$('pick-q').addEventListener('input', drawOffered);
$('pick').addEventListener('submit', (e) => e.preventDefault());

// ---- one recording: how it was sent, and sending it
/** The recording in sight, what the user picked for it (`to`, `text`), the parts that ask for that (`form`), and what its rows were drawn for (`rows`). */
let post = null;
/** Shows how a recording was sent, when it was. One that is in sight and is read again keeps what the user picked for it. */
export function openPost(item, deliveries, hasLines) {
  if (post?.item === item) Object.assign(post, { deliveries, hasLines });
  else {
    post = { item, deliveries, hasLines, to: '', text: null, form: form(item.code), rows: '' };
    $('post').hidden = $('post-error').hidden = true;
  }
  if (deliveries.length) $('post').hidden = false;
  drawForm(); drawDeliveries();
}
export function closePost() { post = null; }
export function hearPost({ id, deliveries }) {
  if (post?.item.id !== id) return;
  post.deliveries = deliveries;
  if (deliveries.length) $('post').hidden = false;
  drawDeliveries();
}
function send(channel, transcript) {
  $('post-error').hidden = true;
  return ask('send', { id: post.item.id, channel, transcript }).catch((e) => wrong('post', t('Not sent. {why}', { why: inWords({ said: e }) })));
}
function drawDeliveries() {
  if (!post) return;
  const all = post.deliveries.map((d) => { const [says, again] = told(d); return { d, says, again: sending.channels.some((c) => c.id === d.channel) && again }; });
  const rows = JSON.stringify(all.map(({ d, again }) => [d.channel, d.name, d.transcript, d.state.is, again]));
  // It is told many times a minute how far a sending is. A button that is made anew each time cannot be clicked.
  if (rows === post.rows) all.forEach(({ says }, i) => write($('post-list').children[i].querySelector('small'), says));
  else {
    const focused = [...$('post-list').children].findIndex((row) => row.contains(document.activeElement));
    $('post-list').replaceChildren(...all.map(({ d, says, again }) => {
      const row = el('div', 'dl'), who = el('div');
      who.append(el('b', '', d.name), el('small', d.state.is === 'failed' ? 'bad' : '', says));
      row.append(who);
      if (again) { const b = el('button', 'gbtn', again); b.addEventListener('click', () => send(d.channel, d.transcript)); row.append(b); }
      if (d.state.is === 'waiting') { const b = el('button', 'gbtn', t('Do not send')); b.addEventListener('click', () => ask('hold', { id: post.item.id, channel: d.channel })); row.append(b); }
      return row;
    }));
    // The keyboard stays in the row, and does not fall to the page, where a space plays the recording.
    $('post-list').children[focused]?.querySelector('button')?.focus();
  }
  post.rows = rows;
  $('post-stay').hidden = !post.deliveries.some((d) => d.state.is === 'waiting');
}
/** Made for each recording that is opened, so that nothing of the one before stays in it. */
function form(code) {
  const to = picker('', (id) => { post.to = id; }), text = words((on) => { post.text = on; }), go = el('button', 'btn', t('Send')), when = el('span');
  const goes = rule(code, (why) => { if (why) wrong('post', why); else $('post-error').hidden = true; });
  go.addEventListener('click', () => send(post.to, post.text));
  $('post-now').replaceChildren(to.box, text.box, go);
  $('post-then').replaceChildren(when, ...goes.boxes);
  return { to, text, when, goes };
}
function drawForm() {
  if (!post) return;
  const { item, hasLines, form: { to, text, when, goes } } = post, always = sending.meetings.find((m) => m.code === item.code && m.channel);
  const any = sending.channels.length > 0;
  $('post-none').hidden = any; $('post-now').hidden = !any;
  // Nothing tells which huddle is held again.
  $('post-then').hidden = !any || isHuddle(item);
  if (!any) return;
  // What is in sight does not change by itself: the button beside it would send something else.
  if (!sending.channels.some((c) => c.id === post.to)) post.to = always?.channel ?? sending.channels[0].id;
  post.text ??= hasLines && always?.transcript === true;
  to.show(t('Channel'), post.to); text.show(post.text);
  text.box.disabled = !hasLines; text.box.title = hasLines ? '' : t('This recording has no transcript');
  write(when, t('When {title} is recorded again:', { title: item.title || t('this meeting') })); goes.show(item.title);
}
$('send').addEventListener('click', () => {
  $('post').hidden = false;
  $('post').scrollIntoView({ block: 'nearest' });
  // Not on a button of the rows above: a space would send it once more, or cancel it.
  $($('post-none').hidden ? 'post-now' : 'post-none').querySelector('select, button').focus();
});
$('post-none').querySelector('button').addEventListener('click', () => toSettings('channels-card'));
export const goesTo = (code) => { const { channel } = sending.meetings.find((m) => m.code === code) ?? {}; return sending.channels.find((c) => c.id === channel); };
