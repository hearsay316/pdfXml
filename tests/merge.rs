//! 合并：把注释追加进一份已有的 PDF。原有的注释和页面内容不能丢，输入文件不能被改动。

mod common;

use common::*;
use lopdf::Object::String as PdfString;
use lopdf::{Object, StringFormat};
use pdfxml::{
    load_annotations_from_pdf, Annotation, LinkTarget, PdfAnnotationExporter, XfdfDocument,
};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use tempfile::NamedTempFile;

#[test]
fn test_export_to_existing_pdf_appends_missing_pages() {
    // 检查“补页”逻辑：
    // 原 PDF 只有 1 页，但注释出现在第 2 页时，
    // 导出逻辑应该把第 2 页补出来，而不是把注释丢掉。
    let base_pdf_doc = XfdfDocument {
        xmlns: Some("http://ns.adobe.com/xfdf/".to_string()),
        fields: Vec::new(),
        annotations: Vec::new(),
        metadata: HashMap::new(),
        ..XfdfDocument::default()
    };
    let merge_doc = XfdfDocument::parse(
        r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <text page="1" rect="100,680,250,720" color="#3366FF">Second page note</text>
  </annots>
</xfdf>"##,
    )
    .expect("Failed to parse merge XFDF");

    let input_file = NamedTempFile::new().expect("Failed to create source pdf");
    let output_file = NamedTempFile::new().expect("Failed to create merged pdf");

    let mut exporter = PdfAnnotationExporter::new();
    exporter
        .export_to_new_pdf(&base_pdf_doc, input_file.path())
        .expect("Failed to create base pdf");
    exporter
        .export_to_existing_pdf(&merge_doc, input_file.path(), output_file.path())
        .expect("Failed to merge annotations into existing pdf");

    let loaded =
        load_annotations_from_pdf(output_file.path()).expect("Failed to load merged annotations");
    assert_eq!(loaded.annotations.len(), 1);
    assert_eq!(loaded.total_pages(), 2);
    assert_eq!(loaded.annotations[0].page(), 1);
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
    let added = parse(&annots_xml(
        r##"<text name="added" page="0" rect="0,0,20,20">added</text>"##,
    ));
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

#[test]
fn test_pdf_input_inline_xref_merge_preserves_content_and_source() {
    for separator in *b" \t" {
        let bytes = inline_xref_pdf(separator, b"\nWebFastLoad<FileProperty/>");
        let input = NamedTempFile::new().unwrap();
        let output = NamedTempFile::new().unwrap();
        fs::write(input.path(), &bytes).unwrap();
        let added = XfdfDocument::parse(
            r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
            <text name="added" page="0" rect="40,40,60,60"><contents>added note</contents></text>
            </annots></xfdf>"#,
        )
        .unwrap();
        PdfAnnotationExporter::new()
            .export_to_existing_pdf(&added, input.path(), output.path())
            .unwrap();

        let merged = lopdf::Document::load(output.path()).unwrap();
        assert_eq!(merged.get_pages().len(), 1);
        assert!(merged
            .extract_text(&[1])
            .unwrap()
            .contains("Annotations - Page 1"));
        let loaded = load_annotations_from_pdf(output.path()).unwrap();
        let names: Vec<_> = loaded
            .annotations
            .iter()
            .map(|annotation| annotation.base().name.as_deref())
            .collect();
        assert_eq!(names, vec![Some("original"), Some("added")]);
        assert_eq!(fs::read(input.path()).unwrap(), bytes);
    }
}

#[test]
fn test_pdf_input_inline_xref_preserves_stream_bytes() {
    let mut document = lopdf::Document::load_mem(&classic_xref_pdf()).unwrap();
    let page_id = document.get_pages()[&1];
    let stream_id = document.get_page_contents(page_id)[0];
    let mut content = document
        .get_object(stream_id)
        .unwrap()
        .as_stream()
        .unwrap()
        .content
        .clone();
    content.extend_from_slice(b"\n% xref 0 175\n% startxref\n% %%EOF\n");
    document.set_object(
        stream_id,
        lopdf::Stream::new(lopdf::Dictionary::new(), content.clone()),
    );
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    let xref_start = lopdf::Document::load_mem(&bytes).unwrap().xref_start;
    bytes[xref_start + 4] = b' ';

    let input = NamedTempFile::new().unwrap();
    let output = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    PdfAnnotationExporter::new()
        .export_to_existing_pdf(&XfdfDocument::default(), input.path(), output.path())
        .unwrap();

    let merged = lopdf::Document::load(output.path()).unwrap();
    assert_eq!(
        merged
            .get_object(stream_id)
            .unwrap()
            .as_stream()
            .unwrap()
            .content,
        content
    );
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn advanced_annotations_merge_without_losing_existing_annotations_or_page_content() {
    let base = parse_strict(&annots_xml(
        r#"<caret name="existing" page="0" rect="10,10,30,30"/>"#,
    ));
    let (input, original) = exported(&base);
    let doc = parse_strict(&annots_xml(
        r#"<freetext name="added-callout" page="0" rect="100,100,200,160" callout="20,40,100,120" head="OpenArrow" width="2" style="dash" dashes="4,2"><contents>Merged callout</contents></freetext>
        <polygon name="added-polygon" page="1" rect="0,0,100,50" vertices="5,5 95,5 50,45" width="0.5" style="dash" dashes="5,3" intent="PolygonDimension"/>"#,
    ));
    let output = NamedTempFile::new().unwrap();
    PdfAnnotationExporter::new()
        .export_to_existing_pdf(&doc, input.path(), output.path())
        .unwrap();
    let pdf = lopdf::Document::load(output.path()).unwrap();
    assert_eq!(pdf.get_pages().len(), 2);
    assert_eq!(
        original.get_page_content(original.get_pages()[&1]),
        pdf.get_page_content(pdf.get_pages()[&1])
    );
    let page_zero_ids = page_one_annotation_ids(&pdf);
    assert_eq!(page_zero_ids.len(), 2);
    let callout = pdf.get_object(page_zero_ids[1]).unwrap().as_dict().unwrap();
    assert_eq!(
        callout.get(b"IT").unwrap().as_name().unwrap(),
        b"FreeTextCallout"
    );
    assert!(operations(appearance_stream(&pdf, callout))
        .iter()
        .any(|o| o.operator == "Do"));
    let read = load_annotations_from_pdf(output.path()).unwrap();
    assert_eq!(read.annotations.len(), 3);
    assert_eq!(read.annotations[0].base().name.as_deref(), Some("existing"));
    assert_eq!(
        read.annotations[1].base().name.as_deref(),
        Some("added-callout")
    );
    assert_eq!(read.annotations[2].base().page, 1);
    assert_eq!(
        read.annotations[2].base().intent.as_deref(),
        Some("PolygonDimension")
    );
    assert_eq!(read.annotations[2].base().dashes, Some(vec![5.0, 3.0]));
    assert!(try_parse_strict(&read.to_xfdf_string().unwrap()).is_ok());
}

#[test]
fn merged_annotations_keep_hover_contents_without_literal_layout_escapes() {
    let base = parse_strict(&annots_xml(
        r#"<caret name="existing" page="0" rect="10,10,30,30"/>"#,
    ));
    let (input, original) = exported(&base);
    let doc = parse_strict(&annots_xml(
        r#"<highlight page="0" rect="0,100,100,120" title="1661869481" coords="0,120,100,120,0,100,100,100">\n\t\t\t\n\t\t<popup rect="100,100,250,250"/></highlight>
        <underline page="0" rect="0,130,100,150" title="1661869481"><contents>\n\t</contents></underline>
        <highlight page="0" rect="0,160,100,180">
            <trn-custom-data bytes="{}"/>
        </highlight>"#,
    ));
    assert_eq!(
        doc.annotations[0].base().contents.as_deref(),
        Some("\n\t\t\t\n\t\t")
    );
    assert_eq!(doc.annotations[2].base().contents.as_deref(), Some("\n\t"));
    assert_eq!(doc.annotations[3].base().contents, None);

    let output = NamedTempFile::new().unwrap();
    PdfAnnotationExporter::new()
        .export_to_existing_pdf(&doc, input.path(), output.path())
        .unwrap();
    let pdf = lopdf::Document::load(output.path()).unwrap();
    assert_eq!(
        original.get_page_content(original.get_pages()[&1]),
        pdf.get_page_content(pdf.get_pages()[&1])
    );
    let annotation_ids = page_one_annotation_ids(&pdf);
    let highlight = pdf
        .get_object(annotation_ids[1])
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(
        highlight.get(b"Contents").unwrap().as_str().unwrap(),
        b"\n\t\t\t\n\t\t"
    );
    assert_eq!(
        highlight.get(b"T").unwrap().as_str().unwrap(),
        b"1661869481"
    );
    let popup_id = highlight.get(b"Popup").unwrap().as_reference().unwrap();
    let popup = pdf.get_object(popup_id).unwrap().as_dict().unwrap();
    assert_eq!(
        popup.get(b"Parent").unwrap().as_reference().unwrap(),
        annotation_ids[1]
    );
    let restored = load_annotations_from_pdf(output.path()).unwrap();
    assert_eq!(
        restored.annotations[1].base().contents,
        doc.annotations[0].base().contents
    );
    assert_eq!(
        restored.annotations[3].base().contents,
        doc.annotations[2].base().contents
    );
}

#[test]
fn merged_pdf_links_can_target_newly_appended_pages() {
    let base = XfdfDocument::default();
    let input = NamedTempFile::new().unwrap();
    let output = NamedTempFile::new().unwrap();
    let mut exporter = PdfAnnotationExporter::new();
    exporter.export_to_new_pdf(&base, input.path()).unwrap();
    let doc = parse_strict(&xfdf(
        r#"<annots><link page="0" rect="0,0,10,20"><Dest><Fit Page="2"/></Dest></link><caret page="1" rect="10,20,30,40"/></annots>"#,
    ));
    exporter
        .export_to_existing_pdf(&doc, input.path(), output.path())
        .unwrap();
    let read = load_annotations_from_pdf(output.path()).unwrap();
    assert_eq!(read.annotations.len(), 2);
    match &read.annotations[0] {
        Annotation::Link(link) => assert!(matches!(
            link.target,
            Some(LinkTarget::Page { page: 1, .. })
        )),
        _ => panic!("expected link"),
    }
}
