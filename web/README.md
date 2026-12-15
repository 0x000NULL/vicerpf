# vicerpf web

This is vicerpf in the browser. You pick your game folder, browse every archive (nested ones show as folders),
preview entries as text or hex, and extract them. Nothing gets installed and nothing gets uploaded. A worker reads
your own files a range at a time (`FileReaderSync` over `File.slice`), and a WebAssembly build of vicerpf-core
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
exports `exe_names` (the executables' names, one per platform, which is what the page looks for in the folder),
`load_exe`, `load_names`, `open_archive`, `list`, `open_nested` and `read_entry`. Their results are read with
`out_ptr`/`out_len`. See `src/lib.rs`. `node web/test.mjs <wasm> <game folder>` drives it the same way the worker
does, against the real files.

The page is `index.html`, `app.js` and `worker.js`. A Content-Security-Policy in `index.html` only lets the page load
those, the module and `blob:` downloads, and it can't connect to anything but its own origin. So "nothing is
uploaded" is enforced by the browser and doesn't just depend on what the code does. A policy in a page doesn't cover
the worker's own requests, though. For those you have to look at `worker.js`, and its one `fetch` is the module.

Chromium browsers and Firefox let you pick a folder (`webkitdirectory`). A 209 GB package lists right away, because
only the tables of contents get read until you open an entry.
