const $ = s => document.querySelector(s);
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const fmt = n => n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' KB' : (n / 1048576).toFixed(1) + ' MB';
const worker = new Worker('worker.js');
let seq = 0; const pending = new Map();
worker.onmessage = e => { const p = pending.get(e.data.id); pending.delete(e.data.id); e.data.ok ? p.res(e.data.data) : p.rej(new Error(e.data.error)); };
const ask = (cmd, args) => new Promise((res, rej) => { const id = ++seq; pending.set(id, { res, rej }); worker.postMessage({ id, cmd, args }); });
let gameFiles = null, namesFile = null;

$('#names').onchange = e => { namesFile = e.target.files[0]; if (gameFiles) start(); };
$('#dir').onchange = e => { gameFiles = [...e.target.files]; start(); };

async function start() {
  try {
    // the executable's name is the module's to say: one per platform it knows
    const exeNames = await ask('exe_names', { wasm: 'vicerpf_web.wasm' });
    const exe = gameFiles.find(f => exeNames.includes(f.name.toLowerCase()));
    if (!exe) return $('#status').textContent = `No ${exeNames.join(' or ')} in that folder.`;
    $('#status').textContent = 'Reading the executable…';
    const r = await ask('init', { wasm: 'vicerpf_web.wasm', exe, names: namesFile });
    const rpfs = gameFiles.filter(f => f.name.toLowerCase().endsWith('.rpf'));
    $('#status').textContent = `${rpfs.length} archives${r.names ? `, ${r.names} names` : ''}. Nothing leaves this tab.`;
    const tree = $('#tree'); tree.innerHTML = '';
    for (const f of rpfs.sort((a, b) => a.webkitRelativePath.localeCompare(b.webkitRelativePath))) {
      const label = f.webkitRelativePath.split('/').slice(1).join('/');
      const row = mkRow(label, true, 0, fmt(f.size));
      row.onclick = async () => { if (row.h === undefined) row.h = await ask('open', { file: f, label }); toggle(row, row.h, 0); };
      tree.append(row);
    }
  } catch (err) { $('#status').textContent = err.message; }
}

function mkRow(name, dir, depth, size) {
  const r = document.createElement('div');
  r.className = 'row'; r.style.paddingLeft = (10 + depth * 14) + 'px';
  r.innerHTML = `<span>${dir ? '📦' : '📄'}</span><span>${esc(name)}</span><span class="size">${size || ''}</span>`;
  return r;
}

async function toggle(row, h, depth) {
  if (row.kids) { row.kids.forEach(k => k.remove()); row.kids = null; return; }
  const list = await ask('list', { h });
  row.kids = []; let after = row;
  for (const e of list.entries) {
    const r = mkRow(e.name, e.archive, depth + 1, fmt(e.size));
    r.onclick = async ev => {
      ev.stopPropagation();
      if (e.archive) { if (r.h === undefined) r.h = await ask('nested', { h, i: e.i }); return toggle(r, r.h, depth + 1); }
      show(r, h, e, list.label);
    };
    after.after(r); after = r; row.kids.push(r);
  }
}

async function show(row, h, e, label) {
  document.querySelectorAll('.row.sel').forEach(x => x.classList.remove('sel')); row.classList.add('sel');
  const v = $('#view');
  v.innerHTML = `<h2>${esc(label + '/' + e.name)}</h2><div class="note">${fmt(e.size)}${e.encrypted ? ' · encrypted in the archive' : ''} · decoding…</div>`;
  try {
    const buf = new Uint8Array(await ask('read', { h, i: e.i }));
    const url = URL.createObjectURL(new Blob([buf]));
    const head = new TextDecoder('utf-8', { fatal: false }).decode(buf.subarray(0, 4096));
    const isText = buf.length && !head.includes('\0');
    let body;
    if (isText) body = new TextDecoder().decode(buf.subarray(0, 400000));
    else {
      const lines = [];
      for (let o = 0; o < Math.min(buf.length, 65536); o += 16) {
        const b = buf.subarray(o, o + 16);
        lines.push(o.toString(16).padStart(8, '0') + '  ' + [...b].map(x => x.toString(16).padStart(2, '0')).join(' ').padEnd(48) + '  ' + [...b].map(x => x >= 32 && x < 127 ? String.fromCharCode(x) : '.').join(''));
      }
      body = lines.join('\n');
    }
    v.innerHTML = `<h2>${esc(label + '/' + e.name)}</h2><p><a download="${esc(e.name)}" href="${url}"><button>Extract</button></a> <span class="note">${fmt(buf.length)}</span></p><pre></pre>`;
    v.querySelector('pre').textContent = body;
  } catch (err) { v.querySelector('.note').textContent = err.message; }
}
