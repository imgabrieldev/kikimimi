// A newer version of the app: the window that says it when the app opens, the line beside the screens, and the card in the
// settings. The app looks for one, fetches it and puts it in place. Here is how far that is, and what the user says to it.
import { ask } from './bridge.js';
import { t } from './language.js';
import { inTurn, write } from './parts.js';
import { fill } from './video.js';
import { $, inWords } from './words.js';

/** What the app last said of it, and what the card asks of the settings: whether the app may do it by itself. */
export const updates = { mine: '', can: false, only_tells: false, newest: null, how: { is: 'unknown' }, window: false, asked: false, by_itself: false, came: null, wanted: () => true };
const win = $('update');
/** The user wants to see how it goes, or has read what the window says. */
let looks = false, read = false;
/** Whether the app was told that its window is seen. The time to say no counts from then. */
let isSeen = false;

export const readUpdates = inTurn(async () => {
  const before = updates.window;
  Object.assign(updates, await ask('updates'));
  // The app was opened once more since somebody read it.
  if (updates.window && !before) read = false;
  showUpdates();
});
export function showUpdates() {
  drawWindow(); tellWhetherSeen(); drawLine(); drawCard();
}

// ---- in words
const isOf = (what) => updates.how.is === what;
const isHere = () => t('Kikimimi {version} is here', { version: updates.newest });
const WAITS = {
  call: t('It waits for the call or the huddle to end.'),
  recordings: t('It waits until your recordings are ready.'),
  text: t('It waits until you have saved what you typed.'),
  meeting: t('It waits, because a meeting is about to begin.'),
};
const waits = () => WAITS[updates.how.for];
/** Whether it waits only for as long as the user does not ask for it. */
const isTheirs = () => isOf('waiting') && (updates.how.for === 'text' || updates.how.for === 'meeting');
/** Why it did not work, and what comes next. */
const FAULTS = {
  offline: t('There is no connection.'),
  busy: t('GitHub asked to wait.'),
  disk_full: t('There is no room on the disk for the new version.'),
  wrong_file: t('What came is not the new version.'),
};
const LAST = {
  not_signed: t('The new version could not be signed on this Mac, and macOS would ask for everything again. Install it as the guide says.'),
  not_allowed: t('macOS does not let Kikimimi change what is in Applications. Allow it in System Settings, App Management, and click Update.'),
};
function fault() {
  const { at, why } = updates.how;
  if (LAST[why.kind]) return LAST[why.kind];
  // Looking goes on whatever the user chose. What they asked for, they ask for again.
  const goesOn = at === 'looking' || (at === 'fetching' && updates.by_itself);
  return (FAULTS[why.kind] ?? inWords(why)) + ' ' + (goesOn ? t('The app tries again by itself.') : t('Click Update to try again.'));
}
/** What is wrong, or nothing. */
function trouble() {
  if (isOf('failed')) return fault();
  return updates.only_tells && updates.newest !== null ? t('Kikimimi cannot change what is in Applications. Ask whoever installed it to update it, or install it again as the guide says.') : '';
}

