//! 外观流：pdfxml 自己给注释画的那张图，也就是 `/AP` 里 `/N` 指向的那个流，
//! 里面画了什么。

mod common;

use common::*;
use pdfxml::{
    load_annotations_from_pdf, Annotation, BorderStyle, LineEndingStyle, PdfAnnotationExporter,
};
use tempfile::NamedTempFile;

#[test]
fn multi_line_freetext_appearance_emits_one_text_matrix_per_line() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,240,90"><contents>first line\nsecond line\nthird line</contents></freetext>"#,
    ));
    let (_file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let rendered =
        String::from_utf8_lossy(&stream_bytes(appearance_stream(&pdf, dict))).into_owned();
    assert_eq!(
        rendered.matches(" Tm").count(),
        3,
        "each line needs its own text matrix: {rendered}"
    );
    assert!(rendered.contains("(first line) Tj"));
    assert!(rendered.contains("(second line) Tj"));
    assert!(rendered.contains("(third line) Tj"));
}

#[test]
fn literal_tab_escapes_become_spaces_in_rendered_text() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,240,60"><contents>col1\tcol2\tcol3</contents></freetext>"#,
    ));
    assert_eq!(
        first_freetext(&doc).base.contents.as_deref(),
        Some("col1\tcol2\tcol3")
    );

    let (_file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let ap = appearance_stream(&pdf, dict);
    let rendered = String::from_utf8_lossy(&stream_bytes(ap)).into_owned();
    assert!(!rendered.contains('\t'));
    assert!(!rendered.contains(r#"\t"#));
    assert!(rendered.contains("col1    col2"));
}

#[test]
fn freetext_background_is_painted_under_the_text() {
    // #24: WebViewer paints a FreeText's `color` as the background of the text box. In a PDF it
    // writes that colour to /C and fills the box in the appearance stream. We wrote /C but never
    // painted, so viewers that draw the appearance stream showed no background at all.
    let document = parse_strict(&annots_xml(
        r##"<freetext name="painted" page="0" rect="0,0,260,40" color="#FFE6A2"><contents>background</contents></freetext><freetext name="clear" page="0" rect="0,60,260,100"><contents>no background</contents></freetext>"##,
    ));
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
    let document = parse_strict(&annots_xml(
        r##"<freetext name="framed" page="0" rect="40,700,300,740" color="#FFE6A2" fringe="10,4,10,4"><contents>framed</contents></freetext><freetext name="leader" page="0" rect="320,700,520,740" color="#FFE6A2" callout="300,760,340,730" width="2"><contents>callout</contents></freetext>"##,
    ));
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
    let document = parse_strict(&annots_xml(
        r##"<freetext name="swatch" page="0" rect="0,0,80,30" color="#FFDD4A"><contents></contents></freetext>"##,
    ));
    let pdf = lopdf::Document::load(export_new(&document).path()).unwrap();
    let content = appearance_content(&pdf, exported_annotation(&pdf, "swatch"));
    assert!(content.starts_with("q\n1 "), "{content}");
    assert!(content.ends_with(" rg\n0 0 80 30 re\nf\nQ\n"), "{content}");
    assert!(!content.contains("BT"), "nothing to write: {content}");
}

#[test]
fn freetext_background_is_painted_under_cjk_glyphs() {
    let document = parse_strict(&annots_xml(
        r##"<freetext name="cjk" page="0" rect="0,0,200,40" color="#FFE6A2"><contents>带底色的中文</contents></freetext>"##,
    ));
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

#[test]
fn cjk_callout_uses_glyph_outlines_or_reports_a_missing_font() {
    let doc = parse_strict(&annots_xml(
        r#"<freetext page="0" rect="0,0,300,100" callout="10,10,80,50" fringe="80,20,10,10" width="1"><contents>中文引出线</contents></freetext>"#,
    ));
    let file = NamedTempFile::new().unwrap();
    if let Err(error) = PdfAnnotationExporter::new().export_to_new_pdf(&doc, file.path()) {
        assert!(
            error.to_string().contains("未找到可用的中文字体文件"),
            "{error}"
        );
        return;
    }
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let stream = appearance_stream(&pdf, dict);
    let text_id = stream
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
    let text_stream = pdf.get_object(text_id).unwrap().as_stream().unwrap();
    let ops = operations(text_stream);
    assert!(ops.iter().filter(|o| o.operator == "f").count() >= "中文引出线".chars().count());
    assert!(ops.iter().any(|o| o.operator == "c" || o.operator == "l"));
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(
        first_freetext(&read).base.contents.as_deref(),
        Some("中文引出线")
    );
    assert_eq!(first_freetext(&read).callout, first_freetext(&doc).callout);
}

#[test]
fn callout_has_real_dictionary_geometry_text_resources_and_opacity() {
    let doc = parse_strict(&annots_xml(
        r##"<freetext page="0" rect="0,0,300,200" intent="FreeTextCallout" callout="20,20,90,65,140,100" fringe="140,70,10,20" head="ClosedArrow" width="2" style="dash" dashes="5,2" opacity="0.4" TextColor="#123456"><contents>Callout text</contents><defaultappearance>/Courier 14 Tf</defaultappearance></freetext>"##,
    ));
    let (file, pdf) = exported(&doc);
    let dict = pdf
        .get_object(page_one_annotation_ids(&pdf)[0])
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(dict.get(b"CL").unwrap().as_array().unwrap().len(), 6);
    assert_eq!(dict.get(b"LE").unwrap().as_name().unwrap(), b"ClosedArrow");
    assert_eq!(
        dict.get(b"IT").unwrap().as_name().unwrap(),
        b"FreeTextCallout"
    );
    let stream = appearance_stream(&pdf, dict);
    let ops = operations(stream);
    assert!(ops
        .iter()
        .any(|o| o.operator == "d" && o.operands[0].as_array().unwrap().len() == 2));
    assert!(ops.iter().any(|o| o.operator == "B"));
    assert!(ops.iter().any(|o| o.operator == "Do"));
    assert!(ops.iter().any(|o| o.operator == "cm"
        && o.operands[4].as_float().unwrap() == 142.0
        && o.operands[5].as_float().unwrap() == 72.0));
    let resources = stream.dict.get(b"Resources").unwrap().as_dict().unwrap();
    let state = resources
        .get(b"ExtGState")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Opacity")
        .unwrap()
        .as_dict()
        .unwrap();
    assert_eq!(state.get(b"CA").unwrap().as_float().unwrap(), 0.4);
    assert_eq!(state.get(b"ca").unwrap().as_float().unwrap(), 0.4);
    let inner = resources
        .get(b"XObject")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Text")
        .unwrap()
        .as_reference()
        .unwrap();
    let inner = pdf.get_object(inner).unwrap().as_stream().unwrap();
    assert!(String::from_utf8_lossy(&stream_bytes(inner)).contains("/Courier 14 Tf"));
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(first_freetext(&read).callout, first_freetext(&doc).callout);
    assert_eq!(
        first_freetext(&read).head_style,
        LineEndingStyle::ClosedArrow
    );
    assert_eq!(first_freetext(&read).base.dashes, Some(vec![5.0, 2.0]));
    let fringe = first_freetext(&read).fringe.as_ref().unwrap();
    assert_eq!(
        [fringe.left, fringe.bottom, fringe.right, fringe.top],
        [140.0, 70.0, 10.0, 20.0]
    );
    assert!(try_parse_strict(&read.to_xfdf_string().unwrap()).is_ok());
}

#[test]
fn freetext_whose_appearance_cannot_be_drawn_keeps_its_properties_without_appearance() {
    // 引出线的内边距比矩形还大时文字区域是空的：以前会让整次转换中止，
    // 现在这条注释不写外观流，其余属性照常写入，别的注释不受影响。
    let doc = parse_strict(&annots_xml(
        r#"<freetext name="bad" page="0" rect="0,0,100,50" callout="10,10,90,30" fringe="100,0,1,0"/><text name="ok" page="0" rect="0,60,20,80">note</text>"#,
    ));
    let (file, pdf) = exported(&doc);
    let ids = page_one_annotation_ids(&pdf);
    let bad = pdf.get_object(ids[0]).unwrap().as_dict().unwrap();
    assert_eq!(bad.get(b"Subtype").unwrap().as_name().unwrap(), b"FreeText");
    assert!(bad.get(b"CL").is_ok(), "引出线坐标仍然写入");
    assert!(bad.get(b"AP").is_err(), "画不出来的外观不写");
    assert!(pdf
        .get_object(ids[1])
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Subtype")
        .is_ok());
    let read = load_annotations_from_pdf(file.path()).unwrap();
    assert_eq!(read.annotations.len(), 2);
    assert!(matches!(&read.annotations[0], Annotation::FreeText(a) if a.callout.is_some()));
}

#[test]
fn empty_callout_contents_keep_geometry_without_a_text_xobject() {
    for contents in ["", "<contents/>"] {
        let doc = parse_strict(&annots_xml(&format!(
            r#"<freetext page="0" rect="0,0,100,50" callout="10,10,90,30" fringe="2,3,4,5" head="OpenArrow" width="1">{contents}</freetext>"#
        )));
        let (file, pdf) = exported(&doc);
        let dict = pdf
            .get_object(page_one_annotation_ids(&pdf)[0])
            .unwrap()
            .as_dict()
            .unwrap();
        assert!(dict.get(b"DA").is_ok());
        assert_eq!(dict.get(b"CL").unwrap().as_array().unwrap().len(), 4);
        let stream = appearance_stream(&pdf, dict);
        assert!(!operations(stream).iter().any(|o| o.operator == "Do"));
        assert!(stream
            .dict
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"XObject")
            .is_err());
        let read = load_annotations_from_pdf(file.path()).unwrap();
        assert_eq!(
            first_freetext(&read).base.contents,
            first_freetext(&doc).base.contents
        );
        assert_eq!(first_freetext(&read).callout, first_freetext(&doc).callout);
    }
}

#[test]
fn every_callout_line_ending_has_a_parseable_appearance_and_round_trip() {
    for name in [
        "None",
        "Square",
        "Circle",
        "Diamond",
        "OpenArrow",
        "ClosedArrow",
        "Butt",
        "ROpenArrow",
        "RClosedArrow",
        "Slash",
    ] {
        let doc = parse_strict(&annots_xml(&format!(
            r#"<freetext page="0" rect="0,0,100,50" callout="20,20,80,30" head="{name}"/>"#
        )));
        let (file, pdf) = exported(&doc);
        let dict = pdf
            .get_object(page_one_annotation_ids(&pdf)[0])
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(dict.get(b"LE").unwrap().as_name().unwrap(), name.as_bytes());
        assert!(!operations(appearance_stream(&pdf, dict)).is_empty());
        let read = load_annotations_from_pdf(file.path()).unwrap();
        assert_eq!(first_freetext(&read).head_style.name(), name);
    }
}

#[test]
fn shape_dash_width_and_opacity_are_preserved_in_both_dictionary_and_appearance() {
    let doc = parse_strict(&annots_xml(
        r#"<square page="0" rect="0,0,100,50" width="0.25" style="dash" dashes="4,2" opacity="0.5"/>
        <circle page="0" rect="0,0,100,50" width="0.25" style="dash" dashes="4,2" opacity="0.5"/>
        <line page="0" rect="0,0,100,50" start="5,5" end="95,45" width="0.25" style="dash" dashes="4,2" opacity="0.5"/>
        <polygon page="0" rect="0,0,100,50" vertices="5,5 95,5 50,45" width="0.25" style="dash" dashes="4,2" opacity="0.5"/>"#,
    ));
    let (file, pdf) = exported(&doc);
    for id in page_one_annotation_ids(&pdf) {
        let dict = pdf.get_object(id).unwrap().as_dict().unwrap();
        let bs = dict.get(b"BS").unwrap().as_dict().unwrap();
        assert_eq!(bs.get(b"W").unwrap().as_float().unwrap(), 0.25);
        assert_eq!(bs.get(b"S").unwrap().as_name().unwrap(), b"D");
        let stream = appearance_stream(&pdf, dict);
        let ops = operations(stream);
        assert!(ops
            .iter()
            .any(|o| o.operator == "w" && o.operands[0].as_float().unwrap() == 0.25));
        if dict.get(b"Subtype").unwrap().as_name().unwrap() == b"Square" {
            let rectangle = ops.iter().find(|o| o.operator == "re").unwrap();
            let values: Vec<f32> = rectangle
                .operands
                .iter()
                .map(|n| n.as_float().unwrap())
                .collect();
            assert_eq!(values, [0.125, 0.125, 99.75, 49.75]);
        }
        let dash = ops.iter().find(|o| o.operator == "d").unwrap();
        assert_eq!(dash.operands[0].as_array().unwrap().len(), 2);
        let resources = stream.dict.get(b"Resources").unwrap().as_dict().unwrap();
        let state = resources
            .get(b"ExtGState")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"BorderOpacity")
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(state.get(b"CA").unwrap().as_float().unwrap(), 0.5);
    }
    let read = load_annotations_from_pdf(file.path()).unwrap();
    for annotation in &read.annotations {
        assert_eq!(annotation.base().border_style, Some(BorderStyle::Dashed));
        assert_eq!(annotation.base().dashes, Some(vec![4.0, 2.0]));
    }
}

#[test]
fn zero_width_shapes_do_not_become_one_point_or_hairline_strokes() {
    let doc = parse_strict(&annots_xml(
        r#"<square page="0" rect="0,0,100,50" width="0"/>
        <circle page="0" rect="0,0,100,50" width="0"/>
        <line page="0" rect="0,0,100,50" start="5,5" end="95,45" head="OpenArrow" width="0"/>
        <polygon page="0" rect="0,0,100,50" vertices="5,5 95,5 50,45" width="0"/>"#,
    ));
    let (_, pdf) = exported(&doc);
    for id in page_one_annotation_ids(&pdf) {
        let dict = pdf.get_object(id).unwrap().as_dict().unwrap();
        assert_eq!(
            dict.get(b"BS")
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"W")
                .unwrap()
                .as_float()
                .unwrap(),
            0.0
        );
        assert!(!operations(appearance_stream(&pdf, dict))
            .iter()
            .any(|o| matches!(o.operator.as_str(), "S" | "s" | "B" | "b")));
    }
}

