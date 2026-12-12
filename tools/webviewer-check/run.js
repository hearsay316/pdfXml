// Drives the interop page in headless Chrome/Edge. Usage: node run.js jobs.json [timeoutMs]
const puppeteer = require('puppeteer-core');
const fs = require('fs');
const path = require('path');

const CHROME = process.env.CHROME || 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe';
const BASE = process.env.BASE || 'http://127.0.0.1:18765';
const jobs = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const timeoutMs = Number(process.argv[3] || 240000);

(async () => {
  const browser = await puppeteer.launch({
    executablePath: CHROME,
    headless: true,
    args: ['--no-sandbox', '--disable-setuid-sandbox', '--disable-dev-shm-usage', '--disable-gpu'],
    defaultViewport: { width: 1280, height: 900 },
  });
  let failed = false;
  try {
    for (const job of jobs) {
      fs.mkdirSync(path.join(__dirname, 'work'), { recursive: true });
      fs.writeFileSync(path.join(__dirname, 'work/job.json'), JSON.stringify(job));
      const page = await browser.newPage();
      const title = job.id || job.op;
      page.on('console', msg => {
        const type = msg.type();
        if (type === 'error' || type === 'warning' || job.verbose) {
          console.log(`[page:${type}] ${msg.text().slice(0, 600)}`);
        }
      });
      page.on('pageerror', err => console.log(`[pageerror] ${String(err).slice(0, 800)}`));
      page.on('requestfailed', req => console.log(`[reqfailed] ${req.url().slice(0, 200)} ${req.failure() && req.failure().errorText}`));
      const t0 = Date.now();
      await page.goto(BASE + '/app/index.html', { waitUntil: 'load', timeout: 60000 });
      try {
        await page.waitForFunction('window.__result && window.__result.done', { timeout: timeoutMs });
      } catch (e) {
        console.log(`[job ${title}] TIMEOUT after ${Date.now() - t0}ms`);
        failed = true;
        await page.close();
        continue;
      }
      const result = await page.evaluate(() => window.__result);
      for (const line of result.logs || []) console.log(`[${title}] ${line}`);
      if (result.error) { failed = true; console.log(`[${title}] ERROR: ${result.error}`); }
      else console.log(`[${title}] done in ${Date.now() - t0}ms`);
      await page.close();
    }
  } finally {
    await browser.close();
  }
  process.exit(failed ? 1 : 0);
})().catch(e => { console.error(e); process.exit(2); });
