// The app behind the screens: one question by name, one answer.
const T = window.__TAURI_INTERNALS__;

export const ask = (what, data = null) => T.invoke('ui', { what, data });
/** The address a file of this computer has in a page. */
export const srcOf = (path) => T.convertFileSrc(path);
