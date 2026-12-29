// The accounts whose meetings the app reads by itself: in the sidebar, in Settings, and on the screen that the call's tab
// has while no call is in it.
import { ask } from './bridge.js';
import { huddleFace, huddles, huddlesAre, isHere, isSetUp } from './huddles.js';
import { t } from './language.js';
import { each, inTurn, options, put, redraw, toSettings, toTab, twice, write } from './parts.js';
import { sending } from './sending.js';
import { $, av, el, inWords, isToday, moment } from './words.js';

/** What the app last said of them. */
export const book = { accounts: [], signing_in: null, waits_for: null, call: null };

/** Reads them again, draws them, and lets the other screens know. */
export const readAccounts = inTurn(async () => {
  const waited = book.waits_for !== null;
  Object.assign(book, await ask('accounts'));
  drawAccounts();
  // Somebody signed in for a call, which opens now. By then they may have gone to another tab.
  if (waited && book.waits_for === null && book.call) toTab('call');
  document.dispatchEvent(new Event('accounts'));
});

// ---- words
const SERVICE = { google: 'Google' };
/** What tells an account from the others. Two of them may have the same name. */
export const titleOf = (account) => account.address || account.name || t('Google account');
export const accountOf = (id) => book.accounts.find((account) => account.id === id);
const IS = {
  leaving: t('Signing out…'),
  signing_in: t('Waiting for you to sign in…'),
  signed_out: t('Signed out'),
  silent: t('It did not answer'),
};
/** Whether its last reading came to nothing. */
const isAbsent = ({ is }) => is === 'signed_out' || is === 'silent';
/** Whether what it has today is not known yet. */
export const isUnread = ({ read_at }) => !read_at || !isToday(read_at);
/** Whether it would be read at once if somebody asked. */
export const canRead = (account) => account.is === 'connected' || isAbsent(account);
/** Whether a call or a meeting can be opened with it at once. */
export const canEnter = ({ is }) => is !== 'signed_out' && is !== 'signing_in' && is !== 'leaving';
const say = (...said) => document.dispatchEvent(Object.assign(new Event('trouble'), { said }));

// ---- what can be asked of them
const signIn = (what, data) => ask(what, data).catch(() => say(t('The window to sign in did not open'), t('Try again.')));
export const connect = () => signIn('connect-account');
export const signInAgain = (account) => signIn('sign-in', { account: account.id });
export const readAgain = () => ask('read-accounts').catch(() => {});
const remove = (id) => ask('remove-account', { account: id }).catch((e) => say(t('It was not removed'), inWords({ said: e })));
/** What the user can do about one. */
const HELP = {
  signing_in: [t('Show the window'), signInAgain],
  signed_out: [t('Sign in again'), signInAgain],
  silent: [t('Try again'), readAgain],
};
function helps(id, looks) {
  const button = el('button', looks);
  button.addEventListener('click', () => { const account = accountOf(id); HELP[account.is]?.[1](account); });
  return { button, show: ({ is, reading }) => { button.hidden = !HELP[is]; button.disabled = is === 'silent' && reading; write(button, HELP[is]?.[0] ?? ''); } };
}
const notYet = (of) => t('{account} was not read yet, and its meetings may be missing here.', of);
const MISSING = {
  signed_out: (of) => t('{account} is signed out, and its meetings may be missing here.', of),
  signing_in: (of) => t('{account} is waiting for you to sign in, and its meetings may be missing here.', of),
  silent: (of) => t('{account} did not answer, and its meetings may be missing here.', of),
  waiting: (of) => t('{account} is read after the call, and its meetings may be missing here.', of),
  reading: notYet,
  connected: notYet,
};
/** Whether its meetings may be missing. What was read earlier today is shown until there is something newer. */
const isMissing = (account) => isAbsent(account) || account.is === 'signing_in' || (account.is !== 'leaving' && isUnread(account));
/** A line for each account whose meetings may be missing from a list. */
export const absent = (rows) => each(rows, book.accounts.filter(isMissing), (account) => account.id, ({ id }) => {
  const row = el('p', 'foot'), says = el('span'), help = helps(id, 'lk');
  row.append(says, ' ', help.button);
  return { row, show: (account) => {
    write(says, MISSING[account.is]({ account: titleOf(account) }));
    help.show(account);
  } };
});

