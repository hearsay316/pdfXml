// Compares two WebViewer public-property snapshots keyed by annotation Id.
// Usage: node compare.js <title> <a.json> <b.json> [labelMap.json] [ignore,keys]
const fs = require('fs');
const load = (f) => JSON.parse(fs.readFileSync(f, 'utf8').replace(/^\uFEFF/, ''));
const [,, title, fa, fb, labelFile, ignoreList] = process.argv;
const IGNORE = new Set(('__label,__returned,isImporting,ToolName,DateModified,' + (ignoreList || '')).split(',').filter(Boolean));
const A = load(fa), B = load(fb);
const labels = {};
for (const x of A) if (x.__label) labels[x.Id] = x.__label;
if (labelFile && labelFile !== '-') { try { const d = load(labelFile); for (const x of d.annotations || d) if (x.__label) labels[x.Id] = x.__label; } catch (e) {} }
const keyOf = (x) => x.Id || JSON.stringify([x.__elementName, x.X, x.Y, x.Width, x.Height, x.PageNumber]);
const name = (x) => (labels[x.Id] ? labels[x.Id] : x.Id) + ` <${x.__elementName}> ${String(x.__types || '').split('<').pop()}`;
const norm = (v) => {
  if (v === undefined || v === null) return null;
  if (typeof v === 'number') return Math.abs(v) < 1e-6 ? 0 : Number(v.toFixed(4));
  if (typeof v === 'object' && !Array.isArray(v)) { const o = {}; for (const k of Object.keys(v).sort()) o[k] = norm(v[k]); return o; }
  if (Array.isArray(v)) return v.map(norm);
  if (typeof v === 'string' && /^DATE:/.test(v)) return 'DATE';
  return v;
};
const same = (a, b) => JSON.stringify(norm(a)) === JSON.stringify(norm(b));
const mapB = new Map(); for (const x of B) { const k = keyOf(x); if (!mapB.has(k)) mapB.set(k, []); mapB.get(k).push(x); }
let total = 0, identical = 0, missing = 0;
for (const a of A) {
  total++;
  const cands = mapB.get(keyOf(a)) || [];
  const b = cands.shift();
  if (!b) { missing++; console.log(`MISSING  ${name(a)}`); continue; }
  const diffs = [];
  for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (IGNORE.has(key)) continue;
    const va = a[key], vb = b[key];
    if (norm(va) === null && norm(vb) === null) continue;
    if (!same(va, vb)) diffs.push(`${key}: ${JSON.stringify(norm(va))} -> ${JSON.stringify(norm(vb))}`);
  }
  if (diffs.length) console.log(`CHANGED  ${name(a)}\n           ${diffs.join('\n           ')}`);
  else identical++;
}
console.log(`\n${title}\n  ${A.length} in A, ${B.length} in B; identical=${identical}; changed=${A.length - identical - missing}; missing=${missing}`);
const keysA = new Set(A.map(keyOf));
for (const x of B) if (!keysA.has(keyOf(x))) console.log(`EXTRA    ${name(x)}`);
