// Loading helpers shared by the examples.
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import api from "../pkg-node/rm2k_wasm.js";

// The engine comes from the `RPG_RT.ldb` beside a map, map tree or save.
export async function engineFor(path) {
    const db = api.loadDatabase(await readFile(join(dirname(path), "RPG_RT.ldb")));
    try {
        return api.engineFromLdbId(db.value.system.ldb_id);
    } finally {
        db.free();
    }
}
