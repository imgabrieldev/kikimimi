// Another app, whose window lies on top of whatever stands there once it is told to, until nobody holds it any more.
//
//   electron cover.cjs <x> <y> <width> <height>
const { app, BrowserWindow } = require("electron");

const [x, y, width, height] = process.argv.slice(-4).map(Number);
/** A window can come with a little show. */
const COMES_MS = 500;

app.whenReady().then(async () => {
  const window = new BrowserWindow({ x, y, width, height, show: false });
  await window.loadURL(`data:text/html,${encodeURIComponent('<title>Another app</title><body style="background: #888; font: 30px system-ui">Another app')}`);
  process.stdin.once("data", () => {
    window.show();
    window.moveTop();
    app.focus({ steal: true });
    setTimeout(() => console.log("covers"), COMES_MS);
  });
  process.stdin.once("end", () => app.quit());
});
