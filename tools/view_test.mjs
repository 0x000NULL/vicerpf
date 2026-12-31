// node tools/view_test.mjs: the sums of the window's 3D view and clip player (src/gui.html), on numbers worked out by hand. No cargo test
// runs the page's script.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';

const page = fs.readFileSync(new URL('../src/gui.html', import.meta.url), 'utf8');
// a top-level function or object of the page, up to the line that closes it at the first column
const part = start => {
  const from = page.indexOf('\n' + start);
  assert(from >= 0, `the page has no ${start}`);
  return page.slice(from, page.slice(from + 1).search(/^};?\r?$/m) + from + 3);
};
const { M4, keyed, placed } = vm.runInNewContext(part('const M4 = {') + part('function keyed(') + part('function placed(') + '\n;({ M4, keyed, placed })', { Float32Array, Array, Math });
const near = (got, want, what) => { assert.equal(got.length, want.length, what); want.forEach((w, i) => assert(Math.abs(got[i] - w) < 1e-5, `${what}: ${[...got]} is not ${want}`)); };

// between two keys on the straight line, and the first or last key outside them
const times = Float32Array.of(0, 1, 3), line = Float32Array.of(0, 0, 0, 2, 4, 6, 4, 4, 0);
for (const [t, want] of [[-1, [0, 0, 0]], [0, [0, 0, 0]], [0.5, [1, 2, 3]], [1, [2, 4, 6]], [2, [3, 4, 3]], [3, [4, 4, 0]], [9, [4, 4, 0]]]) near(keyed(times, line, 3, t), want, `line at ${t}`);
// a clip of one frame holds still
near(keyed(Float32Array.of(0), Float32Array.of(1, 2, 3), 3, 5), [1, 2, 3], 'one key');

// a quarter turn about y, its second key given as the same turn's other quaternion: half way is an eighth, at unit length
const s = Math.SQRT1_2, e = Math.PI / 8;
near(keyed(Float32Array.of(0, 1), Float32Array.of(0, 0, 0, 1, 0, -s, 0, -s), 4, 0.5), [0, Math.sin(e), 0, Math.cos(e)], 'the short way');

// an arm at (1, 0, 0) with a hand 2 further along x. The arm turns a quarter about z: the hand comes to (1, 2, 0), and a point of the
// hand's mesh goes with it through the inverse bind matrix
const nodes = [{ children: [1] }, { translation: [1, 0, 0], children: [2] }, { translation: [2, 0, 0] }], order = [[0, -1], [1, 0], [2, 1]];
const rest = placed(nodes, order, new Map()), bent = placed(nodes, order, new Map([[1, { rotation: [0, 0, s, s] }]]));
near(rest[2].slice(12, 15), [3, 0, 0], 'the hand at rest');
near(bent[2].slice(12, 15), [1, 2, 0], 'the hand turned');
const inverse = M4.trs([-3, 0, 0]);
near(M4.apply(M4.mul(rest[2], inverse), [3.5, 0, 0]), [3.5, 0, 0], 'a point at rest');
near(M4.apply(M4.mul(bent[2], inverse), [3.5, 0, 0]), [1, 2.5, 0], 'a point of the turned hand');
// a node the file gives a matrix keeps it
near(placed([{ matrix: [...M4.trs([5, 6, 7])] }], [[0, -1]], new Map())[0].slice(12, 15), [5, 6, 7], 'a matrix');

// the way a picture runs on a square that faces the eye: its right to the right and its top up, so a normal map's green goes up. Mirrored,
// its right runs left and the top is on the other side of it. A corner without an area gives nothing
const { rightward } = vm.runInNewContext(part('function rightward(') + '\n;({ rightward })', { Float32Array, Math });
const square = Float32Array.of(0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0), corners = Uint32Array.of(0, 1, 2, 0, 2, 3), turned = [];
for (const uv of [[0, 1, 1, 1, 1, 0, 0, 0], [1, 1, 0, 1, 0, 0, 1, 0]]) {
  const r = rightward(square, Float32Array.from(uv), corners);
  const [x, y, z, side] = r.slice(0, 4), long = Math.hypot(x, y, z);
  // the top: what the view adds the green along, with the square's own direction (0, 0, 1)
  turned.push([x / long, y / long, z / long], [-y / long * side, x / long * side, 0]);
}
near(turned.flat(), [1, 0, 0, 0, 1, 0, -1, 0, 0, 0, 1, 0], 'the right and the top of a picture');
near(rightward(square, new Float32Array(8), corners), [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1], 'a picture without a place');

