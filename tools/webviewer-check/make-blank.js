// Generates a tiny valid blank PDF (N pages, 612x792) with a correct xref table.
const fs = require('fs');
const pages = Number(process.argv[2] || 2);
const out = process.argv[3] || 'in/blank.pdf';
const objs = [];
objs[1] = '<< /Type /Catalog /Pages 2 0 R >>';
const kids = Array.from({ length: pages }, (_, i) => `${4 + i * 2} 0 R`).join(' ');
objs[2] = `<< /Type /Pages /Kids [${kids}] /Count ${pages} >>`;
objs[3] = '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>';
for (let i = 0; i < pages; i++) {
  const pn = 4 + i * 2, cn = 5 + i * 2;
  objs[pn] = `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents ${cn} 0 R >>`;
  const stream = `BT /F1 24 Tf 72 700 Td (Page ${i + 1}) Tj ET\n`;
  objs[cn] = `<< /Length ${Buffer.byteLength(stream, 'latin1')} >>\nstream\n${stream}endstream`;
}
const latin1 = (s) => Buffer.from(s, 'latin1');
const parts = [latin1('%PDF-1.4\n%\xe2\xe3\xcf\xd3\n')];
let length = parts[0].length;
const offsets = [0];
for (let i = 1; i < objs.length; i++) {
  offsets[i] = length;
  const chunk = latin1(`${i} 0 obj\n${objs[i]}\nendobj\n`);
  parts.push(chunk); length += chunk.length;
}
const xref = length;
let tail = `xref\n0 ${objs.length}\n0000000000 65535 f \n`;
for (let i = 1; i < objs.length; i++) tail += String(offsets[i]).padStart(10, '0') + ' 00000 n \n';
tail += `trailer\n<< /Size ${objs.length} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
parts.push(latin1(tail));
const buf = Buffer.concat(parts);
fs.mkdirSync(require('path').dirname(out), { recursive: true });
fs.writeFileSync(out, buf);
console.log(`wrote ${out} (${buf.length} bytes, ${pages} pages)`);
