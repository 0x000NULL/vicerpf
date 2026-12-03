// node web/test.mjs <wasm> <game folder>: the module through the calls the page's worker makes, reading
// the files by range as FileReaderSync over File.slice does in the browser.
import fs from 'node:fs';
import path from 'node:path';

const [wasmPath, game] = process.argv.slice(2);
let files = [], fds = [], mem;
const { instance } = await WebAssembly.instantiate(fs.readFileSync(wasmPath), {
  env: {
    js_read(file, off, len, dst) {
      return fs.readSync(fds[file], new Uint8Array(mem.buffer, dst, len), 0, len, off);
    },
  },
});
const w = instance.exports;
mem = w.memory;
const out = () => new Uint8Array(mem.buffer, w.out_ptr(), w.out_len()).slice();
const text = () => new TextDecoder().decode(out());
const call = (r) => { if (r !== 0) throw new Error(text()); return text(); };
const str = (s) => { const b = new TextEncoder().encode(s); const p = w.alloc(b.length); new Uint8Array(mem.buffer, p, b.length).set(b); return [p, b.length]; };

// the executable's name is the module's to say, as the page asks it
const exeName = JSON.parse(call(w.exe_names())).find(n => fs.existsSync(path.join(game, n)));
console.log('executable:', exeName);
files = [path.join(game, exeName), path.join(game, 'common.rpf')];
fds = files.map(f => fs.openSync(f, 'r'));
let t = Date.now();
call(w.load_exe());
console.log('exe loaded in', Date.now() - t, 'ms');
const [lp, ll] = str('common.rpf');
const h = Number(call(w.open_archive(1, fs.statSync(files[1]).size, lp, ll)));
const list = JSON.parse(call(w.list(h)));
console.log(list.label, list.entries.length, 'entries');
const i = list.entries.findIndex(e => e.name.includes('version'));
call(w.read_entry(h, i >= 0 ? i : 0));
console.log(list.entries[i >= 0 ? i : 0].name, '->', JSON.stringify(text().slice(0, 60)));
const nested = list.entries.find(e => e.archive);
if (nested) {
  const h2 = Number(call(w.open_nested(h, nested.i)));
  console.log('nested', JSON.parse(call(w.list(h2))).entries.length, 'entries');
}
