//! 写 PDF：一条注释写成什么样的字典，写之前拦下哪些无效的值，转成 PDF 会丢些什么。
//!
//! 查外观流里画了什么的测试在 `appearance.rs`。

mod common;

use common::*;
use lopdf::Object;
use pdfxml::{
    load_annotations_from_pdf, Annotation, Color, PdfAnnotationExporter, Rect, XfdfDocument,
};
use std::fs;
use tempfile::NamedTempFile;

#[test]
fn freetext_carries_print_flag_and_rebuildable_rich_text() {
    // Viewers rebuild a FreeText appearance from /DA + /Contents when the
    // annotation is activated. Our /Contents is UTF-16BE while /DA usually
    // references a page font with a legacy encoding, so without /RC the
    // rebuilt text is blank and the annotation seems to vanish on click.
    let doc = parse_strict(&annots_xml(
        r##"<freetext page="0" rect="100,100,220,140" TextColor="#E34134"><contents>0304做批注</contents><defaultappearance>/F0 16 Tf</defaultappearance></freetext>"##,
    ));
    let (_file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();

    assert_eq!(dict.get(b"F").unwrap().as_i64().unwrap(), 4);

    let rc = dict.get(b"RC").expect("FreeText must carry /RC");
    let text = decode_pdf_text(rc.as_str().unwrap());
    assert!(
        text.contains("0304做批注"),
        "rich text should contain the annotation text: {text}"
    );
    assert!(text.contains("http://www.w3.org/1999/xhtml"));
}

#[test]
fn explicit_contents_richtext_is_not_replaced_by_the_synthesized_payload() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,100,50"><contents>plain</contents><contents-richtext>&lt;body&gt;&lt;p&gt;custom&lt;/p&gt;&lt;/body&gt;</contents-richtext></freetext>"#,
    ));
    let (_file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let rc = dict.get(b"RC").unwrap().as_str().unwrap();
    let text = decode_pdf_text(rc);
    assert!(
        text.contains("custom"),
        "explicit rich text must win: {text}"
    );
    assert!(!text.contains("plain"));
}

#[test]
fn rich_text_is_preserved_in_pdf_rc_without_claiming_styled_rendering() {
    let original = parse_strict(&xfdf(
        r#"<annots><freetext page="0" rect="0,0,120,40"><contents-richtext><body xmlns="http://www.w3.org/1999/xhtml"><p><b>Bold</b> &amp; plain</p></body></contents-richtext></freetext></annots>"#,
    ));
    let file = export_new(&original);
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(
        read.annotations[0].base().extra["contents-richtext"],
        original.annotations[0].base().extra["contents-richtext"]
    );
    assert_eq!(
        read.annotations[0].base().contents,
        original.annotations[0].base().contents
    );
}

#[test]
fn interior_color_fills_shapes_in_xfdf_and_pdf() {
    // #2 #11 #13: the spec spelling is `interior-color`; our legacy `interiorcolor` is still read.
    let document = parse_strict(&annots_xml(
        r###"<square name="s" page="0" rect="0,0,100,50" interior-color="#FFFF00"/><circle name="c" page="0" rect="0,60,100,110" interiorcolor="#00FF00"/><polygon name="p" page="0" rect="0,120,100,170"><vertices>0,120;100,120;50,170</vertices></polygon><line name="l" page="0" rect="0,180,100,200" start="0,180" end="100,200" tail="ClosedArrow" interior-color="#FF0000"/>"###,
    ));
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
fn freetext_text_color_reaches_the_pdf_without_borrowing_the_border_color() {
    // Without /TextColor or a `color:` in /DS, WebViewer falls back to /DA's `rg` (the border
    // colour) and then to black for the text. A TextColor attribute that exists only in the XFDF
    // therefore has to be carried by /DS, which Acrobat reads as well.
    let document = parse_strict(&annots_xml(
        r##"<freetext name="style" page="0" rect="0,0,200,50" TextColor="#216EDC"><defaultstyle>font: Helvetica 12pt; text-align: left</defaultstyle><defaultappearance>0.894 0.259 0.204 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext><freetext name="plain" page="0" rect="0,60,200,110" TextColor="#216EDC"><contents>note</contents></freetext><freetext name="conflict" page="0" rect="0,120,200,170" TextColor="#216EDC"><defaultstyle>font: Helvetica 12pt; color: #FF0000</defaultstyle><contents>note</contents></freetext><freetext name="same" page="0" rect="0,180,200,230" TextColor="#E44234"><defaultappearance>0.894 0.259 0.204 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext>"##,
    ));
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
fn outlying_callout_expands_bounds_without_moving_or_scaling_the_text_box() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="100,100,200,160" callout="20,40,100,120" head="OpenArrow" width="2"><contents>Outside</contents></freetext>"#,
    ));
    let before = first_freetext(&doc).base.rect.clone().unwrap();
    let (file, pdf) = exported(&doc);
    let read = load_annotations_from_pdf(file.path()).unwrap();
    let rect = first_freetext(&read).base.rect.as_ref().unwrap();
    let fringe = first_freetext(&read).fringe.as_ref().unwrap();
    assert!(rect.left < 20.0 && rect.bottom < 40.0);
    assert_eq!(rect.left + fringe.left, before.left);
    assert_eq!(rect.bottom + fringe.bottom, before.bottom);
    assert_eq!(rect.right - fringe.right, before.right);
    assert_eq!(rect.top - fringe.top, before.top);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let bbox = appearance_stream(&pdf, dict)
        .dict
        .get(b"BBox")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(bbox[2].as_float().unwrap() as f64, rect.right - rect.left);
    assert_eq!(
        first_freetext(&doc).base.rect.as_ref().unwrap().left,
        before.left
    );
    let (second_file, _) = exported(&read);
    let second = load_annotations_from_pdf(second_file.path()).unwrap();
    assert_eq!(
        first_freetext(&second).base.rect.as_ref().unwrap().left,
        rect.left
    );
}