// ---- the rows. Each is made once, and `show` puts in it what is so now.
/** A face, a name, and how it is. */
function whose(row, who) {
  const name = el('b'), is = el('small');
  let face = el('span');
  who.append(name, is); row.append(face, who);
  return (looks, called, says, bad) => {
    face = redraw(face, looks);
    write(name, called); write(is, says); is.classList.toggle('bad', bad);
  };
}
const beside = new Map(), kept = new Map(), teams = new Map();
/** In the sidebar. */
function side() {
  const row = el('button', 'ac'), tell = whose(row, el('span'));
  row.addEventListener('click', () => toSettings('accounts-card'));
  return { row, show: (account) => {
    const title = titleOf(account);
    row.title = title;
    tell(av(title), account.name || title, IS[account.is] ?? (account.address || SERVICE[account.service]), isAbsent(account));
  } };
}
/** In Settings. */
function inSettings({ id }) {
  const row = el('div', 'acc'), tell = whose(row, el('div')), help = helps(id, 'gbtn'), gone = el('button', 'gbtn', t('Remove')), both = el('span', 'line');
  twice(gone, t('Remove it?'), () => remove(id));
  both.append(help.button, gone); row.append(both);
  return { row, show: (account) => {
    const { is, address, name, read_at, reading } = account, title = titleOf(account);
    const read = read_at ? t('meetings read {when}', { when: moment(read_at) }) : is === 'waiting' ? t('its meetings are read after the call') : '';
    const says = is === 'reading' || (is === 'silent' && reading) ? t('looking for meetings…') : isAbsent(account) ? [IS[is], read].filter(Boolean).join(' · ') : IS[is] ?? read;
    tell(av(title), name || title, [name ? address : '', says].filter(Boolean).join(' · '), isAbsent(account));
    help.show(account); gone.hidden = is === 'leaving';
  } };
}
/** The workspaces that recordings are sent to stand there too. */
function workspaces() {
  const names = new Map();
  for (const { service, team, name } of sending.channels) if (service === 'slack') names.set(team, [...(names.get(team) ?? []), name]);
  return each(teams, [...names], ([team]) => team, () => {
    const row = el('div', 'acc'), tell = whose(row, el('div')), see = el('button', 'gbtn', t('See the channels'));
    see.addEventListener('click', () => toSettings('channels-card'));
    row.append(see);
    return { row, show: ([team, channels]) => tell(av(team || 'Slack'), team || 'Slack', ['Slack', channels.join(', '), t('for sending recordings')].join(' · '), false) };
  });
}
// Slack stands with them where its app is, and is none of them: nobody signs in to it here. Its rows go to where its huddles
// are set up. Who wants none recorded has it in Settings alone.
const slackBeside = el('button', 'ac slack'), slackKept = el('div', 'acc slack'), setUp = el('button', 'gbtn');
const slackRows = [whose(slackBeside, el('span')), whose(slackKept, el('div'))];
slackKept.append(setUp);
for (const b of [slackBeside, setUp]) b.addEventListener('click', () => toSettings('huddles-card'));
function drawSlack() {
  for (const tell of slackRows) tell(huddleFace(), 'Slack', ...huddlesAre());
  write(setUp, isSetUp() ? t('See how it is') : t('Set up'));
  write($('connect-slack'), isHere() ? huddlesAre()[0] : huddles.can ? t('Its app is not on this computer') : t('For this the Mac needs macOS 14.2 or a newer one.'));
}

// ---- the call's tab, while Meet's page is not in it
/** The account the user picked there. */
let picked = null;
function drawCall() {
  const { call, waits_for, accounts } = book, waiting = waits_for !== null, opening = call !== null && !call.shown, as = $('call-as');
  document.body.classList.toggle('onpage', call?.shown === true);
  $('call-now').hidden = !waiting && !opening;
  write($('call-says'), waiting ? t('What you opened comes up by itself as soon as you sign in.') : opening ? t('Opening the meeting…') : '');
  $('call-in').hidden = !waiting;
  // Whoever opened the wrong meeting opens another one from the meetings: here Meet's page has all the room.
  const room = document.querySelector(call?.shown ? '#agenda .grid' : '#call .grid');
  if ($('join').parentElement !== room) room.append($('join'));
  const some = accounts.filter(({ is }) => is !== 'leaving'), now = some.find(({ id }) => id === picked) ?? some.find(canEnter) ?? some[0];
  options(as, some.map((account) => [account.id, t('With {account}', { account: titleOf(account) })]), now?.id ?? '');
  as.hidden = some.length < 2;
  // It leaves the screens a strip of this tab, and a window of theirs would stand in that.
  if (call?.shown && document.body.dataset.tab === 'call') picker.close();
}
/** The account that what is opened there opens with. */
export const chosen = () => Number($('call-as').value) || null;
$('call-as').addEventListener('change', () => { picked = chosen(); });

// ---- the window in which the user picks what to connect
const picker = $('connect');
/** Whether somebody is signing in to an account that is not in the list yet. */
const isSigningIn = () => book.signing_in !== null && !accountOf(book.signing_in);
function pick() {
  // Who is signing in already gets that window, and is not asked again to what.
  if (isSigningIn()) return connect();
  // Meet's page would be in front of it.
  if (document.body.dataset.tab === 'call' && book.call?.shown) toSettings('accounts-card');
  picker.showModal();
}
const PICKED = { google: connect, slack: () => toSettings('huddles-card') };
for (const kind of picker.querySelectorAll('.kind')) {
  const { kind: what } = kind.dataset;
  // Colours are for people, and there are ten of them.
  kind.prepend(what === 'slack' ? huddleFace() : el('span', 'av more', kind.querySelector('b').textContent[0]));
  if (what) kind.addEventListener('click', () => { picker.close(); PICKED[what](); });
}
$('connect-no').addEventListener('click', () => picker.close());
// What is in it fills it, so this is a click beside it. The second of a double click on the button that opens it is one too.
picker.addEventListener('click', (e) => { if (e.target === picker && e.detail < 2) picker.close(); });

function drawAccounts() {
  drawSlack();
  put($('side'), [...each(beside, book.accounts, (account) => account.id, side), ...(isHere() && huddles.wanted() ? [slackBeside] : [])]);
  put($('accounts'), [...each(kept, book.accounts, (account) => account.id, inSettings), ...(isHere() ? [slackKept] : []), ...workspaces()]);
  for (const b of document.querySelectorAll('[data-connect]')) b.lastChild.data = isSigningIn() ? t('Waiting for you to sign in…') : t('Connect an account');
  drawCall();
}
document.addEventListener('sending', drawAccounts);
document.addEventListener('huddles', drawAccounts);
for (const b of document.querySelectorAll('[data-connect]')) b.addEventListener('click', pick);
$('call-in').addEventListener('click', () => { const account = accountOf(book.waits_for); if (account) signInAgain(account); else connect(); });
