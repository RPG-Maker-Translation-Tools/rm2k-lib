// Write a database as JSON, over the same model as the Rust `serde` support.
import { readFile, writeFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node to_json.mjs <RPG_RT.ldb> <output.json>");

const db = api.loadDatabase(await readFile(source));
let json;
try {
    json = JSON.stringify(db.value, null, 2);
} finally {
    db.free();
}
await writeFile(output, json, { flag: "wx" });
