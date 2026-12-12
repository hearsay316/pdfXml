// Page-side orchestrator. Reads /app/job.json and exposes the result on window.__result.
(async () => {
  const out = { logs: [], done: false };
  window.__result = out;
  const safeJson = (x) => {
    try {
      const seen = new WeakSet();
      return JSON.stringify(x, (k, v) => {
        if (typeof v === 'function') return undefined;
        if (typeof v === 'object' && v !== null) { if (seen.has(v)) return '[circular]'; seen.add(v); }
        return v;
      });
    } catch (e) { return String(x); }
  };
  const log = (...a) => {
    const s = a.map(x => (typeof x === 'string' ? x : safeJson(x))).join(' ');
    out.logs.push(s);
    try { console.log(s); } catch (e) {}
  };
  const save = async (name, data) => {
    const body = typeof data === 'string' || data instanceof Uint8Array || data instanceof Blob || data instanceof ArrayBuffer ? data : JSON.stringify(data, null, 1);
    const r = await fetch('/save?name=' + encodeURIComponent(name), { method: 'POST', body });
    if (!r.ok) throw new Error('save failed: ' + name + ' ' + r.status);
  };
  const val = (v, depth) => {
    if (v === null || v === undefined) return v;
    const t = typeof v;
    if (t === 'string' || t === 'number' || t === 'boolean') return v;
    if (v instanceof Date) return 'DATE:' + v.toISOString();
    if (t === 'function') return undefined;
    if (Array.isArray(v)) {
      if (depth > 3) return '[array ' + v.length + ']';
      const arr = v.map(x => val(x, depth + 1)).filter(x => x !== undefined);
      if (arr.length > 64) return arr.slice(0, 64).concat(['... +' + (arr.length - 64) + ' more']);
      return arr;
    }
    if (t === 'object') {
      if (depth > 3) return '[obj]';
      const o = {};
      for (const k of Object.keys(v)) { const x = val(v[k], depth + 1); if (x !== undefined) o[k] = x; }
      return o;
    }
    return String(v);
  };
  const PUBLIC = ['X', 'Y', 'Width', 'Height', 'PageNumber', 'Subject', 'Author', 'Id', 'Listable', 'Printable', 'ReadOnly', 'Locked', 'Hidden', 'Invisible',
    'NoZoom', 'NoRotate', 'NoView', 'LockedContents', 'ToggleNoView', 'Rotation', 'Opacity', 'StrokeThickness', 'Style', 'Dashes', 'IT', 'Intent', 'Icon',
    'InReplyTo', 'ReplyType', 'State', 'StateModel', 'TextColor', 'FillColor', 'StrokeColor', 'FontSize', 'Font', 'TextAlign', 'TextVerticalAlign', 'BlendMode',
    'ViewState', 'ToolName', 'fieldName', 'OverlayText', 'url', 'page', 'elementName'];
  // Snapshot built only from WebViewer's public getters, so "created" and "imported" states are comparable.
  const snapshot = (a) => {
    const o = { __types: a.types ? a.types.join('<') : '', __elementName: a.elementName };
    for (const k of PUBLIC) {
      try { const v = a[k]; if (v !== undefined && v !== null && v !== '' && typeof v !== 'function') o[k] = val(v, 0); } catch (e) {}
    }
    const call = (name, fn) => { try { const v = fn(); if (v !== undefined && v !== null) o[name] = val(v, 0); } catch (e) {} };
    call('contents', () => a.getContents());
    call('quads', () => a.getQuads && a.getQuads().map(q => [q.x1, q.y1, q.x2, q.y2, q.x3, q.y3, q.x4, q.y4]));
    call('path', () => a.getPath && a.getPath().map(p => [p.x, p.y]));
    call('paths', () => a.getPaths && a.getPaths().map(ps => ps.map(p => [p.x, p.y])));
    call('start', () => { const p = a.getStartPoint && a.getStartPoint(); return p && [p.x, p.y]; });
    call('end', () => { const p = a.getEndPoint && a.getEndPoint(); return p && [p.x, p.y]; });
    call('startStyle', () => a.getStartStyle && a.getStartStyle());
    call('endStyle', () => a.getEndStyle && a.getEndStyle());
    call('intent', () => a.getIntent && a.getIntent());
    call('popup', () => { const p = a.getPopup && a.getPopup(); return p && { open: p.isOpen(), X: p.X, Y: p.Y, W: p.Width, H: p.Height, page: p.PageNumber }; });
    call('fieldName', () => a.getFieldName && a.getFieldName());
    call('value', () => a.getValue && a.getValue());
    call('fieldFlags', () => a.getFieldFlags && a.getFieldFlags());
    call('actions', () => {
      const acts = a.getActions && a.getActions();
      if (!acts) return undefined;
      const out = {};
      for (const trigger of Object.keys(acts)) {
        out[trigger] = (acts[trigger] || []).map((act) => {
          const d = act && act.dest;
          return { name: act && act.elementName, uri: act && act.uri, dest: d ? { page: d.page, fit: d.fit, top: d.top, left: d.left, right: d.right, bottom: d.bottom, zoom: d.zoom, name: d.name } : undefined };
        });
      }
      return out;
    });
    return o;
  };
  // Follows every GoTo action of a link the way a click would, and reports the page the viewer lands on.
  const linkProbe = (annotationManager, documentViewer) => {
    const rows = [];
    for (const a of annotationManager.getAnnotationsList()) {
      const acts = a.getActions && a.getActions();
      if (!acts || !acts.U) continue;
      for (const act of acts.U) {
        if (!act || act.elementName !== 'GoTo') continue;
        const dest = act.dest;
        let landed = null, error = null;
        try {
          if (typeof dest.df === 'function') dest.df(documentViewer);
          else if (typeof act.onTriggered === 'function') act.onTriggered(a, null, documentViewer);
          landed = documentViewer.getCurrentPage();
        } catch (e) { error = String(e); }
        rows.push({ id: a.Id, page: dest.page, fit: dest.fit, top: dest.top, zoom: dest.zoom, landedPage: landed, error });
      }
    }
    return rows;
  };
  const waitEvent = (emitter, okEvent, failEvent) => new Promise((resolve, reject) => {
    const onOk = () => { cleanup(); resolve(); };
    const onFail = (e) => { cleanup(); reject(new Error(failEvent + ': ' + safeJson(e && e.detail || e))); };
    const cleanup = () => { emitter.removeEventListener(okEvent, onOk); if (failEvent) emitter.removeEventListener(failEvent, onFail); };
    emitter.addEventListener(okEvent, onOk);
    if (failEvent) emitter.addEventListener(failEvent, onFail);
  });

  try {
    const job = await (await fetch('/work/job.json?ts=' + Date.now())).json();
    out.job = job;
    const t0 = performance.now();
    const options = Object.assign({
      path: '/wv',
      initialDoc: job.doc || '/in/blank.pdf',
      fullAPI: !!job.fullAPI,
      enableFilePicker: false,
      enableAnnotations: true,
      disableLogs: !!job.disableLogs,
    }, job.webviewerOptions || {});
    const instance = await WebViewer(options, document.getElementById('viewer'));
    const Core = instance.Core;
    const { Annotations, annotationManager, documentViewer } = Core;
    log('WebViewer ready in', Math.round(performance.now() - t0), 'ms; version', JSON.stringify(instance.version || (instance.UI && instance.UI.version) || null));
    if (!documentViewer.getDocument()) await waitEvent(documentViewer, 'documentLoaded', 'loadError');
    const pageInfo = (() => { try { const p = documentViewer.getPageInfo(1); return { width: p.width, height: p.height }; } catch (e) { return String(e); } })();
    log('document loaded; pages =', documentViewer.getPageCount(), 'pageInfo[1] =', safeJson(pageInfo));

    if (job.op === 'inventory') {
      const classes = [];
      for (const key of Object.keys(Annotations).sort()) {
        const v = Annotations[key];
        if (typeof v !== 'function' || !v.prototype) continue;
        let isAnnot = v === Annotations.Annotation;
        try { isAnnot = isAnnot || v.prototype instanceof Annotations.Annotation; } catch (e) {}
        if (!isAnnot) continue;
        const methods = Object.getOwnPropertyNames(v.prototype).filter(k => k !== 'constructor').map(k => k.trim()).filter((x, i, arr) => arr.indexOf(x) === i);
        const chain = []; let p = v; while (p && p !== Function.prototype) { chain.push(p.name); p = Object.getPrototypeOf(p); }
        classes.push({ key, elementName: v.elementName, chain, methods, staticKeys: Object.keys(v) });
      }
      await save('inventory.json', classes);
      // Element names WebViewer's XFDF importer can dispatch on (prototype.elementName of registered classes).
      const protoNames = {};
      for (const key of Object.keys(Annotations).sort()) {
        const v = Annotations[key];
        if (typeof v === 'function' && v.prototype && v.prototype.elementName) {
          const n = v.prototype.elementName;
          (protoNames[n] = protoNames[n] || []).push(key);
        }
      }
      await save('element-names.json', protoNames);
      log('prototype elementNames:', safeJson(Object.keys(protoNames).sort().join(' ')));
      log('annotation classes =', classes.length);
      log(classes.map(c => c.key + (c.elementName ? '(' + c.elementName + ')' : '')).join(', '));
      log('toolNames =', safeJson(Object.keys(Core.Tools && Core.Tools.ToolNames || {}).sort()));
      log('UI modHeaders has tools? ', safeJson(Object.keys(Core.toolModeMap || {}).length));
    }

    if (job.op === 'createAndExport') {
      const ctx = await window.createAll(instance, log, save, snapshot);
      await window.createAll2(ctx, log, save, snapshot);
      await new Promise(r => setTimeout(r, 2500));
      const list = annotationManager.getAnnotationsList();
      log('annotations in manager =', list.length, 'created entries =', ctx.created.length);
      const byLabel = new Map();
      for (const c of ctx.created) if (c.annot) byLabel.set(c.annot.Id, c.label);
      const snaps = [];
      for (const a of list) {
        const s = snapshot(a);
        s.__label = byLabel.get(a.Id) || '(auto)';
        snaps.push(s);
      }
      // per-annotation XFDF so that every element/attribute can be attributed to a type
      const perAnnot = [];
      for (const a of list) {
        try {
          const xfdf = await annotationManager.exportAnnotations({ annotList: [a] });
          perAnnot.push({ label: byLabel.get(a.Id) || '(auto)', id: a.Id, cls: a.constructor.name, xfdf });
        } catch (e) { perAnnot.push({ label: byLabel.get(a.Id), id: a.Id, error: String(e) }); }
      }
      await save('wv-created.json', { created: ctx.created.map(c => ({ label: c.label, cls: c.cls, elementName: c.elementName, id: c.id, error: c.error })), annotations: snaps });
      await save('wv-per-annot.json', perAnnot);
      const full = await annotationManager.exportAnnotations();
      await save('wv-export-full.xfdf', full);
      const noLinkWidget = await annotationManager.exportAnnotations({ links: false, widgets: false });
      await save('wv-export-nolinkwidget.xfdf', noLinkWidget);
      const command = await annotationManager.exportAnnotationCommand();
      await save('wv-export-command.xfdf', command);
      log('xfdf sizes: full =', full.length, 'noLinkWidget =', noLinkWidget.length, 'command =', command.length);
      // PDF with the annotations embedded, as WebViewer writes them. Skip the synthetic callout/sound
      // (known-bad geometry) and links (covered by a dedicated probe) so the worker can embed the rest.
      const skip = new Set(['freetext-callout', 'sound', 'link-url', 'link-page', 'link-named']);
      const embed = list.filter(a => !skip.has(byLabel.get(a.Id)));
      const embedLabels = Object.fromEntries(embed.map(a => [a.Id, byLabel.get(a.Id) || '(auto)']));
      await save('wv-embed-labels.json', embedLabels);
      let pdfOk = false;
      for (const attempt of [embed, embed.filter(a => !/widget/.test(byLabel.get(a.Id) || ''))]) {
        try {
          const xfdfForPdf = await annotationManager.exportAnnotations({ annotList: attempt });
          const data = await documentViewer.getDocument().getFileData({ xfdfString: xfdfForPdf, downloadType: 'pdf' });
          await save('wv-created.pdf', new Uint8Array(data));
          log('saved wv-created.pdf bytes =', data.byteLength, 'annotations embedded =', attempt.length);
          pdfOk = true;
          break;
        } catch (e) { log('getFileData failed:', String(e && (e.message || e.toString())), safeJson(e && (e.result || e.details || e))); }
      }
      out.pdfOk = pdfOk;
    }

    if (job.op === 'cjk') {
      // Non-ASCII text round trip: XFDF and PDF as written by WebViewer.
      const { Annotations, annotationManager } = Core;
      const cjk = job.text || '中文批注内容，测试。日本語テキスト 한국어 텍스트 ✓ 😀 café';
      const mk = (Ctor, x, y, w, h, extra) => { const a = new Ctor(); a.PageNumber = 1; a.X = x; a.Y = y; a.Width = w; a.Height = h; a.Author = '张三'; a.Subject = '中文主题'; a.setContents(cjk); a.Listable = true; extra && extra(a); annotationManager.addAnnotation(a); return a; };
      const types = job.types || ['sticky', 'freetext', 'highlight'];
      if (types.includes('sticky')) mk(Annotations.StickyAnnotation, 60, 60, 25, 25);
      if (types.includes('freetext')) mk(Annotations.FreeTextAnnotation, 60, 120, 300, 80, a => { a.TextColor = new Annotations.Color(33, 110, 220); a.FontSize = '12pt'; });
      if (types.includes('highlight')) mk(Annotations.TextHighlightAnnotation, 60, 240, 200, 20, a => a.setQuads([new Annotations.Quad(60, 260, 260, 260, 260, 240, 60, 240)]));
      await new Promise(r => setTimeout(r, job.wait || 1500));
      const xfdf = await annotationManager.exportAnnotations({ annotList: annotationManager.getAnnotationsList() });
      await save((job.id || 'wv-cjk') + '.xfdf', xfdf);
      // getFileData can hang for some content; never let that block the job.
      const data = await Promise.race([
        documentViewer.getDocument().getFileData({ xfdfString: xfdf, downloadType: 'pdf' }),
        new Promise((_, reject) => setTimeout(() => reject(new Error('getFileData timeout after 40s')), 40000)),
      ]);
      await save((job.id || 'wv-cjk') + '.pdf', new Uint8Array(data));
      log('saved ' + (job.id || 'wv-cjk') + '.xfdf (' + xfdf.length + ' chars) and .pdf (' + data.byteLength + ' bytes)');
    }

    if (job.op === 'importVerify') {
      const xfdf = await (await fetch('/in/' + job.file)).text();
      const tImport = performance.now();
      let returned = null;
      try {
        returned = await annotationManager.importAnnotations(xfdf);
      } catch (e) {
        out.importError = String((e && e.stack) || e);
        log('importAnnotations threw:', String(e));
      }
      log('importAnnotations returned', returned ? returned.length : null, 'annotations in', Math.round(performance.now() - tImport), 'ms');
      await new Promise(r => setTimeout(r, 1200));
      const list = annotationManager.getAnnotationsList();
      const snaps = list.map(a => { const s = snapshot(a); s.__returned = returned ? returned.includes(a) : null; return s; });
      await save(job.id + '.imported.json', snaps);
      if (job.linkProbe) {
        out.linkProbe = linkProbe(annotationManager, documentViewer);
        log('linkProbe:', safeJson(out.linkProbe));
      }
      const reexport = await annotationManager.exportAnnotations();
      await save(job.id + '.reexport.xfdf', reexport);
      log('after import: annotations in manager =', list.length, '->', job.id + '.imported.json');
    }

    if (job.op === 'loadPdf') {
      const loaded = waitEvent(documentViewer, 'documentLoaded', 'loadError');
      const annLoaded = waitEvent(documentViewer, 'annotationsLoaded');
      documentViewer.loadDocument('/in/' + job.file);
      await loaded;
      await annLoaded;
      const list = annotationManager.getAnnotationsList();
      const snaps = list.map(a => { const s = snapshot(a); s.__label = job.labels && job.labels[a.Id] || null; return s; });
      await save(job.id + '.loaded.json', snaps);
      if (job.linkProbe) {
        out.linkProbe = linkProbe(annotationManager, documentViewer);
        log('linkProbe:', safeJson(out.linkProbe));
      }
      const xfdf = await annotationManager.exportAnnotations();
      await save(job.id + '.exported.xfdf', xfdf);
      log('loaded pdf pages =', documentViewer.getPageCount(), 'annotations =', list.length);
    }
  } catch (e) {
    out.error = String((e && e.stack) || e);
    log('FATAL', out.error);
  }
  out.done = true;
})();
