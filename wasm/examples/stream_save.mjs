// Write a database to a file chunk by chunk, without building it as one array first.
import { closeSync, openSync, writeSync } from "node:fs";
import { readFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";

const [source, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node stream_save.mjs <RPG_RT.ldb> <output>");

const db = api.loadDatabase(await readFile(source));
let size = 0;
try {
    const engine = api.engineFromLdbId(db.value.system.ldb_id);
    const file = openSync(output, "wx");
    try {
        api.saveDatabaseStream(db.value, engine, true, db.header, (chunk) => {
            writeSync(file, chunk);
            size += chunk.length;
        });
    } finally {
        closeSync(file);
    }
} finally {
    db.free();
}
console.log(`Wrote ${size} bytes`);
