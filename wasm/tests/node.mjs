import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import wasm from "../pkg-node/rm2k_wasm.js";

const {
  decodeVarint,
  encodeVarint,
  engineFromLdbId,
  loadDatabase,
  saveDatabase,
  saveDatabaseStream,
  setupDatabase,
  walkChunks,
} = wasm;

const fixture = readFileSync(new URL("../../tests/fixtures/RPG_RT.ldb", import.meta.url));
const database = loadDatabase(fixture);
let output;
let engineId;
let engine;
try {
  const value = database.value;
  engineId = value.system.ldb_id;
  assert.equal(typeof engineId, "number");
  engine = engineFromLdbId(engineId);
  output = saveDatabase(value, engine, true, database.header);
  assert.ok(output instanceof Uint8Array);

  const chunks = [];
  saveDatabaseStream(value, engine, true, database.header, (chunk) => {
    assert.ok(chunk instanceof Uint8Array);
    chunks.push(chunk);
  });
  assert.deepEqual(Buffer.concat(chunks), Buffer.from(output));

  const resolved = setupDatabase(value, engine);
  assert.ok(Array.isArray(resolved.actors));
} finally {
  database.free();
}

const reloaded = loadDatabase(output);
try {
  assert.equal(reloaded.value.system.ldb_id, engineId);
} finally {
  reloaded.free();
}

const walked = walkChunks(fixture);
try {
  assert.equal(new TextDecoder().decode(walked.header), "LcfDataBase");
  const fields = walked.fields;
  assert.ok(fields.length > 0);
  assert.equal(walked.fields.length, fields.length);
  assert.ok(fields[0].data instanceof Uint8Array);
} finally {
  walked.free();
}

const encoded = encodeVarint(300);
assert.deepEqual(Array.from(encoded), [0x82, 0x2c]);
const decoded = decodeVarint(encoded);
try {
  assert.equal(decoded.value, 300);
  assert.equal(decoded.consumed, 2);
} finally {
  decoded.free();
}
assert.equal(decodeVarint(new Uint8Array([0x80])), undefined);
