// Insert a Show Message command into the first page of a map's first event.
import { readFile, writeFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";
import { engineFor } from "./files.mjs";

const SHOW_MESSAGE = 10110;

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node add_message.mjs <Map0001.lmu> <output>");

const map = api.loadMap(await readFile(source));
let bytes;
try {
    const value = map.value;
    const page = value.events[0]?.pages[0];
    if (!page) throw new Error("No event pages on map");
    page.trigger = 0; // Action button.
    page.condition.flags.switch_a = true;
    page.condition.switch_a_id = 7;
    page.event_commands.unshift({ code: SHOW_MESSAGE, indent: 0, string: "Welcome!", parameters: [] });
    bytes = api.saveMap(value, await engineFor(source), true, map.header);
} finally {
    map.free();
}
await writeFile(output, bytes, { flag: "wx" });
