// The two sets of colours of the app's screens: that what is written can be read, by WCAG's measure of contrast.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { JSDOM } from "jsdom";

const css = readFileSync(new URL("../../crates/app/ui/style.css", import.meta.url), "utf8");
const DARK = "@media (prefers-color-scheme:dark)";
const colours = (text) => Object.fromEntries([...text.matchAll(/--([\w-]+):([^;}]+)/g)].map(([, name, value]) => [name, value]));
const light = colours(css.slice(css.indexOf(":root{"), css.indexOf(DARK)));
const dark = { ...light, ...colours(css.slice(css.indexOf(DARK), css.indexOf("*{"))) };

/** OKLCH as three shares of light, each from 0 to 1. */
function shares(L, C, H) {
  const [a, b] = [C * Math.cos((H * Math.PI) / 180), C * Math.sin((H * Math.PI) / 180)];
  const [l, m, s] = [L + 0.3963377774 * a + 0.2158037573 * b, L - 0.1055613458 * a - 0.0638541728 * b, L - 0.0894841775 * a - 1.291485548 * b].map((x) => x ** 3);
  const rgb = [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
  return rgb.map((x) => Math.min(1, Math.max(0, x)));
}
function contrast(one, other) {
  const [low, high] = [one, other].map(([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b).sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}
const bytes = (rgb) => rgb.map((x) => Math.round((x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055) * 255));

for (const [look, set] of [["light", light], ["dark", dark]]) {
  const named = (name) => shares(...set[name].match(/oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)/).slice(1).map(Number));
  const of = (l, c, hue, less = 1) => shares(Number(set[l]), Number(set[c]) * less, hue);

  it(`can be read when it is ${look}`, () => {
    const pairs = [
      ...["bg", "rail", "card", "raise", "sel"].flatMap((ground) => ["tx", "tx2", "ac-tx"].map((ink) => [ink, ground])),
      ...["bg", "rail", "card", "raise"].map((ground) => ["tx3", ground]),
      ...[["bad", "card"], ["bad", "bg"], ["stop-tx", "stop"], ["ok-tx", "ok-bg"], ["more-tx", "more-bg"], ["me-tx", "me-bg"]],
    ];
    for (const [ink, ground] of pairs) assert.ok(contrast(named(ink), named(ground)) >= 4.5, `${ink} on ${ground}`);
    assert.ok(contrast([1, 1, 1], named("ac")) >= 4.5, "white on a button");
    for (const ground of ["card", "rail"]) assert.ok(contrast(named("live"), named(ground)) >= 3, `the recording's dot on ${ground}`);
    for (const hue of [5, 30, 75, 110, 150, 200, 250, 280, 305, 340]) {
      assert.ok(contrast(of("nl", "nc", hue), named("card")) >= 4.5, `a name in a transcript, hue ${hue}`);
      assert.ok(contrast(of("avt", "avc", hue, 0.5), of("avl", "avc", hue)) >= 4.5, `initials, hue ${hue}`);
    }
  });

  it(`has one colour from the title bar down when it is ${look}`, () => {
    const shell = readFileSync(new URL("../../crates/app/src/shell.rs", import.meta.url), "utf8");
    const arm = look === "dark" ? "Theme::Dark" : "_";
    const [, ...ground] = shell.match(new RegExp(`fn ground[^}]*?${arm} => Color\\((\\d+), (\\d+), (\\d+), 255\\)`));
    assert.deepEqual(ground.map(Number), bytes(named("rail")));
  });
}

it("has whatever went wrong in the colour of that", () => {
  const { window } = new JSDOM(readFileSync(new URL("../../crates/app/ui/index.html", import.meta.url), "utf8"));
  window.document.head.append(Object.assign(window.document.createElement("style"), { textContent: css }));
  const errors = [...window.document.querySelectorAll(".error")];
  for (const error of errors) error.hidden = false;
  assert.deepEqual(errors.filter((error) => window.getComputedStyle(error).color !== "var(--bad)").map(({ id }) => id), []);
  assert.ok(errors.length > 0);
});
