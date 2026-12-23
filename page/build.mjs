// One file, run before Meet's own scripts. `safari17` is the engine of the oldest macOS the app opens on.
import { build } from "esbuild";

const shared = { bundle: true, format: "iife", target: "safari17", charset: "utf8", legalComments: "none", metafile: true };
const outputs = [
  await build({ ...shared, entryPoints: ["src/main.ts"], outfile: "dist/page.js" }),
  await build({ ...shared, entryPoints: ["sim/browser.ts"], outfile: "dist/sim.js" }),
];
for (const { metafile } of outputs)
  for (const [name, { bytes }] of Object.entries(metafile.outputs)) console.log(`${name} ${(bytes / 1024).toFixed(1)} KB`);
