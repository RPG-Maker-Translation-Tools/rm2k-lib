// Rename the first event of a map.
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";
import { engineFor } from "./files.mjs";

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node edit_map.mjs <Map0001.lmu> <output>");

const map = api.loadMap(await readFile(source));
let bytes;
try {
    const value = map.value;
    if (!value.events.length) throw new Error("No events on map");
    value.events[0].name = "Entrance";
    bytes = api.saveMap(value, await engineFor(source), true, map.header);
} finally {
    map.free();
}
const copy = api.loadMap(bytes);
try {
    assert.equal(copy.value.events[0].name, "Entrance");
} finally {
    copy.free();
}
await writeFile(output, bytes, { flag: "wx" });
