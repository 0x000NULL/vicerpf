# vicerpf web

This is vicerpf in the browser. You pick your game folder and browse every archive. Nested ones show as folders. You
can preview entries as text or hex, and extract them. Nothing gets installed and nothing gets uploaded. A worker
reads your own files a range at a time (`FileReaderSync` over `File.slice`). A WebAssembly build of vicerpf-core
decrypts and decompresses them with the keys from your own `game_scarlett_master.exe`. You can also pick your
`names.txt` (from `vicerpf names build`) to get entry names.

Build and serve it with any static server. The page needs `vicerpf_web.wasm` next to it:

```
rustup target add wasm32-unknown-unknown
cargo build -p vicerpf-web --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/vicerpf_web.wasm web/
python -m http.server -d web 8000        # then open http://127.0.0.1:8000/
```

The module has a plain C interface with no generated glue. It imports `env.js_read(file, offset, len, dst)`. It
exports `exe_names`, `load_exe`, `load_names`, `open_archive`, `list`, `open_nested` and `read_entry`. Their results
are read with `out_ptr`/`out_len`. `exe_names` gives the executables' names, one per platform. That's what the page
looks for in the folder. See `src/lib.rs`. `node web/test.mjs <wasm> <game folder>` drives it the same way the worker
does, against the real files.

The page is `index.html`, `app.js` and `worker.js`. A Content-Security-Policy in `index.html` only lets the page load
those, the module and `blob:` downloads. It can't connect to anything but its own origin. So the browser enforces
"nothing is uploaded". It doesn't just depend on what the code does. But a policy in a page doesn't cover the
worker's own requests. For those you have to look at `worker.js`. Its one `fetch` is the module.

Chromium browsers and Firefox let you pick a folder (`webkitdirectory`). A 209 GB package lists right away. Only the
tables of contents get read until you open an entry.
