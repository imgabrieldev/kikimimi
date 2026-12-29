// Whether the user has typed something that is not saved. The app does not close by itself for an update then.
import { ask } from './bridge.js';

/** The fields somebody typed in: what was there before, and what they made of it. */
const typed = new Map();
const isField = (e) => e.matches?.('input:not([type=search]), textarea, [contenteditable]');
const inIt = (field) => (field.value ?? field.textContent).trim();
let told = null;

/** What the app itself wrote into a field since then is nobody's work. */
const isUnsaved = ([field, { was, made }]) => field.isConnected && made !== '' && made !== was && inIt(field) === made;
export function tellUnsaved() {
  const on = [...typed].some(isUnsaved);
  if (on === told) return;
  told = on;
  ask('typing', { on }).catch(() => {});
}
const isSaved = (field) => { typed.delete(field); before.set(field, inIt(field)); };
/** What was in each field when somebody came to it. One that still has their text in it keeps what it had before that. */
const before = new WeakMap();
const isKept = (field) => typed.get(field)?.made === inIt(field);
document.addEventListener('focusin', ({ target }) => { if (isField(target) && !isKept(target)) isSaved(target); });
document.addEventListener('input', ({ target }) => {
  if (!isField(target)) return;
  typed.set(target, { was: before.get(target) ?? '', made: inIt(target) });
  tellUnsaved();
});
document.addEventListener('submit', ({ target }) => { [...typed.keys()].filter((field) => target.contains(field)).forEach(isSaved); tellUnsaved(); }, true);
// One that is in no form is saved when somebody leaves it.
document.addEventListener('focusout', ({ target }) => { if (isField(target) && !target.closest('form')) { isSaved(target); tellUnsaved(); } });
tellUnsaved();
