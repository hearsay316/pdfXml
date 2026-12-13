//! 从头到尾转一遍：XFDF 读进来，写成 PDF，再从 PDF 读回来，比关键的字段还在不在。

mod common;

use common::*;
use pdfxml::{
    load_annotations_from_pdf, Annotation, CaretSymbol, PdfAnnotationExporter, XfdfDocument,
};
use std::fs;
use tempfile::NamedTempFile;

#[test]
fn test_export_to_pdf() {
    // 导出测试：
    // 确认一份带多条注释、跨多页的 XFDF，
    // 真的能写出一个非空 PDF 文件。
    let xfdf_content = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <text subject="Comment 1" page="0" rect="100,700,250,730" color="#FF0000">
      First comment
    </text>
    <highlight page="0" rect="50,600,200,620" color="#FFFF00"/>
    <text subject="Comment on page 2" page="1" rect="100,500,300,550" color="#00FF00">
      Second page comment
    </text>
  </annots>
</xfdf>"##;

    let doc = XfdfDocument::parse(xfdf_content).expect("Failed to parse XFDF");
    assert_eq!(doc.annotations.len(), 3);

    let output_file = NamedTempFile::new().expect("Failed to create temp file");
    let output_path = output_file.path().to_path_buf();

    let mut exporter = PdfAnnotationExporter::new();
    let result = exporter.export_to_new_pdf(&doc, &output_path);

    assert!(result.is_ok());
    assert!(output_path.exists());

    let metadata = fs::metadata(&output_path).unwrap();
    assert!(metadata.len() > 0);
}

