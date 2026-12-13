//! 读 PDF：PDF 文件本身怎么读（交叉引用表的各种写法、坏掉的文件），
//! 注释字典怎么读成模型，读不了的注释怎么交代。
//!
//! 测试用的 PDF 多数是手工拼出来的，想要什么就写什么。
//! 查的只是读，写回去的断言在 `round_trip.rs`。

mod common;

use common::*;
use lopdf::Object::{Array, Dictionary as Dict, Integer, Name, Real, String as PdfString};
use lopdf::{Dictionary, Object, StringFormat};
use pdfxml::{
    load_annotations_from_pdf, load_annotations_from_pdf_with_report, Annotation, BorderStyle,
    PdfAnnotationExporter, XfdfDocument,
};
use std::fs;
use tempfile::NamedTempFile;

#[test]
fn test_sample_with_skipped_annotations_reads_as_committed() {
    // 这份样例不到 1 KB，里面没有 NUL 字节，git 会把它当成文本。行尾一换，交叉引用表里的偏移就错了，
    // 文档里拿它举的例子都会失败。仓库根目录的 .gitattributes 让 git 把 PDF 按二进制处理。
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/skipped-annotations.pdf"
    );
    let report = PdfAnnotationExporter::new()
        .load_annotations_from_pdf_with_report(std::path::Path::new(path))
        .expect("仓库里的样例应该读得出来");
    assert_eq!(report.document.annotations.len(), 1);
    assert_eq!(report.skipped.len(), 3);
}

