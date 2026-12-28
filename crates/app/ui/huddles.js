// The huddles of Slack, which runs them in an app of its own, where this one hears nothing. hex, a free app, records
// them by itself, and each one is brought in from there. Here is how that stands, and the card in the settings for it.
import { ask } from './bridge.js';
import { many, t } from './language.js';
import { inTurn, write } from './parts.js';
import { $, el, ICON, inWords } from './words.js';

/** What the app last said of them, and what this card asks of the settings: whether the user wants them here. */
export const huddles = { known: false, there: false, open: true, records: false, ends: false, stuck: 0, failed: 0, why: null, wanted: () => true };

/** Reads it again, draws it, and lets the other screens know. An app that does not know the question has none. */
export const readHuddles = inTurn(async () => {
  Object.assign(huddles, await ask('huddles').catch(() => null), { known: true });
  showHuddles();
});
export function showHuddles() {
  drawCard();
  document.dispatchEvent(new Event('huddles'));
}

// ---- what the other screens say of them
export const isHuddle = ({ code }) => code === 'slack-huddle';
/** Whether hex records every huddle from its beginning to its end, as long as it is open. */
export const isSetUp = () => huddles.there && huddles.records && huddles.ends;
/** How it is, under Slack's name, and whether it goes wrong that way. Nothing is said before it is known. */
export function huddlesAre() {
  const { known, there, open, records, ends } = huddles, lost = notHere();
  const missing = () => [many(lost, '{n} huddle did not come in', '{n} huddles did not come in'), true];
  if (!known) return ['', false];
  if (!huddles.wanted()) return [there ? t('Huddles stay in hex') : t('Huddles are not recorded yet'), false];
  // hex can have asked about one, and the user said yes.
  if (!there || !records) return lost ? missing() : [t('Huddles are not recorded yet'), false];
  if (!open) return [t('Huddles are not recorded: hex is closed'), true];
  if (!ends) return [t('Huddles are recorded, but hex does not stop by itself'), true];
  return lost ? missing() : [t('Huddles are recorded'), false];
}
/** How many the app knows of that are over and did not come in. */
const notHere = () => huddles.stuck + huddles.failed;
/** What Slack has where an account has its face. */
export function huddleFace() {
  const face = el('span', 'av more');
  face.innerHTML = ICON.huddle;
  return face;
}

// ---- the card
/** What stands there in place of the steps when they are all done, and under them while hex is closed. */
function whatComes() {
  if (!huddles.wanted()) return t('While the switch below is off, the huddles that hex records stay there.');
  if (!huddles.open) return t('hex is closed, so no huddle is recorded now. Open it. In its settings you can have it open together with the Mac.');
  return notHere() ? '' : t('Every huddle is recorded, and shows up in Recordings some minutes after it ends. For that, hex has to be open. In its settings you can have it open together with the Mac.');
}
function drawCard() {
  const { stuck, failed, why } = huddles, on = huddles.wanted(), ready = isSetUp(), comes = whatComes();
  const isLosingThem = on && huddles.records && !huddles.open;
  $('huddles-on').setAttribute('aria-checked', String(on));
  $('huddles-steps').hidden = ready; $('huddles-ready').hidden = !comes || !(ready || isLosingThem);
  write($('huddles-ready'), comes);
  for (const step of $('huddles-steps').children) {
    const done = huddles[step.dataset.step];
    step.classList.toggle('done', done);
    step.querySelector('[role=img]').hidden = !done;
  }
  $('get-hex').hidden = huddles.there;
  // Nobody waits for what they do not want here.
  $('huddles-stuck').hidden = !on || !stuck; $('huddles-failed').hidden = !on || !failed;
  write($('huddles-stuck'), many(stuck, 'hex did not finish {n} huddle, or wrote it in a way that Kikimimi cannot read. What it did not finish comes in after a day, as it is, if it has any sound and hex is open. The rest stays in hex, which throws it away after a week unless you change that in its settings.', 'hex did not finish {n} huddles, or wrote them in a way that Kikimimi cannot read. What it did not finish comes in after a day, as it is, if it has any sound and hex is open. The rest stays in hex, which throws it away after a week unless you change that in its settings.'));
  write($('huddles-why'), many(failed, '{n} huddle could not be brought in.', '{n} huddles could not be brought in.') + (why ? ' ' + inWords(why) : ''));
}
$('get-hex').addEventListener('click', () => { ask('get-hex').catch(() => {}); });
$('huddles-again').addEventListener('click', async () => {
  const button = $('huddles-again');
  button.disabled = true;
  await ask('bring-huddles').catch(() => {});
  await readHuddles();
  button.disabled = false;
});
// Whoever comes back from hex may have changed something there.
window.addEventListener('focus', () => { readHuddles(); });