#[test]
fn test_round_trip_pdf_to_xfdf() {
    // round-trip 测试：
    // 先 XFDF -> PDF，再 PDF -> XFDF，
    // 看常见字段有没有在来回过程中丢掉。
    let xfdf_content = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <text name="note-1" subject="Comment 1" page="0" rect="100,700,250,730" title="Alice" color="#FF0000">
      First comment
    </text>
    <square page="0" rect="50,600,200,620" color="#FFFF00" width="2"/>
    <circle page="1" rect="100,500,300,550" color="#00FF00" interiorcolor="#FFCCCC" width="3"/>
  </annots>
</xfdf>"##;

    let doc = XfdfDocument::parse(xfdf_content).expect("Failed to parse XFDF");
    let output_file = NamedTempFile::new().expect("Failed to create temp pdf");
    let output_path = output_file.path().to_path_buf();

    let mut exporter = PdfAnnotationExporter::new();
    exporter
        .export_to_new_pdf(&doc, &output_path)
        .expect("Failed to export pdf");

    let loaded =
        load_annotations_from_pdf(&output_path).expect("Failed to load annotations from pdf");
    assert_eq!(loaded.annotations.len(), 3);
    assert_eq!(loaded.total_pages(), 2);

    let xml = loaded.to_xfdf_string().expect("Failed to serialize xfdf");
    assert!(xml.contains("<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">"));
    assert!(xml.contains("<contents>First comment</contents>"));
    assert!(xml.contains("<text name=\"note-1\" page=\"0\" rect=\"100,700,250,730\" title=\"Alice\" subject=\"Comment 1\" color=\"#FF0000\" icon=\"Note\">"));
    assert!(xml.contains("<square page=\"0\" rect=\"50,600,200,620\" color=\"#FFFF00\" style=\"solid\" width=\"2\"/>"));
    assert!(xml.contains("<circle page=\"1\" rect=\"100,500,300,550\" color=\"#00FF00\" style=\"solid\" width=\"3\" interior-color=\"#FFCCCC\"/>"));
}

#[test]
fn test_round_trip_freetext_textcolor_pdf_to_xfdf() {
    // 检查 FreeText 的文字颜色和边框颜色能不能一起保住。
    let xfdf_content = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <freetext page="0" rect="100,700,250,760" color="#0000FF" TextColor="#FF0000" subject="FreeText">Hello FreeText</freetext>
  </annots>
</xfdf>"##;

    let doc = XfdfDocument::parse(xfdf_content).expect("Failed to parse freetext XFDF");
    let output_file = NamedTempFile::new().expect("Failed to create temp pdf");
    let output_path = output_file.path().to_path_buf();

    let mut exporter = PdfAnnotationExporter::new();
    exporter
        .export_to_new_pdf(&doc, &output_path)
        .expect("Failed to export freetext pdf");

    let loaded = load_annotations_from_pdf(&output_path)
        .expect("Failed to load freetext annotations from pdf");
    assert_eq!(loaded.annotations.len(), 1);

    let xml = loaded
        .to_xfdf_string()
        .expect("Failed to serialize freetext xfdf");
    assert!(xml.contains("<freetext"));
    assert!(xml.contains("TextColor=\"#FF0000\""));
    assert!(xml.contains("color=\"#0000FF\""));
}

#[test]
fn test_round_trip_freetext_textcolor_precedes_color() {
    // 检查优先级：
    // 如果同时有 TextColor 和 color，
    // 应该优先把文字颜色当成文字颜色，而不是被外框颜色盖掉。
    let xfdf_content = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <freetext page="0" rect="120,620,280,690" color="#00FF00" TextColor="#112233">Priority check</freetext>
  </annots>
</xfdf>"##;

    let doc = XfdfDocument::parse(xfdf_content).expect("Failed to parse freetext priority XFDF");
    let output_file = NamedTempFile::new().expect("Failed to create temp pdf");
    let output_path = output_file.path().to_path_buf();

    let mut exporter = PdfAnnotationExporter::new();
    exporter
        .export_to_new_pdf(&doc, &output_path)
        .expect("Failed to export freetext priority pdf");

    let loaded = load_annotations_from_pdf(&output_path)
        .expect("Failed to load freetext priority annotations from pdf");
    let xml = loaded
        .to_xfdf_string()
        .expect("Failed to serialize freetext priority xfdf");

    assert!(xml.contains("TextColor=\"#112233\""));
    assert!(xml.contains("color=\"#00FF00\""));
}

#[test]
fn test_round_trip_popup_name_and_opacity() {
    // 检查两件之前容易丢的东西：
    // 1. 注释名字 name
    // 2. 透明度 opacity
    // 还顺手检查 Popup 和父注释的关系能不能读回来。
    let xfdf_content = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <text name="note-1" page="0" rect="100,700,250,730" color="#FF0000" opacity="0.4">
      Parent note
    </text>
    <popup name="popup-1" page="0" rect="160,640,260,700" parent="note-1" open="yes"/>
  </annots>
</xfdf>"##;

    let doc = XfdfDocument::parse(xfdf_content).expect("Failed to parse popup XFDF");
    let output_file = NamedTempFile::new().expect("Failed to create temp pdf");
    let output_path = output_file.path().to_path_buf();

    let mut exporter = PdfAnnotationExporter::new();
    exporter
        .export_to_new_pdf(&doc, &output_path)
        .expect("Failed to export popup pdf");

    let loaded =
        load_annotations_from_pdf(&output_path).expect("Failed to load popup annotations from pdf");
    assert_eq!(loaded.annotations.len(), 2);

    let text = loaded
        .annotations
        .iter()
        .find_map(|annotation| match annotation {
            Annotation::Text(text) => Some(text),
            _ => None,
        })
        .expect("Missing text annotation");
    assert_eq!(text.base.name.as_deref(), Some("note-1"));
    assert!((text.base.opacity - 0.4).abs() < 0.0001);

    let popup = loaded
        .annotations
        .iter()
        .find_map(|annotation| match annotation {
            Annotation::Popup(popup) => Some(popup),
            _ => None,
        })
        .expect("Missing popup annotation");
    assert_eq!(popup.base.name.as_deref(), Some("popup-1"));
    assert_eq!(popup.parent_name.as_deref(), Some("note-1"));
    assert!(popup.open);
}

#[test]
fn intent_standard_and_legacy_names_round_trip_without_typewriter_override() {
    for (tag, intent, additional) in [
        ("freetext", "FreeText", ""),
        ("freetext", "FreeTextTypeWriter", ""),
        ("line", "LineDimension", r#"start="1,1" end="20,20""#),
        ("polygon", "PolygonCloud", r#"vertices="1,1 20,1 10,20""#),
        ("polyline", "PolyLineDimension", r#"vertices="1,1 20,20""#),
        ("ink", "InkHighlight", ""),
        ("stamp", "StampImage", ""),
        ("highlight", "Highlight", ""),
    ] {
        for attribute in ["intent", "IT"] {
            let doc = parse_strict(&annots_xml(&format!(
                r#"<{tag} page="0" rect="0,0,120,50" {attribute}="{intent}" {additional}><contents>Text</contents></{tag}>"#
            )));
            assert_eq!(doc.annotations[0].base().intent.as_deref(), Some(intent));
            assert!(!doc.annotations[0].base().extra.contains_key(attribute));
            let (file, pdf) = exported(&doc);
            let dict = pdf
                .get_object(page_one_annotation_ids(&pdf)[0])
                .unwrap()
                .as_dict()
                .unwrap();
            assert_eq!(
                dict.get(b"IT").unwrap().as_name().unwrap(),
                intent.as_bytes()
            );
            let loaded = load_annotations_from_pdf(file.path()).unwrap();
            assert_eq!(loaded.annotations[0].base().intent.as_deref(), Some(intent));
            let output = loaded.to_xfdf_string().unwrap();
            assert!(output.contains(&format!(r#"intent="{intent}""#)));
            assert!(output.contains(&format!(r#" IT="{intent}""#)));
        }
    }
}

#[test]
fn all_border_styles_round_trip_without_claiming_unimplemented_appearances() {
    for (style, name) in [
        ("solid", "S"),
        ("dash", "D"),
        ("bevelled", "B"),
        ("inset", "I"),
        ("underline", "U"),
    ] {
        let doc = parse_strict(&annots_xml(&format!(
            r#"<square page="0" rect="0,0,100,50" width="2" style="{style}"/>"#
        )));
        let (file, pdf) = exported(&doc);
        let dict = pdf
            .get_object(page_one_annotation_ids(&pdf)[0])
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(
            dict.get(b"BS")
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"S")
                .unwrap()
                .as_name()
                .unwrap(),
            name.as_bytes()
        );
        assert_eq!(dict.get(b"AP").is_ok(), matches!(name, "S" | "D"));
        let read = load_annotations_from_pdf(file.path()).unwrap();
        assert_eq!(
            read.annotations[0].base().border_style,
            doc.annotations[0].base().border_style
        );
        if !matches!(name, "S" | "D") {
            assert!(!doc.pdf_conversion_warnings().is_empty());
        }
    }
}

#[test]
fn link_and_caret_pdf_round_trip_has_real_page_references_and_appearance() {
    let xml = xfdf(
        r##"<annots>
      <link name="uri" page="0" rect="10,10,100,30" highlight="Push" width="2"><OnActivation><Action><URI Name="https://example.test/?a=1&amp;b=2" IsMap="true"/></Action></OnActivation></link>
      <link name="named" page="0" rect="10,40,100,60" dest="章节"/>
      <link name="page" page="0" rect="10,70,100,90"><Dest><XYZ Page="2" Left="12" Top="null" Zoom="1.5"/></Dest></link>
      <caret name="caret" page="1" rect="100,100,120,130" symbol="P" fringe="1,2,3,4" color="#334455" flags="print" opacity="0.5"><contents>插入段落</contents></caret>
    </annots>"##,
    );
    let original = parse_strict(&xml);
    let file = export_new(&original);
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(read.annotations.len(), 4);
    for (first, second) in original.annotations.iter().zip(&read.annotations) {
        match (first, second) {
            (Annotation::Link(first), Annotation::Link(second)) => {
                assert_eq!(first.target, second.target);
                assert_eq!(first.highlight_mode, second.highlight_mode);
                assert_eq!(first.border_width, second.border_width);
            }
            (Annotation::Caret(first), Annotation::Caret(second)) => {
                assert_eq!(second.symbol, CaretSymbol::P);
                assert_eq!(second.fringe.as_ref().unwrap().top, 4.0);
                assert_eq!(second.base.contents, first.base.contents);
                assert_eq!(second.base.flags, 4);
                assert_eq!(second.base.opacity, 0.5);
            }
            _ => panic!("wrong annotation type"),
        }
    }
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let pages = pdf.get_pages();
    let page = pdf.get_object(pages[&1]).unwrap().as_dict().unwrap();
    let annotations = page.get(b"Annots").unwrap().as_array().unwrap();
    let link = pdf
        .get_object(annotations[2].as_reference().unwrap())
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(
        link.get(b"Dest").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap(),
        pages[&2]
    );
    let page = pdf.get_object(pages[&2]).unwrap().as_dict().unwrap();
    let annotations = page.get(b"Annots").unwrap().as_array().unwrap();
    let caret = pdf
        .get_object(annotations[0].as_reference().unwrap())
        .unwrap()
        .as_dict()
        .unwrap();
    let appearance = caret
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap()
        .as_reference()
        .unwrap();
    assert!(pdf.get_object(appearance).unwrap().as_stream().is_ok());
    assert!(try_parse_strict(&read.to_xfdf_string().unwrap()).is_ok());
}

#[test]
fn all_internal_destination_modes_round_trip_through_real_pdf_objects() {
    let destinations = [
        r#"<XYZ Page="2" Left="12.5" Top="null" Zoom="1.25"/>"#,
        r#"<Fit Page="2"/>"#,
        r#"<FitH Page="2"/>"#,
        r#"<FitV Page="2" Left="20.5"/>"#,
        r#"<FitR Page="2" Left="1" Bottom="2" Right="3" Top="4"/>"#,
        r#"<FitB Page="2"/>"#,
        r#"<FitBH Page="2" Top="null"/>"#,
        r#"<FitBV Page="2" Left="50"/>"#,
    ];
    let mut annotations = String::new();
    for (index, destination) in destinations.iter().enumerate() {
        annotations.push_str(&format!(r#"<link name="mode-{index}" page="0" rect="0,0,10,20"><Dest>{destination}</Dest></link>"#));
    }
    annotations.push_str(r#"<caret page="1" rect="0,0,20,20"/>"#);
    let original = parse_strict(&xfdf(&format!("<annots>{annotations}</annots>")));
    let output = export_new(&original);
    let loaded = load_annotations_from_pdf(output.path()).unwrap();
    assert_eq!(loaded.annotations.len(), original.annotations.len());
    let pdf = lopdf::Document::load(output.path()).unwrap();
    let target_page_id = pdf.get_pages()[&2];
    for (index, (before, after)) in original
        .annotations
        .iter()
        .zip(&loaded.annotations)
        .take(8)
        .enumerate()
    {
        match (before, after) {
            (Annotation::Link(before), Annotation::Link(after)) => {
                assert_eq!(before.target, after.target)
            }
            _ => panic!("expected link"),
        }
        let dict = pdf
            .objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .find(|d| {
                d.get(b"NM").ok().and_then(|o| o.as_str().ok())
                    == Some(format!("mode-{index}").as_bytes())
            })
            .unwrap();
        assert_eq!(
            dict.get(b"Dest").unwrap().as_array().unwrap()[0]
                .as_reference()
                .unwrap(),
            target_page_id
        );
    }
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
fn repository_samples_remain_parseable_and_round_trip() {
    let mut samples = vec![
        (
            "minimal.xfdf",
            include_str!("../examples/minimal.xfdf").to_string(),
        ),
        (
            "sample.xfdf",
            include_str!("../examples/sample.xfdf").to_string(),
        ),
    ];
    // 大样例只在仓库里，不随 crate 发布。从发布包里运行测试时找不到它，就只测上面两个。
    let large = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/samples/word-report-annotations.xml");
    match fs::read_to_string(&large) {
        Ok(xml) => samples.push(("word-report-annotations.xml", xml)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("读取样例 {} 失败: {error}", large.display()),
    }

    for (name, xml) in samples {
        let original = XfdfDocument::parse_with_report(&xml)
            .unwrap_or_else(|error| panic!("{name} 解析失败: {error}"))
            .document;
        assert!(!original.annotations.is_empty(), "{name} 没有解析出注释");
        let output = original.to_xfdf_string().unwrap();
        let reread = XfdfDocument::parse(&output).unwrap();
        assert_eq!(reread.annotations.len(), original.annotations.len());
        assert_eq!(reread.fields.len(), original.fields.len());
    }
}
