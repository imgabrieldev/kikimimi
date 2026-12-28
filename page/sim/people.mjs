// The invented people of the README's pictures, drawn as a camera would show them: 640 by 360, somebody at a desk.

const ROOMS = {
  shelf: ({ wood }) => `
    <rect x="28" y="70" width="150" height="8" rx="3" fill="${wood}"/><rect x="28" y="152" width="150" height="8" rx="3" fill="${wood}"/>
    <rect x="42" y="30" width="15" height="40" rx="2" fill="#8f86ea"/><rect x="60" y="22" width="12" height="48" rx="2" fill="#f2b5a0"/>
    <rect x="75" y="34" width="17" height="36" rx="2" fill="#fff" opacity=".8"/><circle cx="140" cy="54" r="16" fill="#f5d08a"/>
    <path d="M60 152c-14-14-20-30-14-44 12 6 17 18 17 30 2-16 9-28 22-34 4 16-4 34-17 48z" fill="#6fae8e"/><rect x="50" y="138" width="26" height="14" rx="3" fill="#c9795b"/>
    <rect x="112" y="112" width="44" height="40" rx="4" fill="#fff" opacity=".85"/><path d="m116 146 12-16 9 10 6-6 9 12z" fill="#9cc7d8"/>`,
  window: ({ wood }) => `
    <rect x="452" y="24" width="152" height="176" rx="6" fill="#fff" opacity=".9"/><rect x="462" y="34" width="62" height="74" rx="2" fill="#bfe0f2"/><rect x="532" y="34" width="62" height="74" rx="2" fill="#bfe0f2"/>
    <rect x="462" y="116" width="62" height="74" rx="2" fill="#cfe9e2"/><rect x="532" y="116" width="62" height="74" rx="2" fill="#cfe9e2"/>
    <circle cx="566" cy="64" r="13" fill="#fbe3a2"/><path d="M462 172c18-16 38-16 62-4v22h-62zM532 166c18-12 42-10 62 4v20h-62z" fill="#8fc3a6"/>
    <rect x="440" y="200" width="176" height="9" rx="3" fill="${wood}"/>`,
  frames: ({ wood }) => `
    <rect x="42" y="42" width="92" height="116" rx="4" fill="${wood}"/><rect x="51" y="51" width="74" height="98" fill="#fff8ee"/><circle cx="88" cy="88" r="20" fill="#f0a58c"/><path d="M51 149v-22c22-18 48-18 74-3v25z" fill="#7d76d9"/>
    <rect x="502" y="60" width="98" height="74" rx="4" fill="${wood}"/><rect x="511" y="69" width="80" height="56" fill="#fff8ee"/><path d="M511 125v-14l24-22 18 17 15-11 23 18v12z" fill="#7fb9a4"/>`,
  plant: ({ wood }) => `
    <path d="M556 262c-8-54-42-74-68-80 2 36 26 66 62 82zM560 258c-2-62 22-100 46-116 12 44-2 90-40 120zM556 254c-20-50-16-100 4-132 22 36 20 90 2 134z" fill="#6fae8e"/>
    <path d="M526 256h72l-9 76h-54z" fill="#c9795b"/><rect x="520" y="246" width="84" height="16" rx="4" fill="#d98a6b"/>
    <circle cx="96" cy="96" r="36" fill="#fff" opacity=".9"/><path d="M96 74v24l15 9" stroke="${wood}" stroke-width="5" fill="none" stroke-linecap="round"/>`,
};

// Behind the head and in front of it.
const CUTS = {
  long: (c) => [`<path d="M238 176c-6-74 30-116 82-116s88 42 82 116c-3 40 12 74 4 108H234c-8-34 7-68 4-108z" fill="${c}"/>`,
    `<path d="M256 166c-6-54 20-92 64-92s70 38 64 92c-9-34-26-52-46-58-18 22-52 26-68 24-7 9-12 20-14 34z" fill="${c}"/>`],
  curls: (c) => [`<g fill="${c}"><circle cx="258" cy="126" r="38"/><circle cx="286" cy="88" r="38"/><circle cx="332" cy="76" r="40"/><circle cx="372" cy="102" r="38"/><circle cx="388" cy="146" r="34"/><circle cx="250" cy="168" r="30"/><circle cx="392" cy="182" r="26"/><circle cx="248" cy="202" r="24"/></g>`,
    `<g fill="${c}"><circle cx="280" cy="112" r="22"/><circle cx="312" cy="98" r="26"/><circle cx="344" cy="100" r="26"/><circle cx="366" cy="118" r="20"/><rect x="268" y="74" width="104" height="38" rx="19"/></g>`],
  short: (c) => [`<path d="M254 150c-8-54 24-84 68-84s74 30 64 86c-2 12-6 20-8 26H262c-3-8-6-16-8-28z" fill="${c}"/>`,
    `<path d="M255 158c-8-52 22-88 66-88 40 0 72 26 65 88-6-18-12-30-20-40-26 4-62 0-84-14-6 18-18 30-27 54z" fill="${c}"/>`],
  bun: (c) => [`<circle cx="320" cy="52" r="28" fill="${c}"/><path d="M250 160c-8-60 24-92 70-92s78 32 70 92c-2 20-6 34-10 42H260c-4-8-8-22-10-42z" fill="${c}"/>`,
    `<path d="M254 160c-4-50 22-82 66-82s70 32 66 82c-8-32-32-52-66-52s-58 20-66 52z" fill="${c}"/>`],
};

