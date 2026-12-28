// What more than one screen does the same way.
//
// The screens are drawn again whenever something happened, and what the user has under the pointer or the keyboard stays
// through that. A button that is made anew between the press and the release gets no click, nor does one whose text was,
// in WebKit. A menu that is made anew closes, and the keyboard is nowhere.
import { $, el } from './words.js';

// A double click is one click. What the first one changes comes under the pointer of the second: "Send" is where "Do not
// send" was, and "Delete for good?" where "Delete" was. The buttons of the player are for clicking again and again. Two
// clicks further apart are two, even where the computer is set to call them a double click: there was time to read.
const DOUBLE_MS = 600;
let clicked = -DOUBLE_MS;
document.addEventListener('click', (e) => {
  const button = e.target.closest('button'), soon = e.timeStamp - clicked < DOUBLE_MS;
  clicked = e.timeStamp;
  if (e.detail > 1 && soon && button && !button.closest('.ctl')) { e.preventDefault(); e.stopPropagation(); }
}, true);
// And a key that is held is pressed once.
document.addEventListener('keydown', (e) => {
  if (e.repeat && e.key === 'Enter' && e.target.matches('button:not(.ctl *)')) e.preventDefault();
}, true);

/** Writes a text into the one that is there. */
export function write(box, text) {
  if (box.textContent === text) return;
  const [only, more] = box.childNodes;
  if (only?.nodeType === 3 && !more) only.data = text; else box.textContent = text;
}
/** Puts what was drawn now in place of what was drawn before, when they are not alike. */
export function redraw(before, now) {
  if (before.isEqualNode(now)) return before;
  before.replaceWith(now);
  return now;
}
/** Puts these in a box, and leaves alone what is there already: a line that comes or goes takes nobody's click. */
export function put(box, all) {
  const focused = document.activeElement;
  for (const one of [...box.children]) if (!all.includes(one)) one.remove();
  all.forEach((one, i) => { if (one !== box.children[i]) box.insertBefore(one, box.children[i] ?? null); });
  // What had to change its place has lost the keyboard.
  if (document.activeElement !== focused && box.contains(focused)) focused.focus({ preventScroll: true });
}
/** The row of each thing in a list. It is made once for each key, and shown again each time. */
export function each(rows, things, keyOf, make) {
  const keys = things.map(keyOf);
  for (const key of rows.keys()) if (!keys.includes(key)) rows.delete(key);
  return things.map((thing, i) => {
    if (!rows.has(keys[i])) rows.set(keys[i], make(thing));
    const { row, show } = rows.get(keys[i]);
    show(thing);
    return row;
  });
}
/** What a menu has, each with its text, and which of them is chosen. */
export function options(menu, all, chosen) {
  const now = JSON.stringify(all);
  if (menu.dataset.all !== now) {
    menu.dataset.all = now;
    menu.replaceChildren(...all.map(([value, text]) => { const one = el('option', '', text); one.value = value; return one; }));
  }
  if (menu.value !== String(chosen)) menu.value = chosen;
}

/** Goes to a screen, as the user does. */
export const toTab = (tab) => document.querySelector(`[role=tab][data-tab=${tab}]`).click();
/** Goes to a card of the settings. */
export function toSettings(card) {
  toTab('settings');
  $(card).scrollIntoView({ block: 'start' });
}

/** Makes a button ask once more before it does something. */
export function twice(button, sure, act) {
  const text = button.textContent;
  let timer = 0;
  const rest = () => { clearTimeout(timer); timer = 0; button.textContent = text; button.classList.remove('danger'); };
  button.addEventListener('click', async () => {
    if (!timer) { button.textContent = sure; button.classList.add('danger'); timer = setTimeout(rest, 4000); return; }
    rest();
    button.disabled = true;
    try { await act(); } finally { button.disabled = false; }
  });
}

/** One reading at a time. Who asks while one goes on gets one that began after that, so the newest answer is the last. */
export function inTurn(read) {
  let going = null, again = false;
  const go = async () => {
    try {
      do {
        again = false;
        try { await read(); } catch (e) { if (!again) throw e; }
      } while (again);
    } finally {
      // Here and not when the promise is kept: who asks in between would wait for one that is over.
      going = null;
    }
  };
  return () => { again = true; return (going ??= go()); };
}
