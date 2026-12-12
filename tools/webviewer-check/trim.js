// Turns a WebViewer export into a small fixture: long base64 images and embedded
// appearance streams are replaced by placeholders, everything else is kept byte for byte.
// Usage: node trim.js <in.xfdf> <out.xfdf>
const fs = require('fs');
const [,, inFile, outFile] = process.argv;
let s = fs.readFileSync(inFile, 'utf8');
let images = 0, appearances = 0;
s = s.replace(/data:image\/[a-z]+;base64,[A-Za-z0-9+/=]{80,}/g, () => { images++; return 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='; });
s = s.replace(/<appearance\b[^>]*>[\s\S]*?<\/appearance>/g, () => { appearances++; return '<appearance xmlns="http://www.w3.org/1999/xhtml">PD94bWwgdmVyc2lvbj0iMS4wIiA/Pg==</appearance>'; });
const header = `<?xml version="1.0" encoding="UTF-8" ?>\n<!-- Apryse WebViewer 12.2.1 export, captured 2026-12-12 with tools/webviewer-check.\n     ${images} image payload(s) and ${appearances} appearance stream(s) replaced by placeholders. -->\n`;
s = s.replace(/^<\?xml[^>]*\?>\s*/, header);
fs.writeFileSync(outFile, s);
console.log(`wrote ${outFile}: ${s.length} chars, ${images} images, ${appearances} appearances trimmed`);
