// The language the screens are read in. Every text is written in English where it is used, and `pt-BR.js` has them all
// in Portuguese.
import { PORTUGUESE } from './pt-BR.js';

/** As the app says it in the address of this page. Opened anywhere else, it is the browser's. */
export const LANG = /^pt/i.test(new URLSearchParams(location.search).get('lang') ?? navigator.language) ? 'pt-BR' : 'en';
/** What dates and numbers are written by. */
export const LOCALE = LANG === 'en' ? 'en-US' : LANG;

/** A text for the user, with its `{places}` filled in. What comes after a `|` only tells two uses of the words apart. */
export function t(text, places = {}) {
  const [plain] = text.split('|');
  return (LANG === 'en' ? plain : PORTUGUESE[text] ?? plain).replace(/\{(\w+)\}/g, (_, name) => places[name]);
}
export const many = (n, one, more) => t(n === 1 ? one : more, { n });

const READ = ['title', 'aria-label', 'placeholder'];
/** Puts what the page came with in the user's language. */
function translate(root) {
  const own = (e) => e.closest('[translate=no]') === null;
  const texts = document.createTreeWalker(root, 4 /* only text */);
  while (texts.nextNode()) {
    const node = texts.currentNode, text = node.data.trim().replace(/\s+/g, ' ');
    if (text && own(node.parentElement)) node.data = node.data.replace(node.data.trim(), () => t(text));
  }
  for (const name of READ) for (const e of root.querySelectorAll('[' + name + ']')) if (own(e)) e.setAttribute(name, t(e.getAttribute(name)));
}
translate(document.body);
// The page is in sight from here on, and not in the other language before that.
document.documentElement.lang = LANG;

/** Opens the screens again in another language. */
export function speak(language) { if (language !== LANG) location.search = 'lang=' + language; }