const GLASSES = `<g fill="none" stroke="#2f2b45" stroke-width="4"><rect x="272" y="150" width="40" height="30" rx="13"/><rect x="328" y="150" width="40" height="30" rx="13"/><path d="M312 162c5-4 11-4 16 0M272 160l-15-4M368 160l15-4"/></g>`;
const HEADPHONES = `<path d="M250 168c-6-72 26-106 70-106s76 34 70 106" fill="none" stroke="#3a3654" stroke-width="10" stroke-linecap="round"/><rect x="238" y="152" width="22" height="46" rx="10" fill="#3a3654"/><rect x="380" y="152" width="22" height="46" rx="10" fill="#3a3654"/>`;
const beard = (c) => `<path d="M259 178c4 48 26 74 61 74s57-26 61-74c-9 16-18 22-29 23-20-9-44-9-64 0-11-1-20-7-29-23z" fill="${c}"/>`;

const mouths = {
  smiling: `<path d="M298 208c12 13 32 13 44 0" fill="none" stroke="#7c3b3b" stroke-width="5" stroke-linecap="round"/>`,
  talking: `<path d="M300 204c10-4 30-4 40 0 0 16-9 24-20 24s-20-8-20-24z" fill="#7c3b3b"/><path d="M305 206c9-3 21-3 30 0l-1 5h-28z" fill="#fff"/>`,
  listening: `<path d="M303 210c10 6 24 6 34 0" fill="none" stroke="#7c3b3b" stroke-width="5" stroke-linecap="round"/>`,
};

/** One person as an SVG. */
export function portrait({ wall, wood = "#b98a6a", room, skin, shade, hair, cut, shirt, collar, glasses, headphones, bearded, mouth = "smiling", lean = 0 }) {
  const [behind, before] = CUTS[cut](hair);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="640" height="360">
  <rect width="640" height="360" fill="${wall}"/>${ROOMS[room]({ wood })}
  <g transform="translate(${lean} 14)">${behind}
    <path d="M292 226h56v44c0 14-56 14-56 0z" fill="${shade}"/>
    <path d="M150 360c4-62 44-92 128-104 10 20 74 20 84 0 84 12 124 42 128 104z" fill="${shirt}"/>
    <path d="M278 256c10 34 74 34 84 0l12 3c-12 44-96 44-108 0z" fill="${collar}"/>
    <ellipse cx="256" cy="170" rx="11" ry="16" fill="${shade}"/><ellipse cx="384" cy="170" rx="11" ry="16" fill="${shade}"/>
    <path d="M258 152c0-46 24-72 62-72s62 26 62 72c0 58-24 96-62 96s-62-38-62-96z" fill="${skin}"/>
    ${bearded ? beard(hair) : ""}
    <ellipse cx="292" cy="165" rx="6" ry="7.5" fill="#2b2338"/><ellipse cx="348" cy="165" rx="6" ry="7.5" fill="#2b2338"/>
    <path d="M280 144c8-6 17-6 25-2M335 142c8-4 17-4 25 2" fill="none" stroke="${hair}" stroke-width="5" stroke-linecap="round"/>
    <path d="M320 168c-3 10-5 16-4 20 2 3 7 3 10 1" fill="none" stroke="${shade}" stroke-width="4.5" stroke-linecap="round"/>
    ${mouths[mouth]}${before}${glasses ? GLASSES : ""}${headphones ? HEADPHONES : ""}
  </g></svg>`;
}

export const PEOPLE = {
  "Ana Lima": { wall: "#e4ddff", room: "shelf", skin: "#e9b596", shade: "#d79a78", hair: "#5a3322", cut: "long", shirt: "#5b54e8", collar: "#4a43cf", mouth: "talking", lean: 24 },
  "Bia Souza": { wall: "#ffe6d8", room: "window", skin: "#9a6242", shade: "#834f33", hair: "#2a1c1c", cut: "curls", shirt: "#f3b944", collar: "#dda02a", mouth: "smiling", lean: -26 },
  "Caio Reis": { wall: "#d8ede6", room: "frames", skin: "#f1cbab", shade: "#ddae8b", hair: "#8a4a24", cut: "short", shirt: "#2f7a69", collar: "#286858", bearded: true, mouth: "listening", lean: 4 },
  "Davi Melo": { wall: "#d9e6f7", room: "plant", skin: "#c68a62", shade: "#ad7450", hair: "#241c2b", cut: "short", shirt: "#f4f2ff", collar: "#dcd8f5", glasses: true, headphones: true, mouth: "listening", lean: -14 },
  "Eva Rocha": { wall: "#f6dfe9", room: "frames", skin: "#f3d0b8", shade: "#e0b196", hair: "#c4722f", cut: "bun", shirt: "#7a4b8f", collar: "#693f7c", mouth: "talking", lean: 0 },
};
