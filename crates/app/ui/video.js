// The one video of each recording: how far it is, and its way to Downloads.
//
// How the video is comes from the app, in `item.video`. What the user asked of it is in `item.copy`: `wanted` as soon as
// it is made, `saving`, `there` with its path, or `failed` with the reason.
//
// This page opens anew with the app, and in another language. What is wanted is kept beside it until then.
import { ask } from './bridge.js';
import { t } from './language.js';
import { write } from './parts.js';
import { $, ICON, inWords } from './words.js';

const WANTED = 'wanted in Downloads';
const wanted = () => new Set(JSON.parse(window.localStorage.getItem(WANTED) ?? '[]'));
const keep = (ids) => window.localStorage.setItem(WANTED, JSON.stringify([...ids]));
function want(item) { item.copy = { is: 'wanted' }; keep(wanted().add(item.id)); }
/** For a recording that this page did not have yet. Its video may have been made while no page was there to hear it. */
export function remember(item) {
  if (!wanted().has(item.id)) return;
  item.copy = { is: 'wanted' };
  if (item.video.is === 'ready') save(item);
}

const isBusy = ({ is }) => is === 'waiting' || is === 'making' || is === 'after_the_call';
/** Has the screens draw a recording again. What is `said` they say for a while beside the button that records. */
const changed = (item, ...said) => document.dispatchEvent(Object.assign(new Event('video'), { item, said }));

/** What the app is doing with a video, in words and in hundredths. */
export function filming({ is, share }) {
  if (is === 'making') return { says: t('Making the video, {n}%', { n: share }), share };
  if (is === 'after_the_call') return { says: t('The video waits for the call or huddle to end'), share };
  return is === 'waiting' ? { says: t('The video is in line'), share: 0 } : null;
}
/** Shows a bar with that many hundredths of it full. Without a number there is no bar. */
export function fill(bar, share) {
  bar.hidden = share == null;
  bar.setAttribute('aria-valuenow', String(share ?? 0));
  bar.firstElementChild.style.width = (share ?? 0) + '%';
}

/** The app says how a video is now. */
export function hearVideo(item, video) {
  const before = item.video.is;
  item.video = video;
  if (video.is === 'ready' && item.copy?.is === 'wanted') save(item);
  else if (video.is === 'ready' && before !== 'ready') changed(item, t('The video is ready'), '');
  else if (video.is === 'failed') changed(item, t('The video was not made'), inWords(video.why));
  else changed(item);
}
async function make(item) {
  changed(item);
  const video = await ask('make-video', { id: item.id }).catch((e) => ({ is: 'failed', why: { said: e } }));
  // That it waits, and how far it is, was told meanwhile.
  if (!isBusy(video)) hearVideo(item, video);
}

const nameOf = ({ path }) => path.split('/').at(-1);
async function save(item) {
  const left = wanted();
  left.delete(item.id);
  keep(left);
  item.copy = { is: 'saving' };
  changed(item);
  try {
    item.copy = { is: 'there', ...(await ask('download', { id: item.id })) };
    changed(item, t('Saved in Downloads'), nameOf(item.copy));
  } catch (e) {
    // Somebody took it out of the app's folder since this page heard of it. It can be made again.
    if (/is not there/.test(e)) { item.video = { is: 'none' }; want(item); await make(item); return; }
    item.copy = { is: 'failed', why: inWords({ said: e }) };
    changed(item, t('It could not be saved in Downloads'), item.copy.why);
  }
}
/** Saves the video in Downloads, now or when it is made. One that is there is shown in its folder. */
export async function take(item) {
  if (item.copy?.is === 'there' && (await ask('show-download', { path: item.copy.path }).then(() => true, () => false))) return;
  // Or it was there, and somebody moved it since.
  want(item);
  await (item.video.is === 'ready' ? save(item) : make(item));
}
export const tryAgain = (item) => (item.copy?.is === 'failed' ? save(item) : make(item));

export function paintTake(button, { video, copy }) {
  const there = copy?.is === 'there', waits = copy?.is === 'saving' || (copy?.is === 'wanted' && isBusy(video)), text = button.querySelector('span');
  // How far a video is comes many times. An icon or a word that is made anew each time cannot be clicked.
  if (button.dataset.there !== String(there)) {
    button.dataset.there = String(there);
    button.querySelector('svg')?.remove();
    button.insertAdjacentHTML('afterbegin', there ? ICON.done : ICON.down);
  }
  button.disabled = waits;
  button.title = there ? t('Saved in Downloads: {name}', { name: nameOf(copy) }) : waits ? t('It goes to Downloads when it is ready.') : t('Download the video');
  if (text) write(text, there ? t('Show in Finder') : t('Download'));
}
/** The line under the title of the recording in sight: how far its video is, or why it is not there. */
export function drawFilm(item) {
  const { video, copy } = item, now = filming(video);
  const wrong = copy?.is === 'failed' ? t('The video could not be saved in Downloads. {why}', copy) : video.is === 'failed' ? t('The video was not made. {why}', { why: inWords(video.why) }) : '';
  $('film').hidden = !now && !wrong;
  $('film-t').textContent = wrong || [now?.says, now && copy?.is === 'wanted' && t('It goes to Downloads when it is ready.')].filter(Boolean).join('. ');
  $('film').classList.toggle('bad', wrong !== '');
  $('film-again').hidden = wrong === '';
  fill($('film-bar'), wrong ? null : now?.share);
  paintTake($('download'), item);
}
