// Minimal static + save server for the WebViewer <-> pdfxml interop harness.
const http = require('http');
const fs = require('fs');
const path = require('path');

const ROOT = __dirname;
const WV = path.join(ROOT, 'node_modules/@pdftron/webviewer/public');
const WORK = path.join(ROOT, 'work');
const APP = path.join(ROOT, 'app');
const IN = path.join(WORK, 'in');
const OUT = path.join(WORK, 'out');
for (const d of [APP, IN, OUT]) fs.mkdirSync(d, { recursive: true });

const MIME = {
  '.html': 'text/html; charset=utf-8', '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8', '.wasm': 'application/wasm',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.gif': 'image/gif',
  '.svg': 'image/svg+xml', '.ico': 'image/x-icon', '.woff': 'font/woff', '.woff2': 'font/woff2',
  '.ttf': 'font/ttf', '.res': 'application/octet-stream', '.map': 'application/json',
  '.txt': 'text/plain; charset=utf-8', '.xfdf': 'application/xml; charset=utf-8',
  '.pdf': 'application/pdf', '.bcmap': 'application/octet-stream', '.wasm.gz': 'application/wasm',
};

function safeJoin(root, rel) {
  const full = path.normalize(path.join(root, rel));
  return full.startsWith(root) ? full : null;
}

function serveFile(res, file, cacheable) {
  fs.stat(file, (err, st) => {
    if (err || !st.isFile()) { res.writeHead(404); res.end('not found'); return; }
    const ext = path.extname(file).toLowerCase();
    res.writeHead(200, {
      'Content-Type': MIME[ext] || 'application/octet-stream',
      'Content-Length': st.size,
      'Cache-Control': cacheable ? 'public, max-age=3600' : 'no-store',
      'Access-Control-Allow-Origin': '*',
      // 跨页隔离：没有这两个头 WebViewer 会退回单线程版本。
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    });
    fs.createReadStream(file).pipe(res);
  });
}

const PORT = Number(process.env.PORT || 18765);
http.createServer((req, res) => {
  const u = new URL(req.url, 'http://x');
  if (req.method === 'POST' && u.pathname === '/save') {
    const name = u.searchParams.get('name') || 'unnamed';
    const file = safeJoin(OUT, name);
    if (!file) { res.writeHead(400); res.end('bad name'); return; }
    fs.mkdirSync(path.dirname(file), { recursive: true });
    const chunks = [];
    req.on('data', c => chunks.push(c));
    req.on('end', () => {
      fs.writeFileSync(file, Buffer.concat(chunks));
      res.writeHead(200, { 'Content-Type': 'text/plain' }); res.end('ok');
    });
    return;
  }
  if (req.method === 'GET' && u.pathname === '/__ping') { res.writeHead(200); res.end('pong'); return; }
  if (req.method !== 'GET') { res.writeHead(405); res.end(); return; }
  let file = null, cacheable = false;
  if (u.pathname.startsWith('/wv/')) {
    // webviewer.min.js / webviewer.esm.js live in the package root, everything else under public/
    const rel = u.pathname.slice(4);
    const root = /^webviewer\.(min|esm)\.js$/.test(rel) ? path.join(ROOT, 'node_modules/@pdftron/webviewer') : WV;
    file = safeJoin(root, rel); cacheable = true;
  }
  else if (u.pathname.startsWith('/app/')) file = safeJoin(APP, u.pathname.slice(5));
  else if (u.pathname.startsWith('/in/')) file = safeJoin(IN, u.pathname.slice(4));
  else if (u.pathname.startsWith('/work/')) file = safeJoin(WORK, u.pathname.slice(6));
  else if (u.pathname === '/') { res.writeHead(302, { Location: '/app/index.html' }); res.end(); return; }
  if (!file) { res.writeHead(400); res.end('bad path'); return; }
  serveFile(res, file, cacheable);
}).listen(PORT, '127.0.0.1', () => console.log('listening on http://127.0.0.1:' + PORT));
