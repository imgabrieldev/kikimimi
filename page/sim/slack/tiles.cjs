// The huddle in Slack's page: a tile for each of the people, with a picture in it while their camera is on, and one
// more for a screen that somebody shares. It is the same in a window of its own and in a part of the large one. The
// names of the classes and the form of the ids are Slack's own, as far as the tests of hex and a recorder for Chrome
// have them.
const { ipcRenderer } = require("electron");
const { CAMERAS, SCREEN, PLACES, placeAt } = require("./looks.cjs");
const { people } = require(new URLSearchParams(location.search).get("file"));

const SPEAKS = "p-huddle_peer_tile__overlay--active_speaker";
/** Pictures a second. */
const PACE = 30;

const pictures = new Map();
let row;

/** Puts everybody into a part of the page. Nobody has a camera at first. */
function enter(place) {
  place.innerHTML = `<main class="p-huddle_grid"><div role="grid" aria-label="Huddle"><div role="row"></div></div></main>`;
  row = place.querySelector("[role=row]");
  row.append(...people.map((name, i) => {
    const tile = document.createElement("div");
    tile.id = `huddle-grid-gridcell-${i ? `5b1f0c52-7d1e-4a55-9a37-0d6f6f3c2e1${i}` : "self"}_U0AAAAAAA0${i}`;
    tile.className = "p-huddle_peer_tile";
    tile.setAttribute("role", "gridcell");
    tile.innerHTML = `<button aria-label="View ${name}'s profile"></button>
      <div class="p-huddle_peer_tile__name_overlay">${name}</div>
      <div class="p-huddle_peer_tile__overlay" role="group" aria-label="${name}"></div>`;
    return tile;
  }));
}
const tileOf = (who) => row.querySelector(`[aria-label="${who}"]`).parentElement;
ipcRenderer.on("speaks", (_from, who, speaks) => people.includes(who) && tileOf(who).lastElementChild.classList.toggle(SPEAKS, speaks));

/** A video that is all of one colour, but for the block. Something in it moves all the time, as in every camera. */
function picture([width, height], colour, classes) {
  const canvas = Object.assign(document.createElement("canvas"), { width, height }), ink = canvas.getContext("2d");
  const draw = () => {
    const now = Date.now(), place = placeAt(now), [across, down] = [width / PLACES.across, height / PLACES.down];
    ink.fillStyle = `rgb(${colour})`;
    ink.fillRect(0, 0, width, height);
    ink.fillStyle = "#0002";
    ink.fillRect(0, 0, (width * (now % 1000)) / 1000, height / 10);
    ink.fillStyle = "#fff";
    ink.fillRect((place % PLACES.across) * across, Math.floor(place / PLACES.across) * down, across, down);
  };
  draw();
  const goesOn = setInterval(draw, 1000 / PACE);
  const video = Object.assign(document.createElement("video"), { className: classes, muted: true, autoplay: true, srcObject: canvas.captureStream(PACE) });
  return { video, end: () => clearInterval(goesOn) };
}

/** When the first picture of a video is on the screen, and when the page is as it was just made. */
const shown = (video) => new Promise((done) => video.requestVideoFrameCallback((_now, { expectedDisplayTime }) => done(Date.now() + expectedDisplayTime - performance.now())));
const drawn = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(Date.now()))));

function sharedScreen() {
  const tile = document.createElement("div");
  tile.id = "huddle-grid-gridcell-9c2d4e61-3b7f-4f0a-8a55-1e0c7b9d2f04";
  tile.dataset.qa = "huddle_screenshare_tile";
  tile.setAttribute("role", "gridcell");
  row.prepend(tile);
  return tile;
}

const WAYS = {
  "camera on": (who) => [tileOf(who), picture([320, 240], CAMERAS[people.indexOf(who)], "p-calls_video p-huddle_peer_tile__video")],
  "screen on": () => [sharedScreen(), picture([640, 360], SCREEN, "p-calls_video p-huddle_screenshare__video")],
};

/** Has somebody's camera or their screen come or go. Gives when that was to be seen. */
async function show(who, what) {
  if (what in WAYS) {
    const [tile, its] = WAYS[what](who);
    pictures.set(`${who} ${what}`, its);
    tile.prepend(its.video);
    return shown(its.video);
  }
  const { video, end } = pictures.get(`${who} ${what.replace("off", "on")}`);
  end();
  (video.matches("[class*=screenshare]") ? video.parentElement : video).remove();
  return drawn();
}

module.exports = { enter, show };
