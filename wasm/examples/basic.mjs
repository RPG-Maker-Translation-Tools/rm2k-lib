import { readFile, writeFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node basic.mjs RPG_RT.ldb edited.ldb");

const db = api.loadDatabase(await readFile(source));
let bytes;
try {
    const value = db.value;
    if (!value.actors.length) throw new Error("No actors in database");
    console.log("Renaming", value.actors[0].name);
    value.actors[0].name = "Hero";
    const engine = api.engineFromLdbId(value.system.ldb_id);
    bytes = api.saveDatabase(value, engine, true, db.header);
} finally {
    db.free();
}
const copy = api.loadDatabase(bytes);
try {
    if (copy.value.actors[0].name !== "Hero") throw new Error("Rename failed");
} finally {
    copy.free();
}
await writeFile(output, bytes, { flag: "wx" });