#[test]
fn test_pdf_input_inline_xref_and_webfastload() {
    let bytes = inline_xref_pdf(
        b' ',
        b"\nWebFastLoad\xEF\xBB\xBF<FileProperty><FileName>sample</FileName></FileProperty>",
    );
    // 按规范去读，这个文件读不了，要靠库里的兼容处理。
    let strict = lopdf::LoadOptions {
        strict: true,
        ..Default::default()
    };
    assert!(lopdf::Document::load_mem_with_options(&bytes, strict).is_err());
    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();

    let loaded = load_annotations_from_pdf(input.path()).unwrap();
    assert_eq!(loaded.annotations.len(), 1);
    assert_eq!(
        loaded.annotations[0].base().name.as_deref(),
        Some("original")
    );
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn test_pdf_input_inline_xref_with_header_prefix() {
    let mut bytes = b"external prefix\n".to_vec();
    bytes.extend_from_slice(&inline_xref_pdf(b' ', b"\nWebFastLoad<FileProperty/>"));
    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    let loaded = load_annotations_from_pdf(input.path()).unwrap();
    assert_eq!(loaded.annotations.len(), 1);
    assert_eq!(
        loaded.annotations[0].base().name.as_deref(),
        Some("original")
    );
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn test_pdf_input_inline_xref_uses_latest_incremental_revision() {
    let previous_bytes = classic_xref_pdf();
    let previous_document = lopdf::Document::load_mem(&previous_bytes).unwrap();
    let annotation_id = previous_document
        .objects
        .iter()
        .find_map(|(object_id, object)| {
            let dictionary = object.as_dict().ok()?;
            (dictionary.get(b"NM").ok()?.as_str().ok()? == b"original").then_some(*object_id)
        })
        .unwrap();
    let mut incremental =
        lopdf::IncrementalDocument::create_from(previous_bytes, previous_document);
    incremental
        .opt_clone_object_to_new_document(annotation_id)
        .unwrap();
    incremental
        .new_document
        .get_object_mut(annotation_id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Contents", lopdf::Object::string_literal("latest revision"));
    let mut bytes = Vec::new();
    incremental.save_to(&mut bytes).unwrap();
    let latest_xref = lopdf::Document::load_mem(&bytes).unwrap().xref_start;
    assert_eq!(&bytes[latest_xref..latest_xref + 5], b"xref\n");
    bytes[latest_xref + 4] = b' ';
    bytes.extend_from_slice(b"\nWebFastLoad<FileProperty/>");

    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    let loaded = load_annotations_from_pdf(input.path()).unwrap();
    assert_eq!(loaded.annotations.len(), 1);
    assert_eq!(
        loaded.annotations[0].base().contents.as_deref(),
        Some("latest revision")
    );
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn test_pdf_input_standard_xref_accepts_webfastload_without_fallback() {
    let mut bytes = classic_xref_pdf();
    bytes.extend_from_slice(b"\nWebFastLoad\xEF\xBB\xBF<FileProperty/>");
    assert!(lopdf::Document::load_mem(&bytes).is_ok());
    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    assert_eq!(
        load_annotations_from_pdf(input.path())
            .unwrap()
            .annotations
            .len(),
        1
    );
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn test_pdf_input_invalid_xref_does_not_overwrite_output() {
    let mut bytes = inline_xref_pdf(b' ', b"");
    let startxref = bytes
        .windows(9)
        .rposition(|window| window == b"startxref")
        .unwrap();
    bytes[startxref + 10] = b'x';
    let input = NamedTempFile::new().unwrap();
    let output = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    fs::write(output.path(), b"keep existing output").unwrap();

    assert!(load_annotations_from_pdf(input.path()).is_err());
    assert!(PdfAnnotationExporter::new()
        .export_to_existing_pdf(&XfdfDocument::default(), input.path(), output.path())
        .is_err());
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
    assert_eq!(fs::read(output.path()).unwrap(), b"keep existing output");
}

#[test]
fn test_pdf_input_broken_latest_revision_is_not_rolled_back() {
    let mut bytes = inline_xref_pdf(b' ', b"");
    bytes.extend_from_slice(b"\nstartxref\n99999999\n%%EOF\n");
    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    assert!(load_annotations_from_pdf(input.path()).is_err());
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn test_pdf_input_misplaced_startxref_is_not_corrected() {
    let mut bytes = classic_xref_pdf();
    let startxref = bytes
        .windows(9)
        .rposition(|window| window == b"startxref")
        .unwrap();
    let number = startxref + 10;
    let end = bytes[number..]
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap()
        + number;
    let offset: usize = std::str::from_utf8(&bytes[number..end])
        .unwrap()
        .parse()
        .unwrap();
    // 让 startxref 指向 `xref` 前面的那个字节。
    let moved = (offset - 1).to_string().into_bytes();
    assert_eq!(moved.len(), end - number);
    bytes.splice(number..end, moved);

    // lopdf 宽容读取时会在附近找到真正的交叉引用表，把偏移纠正过来。库不采用这种结果。
    let lenient = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(
        lenient.xref_recovery,
        Some(lopdf::xref::XrefRecovery::OffsetCorrected)
    );

    let input = NamedTempFile::new().unwrap();
    fs::write(input.path(), &bytes).unwrap();
    assert!(load_annotations_from_pdf(input.path()).is_err());
    assert_eq!(fs::read(input.path()).unwrap(), bytes);
}

#[test]
fn test_pdf_input_line_endpoints_use_the_shared_number_format() {
    // Adobe 一类的工具把坐标写成 32 位浮点数的值放宽成 64 位以后的样子。
    // 别的坐标读回来都按最短的写法输出，直线的两个端点以前是例外，带着一串尾数。
    let annotations = XfdfDocument::parse(
        r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
        <line name="arrow" page="0" rect="10,10,110,50" start="10,10" end="110,50"/>
        </annots></xfdf>"#,
    )
    .unwrap();
    let file = export_new(&annotations);
    let mut document = lopdf::Document::load(file.path()).unwrap();
    let annotation_id = document
        .objects
        .iter()
        .find_map(|(object_id, object)| {
            let dictionary = object.as_dict().ok()?;
            (dictionary.get(b"NM").ok()?.as_str().ok()? == b"arrow").then_some(*object_id)
        })
        .unwrap();
    let mut dictionary = document.get_dictionary(annotation_id).unwrap().clone();
    dictionary.set(
        "L",
        vec![
            lopdf::Object::Real(80.2941f32 as f64),
            lopdf::Object::Real(236.378f32 as f64),
            lopdf::Object::Real(236.7647f32 as f64),
            lopdf::Object::Real(241.5278f32 as f64),
        ],
    );
    document
        .objects
        .insert(annotation_id, lopdf::Object::Dictionary(dictionary));
    let edited = NamedTempFile::new().unwrap();
    document.save(edited.path()).unwrap();

    let loaded = load_annotations_from_pdf(edited.path()).unwrap();
    let [Annotation::Line(line)] = loaded.annotations.as_slice() else {
        panic!("应当读到一条直线注释");
    };
    assert_eq!(line.start.as_deref(), Some("80.2941,236.378"));
    assert_eq!(line.end.as_deref(), Some("236.7647,241.5278"));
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
fn nonnumeric_pdf_callout_is_not_silently_shortened_to_a_valid_line() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,100,50" callout="20,20,80,30"/>
        <caret page="0" rect="120,0,140,20"/>"#,
    ));
    let (file, mut pdf) = exported(&doc);
    let id = page_one_annotation_ids(&pdf)[0];
    pdf.get_object_mut(id).unwrap().as_dict_mut().unwrap().set(
        "CL",
        lopdf::Object::Array(vec![
            20.into(),
            20.into(),
            80.into(),
            30.into(),
            lopdf::Object::string_literal("not-a-number"),
        ]),
    );
    pdf.save(file.path()).unwrap();
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(read.annotations.len(), 1);
    assert!(matches!(read.annotations[0], Annotation::Caret(_)));
}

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
fn pdf_indirect_dash_numbers_and_legacy_border_patterns_are_read() {
    let doc = parse_strict(&annots_xml(
        r#"<link page="0" rect="0,0,100,50" width="2" uri="https://example.test"/>"#,
    ));
    for legacy in [false, true] {
        let (file, mut pdf) = exported(&doc);
        let id = page_one_annotation_ids(&pdf)[0];
        let four = pdf.add_object(4);
        let two = pdf.add_object(2);
        let dashes = vec![
            lopdf::Object::Reference(four),
            lopdf::Object::Reference(two),
        ];
        let dict = pdf.get_object_mut(id).unwrap().as_dict_mut().unwrap();
        if legacy {
            dict.remove(b"BS");
            dict.set(
                "Border",
                lopdf::Object::Array(vec![
                    0.into(),
                    0.into(),
                    2.into(),
                    lopdf::Object::Array(dashes),
                ]),
            );
        } else {
            let bs = dict.get_mut(b"BS").unwrap().as_dict_mut().unwrap();
            bs.set("S", lopdf::Object::Name(b"D".to_vec()));
            bs.set("D", lopdf::Object::Array(dashes));
        }
        pdf.save(file.path()).unwrap();
        let read = load_annotations_from_pdf(file.path()).unwrap();
        assert_eq!(
            read.annotations[0].base().border_style,
            Some(BorderStyle::Dashed)
        );
        assert_eq!(read.annotations[0].base().dashes, Some(vec![4.0, 2.0]));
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
fn pdf_goto_actions_and_link_quadpoints_are_read_without_executing_actions() {
    let original = parse_strict(&xfdf(
        r#"<annots>
        <link page="0" rect="0,0,20,20" coords="0,20,20,20,0,0,20,0"><Dest><Fit Page="1"/></Dest></link>
        <caret page="1" rect="0,0,20,20"/>
    </annots>"#,
    ));
    let output = export_new(&original);
    let mut pdf = lopdf::Document::load(output.path()).unwrap();
    let annotation_id = pdf
        .objects
        .iter()
        .find_map(|(object_id, object)| {
            let dict = object.as_dict().ok()?;
            (dict.get(b"Subtype").ok()?.as_name().ok()? == b"Link").then_some(*object_id)
        })
        .unwrap();
    let dict = pdf
        .get_object_mut(annotation_id)
        .unwrap()
        .as_dict_mut()
        .unwrap();
    let destination = dict.remove(b"Dest").unwrap();
    let mut action = lopdf::Dictionary::new();
    action.set("S", lopdf::Object::Name(b"GoTo".to_vec()));
    action.set("D", destination);
    dict.set("A", action);
    pdf.save(output.path()).unwrap();
    let reread = load_annotations_from_pdf(output.path()).unwrap();
    match (&original.annotations[0], &reread.annotations[0]) {
        (Annotation::Link(before), Annotation::Link(after)) => {
            assert_eq!(before.target, after.target);
            assert_eq!(before.coords, after.coords);
        }
        _ => panic!("expected link"),
    }
    let dict = pdf
        .get_object_mut(annotation_id)
        .unwrap()
        .as_dict_mut()
        .unwrap();
    let mut unsupported = lopdf::Dictionary::new();
    unsupported.set("S", lopdf::Object::Name(b"JavaScript".to_vec()));
    unsupported.set("JS", lopdf::Object::string_literal("throw 'must not run'"));
    dict.set("A", unsupported);
    pdf.save(output.path()).unwrap();
    let reread = load_annotations_from_pdf(output.path()).unwrap();
    assert_eq!(reread.annotations.len(), 1);
    assert!(matches!(reread.annotations[0], Annotation::Caret(_)));
}
