// smoke.mjs -- run the page's audio core in Node: every demo, every instrument, no NaN, sane levels.
//   node smoke.mjs   (after ./build.sh)
import fs from 'fs';
const html = fs.readFileSync(new URL('./build/prismo-sampler-demo.html', import.meta.url), 'utf8');
const core = html.match(/\n(class Core \{[\s\S]*?\n\})\nconst CORE/)[1];
const b64 = html.match(/const WASM_B64 = "([^"]+)"/)[1];
const bytes = Buffer.from(b64, 'base64');
const page = html.match(/<script>\n\{([\s\S]*)\n\}\n<\/script>/)[1];
const demoSrc = page.match(/function demo\(i\) \{[\s\S]*?\n\}\n/)[0];
const demo = new Function(demoSrc + 'return demo;')();
const Core = new Function(core + '; return Core;')();
let t = performance.now();
const c = new Core(bytes, 48000);
console.log('setup', (performance.now() - t).toFixed(0), 'ms');
const zones = c.on({t: 'hello'}).zones;
console.log('zones', zones.map(z => z.length).join(' '));
let bad = 0;
for (let i = 0; i < 4; i++) {
  c.on({t: 'choose', i, ids: ['volume', 'quality']});
  c.on({t: 'seq', evs: demo(i)});
  const L = new Float32Array(128), R = new Float32Array(128);
  let peak = 0, sum = 0, n = 0, maxv = 0, secs = 0; t = performance.now();
  while (n < 48000 * 30) {
    const m = c.render(L, R);
    for (let k = 0; k < 128; k++) { if (!Number.isFinite(L[k]) || !Number.isFinite(R[k])) bad++; peak = Math.max(peak, Math.abs(L[k]), Math.abs(R[k])); sum += L[k] * L[k]; }
    n += 128;
    if (m) { maxv = Math.max(maxv, m.voices); if (!m.playing && m.voices === 0 && n > 48000) break; }
  }
  console.log(['keys', 'kit', 'pad', 'alias'][i], 'secs', (n / 48000).toFixed(1), 'peak', peak.toFixed(3), 'rms', Math.sqrt(sum / n).toFixed(3), 'max voices', maxv, 'cpu', ((performance.now() - t) / (n / 48)).toFixed(3));
}
if (bad) { console.log('NaN or infinity:', bad); process.exit(1); }
