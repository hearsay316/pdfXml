//! 读 XFDF：一段 XFDF 文本读进来得到什么，哪些写法会报诊断，哪些干脆读不了。
//!
//! 这里只查从文本到模型这一步，不碰 PDF。写出去的文字在 `xfdf_write.rs`。

mod common;

use common::*;
use pdfxml::{
    load_annotations_from_pdf, load_xfdf_with_options, Annotation, CalloutLine, Color,
    LinkDestinationMode, LinkTarget, Rect, XfdfDiagnosticCode, XfdfDocument, XfdfParseOptions,
};
use std::fs;
use tempfile::NamedTempFile;

#[test]
fn test_full_workflow_minimal_xfdf() {
    // 最小流程测试：
    // 给一段最简单的 XFDF，确认能成功解析出 1 条注释。
    let xfdf_content = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <text subject="Test" page="0" rect="100,700,250,730" color="#FFFF00">
      Hello World
    </text>
  </annots>
</xfdf>"##;

    let doc = XfdfDocument::parse(xfdf_content).expect("Failed to parse XFDF");

    assert_eq!(doc.annotations.len(), 1);
    assert_eq!(doc.total_pages(), 1);
}

#[test]
fn invalid_attributes_are_diagnosed_and_strict_mode_rejects_them() {
    for (tag, key, value) in [
        ("text", "page", "-1"),
        ("text", "rect", "0,NaN,1,2"),
        ("text", "opacity", "2"),
        ("text", "color", "三abc"),
        ("text", "flags", "unknown"),
        ("square", "width", "NaN"),
        ("freetext", "align", "3"),
        ("caret", "symbol", "unknown"),
        ("caret", "fringe", "-1,0,0,0"),
    ] {
        let xml = xfdf(
            &format!(r#"<annots><{tag} page="0" rect="0,0,1,1" {key}="{value}"/></annots>"#)
                .replace(
                    if key == "page" {
                        "page=\"0\" "
                    } else if key == "rect" {
                        "rect=\"0,0,1,1\" "
                    } else {
                        "__not_present__"
                    },
                    "",
                ),
        );
        let report = XfdfDocument::parse_with_report(&xml).unwrap();
        assert_eq!(report.document.annotations.len(), 1);
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == XfdfDiagnosticCode::InvalidAttribute),
            "{key}"
        );
        assert!(try_parse_strict(&xml).is_err());
    }
    assert!(Color::from_hex("三abc").is_none());
    assert!(Rect::from_string("0,0,inf,10").is_none());
}

#[test]
fn malformed_advanced_numbers_are_diagnosed_and_unknown_styles_survive() {
    for attribute in [
        r#"callout="1,2,3""#,
        r#"callout="1,2,NaN,4""#,
        r#"fringe="-1,0,0,0""#,
        r#"width="inf""#,
        r#"dashes="0,0""#,
        r#"dashes="2,-1""#,
        r#"dashes="NaN""#,
        r#"head="Invalid""#,
        r#"intent="bad intent""#,
    ] {
        let value = annots_xml(&format!(
            r#"<freetext page="0" rect="0,0,100,50" {attribute}/>"#
        ));
        let report = XfdfDocument::parse_with_report(&value).unwrap();
        assert!(!report.diagnostics.is_empty(), "{attribute}");
        assert!(try_parse_strict(&value).is_err(), "{attribute}");
    }
    for style in ["cloudy", "vendor-border", "font: bold 14px Arial;"] {
        let doc = parse_strict(&annots_xml(&format!(
            r#"<freetext page="0" rect="0,0,100,50" style="{style}"/>"#
        )));
        assert_eq!(first_freetext(&doc).base.extra["style"], style);
        let output = doc.to_xfdf_string().unwrap();
        assert_eq!(
            first_freetext(&XfdfDocument::parse(&output).unwrap())
                .base
                .extra["style"],
            style
        );
        assert!(!doc.pdf_conversion_warnings().is_empty());
    }
}

#[test]
fn contradictory_intent_has_a_diagnostic_and_is_not_silently_overwritten() {
    for annots in [
        r#"<freetext page="0" rect="0,0,100,50" intent="FreeTextTypeWriter" callout="10,10,90,30"/>"#,
        r#"<freetext page="0" rect="0,0,100,50" intent="FreeText" IT="FreeTextTypeWriter"/>"#,
    ] {
        let report = XfdfDocument::parse_with_report(&annots_xml(annots)).unwrap();
        assert!(!report.diagnostics.is_empty());
        assert!(try_parse_strict(&annots_xml(annots)).is_err());
        let (_, pdf) = exported(&report.document);
        let dict = pdf
            .get_object(page_one_annotation_ids(&pdf)[0])
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(
            dict.get(b"IT").unwrap().as_name().unwrap(),
            first_freetext(&report.document)
                .base
                .intent
                .as_ref()
                .unwrap()
                .as_bytes()
        );
    }
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,100,50"><contents>Plain</contents></freetext>"#,
    ));
    let (_, pdf) = exported(&doc);
    assert!(pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"IT")
        .is_err());
}

