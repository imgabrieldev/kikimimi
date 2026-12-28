// A stand-in for the two addresses of Google that the accounts need, with two people: Ana, and Ana at work. It says each
// page it gives, and whose session asked for it, one line for each.
//
//   node google.mjs <certificate> <key>
//
// It answers for meet.google.com and accounts.google.com, in a network where these names lead here. A session is a
// cookie. Whoever comes to the sign-in's own address is signed in after two seconds: the first time as Ana, and after
// that as Ana at work. Whoever is sent there from another page only sees that they have no session.
import { readFileSync } from "node:fs";
import { createServer } from "node:https";

const [certificate, key] = process.argv.slice(2);
const MINUTE = 60_000;
const start = Math.ceil(Date.now() / (5 * MINUTE)) * 5 * MINUTE;
const meeting = (id, title, after, code) => ({ id, title, start: start + after * MINUTE, code });
const weekly = meeting("weekly", "Weekly", 40, "aaa-aaaa-aaa");
const PEOPLE = {
  home: { name: "Ana Lima", address: "ana@example.com", meetings: [weekly, meeting("book", "Book club", 90, "bbb-bbbb-bbb")] },
  work: { name: "Ana Lima", address: "ana@work.example", meetings: [meeting("plan", "Planning", 10, "ccc-cccc-ccc"), weekly] },
};
const signIns = ["home", "work"];

const two = (n) => String(n).padStart(2, "0");
const clock = (t) => `${two(new Date(t).getHours())}:${two(new Date(t).getMinutes())}`;
/** A card as Meet draws it: the code is nowhere, and the date is in its id. */
const card = ({ id, title, start: from, code }) => {
  const stamp = new Date(from).toISOString().replace(/[-:]|\.\d+/g, "");
  return `<li><div role="button" tabindex="0" id="${id}_${stamp}" aria-label="${title}" aria-labelledby="t-${id} w-${id}" onclick="location.assign('/${code}')">
    <span id="w-${id}">${clock(from)} – ${clock(from + 30 * MINUTE)}</span> <span id="t-${id}">${title}</span></div></li>`;
};
const page = (title, body) => `<!doctype html><meta charset="utf-8"><title>${title}</title><body style="font:16px system-ui;padding:40px;background:#fff;color:#222">${body}`;
const account = ({ name, address }) => `<a href="#" aria-label="Google Account: ${name} \n(${address})">${address}</a>`;

const go = (to, cookie) => [302, { Location: to, ...(cookie === undefined ? {} : { "Set-Cookie": cookie }) }, ""];
const SESSION = "; Domain=google.com; Path=/; Secure; HttpOnly; SameSite=None";
function answer(host, { pathname, searchParams }, who) {
  const person = PEOPLE[who];
  if (host === "accounts.google.com") {
    const next = searchParams.get("continue") ?? "https://meet.google.com/landing";
    if (pathname === "/Logout") return [200, { "Set-Cookie": `session=; Max-Age=0${SESSION}` }, page("Signed out", "<h1>Signed out</h1>")];
    if (pathname === "/ServiceLogin" && person) return go(next);
    if (pathname === "/ServiceLogin")
      return [200, {}, page("Sign in", `<h1>Sign in</h1><p>A stand-in for Google.</p><script>setTimeout(() => location.assign("/done?continue=" + encodeURIComponent(${JSON.stringify(next)})), 2000)</script>`)];
    if (pathname === "/done") return go(next, `session=${signIns.length > 1 ? signIns.shift() : signIns[0]}; Max-Age=86400${SESSION}`);
    return [200, {}, page("Sign in", "<h1>Sign in to go on</h1>")];
  }
  if (!person) return go("https://accounts.google.com/v3/signin/identifier");
  if (pathname === "/landing" || pathname === "/home") return [200, {}, page("Google Meet", `${account(person)}<h1>Meet</h1><ul>${person.meetings.map(card).join("")}</ul>`)];
  return [200, {}, page("Meet - a call", `${account(person)}<h1>The call ${pathname.slice(1)}</h1><p>A stand-in for Meet.</p>`)];
}

createServer({ cert: readFileSync(certificate), key: readFileSync(key) }, (request, response) => {
  const host = request.headers.host ?? "", url = new URL(request.url, `https://${host}`);
  if (url.pathname === "/favicon.ico") return response.writeHead(404).end();
  const who = /session=(\w+)/.exec(request.headers.cookie ?? "")?.[1] ?? "nobody";
  console.log(`${who} ${host.split(".")[0]}${url.pathname}`);
  const [status, headers, body] = answer(host, url, who);
  response.writeHead(status, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store", ...headers }).end(body);
}).listen(443, "127.0.0.1", () => console.log("ready"));
