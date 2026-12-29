// A stand-in for Slack's app on a Mac. Slack is made with Electron too, so its sound comes from the same processes and
// its windows are read the same way. Somebody calls, and a card rings. Then it takes one huddle: everybody says
// something in turn while it listens to the microphone, and cameras and a shared screen come and go. The app stays for
// a while after that, as Slack does.
//
//   open -n Slack.app --args <file> <the program of another app that is made with Electron>
//
// The file says who is there, what they say and what is to be seen:
//   {"title", "isInside": <it has no window of its own, and is a part of Slack's large one>,
//    "wait": <seconds before and after it>, "people": [<names, the user's first>], "says": [{"who", "sound"}],
//    "shows": [{"after": <seconds after the last one, and at first after somebody began to speak>, "who", "what"}]}
// Somebody has their camera or their screen on or off, and the `window` is one of WINDOW below. It prints each of them
// with when it was to be seen, as it does with who begins to speak.
// Before somebody speaks who is not among the people, the user closes the huddle's window. They stay in the huddle, and
// Slack has a bar for it in its own window.
const { app, BrowserWindow, ipcMain, session } = require("electron");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const { join } = require("node:path");

/** Slack rings this long too when nobody answers. */
const RINGS_S = 15;
/** The last thing that was to be seen is there for so long before the window is closed. */
const STAYS_S = 2;
/** Nothing in here takes longer, unless it hangs. */
const PATIENCE_S = 10, LONGEST_S = 300;
/** How far the user moves Slack's large window, and how quickly. */
const [RIGHT, DOWN, STEPS, STEP_S] = [200, 60, 40, 0.025];
const [file, another] = process.argv.slice(-2);
const { title, isInside, wait, shows } = require(file);
const passed = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));
const soon = (what) => Promise.race([what, passed(PATIENCE_S).then(() => Promise.reject(new Error("it did not come")))]);
/** Electron's own events for a window that is put away come late or not at all on a Mac that is busy. */
const until = async (is) => {
  while (!is()) await passed(0.05);
};

/** What the user does with the window that the huddle is in. Each gives when that was. */
const WINDOW = (window) => {
  const { x, y, width, height } = window.getBounds();
  const around = [x - 20, y - 20, width + 40, height + 40].map(String);
  const cover = another && !isInside ? spawn(another, [join(__dirname, "cover.cjs"), ...around], { stdio: ["pipe", "pipe", "inherit"] }) : null;
  let moved;
  const move = async () => {
    for (let step = 1; step <= STEPS; step += 1) {
      window.setPosition(x + Math.round((RIGHT * step) / STEPS), y + Math.round((DOWN * step) / STEPS));
      await passed(STEP_S);
    }
  };
  return {
    async covered() {
      cover.stdin.write("now\n");
      await soon(once(cover.stdout, "data"));
      return Date.now();
    },
    free() {
      const at = Date.now();
      cover.stdin.end();
      return at;
    },
    async minimised() {
      const at = Date.now();
      window.minimize();
      await soon(until(() => window.isMinimized()));
      return at;
    },
    async back() {
      window.restore();
      await soon(until(() => !window.isMinimized()));
      return Date.now();
    },
    moves() {
      moved = move();
      return Date.now();
    },
    async stands() {
      await moved;
      return Date.now();
    },
  };
};

app.whenReady().then(async () => {
  setTimeout(() => (console.log("WRONG it does not end"), app.exit(1)), LONGEST_S * 1000);
  session.defaultSession.setPermissionRequestHandler((_page, _what, answer) => answer(true));
  const webPreferences = {
    nodeIntegration: true,
    contextIsolation: false,
    backgroundThrottling: false,
    autoplayPolicy: "no-user-gesture-required",
  };
  const opened = async (page, how) => {
    const window = new BrowserWindow({ webPreferences, ...how });
    window.webContents.on("console-message", ({ message }) => console.log(message));
    await window.loadFile(join(__dirname, page), { query: { file } });
    return window;
  };
  // The sound of a huddle is in Slack's own window, whether the huddle has another one or not.
  const slack = await opened("slack.html", { width: 800, height: 620, x: 20, y: 40 });
  await passed(wait);
  const card = await opened("card.html", { width: 340, height: 130, x: 600, y: 60, frame: false, alwaysOnTop: true });
  await passed(RINGS_S);
  card.close();
  await passed(wait);
  // Electron has a window draw nothing new while nobody sees it. Slack's may do so too, and has to be in the film.
  const slowed = { ...webPreferences, backgroundThrottling: true };
  const huddle = { webPreferences: slowed, title, width: 720, height: 520, x: 60, y: 60 };
  const place = isInside ? slack : await opened("huddle.html", huddle);
  const ask = (what, ...of) => place.webContents.executeJavaScript(`${what}(...${JSON.stringify(of)})`);
  if (isInside) await ask("comes");
  const tell = (who, what, at = Date.now()) => console.log(`${Math.round(at)} ${who} ${what}`);
  tell("window", "open");
  const does = WINDOW(place);
  const showAll = async () => {
    for (const { after, who, what } of shows) {
      await passed(after);
      try {
        tell(who, what, await (who === "window" ? does[what]() : soon(ask("show", who, what))));
      } catch (error) {
        console.log(`WRONG ${who} ${what}: ${error.message}`);
      }
    }
    await passed(STAYS_S);
  };
  const isShown = once(ipcMain, "begins").then(showAll);
  let isThere = true;
  const close = async () => {
    await isShown;
    if (!isThere) return;
    isThere = false;
    tell("window", "closed");
    await (isInside ? ask("goes") : place.close());
  };
  ipcMain.handle("shown", () => isShown);
  ipcMain.handle("close", close);
  ipcMain.on("speaks", (_from, who, speaks) => isThere && place.webContents.send("speaks", who, speaks));
  await slack.webContents.executeJavaScript("huddle()");
  await close();
  await passed(wait);
  app.quit();
});