#[test]
fn invalid_sdk_values_fail_before_overwriting_output_and_allow_reuse() {
    let original = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,100,50" callout="10,10,90,30"/>"#,
    ));
    let mut exporter = PdfAnnotationExporter::new();
    for case in 0..7 {
        let mut doc = original.clone();
        if let Annotation::FreeText(a) = &mut doc.annotations[0] {
            match case {
                0 => a.width = f32::NAN,
                1 => a.width = -1.0,
                2 => a.callout.as_mut().unwrap().start[0] = f64::INFINITY,
                3 => a.base.dashes = Some(vec![0.0, 0.0]),
                4 => a.base.dashes = Some(vec![1.0, f32::NAN]),
                5 => a.base.intent = Some("bad intent".into()),
                6 => a.align = 3,
                _ => unreachable!(),
            }
        }
        let file = NamedTempFile::new().unwrap();
        fs::write(file.path(), b"sentinel").unwrap();
        assert!(
            exporter.export_to_new_pdf(&doc, file.path()).is_err(),
            "{case}"
        );
        assert_eq!(fs::read(file.path()).unwrap(), b"sentinel");
        exporter.export_to_new_pdf(&original, file.path()).unwrap();
    }
}

#[test]
fn invalid_link_page_does_not_overwrite_output_and_exporter_is_reusable() {
    let doc = parse_strict(&xfdf(
        r#"<annots><link page="0" rect="0,0,10,20"><Dest><Fit Page="8"/></Dest></link></annots>"#,
    ));
    let output = NamedTempFile::new().unwrap();
    fs::write(output.path(), b"unchanged").unwrap();
    let mut exporter = PdfAnnotationExporter::new();
    assert!(exporter.export_to_new_pdf(&doc, output.path()).is_err());
    assert_eq!(fs::read(output.path()).unwrap(), b"unchanged");
    exporter
        .export_to_new_pdf(&XfdfDocument::default(), output.path())
        .unwrap();
}

#[test]
fn invalid_programmatic_geometry_is_rejected_before_overwriting_output() {
    for (opacity, right) in [
        (f32::NAN, 20.0),
        (2.0, 20.0),
        (1.0, f64::INFINITY),
        (1.0, f64::MAX),
    ] {
        let mut doc = parse_strict(&xfdf(
            r#"<annots><caret page="0" rect="0,0,20,20"/></annots>"#,
        ));
        if let Annotation::Caret(caret) = &mut doc.annotations[0] {
            caret.base.opacity = opacity;
            caret.base.rect.as_mut().unwrap().right = right;
        }
        let output = NamedTempFile::new().unwrap();
        fs::write(output.path(), b"unchanged").unwrap();
        assert!(PdfAnnotationExporter::new()
            .export_to_new_pdf(&doc, output.path())
            .is_err());
        assert_eq!(fs::read(output.path()).unwrap(), b"unchanged");
    }
    assert!(Rect::from_string("0,0,1e300,20").is_none());
    assert!(Color::from_hex("##123456").is_none());
}

#[test]
fn named_destinations_have_an_explicit_resolution_limit_warning() {
    let doc = parse_strict(&xfdf(
        r#"<annots><link page="0" rect="0,0,10,20"><Dest><Named Name="chapter-one"/></Dest></link></annots>"#,
    ));
    assert!(doc
        .pdf_conversion_warnings()
        .iter()
        .any(|w| w.contains("命名目的地")));
}

#[test]
fn the_width_marker_is_not_an_unmapped_extension() {
    // `_width-explicit` is our own bookkeeping, not something the input carried.
    let document = parse(&annots_xml(
        r##"<freetext name="w" page="0" rect="0,0,100,50" width="0"><contents>note</contents></freetext>"##,
    ));
    let warnings = document.pdf_conversion_warnings();
    assert!(
        !warnings.iter().any(|w| w.contains("未映射的扩展")),
        "{warnings:?}"
    );
    let extended = parse(&annots_xml(
        r##"<square name="s" page="0" rect="0,0,100,50" vendor-token="abc"/>"##,
    ));
    assert!(
        extended
            .pdf_conversion_warnings()
            .iter()
            .any(|w| w.contains("未映射的扩展")),
        "{:?}",
        extended.pdf_conversion_warnings()
    );
}
