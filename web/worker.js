// vicerpf web worker: owns the WebAssembly module and the user's File objects. The module reads them
// through js_read: FileReaderSync over File.slice, so only the ranges it asks for are read, and nothing
// is sent anywhere.
let w, mem, files = [];
const reader = new FileReaderSync();

function js_read(file, off, len, dst) {
  const f = files[file];
  if (!f) return 0;
  const buf = reader.readAsArrayBuffer(f.slice(off, off + len));
  new Uint8Array(mem.buffer, dst, buf.byteLength).set(new Uint8Array(buf));
  return buf.byteLength;
}

const out = () => new Uint8Array(mem.buffer, w.out_ptr(), w.out_len()).slice();
const text = () => new TextDecoder().decode(out());
function call(r) { if (r !== 0) throw new Error(text()); }
function str(s) {
  const b = new TextEncoder().encode(s);
  const p = w.alloc(b.length);
  new Uint8Array(mem.buffer, p, b.length).set(b);
  return [p, b.length];
}

// The module is instantiated once, when first asked for.
let loaded;
async function instantiate(wasm) {
  loaded ??= WebAssembly.instantiateStreaming(fetch(wasm), { env: { js_read } }).then(({ instance }) => { w = instance.exports; mem = w.memory; });
  await loaded;
}

const handlers = {
  // the names of the game executables the module knows (one per platform)
  async exe_names({ wasm }) {
    await instantiate(wasm);
    call(w.exe_names());
    return JSON.parse(text());
  },
  async init({ wasm, exe, names }) {
    await instantiate(wasm);
    files = [exe];
    call(w.load_exe());
    let n = 0;
    if (names) {
      const b = new Uint8Array(await names.arrayBuffer());
      const p = w.alloc(b.length);
      new Uint8Array(mem.buffer, p, b.length).set(b);
      call(w.load_names(p, b.length));
      n = JSON.parse(text()).names;
    }
    return { names: n };
  },
  open({ file, label }) {
    files.push(file);
    const [p, l] = str(label);
    call(w.open_archive(files.length - 1, file.size, p, l));
    return Number(text());
  },
  list({ h }) { call(w.list(h)); return JSON.parse(text()); },
  nested({ h, i }) { call(w.open_nested(h, i)); return Number(text()); },
  read({ h, i }) { call(w.read_entry(h, i)); return out().buffer; },
};

onmessage = async (e) => {
  const { id, cmd, args } = e.data;
  try {
    const data = await handlers[cmd](args);
    postMessage({ id, ok: true, data }, data instanceof ArrayBuffer ? [data] : []);
  } catch (err) {
    postMessage({ id, ok: false, error: String(err.message || err) });
  }
};
