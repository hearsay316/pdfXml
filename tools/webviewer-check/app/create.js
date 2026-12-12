// Builds one annotation per WebViewer annotation type, snapshots them and exports XFDF in several shapes.
window.createAll = async function (instance, log, save, snapshot) {
  const Core = instance.Core;
  const { Annotations, annotationManager, documentViewer } = Core;
  const Tools = Core.Tools || {};
  const TN = Tools.ToolNames || {};
  const tools = Core.toolModeMap || {};
  const Point = Core.Math.Point;
  const created = [];

  const color = (r, g, b) => new Annotations.Color(r, g, b);
  const RED = () => color(228, 66, 52);
  const BLUE = () => color(33, 110, 220);
  const YELLOW = () => color(255, 221, 74);
  const GREEN = () => color(60, 170, 80);
  const pt = (x, y) => new Point(x, y);

  function place(a, x, y, w, h) { a.X = x; a.Y = y; a.Width = w; a.Height = h; }
  // A deliberately slanted quad so the coordinate order in XFDF/PDF can be told apart.
  // Page space is top-left origin (y down): TL(100,100) TR(300,96) BL(100,120) BR(300,116)
  const slantedQuad = (x, y) => new Annotations.Quad(x, y + 20, x + 200, y + 16, x + 200, y, x, y + 4);
  function meta(a, label) {
    a.PageNumber = 1; a.Author = 'Tester'; a.Subject = label;
    // the public setter stores contents where the XFDF serializer reads them from
    try { a.setContents('contents of ' + label); } catch (e) { a.Contents = 'contents of ' + label; }
    a.DateCreated = new Date('2026-12-12T00:00:00Z');
    a.Listable = true; a.Printable = true; a.StrokeColor = RED();
  }
  const numberFormat = (factor, unit) => ({ factor, unit, decimalSymbol: '.', thousandsSymbol: ',', display: 'D', precision: 100, unitPrefix: '', unitSuffix: '', unitPosition: 'S' });
  // Same shape as WebViewer's internal default measure dictionary (see XFDFUtils.serializeMeasure).
  const defaultMeasure = () => ({ scale: '1 in = 1 in', axis: [numberFormat(72, 'in')], distance: [numberFormat(1, 'in')], area: [numberFormat(1, 'in')], ordinal: [numberFormat(1, 'in')] });
  const MEASURE_IT = {
    DISTANCE_MEASUREMENT: 'LineDimension', PERIMETER_MEASUREMENT: 'PolyLineDimension', AREA_MEASUREMENT: 'PolygonDimension',
    RECTANGULAR_AREA_MEASUREMENT: 'PolygonDimension', CLOUDY_RECTANGULAR_AREA_MEASUREMENT: 'PolygonDimension',
    ARC_MEASUREMENT: 'ArcDimension', ELLIPSE_MEASUREMENT: 'EllipseDimension',
  };
  function applyMeasure(a, toolName) {
    if (!MEASURE_IT[toolName]) throw new Error('unknown measurement: ' + toolName);
    a.IT = MEASURE_IT[toolName];
    a.Measure = defaultMeasure();
  }
  async function add(label, cls, build, ctorArgs) {
    const Ctor = typeof cls === 'string' ? Annotations[cls] : cls;
    let entry = { label, cls: Ctor ? Ctor.name : String(cls) };
    try {
      if (typeof Ctor !== 'function') throw new Error('class not found');
      const a = new Ctor(...(ctorArgs || []));
      meta(a, label);
      await build(a);
      annotationManager.addAnnotation(a);
      entry.annot = a;
      entry.elementName = a.elementName || Ctor.elementName;
      entry.id = a.Id;
    } catch (e) {
      entry.error = String((e && e.stack) || e).slice(0, 500);
      log('CREATE FAILED', label, entry.error.split('\n')[0]);
    }
    created.push(entry);
    return entry;
  }

  // ---------- Sticky notes (text) ----------
  await add('sticky-note', 'StickyAnnotation', a => { place(a, 40, 40, 25, 25); });
  await add('sticky-icon-help', 'StickyAnnotation', a => { place(a, 90, 40, 25, 25); a.Icon = 'Help'; });
  await add('count-measurement', 'StickyAnnotation', a => { place(a, 140, 40, 25, 25); a.setCustomData('trn-is-count', true); });
  {
    const parent = created[0].annot;
    await add('sticky-reply', 'StickyAnnotation', a => { place(a, 190, 40, 25, 25); a.InReplyTo = parent && parent.Id; a.ReplyType = 'R'; a.State = 'Accepted'; a.StateModel = 'Review'; });
  }

  // ---------- Text markup ----------
  let ty = 80;
  for (const [label, cls] of [['highlight', 'TextHighlightAnnotation'], ['underline', 'TextUnderlineAnnotation'], ['squiggly', 'TextSquigglyAnnotation'], ['strikeout', 'TextStrikeoutAnnotation']]) {
    await add(label, cls, a => { a.setQuads([slantedQuad(100, ty)]); place(a, 100, ty, 200, 24); a.StrokeColor = YELLOW(); });
    ty += 40;
  }

  // ---------- Free text ----------
  await add('freetext', 'FreeTextAnnotation', a => { place(a, 100, 260, 180, 40); a.TextColor = BLUE(); a.FillColor = YELLOW(); a.FontSize = '12pt'; a.Font = 'Helvetica'; a.TextAlign = 'left'; });
  await add('freetext-callout', Annotations.FreeTextAnnotation, a => { place(a, 320, 260, 180, 40); a.TextColor = BLUE(); a.setPath([pt(300, 330), pt(360, 300)]); a.setStartStyle('OpenArrow'); }, );
  await add('freetext-typewriter', Annotations.FreeTextAnnotation, a => { place(a, 100, 320, 180, 30); a.TextColor = BLUE(); });
  await add('freetext-date', Annotations.FreeTextAnnotation, a => { place(a, 320, 350, 180, 30); a.TextColor = BLUE(); a.ToolName = 'AnnotationCreateDateFreeText'; try { a.setDateFormat('dd/mm/yyyy'); } catch (e) { log('setDateFormat failed', String(e)); } });
  // fix the intent of the callout/typewriter entries (constructor arg form)
  try {
    const callout = created.find(c => c.label === 'freetext-callout').annot;
    callout.setIntent(Annotations.FreeTextAnnotation.Intent.FreeTextCallout);
    const tw = created.find(c => c.label === 'freetext-typewriter').annot;
    tw.setIntent(Annotations.FreeTextAnnotation.Intent.FreeTextTypeWriter);
  } catch (e) { log('setIntent failed', String(e)); }

  // ---------- Shapes ----------
  await add('rectangle', 'RectangleAnnotation', a => { place(a, 100, 420, 160, 90); a.StrokeThickness = 3; a.Style = 'solid'; a.FillColor = YELLOW(); });
  await add('rectangle-dashed', 'RectangleAnnotation', a => { place(a, 300, 420, 160, 90); a.StrokeThickness = 2; a.Style = 'dashed'; a.Dashes = [4, 2]; });
  await add('rectangle-cloudy', 'RectangleAnnotation', a => { place(a, 500, 420, 90, 90); a.setBorderStyle('cloudy'); try { a.setCloudIntensity(1); } catch (e) { log('setCloudIntensity failed', String(e)); } });
  await add('ellipse', 'EllipseAnnotation', a => { place(a, 100, 540, 120, 80); a.FillColor = GREEN(); a.StrokeThickness = 3; });
  await add('ellipse-dashed', 'EllipseAnnotation', a => { place(a, 260, 540, 120, 80); a.Style = 'dashed'; a.Dashes = '6,3'; });
  await add('ellipse-measurement', 'EllipseAnnotation', a => { place(a, 420, 540, 160, 80); applyMeasure(a, 'ELLIPSE_MEASUREMENT'); });

  // ---------- Lines ----------
  await add('line', 'LineAnnotation', a => { a.setStartPoint(100, 680); a.setEndPoint(220, 720); a.StrokeThickness = 2; });
  await add('line-dashed', 'LineAnnotation', a => { a.setStartPoint(100, 730); a.setEndPoint(220, 760); a.Style = 'dashed'; a.Dashes = [4, 2]; });
  await add('line-arrow', 'LineAnnotation', a => { a.setStartPoint(260, 680); a.setEndPoint(380, 720); a.setStartStyle('OpenArrow'); a.IT = 'LineArrow'; });
  await add('line-both-ends', 'LineAnnotation', a => { a.setStartPoint(260, 730); a.setEndPoint(380, 760); a.setStartStyle('ClosedArrow'); a.setEndStyle('Circle'); });
  await add('distance-measurement', 'LineAnnotation', a => { a.setStartPoint(420, 680); a.setEndPoint(540, 720); applyMeasure(a, 'DISTANCE_MEASUREMENT'); });

  // ---------- Polygon / polyline / arc (page 2) ----------
  const on2 = a => { a.PageNumber = 2; };
  const tri = [pt(80, 120), pt(200, 160), pt(120, 240)];
  await add('polygon', 'PolygonAnnotation', a => { on2(a); a.setPath(tri.map(p => pt(p.x, p.y))); a.StrokeThickness = 2; a.FillColor = YELLOW(); });
  await add('polygon-dashed', 'PolygonAnnotation', a => { on2(a); a.setPath([pt(260, 120), pt(380, 160), pt(300, 240)]); a.Style = 'dashed'; a.Dashes = [4, 2]; });
  await add('polygon-cloudy', 'PolygonAnnotation', a => { on2(a); a.setPath([pt(430, 120), pt(550, 160), pt(470, 240)]); a.setBorderStyle('cloudy'); try { a.setCloudIntensity(1); } catch (e) { log('setCloudIntensity(poly) failed', String(e)); } });
  await add('area-measurement', 'PolygonAnnotation', a => { on2(a); a.setPath([pt(80, 290), pt(200, 330), pt(120, 410)]); applyMeasure(a, 'AREA_MEASUREMENT'); });
  await add('rect-area-measurement', 'PolygonAnnotation', a => { on2(a); a.setPath([pt(260, 290), pt(400, 290), pt(400, 380), pt(260, 380)]); applyMeasure(a, 'RECTANGULAR_AREA_MEASUREMENT'); });
  await add('cloudy-rect-area-measurement', 'PolygonAnnotation', a => { on2(a); a.setPath([pt(440, 290), pt(580, 290), pt(580, 380), pt(440, 380)]); a.setBorderStyle('cloudy'); applyMeasure(a, 'CLOUDY_RECTANGULAR_AREA_MEASUREMENT'); });
  await add('polyline', 'PolylineAnnotation', a => { on2(a); a.setPath([pt(80, 460), pt(200, 500), pt(120, 580)]); a.StrokeThickness = 2; a.setStartStyle('OpenArrow'); a.setEndStyle('ClosedArrow'); });
  await add('perimeter-measurement', 'PolylineAnnotation', a => { on2(a); a.setPath([pt(260, 460), pt(380, 500), pt(300, 580)]); applyMeasure(a, 'PERIMETER_MEASUREMENT'); });
  await add('arc', 'ArcAnnotation', a => { on2(a); a.setPath([[440, 460], [500, 520], [560, 460]]); a.StrokeThickness = 2; });
  await add('arc-measurement', 'ArcAnnotation', a => { on2(a); a.setPath([[440, 600], [500, 660], [560, 600]]); applyMeasure(a, 'ARC_MEASUREMENT'); });

  // ---------- Free hand ----------
  await add('freehand', 'FreeHandAnnotation', a => { on2(a); a.setPath([pt(80, 650), pt(130, 680), pt(180, 640), pt(230, 690)], 0); a.setPath([pt(90, 700), pt(200, 720)], 1); a.StrokeThickness = 3; a.StrokeColor = BLUE(); });
  await add('freehand-highlight', Annotations.FreeHandAnnotation, a => { on2(a); a.setPath([pt(280, 650), pt(330, 670), pt(380, 645), pt(430, 680)], 0); a.StrokeThickness = 12; a.StrokeColor = YELLOW(); a.setIntent(Annotations.FreeHandAnnotation.Intent.InkHighlight); });
  await add('ink-signature', 'FreeHandAnnotation', a => { on2(a); a.setPath([pt(80, 740), pt(110, 710), pt(150, 750), pt(190, 715)], 0); a.StrokeThickness = 2; a.Subject = 'Signature'; });

  // ---------- Popups (as the note panel / tools would attach them) ----------
  function attachPopup(a, open) {
    const popup = new Annotations.PopupAnnotation();
    popup.PageNumber = a.PageNumber || 1;
    popup.X = (a.X || 0) + 30; popup.Y = (a.Y || 0) + 30; popup.Width = 112.5; popup.Height = 75;
    if (open) popup.open(); else popup.close();
    a.setPopup(popup);
    return popup;
  }
  for (const [label, open] of [['sticky-note', true], ['sticky-reply', false], ['highlight', true], ['freetext', true], ['rectangle', false], ['freehand', false]]) {
    try { const e = created.find(c => c.label === label); if (e && e.annot) attachPopup(e.annot, open); }
    catch (e) { log('popup attach failed for', label, String(e)); }
  }

  return { created, Core, Annotations, annotationManager, documentViewer, place, color, RED, BLUE, GREEN, applyMeasure, add, pt, on2, attachPopup };
};