#[test]
fn callout_infers_intent_and_default_width_but_preserves_explicit_zero() {
    for (width, expected) in [("", 1.0), (r#"width="0""#, 0.0)] {
        let doc = parse_strict(&annots_xml(&format!(
            r#"<freetext page="0" rect="0,0,100,50" callout="10,10,90,30" {width}/>"#
        )));
        assert_eq!(
            first_freetext(&doc).base.intent.as_deref(),
            Some("FreeTextCallout")
        );
        assert_eq!(first_freetext(&doc).width, expected);
        let serialized = doc.to_xfdf_string().unwrap();
        let read = XfdfDocument::parse(&serialized).unwrap();
        assert_eq!(first_freetext(&read).width, expected);
        let (_, pdf) = exported(&doc);
        let dict = pdf
            .get_object(page_one_annotation_ids(&pdf)[0])
            .unwrap()
            .as_dict()
            .unwrap();
        assert!(dict.get(b"DA").is_ok());
        let ops = operations(appearance_stream(&pdf, dict));
        assert_eq!(ops.iter().any(|o| o.operator == "S"), expected > 0.0);
    }
}

#[test]
fn callout_coordinates_are_typed_bounded_and_keep_the_optional_knee() {
    for values in ["1,2,3,4", "1,2,3,4,5,6"] {
        let callout = CalloutLine::from_string(values).unwrap();
        assert_eq!(callout.knee.is_some(), values.split(',').count() == 6);
        assert_eq!(
            CalloutLine::from_coordinates(&callout.coordinates()),
            Some(callout)
        );
    }
    for values in [
        "",
        "1,2",
        "1,2,3,4,5",
        "1,2,3,4,5,6,7,8",
        "NaN,2,3,4",
        "1,2,inf,4",
        "1,2,1e300,4",
        "1,2,,4",
    ] {
        assert!(CalloutLine::from_string(values).is_none(), "{values}");
    }
}

#[test]
fn malformed_attributes_and_document_structure_never_succeed_silently() {
    for xml in [
        r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots><text page="0" page="1"/></annots></xfdf>"#,
        r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots><text title=unquoted/></annots></xfdf>"#,
        r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>"#,
        r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"/><xfdf/>"#,
        "<other/>",
        "",
        "text<xfdf/>",
        r#"<xfdf xmlns="urn:wrong"/>"#,
        r#"<x:xfdf/>"#,
        r#"<xfdf xmlns="http://ns.adobe.com/xfdf/" a:attr="x"/>"#,
    ] {
        assert!(
            XfdfDocument::parse(xml).is_err(),
            "unexpected success: {xml}"
        );
    }
    assert!(try_parse_strict(r#"<x:xfdf xmlns:x="http://ns.adobe.com/xfdf/"/>"#).is_ok());
    let report = XfdfDocument::parse_with_report("<xfdf/>").unwrap();
    assert_eq!(
        report.diagnostics[0].code,
        XfdfDiagnosticCode::MissingNamespace
    );
    assert!(try_parse_strict("<xfdf/>").is_err());
}

#[test]
fn malformed_xml_names_expanded_duplicate_attributes_and_comments_are_rejected() {
    for body in [
        r#"<annots><text page="0" rect="0,0,10,20" 1invalid="x"/></annots>"#,
        r#"<annots><1invalid/></annots>"#,
        r#"<annots><vendor::item xmlns:vendor="urn:vendor"/></annots>"#,
        r#"<annots><text xmlns:a="urn:vendor" xmlns:b="urn:vendor" a:id="1" b:id="2"/></annots>"#,
        "<!--bad--comment-->",
    ] {
        assert!(XfdfDocument::parse(&xfdf(body)).is_err(), "{body}");
    }
    let mut doc = XfdfDocument::default();
    doc.metadata.insert("1invalid".into(), "x".into());
    assert!(doc.to_xfdf_string().is_err());
    doc.metadata.clear();
    doc.metadata.insert("供应商".into(), "有效名称".into());
    assert!(try_parse_strict(&doc.to_xfdf_string().unwrap()).is_ok());
}

#[test]
fn utf8_bom_and_a_single_xml_declaration_are_supported() {
    for prefix in ["", "\u{feff}"] {
        let xml = format!(
            "{prefix}<?xml version=\"1.0\" encoding=\"UTF-8\"?>{}",
            xfdf("<fields/>")
        );
        assert!(try_parse_strict(&xml).is_ok());
    }
    for xml in [
        format!(" <?xml version=\"1.0\"?>{}", xfdf("")),
        format!("<?xml version=\"1.0\"?><?xml version=\"1.0\"?>{}", xfdf("")),
        xfdf("<?xml version=\"1.0\"?>"),
    ] {
        assert!(XfdfDocument::parse(&xml).is_err());
    }
}

#[test]
fn xml_resource_limits_and_dtd_are_enforced() {
    let xml = xfdf(r#"<annots><text page="0" rect="0,0,1,1"/></annots>"#);
    for options in [
        XfdfParseOptions {
            max_input_bytes: 8,
            ..Default::default()
        },
        XfdfParseOptions {
            max_depth: 2,
            ..Default::default()
        },
        XfdfParseOptions {
            max_nodes: 2,
            ..Default::default()
        },
        XfdfParseOptions {
            max_annotations: 0,
            ..Default::default()
        },
    ] {
        assert!(XfdfDocument::parse_with_options(&xml, &options).is_err());
    }
    for xml in [
        r#"<!DOCTYPE xfdf [<!ENTITY a SYSTEM "file:///C:/private">]><xfdf/>"#,
        r#"<?xml version="1.0" encoding="GBK"?><xfdf/>"#,
    ] {
        assert!(XfdfDocument::parse(xml).is_err());
    }
    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), xfdf("<fields/>")).unwrap();
    assert!(load_xfdf_with_options(
        input.path(),
        &XfdfParseOptions {
            max_input_bytes: 5,
            ..Default::default()
        }
    )
    .is_err());
    fs::write(input.path(), [0xff, 0xfe, 0x00]).unwrap();
    assert!(load_xfdf_with_options(input.path(), &XfdfParseOptions::default()).is_err());
    fs::write(input.path(), "中文").unwrap();
    let error = load_xfdf_with_options(
        input.path(),
        &XfdfParseOptions {
            max_input_bytes: 1,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("字节限制"));
}

#[test]
fn spoofed_annotation_namespace_is_not_treated_as_a_supported_annotation() {
    let report = XfdfDocument::parse_with_report(&xfdf(
        r#"<annots><v:text xmlns:v="urn:vendor" page="0" rect="0,0,10,20"/></annots>"#,
    ))
    .unwrap();
    assert!(report.document.annotations.is_empty());
    assert_eq!(report.document.unsupported_annotations.len(), 1);
    assert!(try_parse_strict(&xfdf(r#"<annots><v:text xmlns:v="urn:vendor"/></annots>"#)).is_err());
}

#[test]
fn destination_modes_keep_nulls_and_page_numbers_in_the_typed_model() {
    let doc = parse_strict(&xfdf(
        r#"<annots><link page="0" rect="0,0,1,1"><Dest><XYZ Page="4" Left="0" Zoom="2"/></Dest></link></annots>"#,
    ));
    match &doc.annotations[0] {
        Annotation::Link(link) => match &link.target {
            Some(LinkTarget::Page { page, view }) => {
                assert_eq!(*page, 3);
                assert_eq!(view.mode, LinkDestinationMode::XYZ);
                assert_eq!(view.parameters, [Some(0.0), None, Some(2.0)]);
            }
            _ => panic!("expected page target"),
        },
        _ => panic!("expected link"),
    }
}

#[test]
fn empty_destination_parameters_and_callout_mean_null() {
    // #3: WebViewer writes Zoom="" for "keep the current value" and callout="" for "no leader line".
    let document = parse_strict(&annots_xml(
        r##"<link name="page" page="0" rect="0,0,100,20"><OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="2" Top="500" Left="" Zoom=""/></Dest></GoTo></Action></OnActivation></link><freetext name="text" page="0" rect="0,100,100,150" callout="" IT="FreeTextCallout" head="OpenArrow">text</freetext>"##,
    ));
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
    // 从文件里读也一样：只有三个还没实现的类型过不了严格模式，没有哪个属性被拒绝。
    let report = load_xfdf_with_options(fixture_path("webviewer-export.xfdf"), &strict_options());
    let error = report.err().unwrap().to_string();
    assert!(error.contains("UnsupportedAnnotation"), "{error}");
}

#[test]
fn nan_destination_parameters_mean_null() {
    // WebViewer writes Zoom="NaN" while the zoom level is undecided. It means the same as Zoom="":
    // keep the viewer's current value, so the link must survive instead of being dropped.
    let document = parse_strict(&annots_xml(
        r##"<link name="page" page="0" rect="0,0,100,20"><OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="2" Top="NaN" Left="NaN" Zoom="NaN"/></Dest></GoTo></Action></OnActivation></link><text name="note" page="1" rect="0,0,100,20"><contents>second page</contents></text>"##,
    ));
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
        let report = XfdfDocument::parse_with_report(&annots_xml(&annots)).unwrap();
        assert!(report.document.annotations.is_empty(), "Zoom={value}");
        assert_eq!(
            report.document.unsupported_annotations.len(),
            1,
            "Zoom={value}"
        );
        assert!(
            try_parse_strict(&annots_xml(&annots)).is_err(),
            "Zoom={value}"
        );
    }
}

#[test]
fn numeric_character_references_are_decoded_in_richtext() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,240,60"><contents-richtext><body><p><span>&#x8FD8;&#x53EF;&#x4EE5;&#20570;&#25209;&#27880;</span></p></body></contents-richtext></freetext>"#,
    ));
    assert_eq!(
        first_freetext(&doc).base.contents.as_deref(),
        Some("还可以做批注")
    );
}

#[test]
fn escaped_layout_text_does_not_become_visible_annotation_contents() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,140,50" title="1661869481">\n\t\t<defaultstyle>color:#E44234;font:Helvetica 12pt;</defaultstyle>\n\t\t<contents-richtext><body><p><span>research object</span></p></body></contents-richtext>\n\t\t</freetext>"#,
    ));
    assert_eq!(
        first_freetext(&doc).base.contents.as_deref(),
        Some("research object")
    );

    let (_file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let contents = decode_pdf_text(dict.get(b"Contents").unwrap().as_str().unwrap());
    assert_eq!(contents, "research object");
    assert!(!contents.contains(r#"\n"#));
    assert!(!contents.contains(r#"\t"#));
}

#[test]
fn escaped_layout_preserves_hover_contents_and_explicit_text() {
    let doc = parse_strict(&annots_xml(
        r#"<highlight page="0" rect="0,0,100,20" title="1661869481">\n\t<trn-custom-data bytes="{}"/>\r\n\t</highlight>
        <freetext page="0" rect="0,30,140,80">\n\t<contents>C:\new\test.txt (\n, \t)</contents>\n\t</freetext>
        <text page="0" rect="0,90,20,110">\n\t<contents/>\n\t</text>"#,
    ));
    assert_eq!(
        doc.annotations[0].base().contents.as_deref(),
        Some("\n\t\r\n\t")
    );
    assert_eq!(
        doc.annotations[1].base().contents.as_deref(),
        Some(r#"C:\new\test.txt (\n, \t)"#)
    );
    assert_eq!(doc.annotations[2].base().contents.as_deref(), Some(""));

    let (file, pdf) = exported(&doc);
    let annotation_ids = page_one_annotation_ids(&pdf);
    let highlight = pdf
        .get_object(annotation_ids[0])
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(
        highlight.get(b"Contents").unwrap().as_str().unwrap(),
        b"\n\t\r\n\t"
    );
    assert_eq!(
        highlight.get(b"T").unwrap().as_str().unwrap(),
        b"1661869481"
    );
    let read = load_annotations_from_pdf(file.path()).unwrap();
    for (original, restored) in doc.annotations.iter().zip(&read.annotations) {
        assert_eq!(restored.base().contents, original.base().contents);
    }
}

#[test]
fn mixed_text_with_literal_escapes_becomes_real_line_breaks() {
    // 上游工具常把换行写成字面 \n；混在正常文字里也必须还原。
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,240,80"><contents>CI SITUATIONAL ANALYSIS AND\nDEVELOPMENT</contents></freetext>"#,
    ));
    assert_eq!(
        first_freetext(&doc).base.contents.as_deref(),
        Some("CI SITUATIONAL ANALYSIS AND\nDEVELOPMENT")
    );

    let (file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let contents = decode_pdf_text(dict.get(b"Contents").unwrap().as_str().unwrap());
    assert!(!contents.contains(r#"\n"#));
    assert_eq!(contents, "CI SITUATIONAL ANALYSIS AND\nDEVELOPMENT");

    let restored = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(
        restored.annotations[0].base().contents.as_deref(),
        Some("CI SITUATIONAL ANALYSIS AND\nDEVELOPMENT")
    );
}

#[test]
fn windows_paths_are_not_mistaken_for_escapes() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,240,60"><contents>C:\new\test.txt 和 C:\temp</contents></freetext>"#,
    ));
    assert_eq!(
        first_freetext(&doc).base.contents.as_deref(),
        Some(r#"C:\new\test.txt 和 C:\temp"#)
    );

    // 一旦识别出盘符路径就整段保留：
    // `C:\test` 里的 `\t` 与真正的制表符在文本层面无法区分，
    // 宁可不换行，也不能把路径改坏。
    let doc = parse_strict(&annots_xml(
        r#"<text page="0" rect="0,0,20,20"><contents>C:\new\test.txt\nsecond line</contents></text>"#,
    ));
    assert_eq!(
        doc.annotations[0].base().contents.as_deref(),
        Some(r#"C:\new\test.txt\nsecond line"#)
    );
}
