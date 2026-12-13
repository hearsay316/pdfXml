//! 写 XFDF：模型写出去的文字长什么样；读进来时没认出来的属性和子元素，
//! 写出去时还在不在。
//!
//! 多数测试是读进来、写出去、再读进来，比前后是不是一样。
//! 样例文件从头到尾的转换在 `round_trip.rs`。

mod common;

use common::*;
use pdfxml::{load_annotations_from_pdf, Annotation, XfdfDiagnosticCode, XfdfDocument};

#[test]
fn fields_references_ids_metadata_and_entities_round_trip() {
    let xml = r#"<x:xfdf xmlns:x="http://ns.adobe.com/xfdf/" xml:space="preserve" custom="a &amp; &quot;b&quot;">
      <x:f href="a&amp;b.pdf"/><x:ids original="a&amp;b" modified="modified"/>
      <x:fields><x:field name="A &amp; B"><x:value> leading <![CDATA[<中>]]>&amp; trailing </x:value><x:value/><x:value>third</x:value>
        <x:field name="child"><x:value>nested</x:value></x:field><x:field name="empty"/>
      </x:field></x:fields></x:xfdf>"#;
    let report = try_parse_strict(xml).unwrap();
    assert!(report.diagnostics.is_empty());
    let doc = report.document;
    assert_eq!(doc.file_reference.as_deref(), Some("a&b.pdf"));
    assert_eq!(doc.ids.as_ref().unwrap().original.as_deref(), Some("a&b"));
    assert_eq!(doc.metadata["custom"], "a & \"b\"");
    let field = &doc.fields[0];
    assert_eq!(field.name, "A & B");
    assert_eq!(
        field.values().collect::<Vec<_>>(),
        [" leading <中>& trailing ", "", "third"]
    );
    assert_eq!(field.children[0].value.as_deref(), Some("nested"));
    assert!(field.children[1].value.is_none());
    let output = doc.to_xfdf_string().unwrap();
    let second = parse_strict(&output);
    assert_eq!(
        second.fields[0].values().collect::<Vec<_>>(),
        field.values().collect::<Vec<_>>()
    );
    assert_eq!(second.ids, doc.ids);
    assert_eq!(second.metadata["custom"], doc.metadata["custom"]);
    assert!(!second.pdf_conversion_warnings().is_empty());
}

#[test]
fn legacy_f_fields_wrapper_is_normalized_without_creating_a_fake_field() {
    let xml = xfdf(
        r#"<f id="legacy"><fields><field name="Title"><value>Hello</value></field></fields></f>"#,
    );
    let report = XfdfDocument::parse_with_report(&xml).unwrap();
    assert_eq!(report.document.fields.len(), 1);
    assert_eq!(report.document.fields[0].name, "Title");
    assert!(report.document.file_reference.is_none());
    assert!(report
        .diagnostics
        .iter()
        .any(|d| d.code == XfdfDiagnosticCode::LegacyStructure));
    assert!(try_parse_strict(&xml).is_err());
    assert!(try_parse_strict(&report.document.to_xfdf_string().unwrap()).is_ok());
}

#[test]
fn annotation_contents_cdata_entities_and_whitespace_are_not_lost() {
    let doc = parse_strict(&xfdf(
        r#"<annots><text name="a&amp;b" page="0" rect="0,0,10,20" title="a &quot;quote&quot;"><contents> first <![CDATA[<x>]]>&amp;
last </contents></text><text page="0" rect="0,0,1,1"><contents/></text></annots>"#,
    ));
    assert_eq!(doc.annotations[0].base().name.as_deref(), Some("a&b"));
    assert_eq!(
        doc.annotations[0].base().title.as_deref(),
        Some("a \"quote\"")
    );
    assert_eq!(
        doc.annotations[0].base().contents.as_deref(),
        Some(" first <x>&\nlast ")
    );
    assert_eq!(doc.annotations[1].base().contents.as_deref(), Some(""));
    let reread = parse_strict(&doc.to_xfdf_string().unwrap());
    assert_eq!(
        reread.annotations[0].base().contents,
        doc.annotations[0].base().contents
    );
    assert_eq!(
        reread.annotations[1].base().contents,
        doc.annotations[1].base().contents
    );
}

