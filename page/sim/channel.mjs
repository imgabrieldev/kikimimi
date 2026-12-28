// Stands in for Discord and Slack on this computer: answers as their documentation says, and keeps what was posted.
import { createServer } from "node:http";

export const WEBHOOK = "https://discord.com/api/webhooks/123/key-1";
export const TOKEN = "xoxb-1-key";

/** The parts of a form with files in it. */
function parts(body, boundary) {
  const line = Buffer.from(`--${boundary}`);
  const found = [];
  for (let at = body.indexOf(line); ; ) {
    const next = body.indexOf(line, at + line.length);
    if (next < 0) return found;
    const part = body.subarray(at + line.length + 2, next - 2);
    const head = part.indexOf("\r\n\r\n");
    const words = part.subarray(0, head).toString();
    found.push({ name: /name="([^"]*)"/.exec(words)[1], file: /filename="([^"]*)"/.exec(words)?.[1], bytes: part.subarray(head + 4) });
    at = next;
  }
}

/**
 * `limit` is the most bytes a file may have in Discord. `pause` is how long a post takes to be answered, in ms. `team` is
 * the workspace's name in Slack.
 */
export async function channels({ limit = 20 * 1024 * 1024, pause = 0, team = "Time" } = {}) {
  const posted = [];
  const files = new Map();
  const server = createServer(async (request, response) => {
    const pieces = [];
    for await (const piece of request) pieces.push(piece);
    const body = Buffer.concat(pieces);
    const { pathname } = new URL(request.url, "http://x");
    const say = (status, answer) => response.writeHead(status, { "Content-Type": "application/json" }).end(JSON.stringify(answer));
    const form = () => new URLSearchParams(body.toString());
    if (pathname === "/discord/webhooks/123/key-1") {
      if (request.method === "GET") return say(200, { id: "123", name: "Kikimimi", type: 1, channel_id: "9", token: "key-1" });
      const boundary = /boundary=(.*)/.exec(request.headers["content-type"])?.[1];
      const found = boundary ? parts(body, boundary) : [];
      const { content } = JSON.parse(boundary ? found[0].bytes.toString() : body.toString());
      const sent = found.slice(1).map(({ file, bytes }) => ({ name: file, bytes }));
      if (sent.some(({ bytes }) => bytes.length > limit)) return say(400, { code: 40005, message: "Request entity too large" });
      await new Promise((done) => setTimeout(done, pause));
      posted.push({ to: "discord", text: content, files: sent });
      return say(200, { id: String(posted.length), content });
    }
    if (pathname.startsWith("/discord/")) return say(404, { code: 10015, message: "Unknown Webhook" });
    if (pathname.startsWith("/slack/upload/")) {
      files.set(pathname.slice(14), { ...files.get(pathname.slice(14)), bytes: body });
      return response.writeHead(200).end("OK");
    }
    if (request.headers.authorization !== `Bearer ${TOKEN}`) return say(200, { ok: false, error: "invalid_auth" });
    switch (pathname) {
      case "/slack/auth.test":
        return say(200, { ok: true, team, team_id: "T1" });
      case "/slack/conversations.list": {
        const channels = [{ id: "C2", name: "geral", is_private: false }, { id: "C1", name: "daily", is_private: true }];
        return say(200, { ok: true, channels, response_metadata: { next_cursor: "" } });
      }
      case "/slack/conversations.join":
        return say(200, { ok: true });
      case "/slack/chat.postMessage":
        posted.push({ to: form().get("channel"), text: form().get("text"), files: [] });
        return say(200, { ok: true });
      case "/slack/files.getUploadURLExternal": {
        const id = `F${files.size + 1}`;
        files.set(id, { name: form().get("filename") });
        return say(200, { ok: true, upload_url: `http://${request.headers.host}/slack/upload/${id}`, file_id: id });
      }
      case "/slack/files.completeUploadExternal": {
        const sent = JSON.parse(form().get("files")).map(({ id }) => files.get(id));
        posted.push({ to: form().get("channel_id"), text: form().get("initial_comment"), files: sent });
        return say(200, { ok: true });
      }
    }
    say(200, { ok: false, error: "unknown_method" });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  const origin = `http://127.0.0.1:${server.address().port}`;
  return {
    posted,
    env: { DISCORD_API: `${origin}/discord`, SLACK_API: `${origin}/slack` },
    close: () => server.close(),
  };
}