#[test]
fn dash_defaults_empty_patterns_and_explicit_solid_are_consistent() {
    for (attrs, expected_style, expected_dash_length) in [
        (r#"dashes="4,2""#, "D", 2),
        (r#"style="dash""#, "D", 1),
        (r#"style="dash" dashes="""#, "D", 0),
        (r#"style="solid" dashes="4,2""#, "S", 0),
        (r#"border-style="dash" dashes="4,2""#, "D", 2),
    ] {
        let doc = parse_strict(&annots_xml(&format!(
            r#"<square page="0" rect="0,0,100,50" {attrs}/>"#
        )));
        let (_, pdf) = exported(&doc);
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
            expected_style.as_bytes()
        );
        let ops = operations(appearance_stream(&pdf, dict));
        assert_eq!(
            ops.iter().find(|o| o.operator == "d").unwrap().operands[0]
                .as_array()
                .unwrap()
                .len(),
            expected_dash_length
        );
    }
}

#[test]
fn freetext_border_color_is_not_overwritten_by_the_text_color() {
    // #22: WebViewer takes the border colour from the first `rg` in /DA, and the text colour from
    // /TextColor, then /DS, then /DA. We used to write the text colour into /DA, which turned
    // every FreeText border into the text colour as soon as the border was visible.
    let document = parse_strict(&annots_xml(
        r##"<freetext name="wv" page="0" rect="0,0,200,50" TextColor="#216EDC"><defaultstyle>font: Helvetica 12pt; text-align: left; color: #216EDC</defaultstyle><defaultappearance>0.894 0.259 0.204 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext>"##,
    ));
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
fn callout_without_a_border_color_keeps_its_line() {
    // A leader line nobody can see is not a callout. WebViewer treats this input as transparent;
    // we keep the line in the text colour (then fill colour, then black) and put that colour into
    // /DA so WebViewer's own border colour agrees with the appearance we draw.
    let document = parse_strict(&annots_xml(
        r##"<freetext name="c" page="0" rect="0,0,100,50" callout="10,10,90,30" head="OpenArrow" TextColor="#FF0000"><contents>note</contents></freetext>"##,
    ));
    let file = export_new(&document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    let dict = exported_annotation(&pdf, "c");
    assert_eq!(text_of(dict, b"DA"), b"1 0 0 rg /Helvetica 12 Tf");
    let content = appearance_content(&pdf, dict);
    assert!(content.contains("1 0 0 RG\n"), "{content}");
}

#[test]
fn freetext_width_defaults_to_one_but_only_a_border_color_draws_a_border() {
    // A missing width means 1, as in WebViewer. The border is still only drawn when /DA has an
    // `rg`: WebViewer shows no border otherwise, whatever the width.
    let document = parse_strict(&annots_xml(
        r##"<freetext name="bare" page="0" rect="0,0,200,50"><contents>note</contents></freetext><freetext name="font-only" page="0" rect="0,60,200,110" width="3"><defaultappearance>/Courier 14 Tf</defaultappearance><contents>note</contents></freetext><freetext name="zero" page="0" rect="0,120,200,170" width="0"><defaultappearance>0 1 0 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext><freetext name="one" page="0" rect="0,180,200,230" width="1"><defaultappearance>0 1 0 rg /Helvetica 12 Tf</defaultappearance><contents>note</contents></freetext>"##,
    ));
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