#[test]
fn rich_text_styles_and_unknown_children_survive_xfdf_round_trip() {
    let doc = parse_strict(&xfdf(
        r#"<annots><text page="0" rect="0,0,10,20">
      <contents-richtext><body xmlns="http://www.w3.org/1999/xhtml"><p><span style="font-weight:bold">Hello &amp; world</span></p><p>Second</p></body></contents-richtext>
      <vendor:data xmlns:vendor="urn:vendor" label="a&amp;b"><vendor:item>extra</vendor:item></vendor:data>
      </text></annots>"#,
    ));
    assert_eq!(
        doc.annotations[0].base().contents.as_deref(),
        Some("Hello & world\nSecond")
    );
    let rich = &doc.annotations[0].base().extra["contents-richtext"];
    assert!(rich.contains("font-weight:bold"));
    let output = doc.to_xfdf_string().unwrap();
    assert!(output.contains("vendor:item"));
    let reread = parse_strict(&output);
    assert_eq!(
        &reread.annotations[0].base().extra["contents-richtext"],
        rich
    );
    assert_eq!(
        reread.annotations[0].base().contents,
        doc.annotations[0].base().contents
    );
}

#[test]
fn rich_text_in_cdata_can_round_trip_non_xml_html_entities() {
    let doc = XfdfDocument::parse(&xfdf(r#"<annots><text page="0" rect="0,0,20,20"><contents-richtext><![CDATA[<body><p>A&nbsp;B</p></body>]]></contents-richtext></text></annots>"#)).unwrap();
    assert_eq!(doc.annotations[0].base().contents.as_deref(), Some("A B"));
    let output = doc.to_xfdf_string().unwrap();
    let reread = XfdfDocument::parse(&output).unwrap();
    assert_eq!(
        reread.annotations[0].base().extra["contents-richtext"],
        doc.annotations[0].base().extra["contents-richtext"]
    );
}

#[test]
fn type_specific_attributes_do_not_consume_other_annotations_extensions() {
    let xml = xfdf(
        r#"<annots>
        <freetext page="0" rect="0,0,100,50" fringe="1,2,3,4" width="2" symbol="custom" IT="FreeTextCallout" callout="1,2,3,4"/>
        <text page="0" rect="0,0,20,20" highlight="custom" align="left"/>
        <polygon page="0" rect="0,0,20,20" width="2" head="OpenArrow" vertices="0,0;20,20 10,0"/>
        <caret page="0" rect="0,0,20,20" defaultstyle="vendor-style"/>
    </annots>"#,
    );
    let original = parse_strict(&xml);
    let reread = parse_strict(&original.to_xfdf_string().unwrap());
    for (index, attributes) in [
        &["symbol"][..],
        &["highlight", "align"][..],
        &["head"][..],
        &["defaultstyle"][..],
    ]
    .iter()
    .enumerate()
    {
        for key in *attributes {
            assert_eq!(
                reread.annotations[index].base().extra.get(*key),
                original.annotations[index].base().extra.get(*key),
                "{key}"
            );
            assert!(
                original.annotations[index].base().extra.contains_key(*key),
                "{key}"
            );
        }
    }
}

#[test]
fn unsupported_style_children_are_preserved_instead_of_consumed_by_the_wrong_type() {
    let xml = xfdf(
        r#"<annots><text page="0" rect="0,0,10,20"><defaultstyle vendor="x">color:red</defaultstyle><imagedata>not-a-stamp</imagedata></text></annots>"#,
    );
    let original = parse_strict(&xml);
    let serialized = original.to_xfdf_string().unwrap();
    assert!(serialized.contains("<defaultstyle"));
    assert!(serialized.contains("vendor=\"x\""));
    assert!(serialized.contains("not-a-stamp"));
    let reread = parse_strict(&serialized);
    assert_eq!(
        original.annotations[0].base().extra,
        reread.annotations[0].base().extra
    );
}

#[test]
fn annotation_attribute_namespaces_inherited_from_annots_survive_round_trip() {
    let original = parse_strict(&xfdf(
        r#"<annots xmlns:vendor="urn:vendor"><text page="0" rect="0,0,20,20" vendor:id="value"/></annots>"#,
    ));
    let serialized = original.to_xfdf_string().unwrap();
    let reread = parse_strict(&serialized);
    assert_eq!(reread.annotations[0].base().extra["vendor:id"], "value");
    assert_eq!(
        reread.annotations[0].base().extra["xmlns:vendor"],
        "urn:vendor"
    );
}

#[test]
fn nested_popups_do_not_replace_the_parent_annotation() {
    for popup in [
        r#"<popup rect="20,20,40,40" open="yes"/>"#,
        r#"<popup rect="20,20,40,40" open="yes"><contents>popup</contents></popup>"#,
    ] {
        let xml = xfdf(&format!(
            r#"<annots><text page="2" rect="0,0,10,20"><contents>parent</contents>{popup}</text><text name="next" page="0" rect="1,1,2,2"/></annots>"#
        ));
        let doc = parse_strict(&xml);
        assert_eq!(doc.annotations.len(), 3);
        assert!(matches!(doc.annotations[0], Annotation::Text(_)));
        assert_eq!(
            doc.annotations[0].base().contents.as_deref(),
            Some("parent")
        );
        match &doc.annotations[1] {
            Annotation::Popup(popup) => {
                assert_eq!(popup.parent_name, doc.annotations[0].base().name);
                assert_eq!(popup.base.page, 2);
                assert!(popup.open);
            }
            _ => panic!("expected popup"),
        }
        let reread = parse_strict(&doc.to_xfdf_string().unwrap());
        assert_eq!(reread.annotations.len(), 3);
    }
}

#[test]
fn popups_are_nested_under_their_parent() {
    // #12: a top-level <popup> element is rejected by WebViewer; it only understands the nested form.
    let document = parse(&annots_xml(
        r##"<text name="note" page="0" rect="0,0,20,20">note<popup page="0" rect="30,0,140,75"/></text><popup name="orphan" page="0" rect="0,100,50,150" parent="missing"/>"##,
    ));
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

#[test]
fn flags_support_names_and_keep_legacy_hex_compatibility() {
    for (value, mask) in [
        ("print,readonly,locked", 196),
        ("hidden nozoom norotate", 26),
        ("10", 16),
        ("0xA", 10),
        ("0x8000", 32768),
    ] {
        let doc = parse_strict(&xfdf(&format!(
            r#"<annots><text page="0" rect="0,0,1,1" flags="{value}"/></annots>"#
        )));
        assert_eq!(doc.annotations[0].base().flags, mask);
        let output = doc.to_xfdf_string().unwrap();
        let reread = parse_strict(&output);
        assert_eq!(reread.annotations[0].base().flags, mask);
    }
}

#[test]
fn unsupported_annotations_are_reported_and_preserved_without_pdf_support_claims() {
    let xml = xfdf(
        r#"<annots><fileattachment page="0" rect="0,0,1,1"><data>unsafe or unsupported</data></fileattachment><redact page="0" rect="0,0,1,1"/></annots>"#,
    );
    let report = XfdfDocument::parse_with_report(&xml).unwrap();
    assert!(report.document.annotations.is_empty());
    assert_eq!(report.document.unsupported_annotations.len(), 2);
    assert_eq!(report.diagnostics.len(), 2);
    assert!(try_parse_strict(&xml).is_err());
    let output = report.document.to_xfdf_string().unwrap();
    let reread = XfdfDocument::parse_with_report(&output).unwrap();
    assert_eq!(reread.document.unsupported_annotations.len(), 2);
    assert!(!reread.document.pdf_conversion_warnings().is_empty());
}

#[test]
fn deterministic_output_preserves_float_precision_and_ink_gestures() {
    let doc = parse_strict(&xfdf(
        r#"<annots><ink page="0" rect="0,0,100,100" opacity="0.12345678" zz="2" aa="1"><contents> Ink </contents><inklist><gesture>1;2;<![CDATA[3;4]]></gesture><gesture>5;6;7;8</gesture></inklist></ink></annots>"#,
    ));
    let first = doc.to_xfdf_string().unwrap();
    assert_eq!(first, doc.to_xfdf_string().unwrap());
    let reread = parse_strict(&first);
    assert_eq!(
        reread.annotations[0].base().opacity,
        doc.annotations[0].base().opacity
    );
    match &reread.annotations[0] {
        Annotation::Ink(ink) => assert_eq!(ink.ink_list, ["1;2;3;4", "5;6;7;8"]),
        _ => panic!("expected ink"),
    }
}

#[test]
fn manually_corrupted_raw_extension_cannot_be_serialized_as_valid_xml() {
    let doc = XfdfDocument {
        extensions: vec!["</xfdf><external/>".into()],
        ..Default::default()
    };
    assert!(doc.to_xfdf_string().is_err());
}

#[test]
fn vertices_child_element_is_read_and_written_as_child_element() {
    // #1: WebViewer and Acrobat write <vertices>x,y;x,y</vertices>; the attribute form still parses.
    let document = parse_strict(&annots_xml(
        r##"<polygon name="poly" page="0" rect="79,181,201,243" width="2"><vertices>80,240;200,200;120,182</vertices></polygon><polyline name="open" page="0" rect="0,0,20,20" head="OpenArrow" tail="ClosedArrow" vertices="0,0;20,20"/>"##,
    ));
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

#[test]
fn freetext_width_is_only_written_when_it_was_given_and_dashes_use_the_spec_name() {
    // #10 #15: WebViewer reads a missing width as 1; writing 0 on its behalf added or removed borders.
    let document = parse(&annots_xml(
        r#"<freetext name="bare" page="0" rect="0,0,100,50"/><freetext name="zero" page="0" rect="0,60,100,110" width="0"/><square name="dashed" page="0" rect="0,120,100,170" style="dash" dashes="4,2"/>"#,
    ));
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

#[test]
fn freetext_justification_and_zero_width_survive_for_webviewer() {
    // #7 #10 #15: justification is the spec name, `align` stays readable, width is always written.
    let document = parse(&annots_xml(
        r##"<freetext name="center" page="0" rect="0,0,100,50" justification="centered" width="0"><contents>hi</contents></freetext><freetext name="legacy" page="0" rect="0,60,100,110" align="2"/>"##,
    ));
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
fn standard_link_uri_named_and_page_modes_round_trip() {
    let targets = [
        r#"<OnActivation><Action><URI Name="https://example.test/?a=1&amp;b=2" IsMap="true"/></Action></OnActivation>"#,
        r#"<Dest><Named Name="chapter &amp; 1"/></Dest>"#,
        r#"<Dest><XYZ Page="1" Left="10" Top="null" Zoom="1.25"/></Dest>"#,
        r#"<Dest><Fit Page="1"/></Dest>"#,
        r#"<Dest><FitB Page="1"/></Dest>"#,
        r#"<Dest><FitH Page="1" Top="10"/></Dest>"#,
        r#"<Dest><FitBH Page="1" Top="10"/></Dest>"#,
        r#"<Dest><FitV Page="1" Left="10"/></Dest>"#,
        r#"<Dest><FitBV Page="1" Left="10"/></Dest>"#,
        r#"<OnActivation><Action><GoTo><Dest><FitR Page="1" Left="1" Bottom="2" Right="3" Top="4"/></Dest></GoTo></Action></OnActivation>"#,
    ];
    for target in targets {
        let xml = xfdf(&format!(
            r#"<annots><link page="0" rect="0,0,10,20" width="2" highlight="Outline">{target}</link></annots>"#
        ));
        let doc = parse_strict(&xml);
        let reread = parse_strict(&doc.to_xfdf_string().unwrap());
        match (&doc.annotations[0], &reread.annotations[0]) {
            (Annotation::Link(first), Annotation::Link(second)) => {
                assert_eq!(first.target, second.target)
            }
            _ => panic!("expected link"),
        }
    }
}

#[test]
fn link_convenience_attributes_are_normalized_and_unsafe_actions_are_not_implemented() {
    let doc = parse_strict(&xfdf(
        r#"<annots><link page="0" rect="0,0,10,20" uri="https://example.test/?a=1&amp;b=2"/></annots>"#,
    ));
    let output = doc.to_xfdf_string().unwrap();
    assert!(output.contains("<OnActivation>"));
    // `Zoom="NaN"` used to be rejected as well; it now means "keep the current value"
    // (see nan_destination_parameters_mean_null in xfdf_parse.rs).
    for target in [
        r#"<OnActivation><Action><JavaScript Name="alert(1)"/></Action></OnActivation>"#,
        r#"<OnActivation><Action><Launch/></Action></OnActivation>"#,
        r#"<Dest><FitR Page="1"/></Dest>"#,
    ] {
        let xml = xfdf(&format!(
            r#"<annots><link page="0" rect="0,0,10,20">{target}</link></annots>"#
        ));
        let report = XfdfDocument::parse_with_report(&xml).unwrap();
        assert!(report.document.annotations.is_empty());
        assert_eq!(report.document.unsupported_annotations.len(), 1);
        assert!(try_parse_strict(&xml).is_err());
    }
}

#[test]
fn uri_and_named_links_carry_the_action_wrapper() {
    let document = parse(&annots_xml(
        r##"<link name="uri" page="0" rect="0,0,10,10"><OnActivation><Action><URI Name="https://example.test/"/></Action></OnActivation></link><link name="named" page="0" rect="0,20,10,30" dest="chapter-1"/>"##,
    ));
    let output = document.to_xfdf_string().unwrap();
    assert!(output.contains(r##"<OnActivation><Action Trigger="U"><URI Name="https://example.test/" IsMap="false"/></Action></OnActivation>"##), "{output}");
    assert!(output.contains(r##"<OnActivation><Action Trigger="U"><GoTo><Dest><Named Name="chapter-1"/></Dest></GoTo></Action></OnActivation>"##));
}

#[test]
fn intent_is_written_with_the_alias_webviewer_reads() {
    // #9: WebViewer only reads `IT`; the spec name `intent` is kept for other consumers.
    let document = parse(&annots_xml(
        r##"<line name="arrow" page="0" rect="0,0,100,20" start="0,0" end="100,20" IT="LineArrow"/><ink name="ink" page="0" rect="0,40,100,60" IT="InkHighlight"><inklist><gesture>0,40;100,60</gesture></inklist></ink><caret name="caret" page="0" rect="0,80,5,100" IT="Replace"/>"##,
    ));
    let output = document.to_xfdf_string().unwrap();
    assert!(
        output.contains(r##"intent="LineArrow" IT="LineArrow""##),
        "{output}"
    );
    assert!(output.contains(r##"intent="InkHighlight" IT="InkHighlight""##));
    assert!(output.contains(r##"intent="Replace" IT="Replace""##));
}
