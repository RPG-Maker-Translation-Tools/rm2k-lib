import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import wasm from "../pkg-node/rm2k_wasm.js";

const { engineFromLdbId, loadDatabase, saveDatabase } = wasm;

const fixture = readFileSync(new URL("../../tests/fixtures/RPG_RT.ldb", import.meta.url));
const database = loadDatabase(fixture);
const value = database.value;
const engineId = value.system.ldb_id;
assert.equal(typeof engineId, "number");
const output = saveDatabase(value, engineFromLdbId(engineId), true, database.header);
assert.ok(output instanceof Uint8Array);
const reloaded = loadDatabase(output);
assert.equal(reloaded.value.system.ldb_id, engineId);
database.free();
reloaded.free();