// Second stage: stamps, carets, redaction, attachments, links, widgets, custom annotations.
window.createAll2 = async function (ctx, log, save, snapshot) {
  const { Annotations, annotationManager, documentViewer, place, RED, BLUE, GREEN, pt, add, created, on2 } = ctx;
  // ---------- Stamps (page 2 lower area, page 3 not available -> reuse) ----------
  await add('stamp-approved', 'StampAnnotation', a => { on2(a); place(a, 300, 700, 120, 40); a.Icon = 'Approved'; });
  await add('stamp-draft', 'StampAnnotation', a => { on2(a); place(a, 440, 700, 120, 40); a.Icon = 'Draft'; });
  await add('stamp-dot', 'StampAnnotation', a => { on2(a); place(a, 80, 770, 24, 24); a.setStampText('Dot'); });
  await add('stamp-tick', 'StampAnnotation', a => { on2(a); place(a, 120, 770, 24, 24); a.setStampText('Accepted'); });
  await add('stamp-change-view', 'StampAnnotation', a => { on2(a); place(a, 170, 770, 60, 24); a.ViewState = 'zoom=75'; });
  // image stamp drawn from a canvas
  try {
    const c = document.createElement('canvas'); c.width = 60; c.height = 40;
    const g = c.getContext('2d'); g.fillStyle = '#336edc'; g.fillRect(0, 0, 60, 40); g.fillStyle = '#fff'; g.font = '14px sans-serif'; g.fillText('IMG', 14, 25);
    const dataUrl = c.toDataURL('image/png');
    await add('stamp-image', 'StampAnnotation', async a => { on2(a); place(a, 260, 770, 60, 40); await a.setImageData(dataUrl); });
  } catch (e) { log('stamp-image setup failed', String(e)); }

  // ---------- Caret / redaction (page 1 right column) ----------
  await add('caret-insert', 'CaretAnnotation', a => { place(a, 540, 80, 10, 24); });
  await add('caret-replace', 'CaretAnnotation', a => { place(a, 560, 80, 10, 24); a.IT = 'Replace'; });
  await add('redaction', 'RedactionAnnotation', a => { a.setQuads([new Annotations.Quad(100, 128, 300, 124, 300, 100, 100, 104)]); place(a, 100, 100, 200, 28); try { a.OverlayText = 'REDACTED'; } catch (e) { log('OverlayText failed', String(e)); } });

  // ---------- File attachment / sound ----------
  await add('file-attachment', 'FileAttachmentAnnotation', async a => { place(a, 400, 40, 20, 30); a.Icon = 'Graph'; await a.setFileData(new TextEncoder().encode('hello attachment').buffer, 'text/plain', 'notes.txt'); });
  await add('sound', 'SoundAnnotation', a => { a.PageNumber = 1; a.X = 450; a.Y = 40; });

  // ---------- Links ----------
  await add('link-url', 'Link', a => { place(a, 100, 200, 120, 20); }, [{ actions: { U: [{ name: 'URI', uri: 'https://example.com/path?a=1&b=2' }] } }]);
  await add('link-page', 'Link', a => { place(a, 100, 225, 120, 20); }, [{ actions: { U: [{ name: 'GoTo', dest: { page: 2, fit: 'XYZ', top: 600, left: 40 } }] } }]);
  await add('link-named', 'Link', a => { place(a, 100, 250, 120, 20); }, [{ actions: { U: [{ name: 'GoTo', dest: { named: 'myDest' } }] } }]);

  // ---------- Form widgets ----------
  async function widget(label, cls, fieldName, build) {
    const entry = { label, cls, widget: true };
    try {
      const Field = Annotations.Forms && Annotations.Forms.Field;
      if (!Field) throw new Error('Annotations.Forms.Field missing');
      const field = new Field(fieldName);
      const w = new Annotations[cls](field);
      w.PageNumber = 1; w.Author = 'Tester';
      await build(w, field);
      annotationManager.addAnnotation(w);
      entry.annot = w; entry.id = w.Id; entry.elementName = w.elementName;
    } catch (e) {
      entry.error = String((e && e.stack) || e).slice(0, 500);
      log('WIDGET FAILED', label, entry.error.split('\n')[0]);
    }
    created.push(entry);
  }
  await widget('widget-text', 'TextWidgetAnnotation', 'text1', w => { place(w, 340, 80, 150, 24); w.setValue ? w.setValue('hello') : (w.value = 'hello'); });
  await widget('widget-multiline', 'TextWidgetAnnotation', 'multiline1', (w, f) => { place(w, 340, 110, 150, 24); try { w.setFieldFlag('Multiline', true); } catch (e) { log('Multiline flag failed', String(e)); } });
  await widget('widget-checkbox', 'CheckButtonWidgetAnnotation', 'checkbox1', w => { place(w, 340, 140, 20, 20); try { w.setValue ? w.setValue('Yes') : (w.value = 'Yes'); } catch (e) { log('checkbox value failed', String(e)); } });
  await widget('widget-radio', 'RadioButtonWidgetAnnotation', 'radio1', w => { place(w, 380, 140, 20, 20); });
  await widget('widget-radio-2', 'RadioButtonWidgetAnnotation', 'radio1', w => { place(w, 410, 140, 20, 20); });
  await widget('widget-pushbutton', 'PushButtonWidgetAnnotation', 'push1', w => { place(w, 340, 170, 80, 24); try { w.captions = { down: 'OK', normal: 'OK' }; } catch (e) { log('captions failed', String(e)); } });
  await widget('widget-combobox', 'ChoiceWidgetAnnotation', 'combo1', (w, f) => { place(w, 340, 200, 150, 24); try { w.setFieldOptions([{ label: 'Red', value: 'Red' }, { label: 'Blue', value: 'Blue' }]); w.setValue ? w.setValue('Red') : (w.value = 'Red'); } catch (e) { log('combo options failed', String(e)); } });
  await widget('widget-listbox', 'ListWidgetAnnotation', 'list1', (w, f) => { place(w, 340, 230, 150, 44); try { w.setFieldOptions([{ label: 'One', value: 'One' }, { label: 'Two', value: 'Two' }]); } catch (e) { log('list options failed', String(e)); } });
  await widget('widget-signature', 'SignatureWidgetAnnotation', 'signature1', w => { place(w, 340, 290, 150, 40); });
  await widget('widget-datepicker', 'DatePickerWidgetAnnotation', 'date1', w => { place(w, 340, 340, 150, 24); });

  // ---------- Custom annotation ----------
  try {
    class TriangleAnnotation extends Annotations.CustomAnnotation {
      constructor() { super('triangle'); this.Subject = 'Triangle'; }
    }
    const t = new TriangleAnnotation();
    place(t, 520, 700, 60, 60); t.PageNumber = 1; t.Author = 'Tester';
    annotationManager.addAnnotation(t);
    created.push({ label: 'custom-triangle', cls: 'TriangleAnnotation', annot: t, id: t.Id, elementName: t.elementName });
  } catch (e) { log('custom annotation failed', String(e)); created.push({ label: 'custom-triangle', error: String(e) }); }

  return created;
};
