// Who writes down what was said: the card in the settings where the user chooses, with how that stands, and what the
// screens say of the words of a recording until they are there.
import { ask } from './bridge.js';
import { huddles, isHere } from './huddles.js';
import { t } from './language.js';
import { inTurn, write } from './parts.js';
import { fill } from './video.js';
import { $, inWords, weight } from './words.js';

/** What the app last said of it: how each of the two is that can listen to a recording, and which of them listens to calls
 *  and to huddles. A call that none listens to has what Meet wrote. What the user chose is asked of the settings. */
export const transcription = { calls: null, huddles: null, apple: null, parakeet: null, chosen: () => 'apple' };

/** Reads it again, draws it, and lets the other screens know. */
export const readTranscription = inTurn(async () => {
  Object.assign(transcription, await ask('transcription'));
  drawChoice();
  document.dispatchEvent(new Event('transcription'));
});

/** What the app is doing about the words of a recording that is over, in words and in hundredths. */
export function writing({ is, share }) {
  if (is === 'writing') return { says: t('Writing down what was said, {n}%', { n: share }), share };
  if (is === 'after_the_call') return { says: t('What was said waits for the call or huddle to end'), share };
  if (is === 'fetching') return { says: t('What was said waits for the speech model'), share: 0 };
  return is === 'waiting' ? { says: t('What was said is not written down yet'), share: 0 } : null;
}

// ---- the card
const OBSTACLE = {
  system: t('It needs macOS 26.'),
  computer: t('This Mac does not have it. It comes with macOS 26 on a Mac with an Apple chip.'),
  language: t('It does not know the language chosen below.'),
};
/** What is said until what one of them needs is here. It is fetched once, and macOS does not say how much its own is. */
const ON_ITS_WAY = {
  apple: {
    missing: () => t('macOS fetches the language once, by itself.'),
    coming: (now) => t('macOS is fetching the language, {n}%.', now),
    failed: (now) => t('macOS could not fetch the language. {why} The app tries again by itself.', now),
  },
  parakeet: {
    missing: (now) => t('The speech model is fetched once, by itself: {size}.', now),
    coming: (now) => t('Fetching the speech model, {n}%. Still to come: {size}.', now),
    failed: (now) => t('The speech model could not be fetched. {why} The app tries again by itself.', now),
  },
};
/** What the choice means, and which of the two has to be here for it. */
function meaning() {
  const { apple, parakeet } = transcription, chosen = transcription.chosen();
  // For huddles that nobody records the model is not fetched.
  const ofHuddles = huddles.wanted() && isHere() ? 'parakeet' : null;
  if (chosen === 'captions') return [t('Meet writes its captions during the call. A huddle has none, and Kikimimi’s own writes it down.'), ofHuddles];
  if (chosen === 'apple' && apple.is === 'cannot') return [OBSTACLE[apple.why] + ' ' + t('Kikimimi’s own writes down the huddles instead, and calls keep Meet’s captions.'), ofHuddles];
  const isReady = transcription[chosen].is === 'ready';
  // Nobody waits for what macOS could not fetch. What the huddles need in its place comes first, until it is here.
  if (chosen === 'apple' && !isReady && transcription.huddles === 'parakeet') return [t('Until macOS has the language, Kikimimi’s own writes down the huddles, and calls keep Meet’s captions.'), (parakeet.is !== 'ready' && ofHuddles) || 'apple'];
  const says = [isReady && t('Ready.'), chosen === 'parakeet' && t('It is Parakeet, by NVIDIA.'), isReady && t('In calls, Meet’s captions stay on, to know who is speaking.')];
  return [says.filter(Boolean).join(' '), chosen];
}
function drawChoice() {
  if (!transcription.apple) return;
  const [means, needs] = meaning(), { is, share, why, megabytes } = transcription[needs] ?? {}, says = ON_ITS_WAY[needs]?.[is];
  write($('scribe-t'), means); $('scribe-t').hidden = means === '';
  $('model').hidden = !says;
  if (says) write($('model-t'), says({ n: share, size: weight(megabytes * 1e6), why: why && inWords(why) }));
  $('model').classList.toggle('bad', is === 'failed'); $('model-again').hidden = is !== 'failed';
  fill($('model-bar'), is === 'coming' ? share : null);
}
$('model-again').addEventListener('click', () => { ask('fetch-again').catch(() => {}); });
// Whether anybody records huddles changes what is needed. They are drawn with the settings, and so is this.
document.addEventListener('huddles', drawChoice);
