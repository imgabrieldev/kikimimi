// What tells the pictures of the stand-in for Slack apart, for the page that draws them and for whoever measures a film
// of it. The camera of each of the people has one plain colour, in their order, and a shared screen has another. A
// white block stands in another place of each picture every second, so that one look at it says what it is and when it
// was.
//
// Purple is free: macOS puts a sign of that colour into the window that is filmed. And magenta is what lies around the
// huddle in Slack's large window. It is private, and no film may have a dot of it.
const CAMERAS = [[0, 200, 0], [0, 180, 230], [255, 190, 0]];
const SCREEN = [230, 20, 20];

/** The block has as many places in each row and column. */
const PLACES = { across: 5, down: 2 };
const placeAt = (ms) => Math.floor(ms / 1000) % (PLACES.across * PLACES.down);

module.exports = { CAMERAS, SCREEN, PLACES, placeAt };
