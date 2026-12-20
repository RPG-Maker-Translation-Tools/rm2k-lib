// Print every message and choice in a game's maps. Bytes outside printable ASCII appear as `\xNN`.
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import api from "../pkg-node/rm2k_wasm.js";

const [root] = process.argv.slice(2);
if (!root) throw new Error("Usage: node dump_text.mjs <game dir>");

// Show Message, its continuation lines and choice options.
const kinds = new Map([
    [10110, "msg"],
    [20110, "  +"],
    [20140, "opt"],
]);
let total = 0;
for (const name of (await readdir(root)).filter((file) => /\.lmu$/i.test(file)).sort()) {
    const map = api.loadMap(await readFile(join(root, name)));
    try {
        for (const event of map.value.events) {
            for (const page of event.pages) {
                for (const command of page.event_commands) {
                    const kind = kinds.get(command.code);
                    if (!kind) continue;
                    console.log(`${name}:${event.id}:${page.id} ${kind} ${command.string}`);
                    total++;
                }
            }
        }
    } finally {
        map.free();
    }
}
console.error(`${total} strings`);
