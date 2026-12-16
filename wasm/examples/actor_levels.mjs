// Load a database, resolve the actor defaults and print each actor's level cap.
import { readFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";

const [source] = process.argv.slice(2);
if (!source) throw new Error("Usage: node actor_levels.mjs <RPG_RT.ldb>");

const db = api.loadDatabase(await readFile(source));
try {
    // Fills in the defaults RPG_RT applies after loading. Do not save the result for a byte-exact edit.
    const value = api.setupDatabase(db.value, api.engineFromLdbId(db.value.system.ldb_id));
    for (const actor of value.actors) console.log(`${actor.name}: up to level ${actor.final_level}`);
} finally {
    db.free();
}
