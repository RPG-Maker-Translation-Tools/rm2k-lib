// Set the party's gold in a save.
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";
import { engineFor } from "./files.mjs";

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node edit_save.mjs <Save01.lsd> <output>");

const save = api.loadSave(await readFile(source));
let bytes;
try {
    const value = save.value;
    value.inventory.gold = 500;
    bytes = api.saveSave(value, await engineFor(source), true, save.header);
} finally {
    save.free();
}
const copy = api.loadSave(bytes);
try {
    assert.equal(copy.value.inventory.gold, 500);
} finally {
    copy.free();
}
await writeFile(output, bytes, { flag: "wx" });
