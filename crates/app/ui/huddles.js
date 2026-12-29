// The huddles of Slack, which runs them in an app of its own. Kikimimi listens to it from the outside. Here is how that
// stands: what the user has to allow first, the model that writes down what was said, and the card in the settings that
// has both.
import { ask } from './bridge.js';
import { t } from './language.js';
import { inTurn, write } from './parts.js';
import { fill } from './video.js';
import { $, el, ICON, inWords, weight } from './words.js';

/** What the app last said of them, and what this card asks of the settings: whether the user wants them recorded. */
export const huddles = { known: false, can: false, slack: false, sound: 'unknown', microphone: 'unknown', names: 'unknown', words: { is: 'ready' }, wanted: () => true };

/** Reads it again, draws it, and lets the other screens know. */
export const readHuddles = inTurn(async () => {
  Object.assign(huddles, await ask('huddles'), { known: true });
  showHuddles();
});
export function showHuddles() {
  drawCard();
  document.dispatchEvent(new Event('huddles'));
}

// ---- what the other screens say of them
const CODE = 'slack-huddle';
export const isHuddle = ({ code }) => code === CODE;
/** The same of a recording that is not in the lists yet. */
export const isOfHuddle = (id) => id.endsWith(CODE);
/** Whether the app they run in is on this computer, and can be heard there. */
export const isHere = () => huddles.slack;
const isGiven = (need) => huddles[need] === 'given';
/** Whether nothing is left to allow. */
export const isSetUp = () => ['sound', 'microphone', 'names'].every(isGiven);
/** How it is, under Slack's name, and whether it goes wrong that way. */
export function huddlesAre() {
  if (!huddles.wanted()) return [t('Huddles are not recorded'), false];
  if (!isGiven('sound') || !isGiven('microphone')) return [t('Huddles are not set up yet'), false];
  if (!isGiven('names')) return [t('Huddles are recorded without names'), true];
  return huddles.words.is === 'failed' ? [t('Huddles are recorded, but not written down'), true] : [t('Huddles are recorded'), false];
}
/** What Slack has where an account has its face. */
export function huddleFace() {
  const face = el('span', 'av more');
  face.innerHTML = ICON.huddle;
  return face;
}
/** What the app is doing about the words of one that is over, in words and in hundredths. */
export function writing({ is, share }) {
  if (is === 'writing') return { says: t('Writing down what was said, {n}%', { n: share }), share };
  if (is === 'after_the_call') return { says: t('What was said waits for the call or huddle to end'), share };
  if (is === 'fetching') return { says: t('What was said waits for the speech model'), share: 0 };
  return is === 'waiting' ? { says: t('What was said is not written down yet'), share: 0 } : null;
}

// ---- the card
function drawCard() {
  const { known, can } = huddles, on = huddles.wanted(), ready = isSetUp();
  $('huddles-here').hidden = !isHere(); $('huddles-not').hidden = !known || isHere();
  write($('huddles-not'), can ? t('Slack’s app is not on this computer. A huddle in a browser is not recorded.') : t('For this the Mac needs macOS 14.2 or a newer one.'));
  $('huddles-on').setAttribute('aria-checked', String(on));
  $('huddles-steps').hidden = !on || ready; $('huddles-ready').hidden = !on || !ready;
  for (const step of $('huddles-steps').children) {
    const { need } = step.dataset, done = isGiven(need), allow = step.querySelector('button');
    step.classList.toggle('done', done);
    step.querySelector('[role=img]').hidden = !done; allow.hidden = done;
    write(allow, huddles[need] === 'refused' ? t('Open System Settings') : t('Allow'));
  }
  drawModel(on);
}
/** What writes them down is fetched once, and is said here until it is there. */
function drawModel(on) {
  const { is, share, why, megabytes } = huddles.words, left = { n: share, size: weight(megabytes * 1e6) };
  $('model').hidden = !on || is === 'ready';
  write($('model-t'), is === 'coming' ? t('Fetching the speech model, {n}%. Still to come: {size}.', left) : is === 'failed' ? t('The speech model could not be fetched. {why} The app tries again by itself.', { why: inWords(why) }) : t('The speech model is fetched once, by itself: {size}.', left));
  $('model').classList.toggle('bad', is === 'failed'); $('model-again').hidden = is !== 'failed';
  fill($('model-bar'), is === 'coming' ? share : null);
}
for (const step of $('huddles-steps').children) step.querySelector('button').addEventListener('click', () => { ask('allow-huddles', { need: step.dataset.need }).then(readHuddles, () => {}); });
$('model-again').addEventListener('click', () => { ask('fetch-again').catch(() => {}); });
// Whoever comes back from the System Settings may have changed something there, and macOS says nothing of an answer.
const LOOK_EVERY = 2000;
window.addEventListener('focus', () => { readHuddles(); });
setInterval(() => { if (document.body.dataset.tab === 'settings' && isHere() && !isSetUp()) readHuddles(); }, LOOK_EVERY);
