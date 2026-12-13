//! Interoperability with Apryse WebViewer 12.2.1.
//!
//! The fixtures under `tests/fixtures/webviewer/` are real WebViewer output (long image and
//! appearance payloads replaced by placeholders) plus a hand-written spec-style sample.
//! See `WEBVIEWER_COMPATIBILITY_PLAN.md` for the problem numbers referenced below (#1 … #23).
use lopdf::Object::{
    Array, Dictionary as Dict, Integer, Name, Real, Reference, String as PdfString,
};
use lopdf::{Dictionary, Object, StringFormat};
use pdfxml::{
    load_annotations_from_pdf, load_annotations_from_pdf_with_report, load_xfdf_with_options,
    Annotation, BorderStyle, LinkPageNumbering, LinkTarget, PdfAnnotationExporter,
    XfdfDiagnosticCode, XfdfDiagnosticSeverity, XfdfDocument, XfdfParseMode, XfdfParseOptions,
    XFDF_NAMESPACE,
};
use std::collections::BTreeSet;
use std::fs;
use tempfile::NamedTempFile;

fn fixture(name: &str) -> String {
    fs::read_to_string(format!("tests/fixtures/webviewer/{name}"))
        .unwrap_or_else(|error| panic!("read fixture {name}: {error}"))
}

fn xml(annots: &str) -> String {
    format!(
        r##"<xfdf xmlns="{XFDF_NAMESPACE}" xml:space="preserve"><annots>{annots}</annots></xfdf>"##
    )
}

fn parse(annots: &str) -> XfdfDocument {
    XfdfDocument::parse(&xml(annots)).unwrap()
}

fn export_new(document: &XfdfDocument) -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    PdfAnnotationExporter::new()
        .export_to_new_pdf(document, file.path())
        .unwrap();
    file
}

/// A one-page PDF whose only page carries `annotations`.
/// `indirect_annots` puts the annotation array in its own object, the way most viewers save PDFs.
fn pdf_with(annotations: Vec<Dictionary>, indirect_annots: bool) -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    let mut doc = lopdf::Document::with_version("1.5");
    let pages_id = doc.add_object(Dictionary::new());
    let references: Vec<Object> = annotations
        .into_iter()
        .map(|d| Reference(doc.add_object(d)))
        .collect();
    let mut page = Dictionary::new();
    page.set("Type", Name(b"Page".to_vec()));
    page.set("Parent", Reference(pages_id));
    page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
    page.set(
        "Annots",
        if indirect_annots {
            Reference(doc.add_object(Array(references)))
        } else {
            Array(references)
        },
    );
    let page_id = doc.add_object(page);
    let mut pages = Dictionary::new();
    pages.set("Type", Name(b"Pages".to_vec()));
    pages.set("Kids", vec![Reference(page_id)]);
    pages.set("Count", Integer(1));
    doc.objects.insert(pages_id, Dict(pages));
    let mut catalog = Dictionary::new();
    catalog.set("Type", Name(b"Catalog".to_vec()));
    catalog.set("Pages", Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Reference(catalog_id));
    doc.save(file.path()).unwrap();
    file
}

fn annotation(subtype: &str, entries: Vec<(&[u8], Object)>) -> Dictionary {
    let mut dict = Dictionary::new();
    dict.set("Type", Name(b"Annot".to_vec()));
    dict.set("Subtype", Name(subtype.as_bytes().to_vec()));
    dict.set("Rect", vec![10.into(), 10.into(), 110.into(), 50.into()]);
    for (key, value) in entries {
        dict.set(key, value);
    }
    dict
}

fn colors(values: [f32; 3]) -> Object {
    Array(values.iter().map(|v| Real(*v as f64)).collect())
}

fn by_name<'a>(document: &'a XfdfDocument, name: &str) -> &'a Annotation {
    document
        .annotations
        .iter()
        .find(|a| a.base().name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no annotation {name:?}"))
}

// ---------- Import: WebViewer's XFDF ----------

#[test]
fn webviewer_export_is_modelled_and_only_unimplemented_types_stay_raw() {
    // #2 #3 #4: 61 annotations were created in WebViewer; redact, file attachment and sound are
    // not implemented, everything else is modelled and nothing is dropped for a bad attribute.
    let report = XfdfDocument::parse_with_report(&fixture("webviewer-export.xfdf")).unwrap();
    let document = report.document;
    assert_eq!(document.annotations.len(), 53);
    assert_eq!(document.unsupported_annotations.len(), 3);
    for diagnostic in &report.diagnostics {
        assert_ne!(
            diagnostic.code,
            XfdfDiagnosticCode::InvalidAttribute,
            "{}",
            diagnostic.message
        );
        assert_ne!(
            diagnostic.code,
            XfdfDiagnosticCode::MissingAttribute,
            "{}",
            diagnostic.message
        );
        if diagnostic.severity == XfdfDiagnosticSeverity::Warning {
            assert_eq!(
                diagnostic.code,
                XfdfDiagnosticCode::UnsupportedAnnotation,
                "{}",
                diagnostic.message
            );
        }
    }
    // The whole file converts to PDF; one odd callout no longer aborts the conversion (#8).
    let file = export_new(&document);
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(read.annotations.len(), document.annotations.len());
}

#[test]
fn webviewer_command_format_is_parsed_like_annots() {
    // #7: <add>/<modify> hold whole annotations, <delete> only names.
    let document = XfdfDocument::parse(&fixture("webviewer-command.xfdf")).unwrap();
    let plain = XfdfDocument::parse(&fixture("webviewer-export.xfdf")).unwrap();
    assert_eq!(document.annotations.len(), plain.annotations.len());
    assert_eq!(document.unsupported_annotations.len(), 3);
    assert!(document.deleted_annotation_ids.is_empty());

    let command = format!(
        r##"<xfdf xmlns="{XFDF_NAMESPACE}"><fields/><add><text name="a" page="0" rect="1,1,2,2">added</text></add><modify><text name="b" page="0" rect="1,1,2,2"/></modify><delete><id page="0">gone</id><id page="1">also-gone</id></delete></xfdf>"##
    );
    let document = XfdfDocument::parse(&command).unwrap();
    let names: Vec<&str> = document
        .annotations
        .iter()
        .map(|a| a.base().name.as_deref().unwrap())
        .collect();
    assert_eq!(names, ["a", "b"]);
    assert_eq!(document.deleted_annotation_ids, ["gone", "also-gone"]);
}

