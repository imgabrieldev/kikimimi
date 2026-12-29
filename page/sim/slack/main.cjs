// A stand-in for Slack's app on a Mac. Slack is made with Electron too, so its sound comes from the same processes and its
// windows are read the same way. Somebody calls, and a card rings. Then it takes one huddle: the huddle's window opens, and
// everybody says something in turn while it listens to the microphone. The app stays for a while after that, as Slack does.
//
//   open -n Slack.app --args <file>
//
// The file says who is there and what they say:
//   {"title", "wait": <seconds before and after it>, "people": [<names, the user's first>], "says": [{"who", "sound"}]}
// Before somebody speaks who is not among the people, the user closes the huddle's window. They stay in the huddle, and
// Slack has a bar for it in its own window.
const { app, BrowserWindow, ipcMain, session } = require("electron");
const { join } = require("node:path");

/** Slack rings this long too when nobody answers. */
const RINGS_S = 15;
const file = process.argv.at(-1);
const { title, wait } = require(file);
const passed = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));

app.whenReady().then(async () => {
  session.defaultSession.setPermissionRequestHandler((_page, _what, answer) => answer(true));
  const webPreferences = {
    nodeIntegration: true,
    contextIsolation: false,
    backgroundThrottling: false,
    autoplayPolicy: "no-user-gesture-required",
  };
  // The sound of a huddle is in Slack's own window, whether the huddle has another one or not.
  const slack = new BrowserWindow({ width: 900, height: 600, webPreferences });
  slack.webContents.on("console-message", ({ message }) => console.log(message));
  slack.loadFile(join(__dirname, "slack.html"), { query: { file } });
  await passed(wait);
  const card = new BrowserWindow({ width: 340, height: 130, x: 600, y: 60, frame: false, alwaysOnTop: true, webPreferences });
  card.loadFile(join(__dirname, "card.html"));
  await passed(RINGS_S);
  card.close();
  await passed(wait);
  const huddle = new BrowserWindow({ title, width: 720, height: 420, x: 60, y: 60, webPreferences });
  await huddle.loadFile(join(__dirname, "huddle.html"), { query: { file } });
  const close = () => huddle.isDestroyed() || huddle.close();
  ipcMain.on("close", close);
  ipcMain.on("shows", (_from, who, speaks) => huddle.isDestroyed() || huddle.webContents.send("shows", who, speaks));
  await slack.webContents.executeJavaScript("huddle()");
  close();
  await passed(wait);
  app.quit();
});
