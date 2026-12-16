// List the top-level fields of a database, map or save without loading it into a model.
import { readFile } from "node:fs/promises";
import api from "../pkg-node/rm2k_wasm.js";

const [source] = process.argv.slice(2);
if (!source) throw new Error("Usage: node walk_chunks.mjs <file.ldb|lmu|lsd>");

const file = api.walkChunks(await readFile(source));
try {
    console.log(new TextDecoder().decode(file.header));
    for (const field of file.fields) {
        console.log(`field 0x${field.id.toString(16).padStart(2, "0")}: ${field.data.length} bytes`);
    }
} finally {
    file.free();
}