#[test]
fn vertices_child_element_is_read_and_written_as_child_element() {
    // #1: WebViewer and Acrobat write <vertices>x,y;x,y</vertices>; the attribute form still parses.
    let document = strict_parse(
        r##"<polygon name="poly" page="0" rect="79,181,201,243" width="2"><vertices>80,240;200,200;120,182</vertices></polygon><polyline name="open" page="0" rect="0,0,20,20" head="OpenArrow" tail="ClosedArrow" vertices="0,0;20,20"/>"##,
    );
    let (Annotation::Polygon(polygon), Annotation::Polygon(open)) =
        (&document.annotations[0], &document.annotations[1])
    else {
        panic!("expected polygons")
    };
    assert!(polygon.is_closed);
    assert_eq!(polygon.vertices.as_deref(), Some("80,240 200,200 120,182"));
    assert!(!open.is_closed);
    assert_eq!(open.vertices.as_deref(), Some("0,0 20,20"));
    assert_eq!(
        format!("{:?}", (open.head_style, open.tail_style)),
        "(OpenArrow, ClosedArrow)"
    );
    let output = document.to_xfdf_string().unwrap();
    assert!(
        output.contains("<vertices>80,240;200,200;120,182</vertices>"),
        "{output}"
    );
    assert!(
        !output.contains(" vertices=\""),
        "vertices must not be written as an attribute"
    );
    // and the vertices reach the PDF dictionary and come back
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let vertices: Vec<f64> = pdf
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .find(|d| {
            d.get(b"Subtype")
                .and_then(|s| s.as_name())
                .is_ok_and(|n| n == b"Polygon")
        })
        .and_then(|d| d.get(b"Vertices").ok())
        .and_then(|v| v.as_array().ok())
        .unwrap()
        .iter()
        .map(|v| v.as_float().unwrap() as f64)
        .collect();
    assert_eq!(vertices, [80.0, 240.0, 200.0, 200.0, 120.0, 182.0]);
    // the open polyline carries its end styles in /LE
    let endings: Vec<String> = pdf
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .find(|d| {
            d.get(b"Subtype")
                .and_then(|s| s.as_name())
                .is_ok_and(|n| n == b"PolyLine")
        })
        .and_then(|d| d.get(b"LE").ok())
        .and_then(|v| v.as_array().ok())
        .unwrap()
        .iter()
        .map(|v| String::from_utf8_lossy(v.as_name().unwrap()).to_string())
        .collect();
    assert_eq!(endings, ["OpenArrow", "ClosedArrow"]);
    let loaded = load_annotations_from_pdf(file.path()).unwrap();
    let output = loaded.to_xfdf_string().unwrap();
    assert!(
        output.contains("<vertices>80,240;200,200;120,182</vertices>"),
        "{output}"
    );
    assert!(output.contains(r##"<polyline name="open" page="0" rect="0,0,20,20" color="#FFFF00" style="solid" head="OpenArrow" tail="ClosedArrow">"##), "{output}");
}

fn strict_parse(annots: &str) -> XfdfDocument {
    let report = XfdfDocument::parse_with_options(
        &xml(annots),
        &XfdfParseOptions {
            mode: XfdfParseMode::Strict,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .all(|d| d.severity != XfdfDiagnosticSeverity::Warning),
        "{:?}",
        report.diagnostics
    );
    report.document
}

#[test]
fn interior_color_fills_shapes_in_xfdf_and_pdf() {
    // #2 #11 #13: the spec spelling is `interior-color`; our legacy `interiorcolor` is still read.
    let document = strict_parse(
        r###"<square name="s" page="0" rect="0,0,100,50" interior-color="#FFFF00"/><circle name="c" page="0" rect="0,60,100,110" interiorcolor="#00FF00"/><polygon name="p" page="0" rect="0,120,100,170"><vertices>0,120;100,120;50,170</vertices></polygon><line name="l" page="0" rect="0,180,100,200" start="0,180" end="100,200" tail="ClosedArrow" interior-color="#FF0000"/>"###,
    );
    let (Some(square), Some(circle), Some(polygon), Some(line)) = (
        document.annotations.iter().find_map(|a| match a {
            Annotation::Square(s) => Some(s.interior_color.clone()),
            _ => None,
        }),
        document.annotations.iter().find_map(|a| match a {
            Annotation::Circle(c) => Some(c.interior_color.clone()),
            _ => None,
        }),
        document.annotations.iter().find_map(|a| match a {
            Annotation::Polygon(p) if p.is_closed => Some(p.interior_color.clone()),
            _ => None,
        }),
        document.annotations.iter().find_map(|a| match a {
            Annotation::Line(l) => Some(l.interior_color.clone()),
            _ => None,
        }),
    ) else {
        panic!("shapes")
    };
    assert_eq!(
        (square, circle, polygon, line),
        (
            Some("#FFFF00".into()),
            Some("#00FF00".into()),
            None,
            Some("#FF0000".into())
        )
    );
    let output = document.to_xfdf_string().unwrap();
    assert!(output.contains("interior-color=\"#FFFF00\""));
    assert!(output.contains("interior-color=\"#00FF00\""));
    assert!(!output.contains("interiorcolor="));
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    for (subtype, expected) in [
        ("Square", [1.0f32, 1.0, 0.0]),
        ("Circle", [0.0, 1.0, 0.0]),
        ("Line", [1.0, 0.0, 0.0]),
    ] {
        let dict = pdf
            .objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .find(|d| {
                d.get(b"Subtype")
                    .and_then(|s| s.as_name())
                    .is_ok_and(|n| n == subtype.as_bytes())
            })
            .unwrap();
        let color: Vec<f32> = dict
            .get(b"IC")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect();
        assert_eq!(color, expected, "{subtype}");
    }
}

#[test]
fn freetext_justification_and_zero_width_survive_for_webviewer() {
    // #7 #10 #15: justification is the spec name, `align` stays readable, width is always written.
    let document = parse(
        r##"<freetext name="center" page="0" rect="0,0,100,50" justification="centered" width="0"><contents>hi</contents></freetext><freetext name="legacy" page="0" rect="0,60,100,110" align="2"/>"##,
    );
    match (&document.annotations[0], &document.annotations[1]) {
        (Annotation::FreeText(center), Annotation::FreeText(legacy)) => {
            assert_eq!((center.align, legacy.align), (1, 2));
            assert_eq!(center.width, 0.0);
        }
        _ => panic!("expected freetext"),
    }
    let output = document.to_xfdf_string().unwrap();
    assert!(output.contains(r##"justification="centered""##), "{output}");
    assert!(output.contains(r##"justification="right""##));
    assert!(!output.contains(" align="));
    assert!(
        output.contains(r##"rect="0,0,100,50" justification="centered" width="0""##),
        "{output}"
    );
}

#[test]
fn empty_destination_parameters_and_callout_mean_null() {
    // #3: WebViewer writes Zoom="" for "keep the current value" and callout="" for "no leader line".
    let document = strict_parse(
        r##"<link name="page" page="0" rect="0,0,100,20"><OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="2" Top="500" Left="" Zoom=""/></Dest></GoTo></Action></OnActivation></link><freetext name="text" page="0" rect="0,100,100,150" callout="" IT="FreeTextCallout" head="OpenArrow">text</freetext>"##,
    );
    match (&document.annotations[0], &document.annotations[1]) {
        (Annotation::Link(link), Annotation::FreeText(text)) => {
            assert!(
                matches!(&link.target, Some(LinkTarget::Page { page: 1, view }) if view.mode.name() == "XYZ" && view.parameters == [None, Some(500.0), None])
            );
            assert!(text.callout.is_none());
            assert_eq!(text.base.intent.as_deref(), Some("FreeTextCallout"));
        }
        _ => panic!("expected link and freetext"),
    }
    let strict = XfdfParseOptions {
        mode: XfdfParseMode::Strict,
        ..Default::default()
    };
    let report = load_xfdf_with_options("tests/fixtures/webviewer/webviewer-export.xfdf", &strict);
    // Only the three unimplemented types fail strict mode; no attribute is rejected any more.
    let error = report.err().unwrap().to_string();
    assert!(error.contains("UnsupportedAnnotation"), "{error}");
}

#[test]
fn nan_destination_parameters_mean_null() {
    // WebViewer writes Zoom="NaN" while the zoom level is undecided. It means the same as Zoom="":
    // keep the viewer's current value, so the link must survive instead of being dropped.
    let document = strict_parse(
        r##"<link name="page" page="0" rect="0,0,100,20"><OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="2" Top="NaN" Left="NaN" Zoom="NaN"/></Dest></GoTo></Action></OnActivation></link><text name="note" page="1" rect="0,0,100,20"><contents>second page</contents></text>"##,
    );
    let undecided = [None, None, None];
    match &document.annotations[0] {
        Annotation::Link(link) => assert!(
            matches!(&link.target, Some(LinkTarget::Page { page: 1, view }) if view.mode.name() == "XYZ" && view.parameters == undecided)
        ),
        _ => panic!("expected link"),
    }
    // An undecided parameter is left out, both in XFDF and in the PDF destination.
    let output = document.to_xfdf_string().unwrap();
    assert!(
        output.contains(r##"<Dest><XYZ Page="2"/></Dest>"##),
        "{output}"
    );
    let reread = load_annotations_from_pdf(export_new(&document).path()).unwrap();
    match &reread.annotations[0] {
        Annotation::Link(link) => assert!(
            matches!(&link.target, Some(LinkTarget::Page { page: 1, view }) if view.parameters == undecided)
        ),
        _ => panic!("expected link"),
    }

    // Infinity, numbers out of range and garbage are still rejected.
    for value in ["inf", "-Infinity", "1e300", "abc"] {
        let annots = format!(
            r#"<link name="page" page="0" rect="0,0,100,20"><OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="2" Zoom="{value}"/></Dest></GoTo></Action></OnActivation></link>"#
        );
        let report = XfdfDocument::parse_with_report(&xml(&annots)).unwrap();
        assert!(report.document.annotations.is_empty(), "Zoom={value}");
        assert_eq!(
            report.document.unsupported_annotations.len(),
            1,
            "Zoom={value}"
        );
        let strict = XfdfParseOptions {
            mode: XfdfParseMode::Strict,
            ..Default::default()
        };
        assert!(
            XfdfDocument::parse_with_options(&xml(&annots), &strict).is_err(),
            "Zoom={value}"
        );
    }
}

#[test]
fn link_destination_pages_are_one_based_by_default_and_configurable() {
    // #6 #14: WebViewer numbers destination pages from 1 and silently drops Page="0".
    let probe = fixture("links-page-numbering.xfdf");
    let default = XfdfDocument::parse(&probe).unwrap();
    assert_eq!(
        default.annotations.len(),
        3,
        "Page=\"0\" cannot be represented"
    );
    assert_eq!(default.unsupported_annotations.len(), 1);
    let pages: Vec<usize> = default
        .annotations
        .iter()
        .map(|a| match &a {
            Annotation::Link(link) => match &link.target {
                Some(LinkTarget::Page { page, .. }) => *page,
                _ => panic!("page target"),
            },
            _ => panic!("link"),
        })
        .collect();
    assert_eq!(pages, [0, 1, 2]);

    let legacy = XfdfParseOptions {
        link_page_numbering: LinkPageNumbering::ZeroBased,
        ..Default::default()
    };
    let legacy = XfdfDocument::parse_with_options(&probe, &legacy)
        .unwrap()
        .document;
    assert_eq!(legacy.annotations.len(), 4);
    let pages: Vec<usize> = legacy
        .annotations
        .iter()
        .filter_map(|a| match &a {
            Annotation::Link(link) => match &link.target {
                Some(LinkTarget::Page { page, .. }) => Some(*page),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(pages, [0, 1, 2, 3]);

    // Writing always uses page numbers, and wraps the destination in the action WebViewer needs.
    let output = default.to_xfdf_string().unwrap();
    assert!(output.contains(r##"<OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="1" Left="10" Top="100"/></Dest></GoTo></Action></OnActivation>"##), "{output}");
    assert!(
        output.contains(r##"<GoTo><Dest><XYZ Page="2" Left="10" Top="100"/></Dest></GoTo>"##),
        "{output}"
    );
    assert!(output.contains(r##"<OnActivation><Action Trigger="U"><GoTo><Dest><Fit Page="3"/></Dest></GoTo></Action></OnActivation>"##));
    assert!(!output.contains("<link name=\"probe-page-0\""));
}

#[test]
fn uri_and_named_links_carry_the_action_wrapper() {
    let document = parse(
        r##"<link name="uri" page="0" rect="0,0,10,10"><OnActivation><Action><URI Name="https://example.test/"/></Action></OnActivation></link><link name="named" page="0" rect="0,20,10,30" dest="chapter-1"/>"##,
    );
    let output = document.to_xfdf_string().unwrap();
    assert!(output.contains(r##"<OnActivation><Action Trigger="U"><URI Name="https://example.test/" IsMap="false"/></Action></OnActivation>"##), "{output}");
    assert!(output.contains(r##"<OnActivation><Action Trigger="U"><GoTo><Dest><Named Name="chapter-1"/></Dest></GoTo></Action></OnActivation>"##));
}

#[test]
fn intent_is_written_with_the_alias_webviewer_reads() {
    // #9: WebViewer only reads `IT`; the spec name `intent` is kept for other consumers.
    let document = parse(
        r##"<line name="arrow" page="0" rect="0,0,100,20" start="0,0" end="100,20" IT="LineArrow"/><ink name="ink" page="0" rect="0,40,100,60" IT="InkHighlight"><inklist><gesture>0,40;100,60</gesture></inklist></ink><caret name="caret" page="0" rect="0,80,5,100" IT="Replace"/>"##,
    );
    let output = document.to_xfdf_string().unwrap();
    assert!(
        output.contains(r##"intent="LineArrow" IT="LineArrow""##),
        "{output}"
    );
    assert!(output.contains(r##"intent="InkHighlight" IT="InkHighlight""##));
    assert!(output.contains(r##"intent="Replace" IT="Replace""##));
}

#[test]
fn popups_are_nested_under_their_parent() {
    // #12: a top-level <popup> element is rejected by WebViewer; it only understands the nested form.
    let document = parse(
        r##"<text name="note" page="0" rect="0,0,20,20">note<popup page="0" rect="30,0,140,75"/></text><popup name="orphan" page="0" rect="0,100,50,150" parent="missing"/>"##,
    );
    let output = document.to_xfdf_string().unwrap();
    assert!(
        output.contains("      <popup page=\"0\" rect=\"30,0,140,75\" />\n    </text>"),
        "{output}"
    );
    let reread = XfdfDocument::parse(&output).unwrap();
    // the nested popup comes back as its own annotation again; the orphan stays top-level
    assert_eq!(reread.annotations.len(), 3);
    match &reread.annotations[..] {
        [Annotation::Text(_), Annotation::Popup(nested), Annotation::Popup(orphan)] => {
            assert_eq!(nested.parent_name.as_deref(), Some("note"));
            assert_eq!(orphan.parent_name.as_deref(), Some("missing"));
        }
        _ => panic!("wrong annotations"),
    }
}

// ---------- PDF written by WebViewer ----------

#[test]
fn pdf_border_with_empty_style_name_and_dash_array_is_dashed() {
    // #21: WebViewer writes /BS << /S / /D [4 2] >>; the annotation used to be skipped entirely.
    let mut dashed_border = Dictionary::new();
    dashed_border.set("W", Real(2.0));
    dashed_border.set("S", Name(Vec::new()));
    dashed_border.set("D", vec![Integer(4), Integer(2)]);
    let mut solid_border = Dictionary::new();
    solid_border.set("W", Real(3.0));
    let dashed = annotation("Square", vec![(b"BS", Dict(dashed_border))]);
    let solid = annotation("Circle", vec![(b"BS", Dict(solid_border))]);
    let file = pdf_with(vec![dashed, solid], false);
    let report = load_annotations_from_pdf_with_report(file.path()).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    match &report.document.annotations[..] {
        [Annotation::Square(square), Annotation::Circle(circle)] => {
            assert_eq!(square.base.border_style, Some(BorderStyle::Dashed));
            assert_eq!(square.base.dashes.as_deref(), Some([4.0, 2.0].as_slice()));
            assert_eq!(square.width, 2.0);
            assert_eq!(circle.base.border_style, Some(BorderStyle::Solid));
        }
        _ => panic!("wrong annotations"),
    }
}

#[test]
fn pdf_strings_without_bom_are_pdfdocencoding() {
    // #23: the spec says BOM-less strings are PDFDocEncoding, not UTF-8.
    let text = annotation(
        "Text",
        vec![(
            b"Contents",
            PdfString(
                b"caf\xe9 90\xb0 na\xefve \xfc \xf1 \xa9 \x83q\x84 \xA0".to_vec(),
                StringFormat::Literal,
            ),
        )],
    );
    let utf8 = annotation(
        "Text",
        vec![(
            b"Contents",
            PdfString("中文 café".as_bytes().to_vec(), StringFormat::Literal),
        )],
    );
    let file = pdf_with(vec![text, utf8], false);
    let document = load_annotations_from_pdf(file.path()).unwrap();
    let expected = format!("café 90° naïve ü ñ © …q— {}", '\u{A0}');
    assert_eq!(
        document.annotations[0].base().contents.as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(
        document.annotations[1].base().contents.as_deref(),
        Some("中文 café")
    );
}

#[test]
fn non_ascii_text_is_written_as_utf16_with_bom() {
    // #18: only Chinese used to be encoded; Japanese, Korean and accented letters became mojibake.
    let document = XfdfDocument::parse(&fixture("latin1-text.xfdf")).unwrap();
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let contents: Vec<Vec<u8>> = pdf
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| {
            matches!(
                d.get(b"Subtype").and_then(|s| s.as_name()),
                Ok(b"Text" | b"FreeText")
            )
        })
        .filter_map(|d| d.get(b"Contents").ok())
        .filter_map(|c| match c {
            Object::String(bytes, _) => Some(bytes.to_vec()),
            _ => None,
        })
        .collect();
    assert_eq!(contents.len(), 2);
    for bytes in contents {
        assert!(bytes.starts_with(&[0xFE, 0xFF]), "{bytes:?}");
    }
    let loaded = load_annotations_from_pdf(file.path()).unwrap();
    for (before, after) in document.annotations.iter().zip(&loaded.annotations) {
        assert_eq!(before.base().contents, after.base().contents);
        assert_eq!(before.base().title, after.base().title);
    }
}

#[test]
fn freetext_text_color_comes_from_textcolor_then_style_then_da() {
    // #22: WebViewer's default appearance string carries the border colour, not the text colour.
    let entries = |text_color: Option<Object>, style: &str| {
        let mut entries: Vec<(&[u8], Object)> = vec![
            (
                b"DA",
                PdfString(
                    b"0.894 0.259 0.204 rg /Helvetica 12 Tf".to_vec(),
                    StringFormat::Literal,
                ),
            ),
            (
                b"DS",
                PdfString(style.as_bytes().to_vec(), StringFormat::Literal),
            ),
        ];
        if let Some(text_color) = text_color {
            entries.push((b"TextColor", text_color));
        }
        annotation("FreeText", entries)
    };
    let file = pdf_with(
        vec![
            entries(
                Some(colors([0.129, 0.431, 0.863])),
                "font: Helvetica 12pt; color: #FF0000",
            ),
            entries(None, "font: Helvetica 12pt; color: #216EDC"),
            entries(None, "font: Helvetica 12pt"),
        ],
        false,
    );
    let document = load_annotations_from_pdf(file.path()).unwrap();
    let colors: Vec<Option<&str>> = document
        .annotations
        .iter()
        .map(|a| match a {
            Annotation::FreeText(t) => t.text_color.as_deref(),
            _ => panic!("freetext"),
        })
        .collect();
    assert_eq!(colors, [Some("#216EDC"), Some("#216EDC"), Some("#E44234")]);
}

#[test]
fn freetext_text_color_does_not_fall_back_to_the_annotation_colour() {
    // On a FreeText, /C is the fill (background) colour, never the text colour, and WebViewer has
    // no such fallback: with neither /TextColor, a `color:` in /DS nor an `rg` in /DA, the text is
    // simply black.
    let file = pdf_with(
        vec![annotation(
            "FreeText",
            vec![
                (b"NM", PdfString(b"plain".to_vec(), StringFormat::Literal)),
                (b"C", colors([1.0, 0.0, 0.0])),
                (
                    b"Contents",
                    PdfString("plain text".as_bytes().to_vec(), StringFormat::Literal),
                ),
                (
                    b"DA",
                    PdfString(b"/Helvetica 12 Tf".to_vec(), StringFormat::Literal),
                ),
            ],
        )],
        false,
    );
    let document = load_annotations_from_pdf(file.path()).unwrap();
    match &document.annotations[0] {
        Annotation::FreeText(text) => {
            assert_eq!(text.text_color, None);
            assert_eq!(
                text.base.color.as_deref(),
                Some("#FF0000"),
                "/C is still read as the fill colour"
            );
        }
        _ => panic!("freetext"),
    }
    // No TextColor attribute in the XFDF we export…
    assert!(!document.to_xfdf_string().unwrap().contains("TextColor="));
    // …and the text is drawn in black when the annotation is written back into a PDF.
    let pdf = lopdf::Document::load(export_new(&document).path()).unwrap();
    let content = appearance_content(&pdf, exported_annotation(&pdf, "plain"));
    assert!(content.contains("0 0 0 rg\nBT"), "{content}");
}

// ---------- FreeText written to PDF ----------

/// The annotation dictionary we exported for the annotation whose `/NM` is `name`.
fn exported_annotation<'a>(pdf: &'a lopdf::Document, name: &str) -> &'a Dictionary {
    pdf.objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .find(|d| matches!(d.get(b"NM"), Ok(Object::String(bytes, _)) if bytes == name.as_bytes()))
        .unwrap_or_else(|| panic!("no annotation {name:?}"))
}

fn text_of<'a>(dict: &'a Dictionary, key: &[u8]) -> &'a [u8] {
    match dict.get(key).unwrap() {
        Object::String(bytes, _) => bytes,
        other => panic!(
            "{:?} is not a string: {other:?}",
            String::from_utf8_lossy(key)
        ),
    }
}

fn border_width(dict: &Dictionary) -> f32 {
    dict.get(b"BS")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"W")
        .unwrap()
        .as_float()
        .unwrap()
}

fn appearance_content(pdf: &lopdf::Document, dict: &Dictionary) -> String {
    let id = dict
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap()
        .as_reference()
        .unwrap();
    let stream = pdf.get_object(id).unwrap().as_stream().unwrap();
    String::from_utf8_lossy(
        &stream
            .decompressed_content()
            .unwrap_or_else(|_| stream.content.clone()),
    )
    .into_owned()
}

/// The first `x y w h re` that follows a fill-colour operator, as the numbers written in the stream.
fn first_fill_rect(content: &str) -> [f32; 4] {
    let start = content.find(" rg\n").map(|at| at + " rg\n".len()).unwrap();
    let end = start + content[start..].find(" re\n").unwrap();
    let mut values = content[start..end]
        .split(' ')
        .map(|value| value.parse::<f32>().unwrap());
    let mut rect = [0.0; 4];
    for slot in &mut rect {
        *slot = values.next().unwrap();
    }
    rect
}

#[test]
fn freetext_background_is_painted_under_the_text() {
    // #24: WebViewer paints a FreeText's `color` as the background of the text box. In a PDF it
    // writes that colour to /C and fills the box in the appearance stream. We wrote /C but never
    // painted, so viewers that draw the appearance stream showed no background at all.
    let document = strict_parse(
        r##"<freetext name="painted" page="0" rect="0,0,260,40" color="#FFE6A2"><contents>background</contents></freetext><freetext name="clear" page="0" rect="0,60,260,100"><contents>no background</contents></freetext>"##,
    );
    let pdf = lopdf::Document::load(export_new(&document).path()).unwrap();

    let painted = exported_annotation(&pdf, "painted");
    assert_eq!(
        painted.get(b"C").unwrap().as_array().unwrap().len(),
        3,
        "/C still carries the background colour"
    );
    assert!(
        painted.get(b"IC").is_err(),
        "WebViewer never writes /IC on a FreeText, neither do we"
    );
    let content = appearance_content(&pdf, painted);
    // The whole canvas is filled first, the text is drawn on top of it.
    assert_eq!(
        first_fill_rect(&content),
        [0.0, 0.0, 260.0, 40.0],
        "{content}"
    );
    assert!(content.contains("0 0 0 rg\nBT\n"), "{content}");

    let clear = exported_annotation(&pdf, "clear");
    assert!(
        clear.get(b"C").is_err(),
        "no colour in the XFDF means no /C"
    );
    assert!(!appearance_content(&pdf, clear).contains(" re\nf\n"));
}

#[test]
fn freetext_background_covers_the_whole_box_and_is_painted_once() {
    // A fringe or a callout takes the outer-stream route, where the text lives in a nested form.
    // The background is painted once, in the outer stream, over the whole box including the fringe;
    // the nested text form must not paint it again, twice would darken it at less than full opacity.
    let document = strict_parse(
        r##"<freetext name="framed" page="0" rect="40,700,300,740" color="#FFE6A2" fringe="10,4,10,4"><contents>framed</contents></freetext><freetext name="leader" page="0" rect="320,700,520,740" color="#FFE6A2" callout="300,760,340,730" width="2"><contents>callout</contents></freetext>"##,
    );
    let pdf = lopdf::Document::load(export_new(&document).path()).unwrap();

    for (name, box_width, box_height) in [("framed", 260.0, 40.0), ("leader", 200.0, 40.0)] {
        let dict = exported_annotation(&pdf, name);
        let content = appearance_content(&pdf, dict);
        // The fill comes first, right after the opacity state, before any border or callout line.
        assert!(
            content.starts_with("q\n/Opacity gs\n1 0.9019608 0.63529414 rg\n"),
            "{name}: {content}"
        );
        let [x, y, width, height] = first_fill_rect(&content);
        assert!(
            width == box_width && height == box_height && x >= 0.0 && y >= 0.0,
            "{name}: {x} {y} {width} {height}"
        );
        // The nested text form carries no fill of its own.
        let outer_id = dict
            .get(b"AP")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"N")
            .unwrap()
            .as_reference()
            .unwrap();
        let outer = pdf.get_object(outer_id).unwrap().as_stream().unwrap();
        let nested_id = outer
            .dict
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"XObject")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Text")
            .unwrap()
            .as_reference()
            .unwrap();
        let nested = pdf.get_object(nested_id).unwrap().as_stream().unwrap();
        let nested_content = String::from_utf8_lossy(
            &nested
                .decompressed_content()
                .unwrap_or_else(|_| nested.content.clone()),
        )
        .into_owned();
        assert!(
            !nested_content.contains(" re\nf\n"),
            "{name}: {nested_content}"
        );
    }
}

#[test]
fn freetext_without_text_still_gets_its_background() {
    // An empty FreeText with a colour is a coloured box, which is what WebViewer shows for it.
    let document = strict_parse(
        r##"<freetext name="swatch" page="0" rect="0,0,80,30" color="#FFDD4A"><contents></contents></freetext>"##,
    );
    let pdf = lopdf::Document::load(export_new(&document).path()).unwrap();
    let content = appearance_content(&pdf, exported_annotation(&pdf, "swatch"));
    assert!(content.starts_with("q\n1 "), "{content}");
    assert!(content.ends_with(" rg\n0 0 80 30 re\nf\nQ\n"), "{content}");
    assert!(!content.contains("BT"), "nothing to write: {content}");
}

#[test]
fn freetext_background_is_painted_under_cjk_glyphs() {
    let document = strict_parse(
        r##"<freetext name="cjk" page="0" rect="0,0,200,40" color="#FFE6A2"><contents>带底色的中文</contents></freetext>"##,
    );
    let file = NamedTempFile::new().unwrap();
    // Drawing CJK text needs a Chinese font on the machine; without one the library reports it.
    if let Err(error) = PdfAnnotationExporter::new().export_to_new_pdf(&document, file.path()) {
        assert!(error.to_string().contains("中文字体"), "{error}");
        return;
    }
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let content = appearance_content(&pdf, exported_annotation(&pdf, "cjk"));
    // The background comes first, then the text colour the glyphs are filled with.
    assert!(
        content.starts_with("q\n1 0.9019608 0.63529414 rg\n0 0 200 40 re\nf\n0 0 0 rg\n"),
        "{content}"
    );
    assert!(content.contains("f\nQ\n"), "{content}");
}

/// The start tag of the element exported for the annotation called `name`.
fn start_tag<'a>(output: &'a str, name: &str) -> &'a str {
    let needle = format!("name=\"{name}\"");
    let at = output.find(&needle).unwrap();
    &output[at - "<freetext ".len()..output[at..].find('>').unwrap() + at + 1]
}

#[test]
fn freetext_border_color_is_not_overwritten_by_the_text_color() {
    // #22: WebViewer takes the border colour from the first `rg` in /DA, and the text colour from
    // /TextColor, then /DS, then /DA. We used to write the text colour into /DA, which turned
    // every FreeText border into the text colour as soon as the border was visible.
    let document = strict_parse(
        r##"<freetext name="wv" page="0" rect="0,0,200,50" TextColor="#216EDC"><defaultstyle>font: Helvetica 12pt; text-align: left; color: #216EDC</defaultstyle><defaultappearance>0.894 0.259 0.204 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext>"##,
    );
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let dict = exported_annotation(&pdf, "wv");
    assert_eq!(
        text_of(dict, b"DA"),
        b"0.894 0.259 0.204 rg /Helvetica 12 Tf"
    );
    // No width in the XFDF means 1, so this border really is drawn.
    assert_eq!(border_width(dict), 1.0);
    let content = appearance_content(&pdf, dict);
    assert!(content.contains("0.894 0.259 0.204 RG"), "{content}");
    assert_eq!(
        content.matches(" RG\n").count(),
        1,
        "only the border is stroked: {content}"
    );
    // The text keeps its own colour.
    let text_id = dict
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap()
        .as_reference()
        .unwrap();
    let text = pdf.get_object(text_id).unwrap().as_stream().unwrap();
    let resources = text.dict.get(b"Resources").unwrap().as_dict().unwrap();
    let inner = resources
        .get(b"XObject")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Text")
        .unwrap()
        .as_reference()
        .unwrap();
    let inner =
        String::from_utf8_lossy(&pdf.get_object(inner).unwrap().as_stream().unwrap().content)
            .into_owned();
    assert!(
        inner.contains(" rg\n") && !inner.contains("0.894"),
        "{inner}"
    );
    // /DS already carries the text colour WebViewer reads, so nothing else is needed.
    assert_eq!(
        text_of(dict, b"DS"),
        b"font: Helvetica 12pt; text-align: left; color: #216EDC"
    );
    assert!(dict.get(b"TextColor").is_err());
}

#[test]
fn freetext_text_color_reaches_the_pdf_without_borrowing_the_border_color() {
    // Without /TextColor or a `color:` in /DS, WebViewer falls back to /DA's `rg` (the border
    // colour) and then to black for the text. A TextColor attribute that exists only in the XFDF
    // therefore has to be carried by /DS, which Acrobat reads as well.
    let document = strict_parse(
        r##"<freetext name="style" page="0" rect="0,0,200,50" TextColor="#216EDC"><defaultstyle>font: Helvetica 12pt; text-align: left</defaultstyle><defaultappearance>0.894 0.259 0.204 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext><freetext name="plain" page="0" rect="0,60,200,110" TextColor="#216EDC"><contents>note</contents></freetext><freetext name="conflict" page="0" rect="0,120,200,170" TextColor="#216EDC"><defaultstyle>font: Helvetica 12pt; color: #FF0000</defaultstyle><contents>note</contents></freetext><freetext name="same" page="0" rect="0,180,200,230" TextColor="#E44234"><defaultappearance>0.894 0.259 0.204 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext>"##,
    );
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let style = exported_annotation(&pdf, "style");
    assert_eq!(
        text_of(style, b"DS"),
        b"font: Helvetica 12pt; text-align: left; color: #216EDC;"
    );
    assert!(style.get(b"TextColor").is_err());
    let plain = exported_annotation(&pdf, "plain");
    assert_eq!(text_of(plain, b"DS"), b"color: #216EDC;");
    assert_eq!(
        text_of(plain, b"DA"),
        b"/Helvetica 12 Tf",
        "no border colour was given, none is invented"
    );
    assert!(plain.get(b"TextColor").is_err());
    // A conflicting style colour cannot be overridden through /DS: /TextColor is the one WebViewer
    // reads first.
    let conflict = exported_annotation(&pdf, "conflict");
    assert_eq!(
        text_of(conflict, b"DS"),
        b"font: Helvetica 12pt; color: #FF0000"
    );
    assert_eq!(
        conflict
            .get(b"TextColor")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        3
    );
    // The fallback already yields this colour, so the style string is left alone.
    let same = exported_annotation(&pdf, "same");
    assert!(same.get(b"DS").is_err());
    assert!(same.get(b"TextColor").is_err());
    let loaded = load_annotations_from_pdf(file.path()).unwrap();
    let text_color = |document: &XfdfDocument, name: &str| match by_name(document, name) {
        Annotation::FreeText(t) => t.text_color.clone(),
        _ => panic!("expected freetext {name}"),
    };
    for name in ["style", "plain", "conflict", "same"] {
        assert_eq!(
            text_color(&loaded, name),
            text_color(&document, name),
            "{name}"
        );
    }
    assert_eq!(text_color(&loaded, "conflict").as_deref(), Some("#216EDC"));
}

#[test]
fn freetext_width_defaults_to_one_but_only_a_border_color_draws_a_border() {
    // A missing width means 1, as in WebViewer. The border is still only drawn when /DA has an
    // `rg`: WebViewer shows no border otherwise, whatever the width.
    let document = strict_parse(
        r##"<freetext name="bare" page="0" rect="0,0,200,50"><contents>note</contents></freetext><freetext name="font-only" page="0" rect="0,60,200,110" width="3"><defaultappearance>/Courier 14 Tf</defaultappearance><contents>note</contents></freetext><freetext name="zero" page="0" rect="0,120,200,170" width="0"><defaultappearance>0 1 0 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext><freetext name="one" page="0" rect="0,180,200,230" width="1"><defaultappearance>0 1 0 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext>"##,
    );
    let widths: Vec<f32> = document
        .annotations
        .iter()
        .map(|a| match a {
            Annotation::FreeText(t) => t.width,
            _ => panic!("expected freetext"),
        })
        .collect();
    assert_eq!(widths, [1.0, 3.0, 0.0, 1.0]);
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let exported: Vec<(f32, bool, bool)> = ["bare", "font-only", "zero", "one"]
        .iter()
        .map(|name| {
            let dict = exported_annotation(&pdf, name);
            let content = appearance_content(&pdf, dict);
            (
                border_width(dict),
                content.contains(" RG\n"),
                content.contains("0 1 0 RG"),
            )
        })
        .collect();
    assert_eq!(
        exported,
        [
            (1.0, false, false),
            (3.0, false, false),
            (0.0, false, false),
            (1.0, true, true)
        ]
    );
    assert_eq!(
        text_of(exported_annotation(&pdf, "bare"), b"DA"),
        b"/Helvetica 12 Tf"
    );
    assert_eq!(
        text_of(exported_annotation(&pdf, "font-only"), b"DA"),
        b"/Courier 14 Tf"
    );
    // The default is not written back on WebViewer's behalf; a width that was given is.
    let output = document.to_xfdf_string().unwrap();
    assert!(
        !start_tag(&output, "bare").contains("width="),
        "{}",
        start_tag(&output, "bare")
    );
    assert!(start_tag(&output, "font-only").contains(r#"width="3""#));
    assert!(start_tag(&output, "zero").contains(r#"width="0""#));
    assert!(start_tag(&output, "one").contains(r#"width="1""#));
}

#[test]
fn callout_without_a_border_color_keeps_its_line() {
    // A leader line nobody can see is not a callout. WebViewer treats this input as transparent;
    // we keep the line in the text colour (then fill colour, then black) and put that colour into
    // /DA so WebViewer's own border colour agrees with the appearance we draw.
    let document = strict_parse(
        r##"<freetext name="c" page="0" rect="0,0,100,50" callout="10,10,90,30" head="OpenArrow" TextColor="#FF0000"><contents>note</contents></freetext>"##,
    );
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let dict = exported_annotation(&pdf, "c");
    assert_eq!(text_of(dict, b"DA"), b"1 0 0 rg /Helvetica 12 Tf");
    let content = appearance_content(&pdf, dict);
    assert!(content.contains("1 0 0 RG\n"), "{content}");
}

#[test]
fn grouped_reply_type_is_spelled_the_way_webviewer_checks_it() {
    // WebViewer compares replyType with the lower-case "group" (case-sensitive); the PDF name is /Group.
    let parent = |name: &str| {
        Object::Dictionary(Dictionary::from_iter([(
            b"NM".to_vec(),
            PdfString(name.as_bytes().to_vec(), StringFormat::Literal),
        )]))
    };
    let group = annotation(
        "Text",
        vec![
            (b"NM", PdfString(b"child".to_vec(), StringFormat::Literal)),
            (b"IRT", parent("note")),
            (b"RT", Name(b"Group".to_vec())),
        ],
    );
    let reply = annotation(
        "Text",
        vec![
            (b"NM", PdfString(b"reply".to_vec(), StringFormat::Literal)),
            (b"IRT", parent("note")),
            (b"RT", Name(b"R".to_vec())),
        ],
    );
    let file = pdf_with(vec![group, reply], false);
    let document = load_annotations_from_pdf(file.path()).unwrap();
    let output = document.to_xfdf_string().unwrap();
    assert!(
        start_tag(&output, "child").contains(r#"inreplyto="note" replyType="group""#),
        "{}",
        start_tag(&output, "child")
    );
    assert!(start_tag(&output, "reply").contains(r#"replyType="R""#));
}

#[test]
fn the_width_marker_is_not_an_unmapped_extension() {
    // `_width-explicit` is our own bookkeeping, not something the input carried.
    let document = parse(
        r##"<freetext name="w" page="0" rect="0,0,100,50" width="0"><contents>note</contents></freetext>"##,
    );
    let warnings = document.pdf_conversion_warnings();
    assert!(
        !warnings.iter().any(|w| w.contains("未映射的扩展")),
        "{warnings:?}"
    );
    let extended = parse(r##"<square name="s" page="0" rect="0,0,100,50" vendor-token="abc"/>"##);
    assert!(
        extended
            .pdf_conversion_warnings()
            .iter()
            .any(|w| w.contains("未映射的扩展")),
        "{:?}",
        extended.pdf_conversion_warnings()
    );
}

#[test]
fn skipped_pdf_annotations_are_reported() {
    // #20: unsupported annotations used to vanish with only a log line.
    let redact = annotation(
        "Redact",
        vec![
            (b"NM", PdfString(b"secret".to_vec(), StringFormat::Literal)),
            (b"QuadPoints", Array(vec![Integer(0); 8])),
        ],
    );
    let broken = annotation("Circle", vec![(b"IC", Integer(1))]); // /IC must be an array
    let text = annotation("Text", vec![]);
    let file = pdf_with(vec![redact, broken, text], false);
    let report = load_annotations_from_pdf_with_report(file.path()).unwrap();
    assert_eq!(report.document.annotations.len(), 1);
    assert_eq!(report.skipped.len(), 2);
    assert_eq!(
        (report.skipped[0].page, report.skipped[0].subtype.as_str()),
        (0, "Redact")
    );
    assert_eq!(report.skipped[0].name.as_deref(), Some("secret"));
    assert_eq!(report.skipped[1].subtype, "Circle");
    assert!(
        report.skipped[1].reason.contains("IC"),
        "{}",
        report.skipped[1].reason
    );
}

#[test]
fn merging_appends_to_an_indirect_annotation_array() {
    // #19: replacing the page's /Annots reference dropped every annotation the PDF already had.
    let existing = annotation(
        "Text",
        vec![(
            b"Contents",
            PdfString(b"existing".to_vec(), StringFormat::Literal),
        )],
    );
    let input = pdf_with(vec![existing], true);
    let added = parse(r##"<text name="added" page="0" rect="0,0,20,20">added</text>"##);
    let output = NamedTempFile::new().unwrap();
    PdfAnnotationExporter::new()
        .export_to_existing_pdf(&added, input.path(), output.path())
        .unwrap();
    let loaded = load_annotations_from_pdf(output.path()).unwrap();
    let contents: BTreeSet<&str> = loaded
        .annotations
        .iter()
        .filter_map(|a| a.base().contents.as_deref())
        .collect();
    assert_eq!(contents, BTreeSet::from(["added", "existing"]));
    let pdf = lopdf::Document::load(output.path()).unwrap();
    let page = pdf
        .get_object(pdf.get_pages()[&1])
        .unwrap()
        .as_dict()
        .unwrap();
    assert!(
        matches!(page.get(b"Annots"), Ok(Object::Reference(_))),
        "the array stays an indirect object"
    );
}

// ---------- Output hygiene ----------

fn attributes_and_tags(xml: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    // 属性值不能限定成空串：那样只有 WebViewer 自己写的那几个空属性能被扫到，检查等于没做。
    let attribute = regex::Regex::new(r#"\s([A-Za-z][\w:-]*)="[^"]*""#).unwrap();
    let tag = regex::Regex::new(r"<([A-Za-z][\w:-]*)").unwrap();
    // 富文本正文是内嵌的 XHTML，它里面的标签和属性（xmlns、xfa:spec…）不是注释属性。
    let rich_text = regex::Regex::new(r"(?s)<contents-richtext\b.*?</contents-richtext>").unwrap();
    let body = rich_text.replace_all(xml, "");
    (
        attribute
            .captures_iter(&body)
            .map(|c| c[1].to_string())
            .collect(),
        tag.captures_iter(&body).map(|c| c[1].to_string()).collect(),
    )
}

#[test]
fn every_exported_attribute_and_element_is_one_webviewer_reads() {
    // 设计原则 2：导出的每个属性和子元素都必须在 WebViewer 读取的清单里。
    // 清单取自 WebViewer 自己的导出（它写的就是它读的），再加上实机确认过它能读的几个名字。
    let (reference_attributes, reference_tags) =
        attributes_and_tags(&fixture("webviewer-export.xfdf"));
    let document = XfdfDocument::parse(&fixture("canon.xfdf")).unwrap();
    let output = document.to_xfdf_string().unwrap();
    // only the annotation body counts; <f>/<ids> are document-level elements
    let annots = &output[output.find("<annots>").unwrap()..output.find("</annots>").unwrap()];
    let (exported_attributes, exported_tags) = attributes_and_tags(annots);
    // 两边都得真的扫到注释属性，否则下面的差集永远是空的。
    assert!(reference_attributes.contains("page") && reference_attributes.contains("rect"));
    assert!(exported_attributes.contains("page") && exported_attributes.contains("rect"));
    let also_read: BTreeSet<&str> = BTreeSet::from([
        // intent: the spec name, written next to IT which WebViewer reads; IsMap: read by the URI action
        "intent",
        "IsMap",
        "Trigger",
        "replyType",
        "justification",
        "symbol", // symbol: the caret paragraph mark, a spec attribute
    ]);
    let unknown: Vec<&String> = exported_attributes
        .difference(&reference_attributes)
        .filter(|a| !also_read.contains(a.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "attributes WebViewer does not read: {unknown:?}"
    );
    let unknown: Vec<&String> = exported_tags
        .difference(&reference_tags)
        .filter(|t| t.as_str() != "f")
        .collect();
    assert!(
        unknown.is_empty(),
        "elements WebViewer does not read: {unknown:?}"
    );
}

#[test]
fn numbers_read_from_pdf_do_not_carry_float_noise() {
    // #17: 75.62670135498047 is the 32-bit float 75.6267 written with 64 digits of precision.
    let file = pdf_with(
        vec![annotation(
            "Text",
            vec![(
                b"Rect",
                Array(vec![Real(75.6267), Real(10.0), Real(0.1), Real(1e-5)]),
            )],
        )],
        false,
    );
    let document = load_annotations_from_pdf(file.path()).unwrap();
    let output = document.to_xfdf_string().unwrap();
    let expected = format!("rect={}75.6267,10,0.1,0.00001{}", '"', '"');
    assert!(output.contains(&expected), "{output}");
}

#[test]
fn canon_sample_round_trips_through_pdf() {
    let document = XfdfDocument::parse(&fixture("canon.xfdf")).unwrap();
    assert_eq!(
        document.unsupported_annotations.len(),
        4,
        "redact, file attachment, sound, widget"
    );
    let file = export_new(&document);
    let loaded = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(loaded.annotations.len(), document.annotations.len());
    assert_eq!(
        by_name(&loaded, "c-square-filled").base().color,
        by_name(&document, "c-square-filled").base().color
    );
    let output = loaded.to_xfdf_string().unwrap();
    assert!(
        output.contains(r###"interior-color="#FFFF00""###),
        "{output}"
    );
    assert!(
        output.contains("<vertices>80,240;200,200;120,182</vertices>"),
        "{output}"
    );
}

#[test]
fn freetext_width_is_only_written_when_it_was_given_and_dashes_use_the_spec_name() {
    // #10 #15: WebViewer reads a missing width as 1; writing 0 on its behalf added or removed borders.
    let document = parse(
        r#"<freetext name="bare" page="0" rect="0,0,100,50"/><freetext name="zero" page="0" rect="0,60,100,110" width="0"/><square name="dashed" page="0" rect="0,120,100,170" style="dash" dashes="4,2"/>"#,
    );
    let output = document.to_xfdf_string().unwrap();
    assert!(
        output.contains(r#"<freetext name="bare" page="0" rect="0,0,100,50"/>"#),
        "{output}"
    );
    assert!(
        output.contains(r#"rect="0,60,100,110" width="0""#),
        "{output}"
    );
    // `dashed` is the value in the XFDF specification and the one WebViewer writes itself.
    assert!(
        output.contains(r#"style="dashed" dashes="4,2""#),
        "{output}"
    );
}
