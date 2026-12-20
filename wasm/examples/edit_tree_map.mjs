// Rename the starting map in the map tree.
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";
import { engineFor } from "./files.mjs";

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node edit_tree_map.mjs <RPG_RT.lmt> <output>");

const tree = api.loadTreeMap(await readFile(source));
let bytes;
try {
    const value = tree.value;
    const start = value.maps.find((map) => map.id === value.start.party_map_id);
    if (!start) throw new Error("Starting map not found");
    start.name = "Home";
    bytes = api.saveTreeMap(value, await engineFor(source), true, tree.header);
} finally {
    tree.free();
}
const copy = api.loadTreeMap(bytes);
try {
    assert.ok(copy.value.maps.some((map) => map.name === "Home"));
} finally {
    copy.free();
}
await writeFile(output, bytes, { flag: "wx" });
