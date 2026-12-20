// Load every LCF file under a directory, save it back and compare. Nothing is written to disk.
import { readdir, readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import api from "../pkg-node/rm2k_wasm.js";
import { engineFor } from "./files.mjs";

const [root] = process.argv.slice(2);
if (!root) throw new Error("Usage: node fixture_check.mjs <dir>");

const formats = {
    ldb: [api.loadDatabase, api.saveDatabase],
    lmu: [api.loadMap, api.saveMap],
    lmt: [api.loadTreeMap, api.saveTreeMap],
    lsd: [api.loadSave, api.saveSave],
};
const engines = new Map();
async function dirEngine(path) {
    const dir = dirname(path);
    if (!engines.has(dir)) engines.set(dir, await engineFor(path));
    return engines.get(dir);
}

let exact = 0;
let differs = 0;
let failed = 0;
const entries = (await readdir(root, { recursive: true, withFileTypes: true }))
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name))
    .sort();
for (const path of entries) {
    const ext = path.slice(-3).toLowerCase();
    const format = formats[ext];
    if (!format || path.at(-4) !== ".") continue;
    const bytes = await readFile(path);
    try {
        const [load, save] = format;
        const file = load(bytes);
        try {
            const engine = ext === "ldb" ? api.engineFromLdbId(file.value.system.ldb_id) : await dirEngine(path);
            if (bytes.equals(save(file.value, engine, true, file.header))) {
                exact++;
            } else {
                differs++;
                console.log("DIFFERS", path);
            }
        } finally {
            file.free();
        }
    } catch (error) {
        failed++;
        console.log("FAILED ", path, error.message);
    }
}
console.log(`${exact} exact, ${differs} differ, ${failed} failed`);
if (differs || failed) process.exitCode = 1;
