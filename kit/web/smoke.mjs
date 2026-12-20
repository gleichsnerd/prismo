// smoke.mjs -- run the kit page's audio core in Node: hits, the four starter patterns, edits.
//   node smoke.mjs   (after ./build.sh)
import fs from 'fs';
const html = fs.readFileSync(new URL('./build/prismo-kit-demo.html', import.meta.url), 'utf8');
const core = html.match(/\n(class Core \{[\s\S]*?\n\})\nconst CORE/)[1];
const bytes = Buffer.from(html.match(/const WASM_B64 = "([^"]+)"/)[1], 'base64');
const Core = new Function(core + '; return Core;')();
const c = new Core(bytes, 48000);
const L = new Float32Array(128), R = new Float32Array(128);
const run = secs => { let peak = 0, sum = 0, n = 0, bad = 0, steps = new Set(), m; while (n < 48000 * secs) { m = c.render(L, R) || m; if (m) steps.add(m.step); for (let k = 0; k < 128; k++) { if (!Number.isFinite(L[k])) bad++; peak = Math.max(peak, Math.abs(L[k]), Math.abs(R[k])); sum += L[k] * L[k]; } n += 128; } return {peak: +peak.toFixed(3), rms: +Math.sqrt(sum / n).toFixed(3), bad, steps: steps.size}; };
for (let p = 0; p < 16; p++) c.on({t: 'hit', pad: p, vel: 1});
console.log('all pads at once', run(3));
const html2 = html;
const page = html2.match(/<script>\n\{([\s\S]*)\n\}\n<\/script>/)[1];
// the page's presets, through its own functions
const pats = new Function(page.match(/const pats = [\s\S]*?\n\}\)\(\);\n/)[0] + 'return pats;')();
const list = []; pats.forEach((pt, p) => pt.forEach((row, pad) => row.forEach((x, s) => { if (x.vel > 0) list.push([p, pad, s, x.vel, x.chance, x.flam, x.ratchet]); })));
c.on({t: 'steps', list}); c.on({t: 'kit', id: 'tempo', v: 96}); c.on({t: 'kit', id: 'swing', v: 0.56}); c.on({t: 'kit', id: 'volume', v: -9});
for (let p = 0; p < 4; p++) { c.on({t: 'queue', p}); c.on({t: 'play', on: true}); console.log('pattern', 'ABCD'[p], run(5)); c.on({t: 'play', on: false}); run(3); }
console.log('model change', c.on({t: 'model', pad: 0, m: 4, ids: ['tune', 'decay']}));