// ---- the window
/** Whether there is something to say in front of everything else. Where Meet's page is, only a strip of these screens is left, and what the user has just opened is not covered. */
function isToSee() {
  const { tab } = document.body.dataset, isBehindMeet = tab === 'call' && document.body.classList.contains('onpage');
  const isInTheWay = isBehindMeet || document.querySelector('dialog[open]:not(#update)') !== null;
  return updates.newest !== null && ((updates.window && !read) || looks) && !isInTheWay;
}
document.addEventListener('close', ({ target }) => { if (target !== win) showUpdates(); }, true);
function tellWhetherSeen() {
  const on = win.open && updates.window;
  if (on === isSeen) return;
  isSeen = on;
  ask('update-seen', { on }).catch(() => {});
}
function drawWindow() {
  const { how, asked, by_itself, only_tells } = updates, bad = trouble();
  if (!isToSee()) return win.close();
  write($('update-t'), isHere());
  const says = isOf('coming') ? t('Downloading it, {n}%.', { n: how.share }) : isOf('waiting') ? waits() : isOf('placing') || (isOf('ready') && (asked || by_itself)) ? t('Kikimimi closes in a moment and opens again.') : '';
  const goes = by_itself && !asked && !isOf('placing');
  write($('update-says'), [goes && !bad ? t('It updates and opens again by itself.') : '', says].filter(Boolean).join(' ') || t('It takes a moment, and Kikimimi opens again by itself.'));
  $('update-says').hidden = bad !== '';
  $('update-bad').hidden = !bad; write($('update-bad'), bad);
  fill($('update-bar'), isOf('coming') ? how.share : null);
  $('update-allow').hidden = !isOf('failed') || how.why.kind !== 'not_allowed';
  $('update-do').hidden = asked || only_tells || isOf('placing') || (by_itself && !bad && !isTheirs());
  // Nothing can be put off that is being done.
  $('update-no').hidden = only_tells || isOf('placing');
  $('update-ok').hidden = !only_tells && (!asked || !isOf('waiting'));
  if (!win.open) win.showModal();
}
function now() {
  looks = true;
  ask('update-now').then(readUpdates, () => {});
}
function notNow() {
  close();
  ask('not-now').then(readUpdates, () => {});
}
/** It goes on without the window. */
function close() { looks = false; read = true; showUpdates(); }
$('update-no').addEventListener('click', notNow);
$('update-ok').addEventListener('click', close);
// The key that closes a window says no as the button does. What the user asked for they do not take back with it.
win.addEventListener('cancel', (e) => { e.preventDefault(); if (updates.asked || isOf('placing')) close(); else notNow(); });

// ---- the line beside the screens
function drawLine() {
  const { newest, how, asked } = updates, isGoing = asked || isOf('placing');
  $('news').hidden = newest === null || win.open;
  $('news').classList.toggle('going', isGoing);
  $('news-do').hidden = isGoing;
  if (newest !== null) write($('news-t'), isGoing && isOf('coming') ? t('Kikimimi {version}: {n}%', { version: newest, n: how.share }) : isHere());
  write($('news-s'), isGoing && isOf('waiting') ? waits() : '');
  $('news').title = $('news-t').textContent;
}

// ---- the card in the settings
function inCard() {
  const { newest, how, by_itself } = updates, version = { version: newest, n: how.share };
  switch (how.is) {
    case 'looking': return t('Looking for a newer one…');
    case 'newest': return t('This is the newest version.');
    case 'coming': return t('Kikimimi {version} is being downloaded, {n}%.', version);
    case 'waiting': return isHere() + '. ' + waits();
    case 'ready': return by_itself ? t('Kikimimi {version} is ready. It takes the place of this one when nobody uses the Mac, or the next time you open the app.', version) : isHere() + '.';
    default: return newest === null ? '' : isHere() + '.';
  }
}
function drawCard() {
  const { mine, can, only_tells, newest, asked } = updates, bad = trouble();
  write($('updates-mine'), mine && t('This is Kikimimi {version}.', { version: mine }));
  $('updates-can').hidden = !can;
  write($('updates-says'), inCard());
  $('updates-bad').hidden = !bad; write($('updates-bad'), bad);
  $('updates-allow').hidden = !isOf('failed') || updates.how.why.kind !== 'not_allowed';
  $('updates-do').hidden = newest === null || asked || only_tells || isOf('placing');
  $('updates-on').hidden = $('updates-when').hidden = only_tells;
  $('updates-look').disabled = isOf('looking');
  $('updates-on').setAttribute('aria-checked', String(updates.wanted()));
}
$('updates-look').addEventListener('click', () => { ask('look-for-updates').then(readUpdates, () => {}); });
for (const id of ['update-do', 'news-do', 'updates-do']) $(id).addEventListener('click', now);
for (const id of ['update-new', 'updates-new']) $(id).addEventListener('click', () => { ask('what-is-new').catch(() => {}); });
for (const id of ['update-allow', 'updates-allow']) $(id).addEventListener('click', () => { ask('allow-updates').catch(() => {}); });

/** What came of the last update, for whoever sees it: once, and not while the window is closed. */
export function whatCame() {
  const { came } = updates;
  if (came === null || document.visibilityState !== 'visible') return null;
  updates.came = null;
  ask('seen-update').catch(() => {});
  return came.is === 'updated' ? t('Kikimimi was updated to {version}.', came) : t('Kikimimi {version} did not start, and this one is back.', came);
}
