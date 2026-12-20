# WebAssembly tests

Run commands from the repository root. The `wasm32` suites need [wasm-pack](https://github.com/wasm-bindgen/wasm-pack) with Node.js or Chrome.

The [host unit test](../src/lib.rs) checks that database IDs select the correct engine. It does not run the `wasm32` suites.

```sh
cargo test -p rm2k-wasm --lib
```

[`smoke.rs`](smoke.rs) runs in Node.js and checks all four formats, engine detection, errors and header preservation.

```sh
wasm-pack test --node wasm --locked
```

[`browser.rs`](browser.rs) checks the JavaScript objects a web page receives, including header bytes, diagnostic field names, escaped strings and exceptions.

```sh
wasm-pack test --headless --chrome wasm --locked
```

If the downloaded driver does not match Chrome, add `--chromedriver /path/to/chromedriver` before `wasm` to select a matching driver.

[`node.mjs`](node.mjs) imports the generated Node.js package, saves the database fixture and checks that the engine ID survives a reload.

```sh
wasm-pack build --release --target nodejs --out-dir pkg-node wasm --locked
node wasm/tests/node.mjs
```
