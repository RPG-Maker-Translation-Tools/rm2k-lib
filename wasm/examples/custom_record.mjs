// Build a record of compressed integers by hand, read its fields back and check them.
import assert from "node:assert/strict";
import api from "../pkg-node/rm2k_wasm.js";

// A field is its chunk id, its length and its value, each a compressed integer.
const field = (id, value) => {
    const encoded = api.encodeVarint(value);
    return [...api.encodeVarint(id), ...api.encodeVarint(encoded.length), ...encoded];
};

// The position (300, 0). Field 1 is x; y keeps its default, so it is left out. A zero chunk ID ends a record.
const record = [...field(1, 300), 0];

const position = { x: 0, y: 0 };
for (let at = 0; record[at] !== 0; ) {
    const read = () => {
        const number = api.decodeVarint(Uint8Array.from(record.slice(at)));
        try {
            at += number.consumed;
            return number.value;
        } finally {
            number.free();
        }
    };
    const id = read();
    const length = read();
    const decoded = api.decodeVarint(Uint8Array.from(record.slice(at, at + length)));
    try {
        position[id === 1 ? "x" : "y"] = decoded.value;
    } finally {
        decoded.free();
    }
    at += length;
}

console.log(record.map((byte) => byte.toString(16).padStart(2, "0")).join(" "));
assert.deepEqual(position, { x: 300, y: 0 });