// hairs: strips of two vertices across, 2 mm wide and 10 cm long. Each vertex knows the way from the middle of its hair
const { halfway, strands } = vm.runInNewContext(part('function halfway(') + part('function strands(') + '\n;({ halfway, strands })', { Float32Array, Uint32Array, Set, Math });
const strip = (x, points) => Array.from({ length: points }, (_, i) => [x, 0, 0.1 * i / (points - 1), x + 0.002, 0, 0.1 * i / (points - 1)]).flat();
const across = (first, points) => Array.from({ length: points - 1 }, (_, i) => [0, 1, 2, 1, 3, 2].map(k => first + 2 * i + k)).flat();
near(halfway(Float32Array.from(strip(0, 2))), [-0.001, 0, 0, 0, 0.001, 0, 0, 0, -0.001, 0, 0, 0, 0.001, 0, 0, 0], 'the middle of a hair');
// two hairs of three points, 5 cm apart: 2 layers on the two square centimetres they grow on, and they stay in their order
const few = Uint32Array.from([...across(0, 3), ...across(6, 3)]), thin = strands(Float32Array.from([...strip(0, 3), ...strip(0.05, 3)]), few);
near([thin.each, thin.wide, thin.layers], [12, 0.002, 2], 'two hairs');
assert.deepEqual([...thin.idx], [...few]);
// ten on one square centimetre are 20 layers: the first of them are spread over all, and none is lost
const many = strands(Float32Array.from(Array.from({ length: 10 }, () => strip(0, 2)).flat()), Uint32Array.from(Array.from({ length: 10 }, (_, h) => across(4 * h, 2)).flat()));
near([many.each, many.layers], [6, 20], 'ten hairs');
assert.deepEqual(Array.from({ length: 10 }, (_, h) => many.idx[6 * h] / 4), [0, 7, 4, 1, 8, 5, 2, 9, 6, 3]);

// the clips by category: by the parts of the name, and by folder when it has none. A name can be a clip and a category at once
const { byCategory } = vm.runInNewContext(page.match(/^const clipParts = .*$/m)[0] + part('function byCategory(') + '\n;({ byCategory })');
const dir = '/anim.rpf/clip_a.rpf/';
const top = byCategory([dir + 'run@fast@base.zcd', dir + 'run@fast@base@lod.zcd', dir + 'run@slow.zcd', '/data.rpf/cs_1.zad']);
const fast = top.kids.get('run').kids.get('fast');
assert.deepEqual([top.n, [...top.kids.keys()].join(), top.kids.get('run').n, fast.n], [4, 'run,data.rpf', 3, 2]);
assert.equal(JSON.stringify([top.kids.get('run').own, fast.own, fast.kids.get('base').own, top.kids.get('data.rpf').own]),
  JSON.stringify([[['slow', dir + 'run@slow.zcd']], [['base', dir + 'run@fast@base.zcd']], [['lod', dir + 'run@fast@base@lod.zcd']], [['cs_1', '/data.rpf/cs_1.zad']]]));

// who a clip is asked for on, when the ped does not come: `says` is what the server says to each request, in turn
const player = says => {
  const asked = [], pane = { innerHTML: '', firstChild: { isConnected: true }, querySelector: () => ({}) };
  const api = async url => {
    const [status, what] = says.shift() ?? [200];
    asked.push(new URLSearchParams(url.split('?')[1]).get('ped'));
    if (status !== 200) throw Object.assign(new Error(what), status && { status });
    return { arrayBuffer: async () => 0 };
  };
  const start = page.indexOf("\nlet clipPed = '';"), state = page.slice(start, page.indexOf('\nconst clipEye', start));
  const { play, pick } = vm.runInNewContext(page.match(/^const esc = .*$/m)[0] + state + part('async function playClip(') + '\n;({ play: playClip, pick: who => clipPed = who })',
    { api, enc: encodeURIComponent, u: x => x, $: () => ({}), clipEye: {}, document: { addEventListener() {} }, viewModel: async () => { throw new Error('no view here'); } });
  // `left` ends it once the ped has come, before anything is drawn
  const on = (clip, left = () => true) => play('/a.zcd', { clip }, pane, left).then(() => 'came', e => e.message);
  return { asked, pane, pick, on };
};
const [woman, man] = ['woman', 'man'].map(ped => () => ({ ped }));
// no answer says nothing of the ped: it is asked for again
let p = player([[0, 'Failed to fetch']]);
assert.deepEqual([await p.on(woman()), await p.on(woman()), await p.on(woman()), p.asked.join()], ['Failed to fetch', 'came', 'came', ',,']);
// a folder without a woman: her skeleton from then on, and a man as before. Who was picked stays picked
p = player([[500, 'no kit']]);
assert.deepEqual([await p.on(woman()), await p.on(woman()), await p.on(man()), p.asked.join()], ['came', 'came', 'came', ',skeleton,skeleton,']);
p = player([[500, 'no kit']]);
p.pick('man');
assert.deepEqual([await p.on(woman()), await p.on(woman()), p.pick('woman'), await p.on(man()), p.asked.join()], ['came', 'came', 'woman', 'came', 'man,skeleton,skeleton,woman']);
// a clip that cannot be shown on the skeleton either says nothing of the ped
p = player([[500, 'cut short'], [500, 'cut short']]);
assert.deepEqual([await p.on(woman()), await p.on(woman()), p.asked.join()], ['cut short', 'came', ',skeleton,']);
// a name from the game's files stays text in the page
p = player([]);
assert.equal(await p.on({ animals: ['a"><img src=x>'] }, () => false), 'no view here');
assert(p.pane.innerHTML.includes('<option value="a&quot;&gt;&lt;img src=x&gt;" selected>a&quot;&gt;&lt;img src=x&gt;</option>') && !p.pane.innerHTML.includes('<img'));
console.log('the 3D view and the clip player: ok');
