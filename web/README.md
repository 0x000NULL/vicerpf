# vicerpf web

vicerpf in the browser: pick your game folder, browse every archive (nested ones as folders), preview
entries as text or hex and extract them. Nothing is installed and nothing is uploaded: a worker reads
your own files a range at a time (`FileReaderSync` over `File.slice`) and a WebAssembly build of
vicerpf-core decrypts and decompresses them, with the keys of your own `game_scarlett_master.exe`.
Your `names.txt` (from `vicerpf names build`) can be picked too, for entry names.

Build and serve (any static server; the page needs `vicerpf_web.wasm` beside it):

```
rustup target add wasm32-unknown-unknown
cargo build -p vicerpf-web --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/vicerpf_web.wasm web/
python -m http.server -d web 8000        # then open http://127.0.0.1:8000/
```

The module has a plain C interface (no generated glue): it imports `env.js_read(file, offset, len,
dst)` and exports `load_exe`, `load_names`, `open_archive`, `list`, `open_nested` and `read_entry`, whose
results are read with `out_ptr`/`out_len`; see `src/lib.rs`. `node web/test.mjs <wasm> <game folder>`
drives it the way the worker does, against the real files.

Chromium browsers and Firefox allow picking a folder (`webkitdirectory`); a 209 GB package lists at
once, since only the tables of contents are read until an entry is opened.
