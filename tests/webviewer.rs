//! 和 Apryse WebViewer 12.2.1 的互通。
//!
//! `tests/fixtures/webviewer/` 里是它自己写出来的文件（长数据换成了占位符），
//! 和一份照规范手写的样例。
//! 注释里的问题编号（#1 到 #23）指 `docs/history/WEBVIEWER_COMPATIBILITY_PLAN.md` 里的编号。

mod common;

use common::*;
use pdfxml::{
    load_annotations_from_pdf, Annotation, LinkPageNumbering, LinkTarget, XfdfDiagnosticCode,
    XfdfDiagnosticSeverity, XfdfDocument, XfdfParseOptions, XFDF_NAMESPACE,
};
use std::collections::BTreeSet;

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
