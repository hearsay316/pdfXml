//! 把一条注释从模型写成 PDF 的注释字典。
//!
//! - `build_annotation` 是总入口，按类型分派
//! - `freetext`：自由文本
//! - `border`：线宽、样式、虚线，以及它们对外观的影响
//! - `link`：链接的目标
//! - `geometry`：XFDF 里写成字符串的坐标，转成 PDF 的数组

use super::*;

mod border;
mod freetext;
mod geometry;
mod link;

impl PdfAnnotationExporter {
    // 这里专门负责“公共字段”。
    // 也就是说，只要大多数注释都会有的字段，
    // 比如位置、名字、内容、颜色、日期，就统一在这里写进 PDF。
    pub(in crate::pdf) fn set_common_annotation_fields(
        dict: &mut lopdf::Dictionary,
        base: &AnnotationBase,
    ) {
        if let Some(r) = base.rect.as_ref() {
            dict.set(
                "Rect",
                lopdf::Object::Array(vec![
                    number(r.left),
                    number(r.bottom),
                    number(r.right),
                    number(r.top),
                ]),
            );
        } else {
            dict.set(
                "Rect",
                lopdf::Object::Array(vec![
                    number(100.0),
                    number(700.0),
                    number(200.0),
                    number(720.0),
                ]),
            );
        }

        // `name` 是这条注释自己的名字。
        // 在 PDF 里，它要写到 `NM` 字段里。
        // 之后如果有 Popup 要找到它，或者我们想把 PDF 再导回 XFDF，
        // 都要靠这个名字，所以这里不能省略。
        // 没有 BOM 的字节串按规范是 PDFDocEncoding；非 ASCII 文本一律写成带 BOM 的 UTF-16BE，
        // 日文、韩文和带重音的字母才不会在规范的阅读器里变成乱码。
        if let Some(name) = &base.name {
            dict.set("NM", pdf_text_string(name));
        }

        if let Some(c) = &base.contents {
            dict.set("Contents", pdf_text_string(c));
        }
        if let Some(t) = &base.title {
            dict.set("T", pdf_text_string(t));
        }
        if let Some(s) = &base.subject {
            dict.set("Subj", pdf_text_string(s));
        }

        if let Some(cs) = &base.color {
            if let Some(c) = Color::from_hex(cs) {
                dict.set(
                    "C",
                    lopdf::Object::Array(vec![number(c.r), number(c.g), number(c.b)]),
                );
            }
        } else {
            dict.set(
                "C",
                lopdf::Object::Array(vec![number(1.0), number(1.0), number(0.0)]),
            );
        }

        if let Some(rich) = base.extra.get("contents-richtext") {
            dict.set("RC", pdf_text_string(rich));
        }
        if let Some(intent) = &base.intent {
            dict.set("IT", lopdf::Object::Name(intent.as_bytes().to_vec()));
        }

        if let Some(dt) = &base.modification_date {
            dict.set(
                "M",
                lopdf::Object::String(dt.clone().into_bytes(), lopdf::StringFormat::Literal),
            );
        }
        if let Some(dt) = &base.creation_date {
            dict.set(
                "CreationDate",
                lopdf::Object::String(dt.clone().into_bytes(), lopdf::StringFormat::Literal),
            );
        }
        // XFDF 的 opacity 对应 PDF 注释字典里的 CA。
        // `opacity` 就是不透明度。
        // 1.0 表示完全不透明，0.4 表示比较透明。
        // PDF 里保存它的字段叫 `CA`。
        // 如果这里不写，之后从 PDF 读回来时就只会看到默认值 1.0。
        if (base.opacity - 1.0).abs() > f32::EPSILON {
            dict.set("CA", number(base.opacity.clamp(0.0, 1.0)));
        }
        if base.flags != 0 {
            dict.set("F", lopdf::Object::Integer(base.flags as i64));
        }
    }

    // 每种注释都有的部分：`/Type /Annot`、按注释种类写的 `/Subtype`，再加上公共字段。
    pub(in crate::pdf) fn build_base_annotation_dict(annotation: &Annotation) -> lopdf::Dictionary {
        let subtype = match annotation {
            Annotation::Text(_) => "Text",
            Annotation::Highlight(_) => "Highlight",
            Annotation::Underline(_) => "Underline",
            Annotation::StrikeOut(_) => "StrikeOut",
            Annotation::Squiggly(_) => "Squiggly",
            Annotation::FreeText(_) => "FreeText",
            Annotation::Square(_) => "Square",
            Annotation::Circle(_) => "Circle",
            Annotation::Line(_) => "Line",
            Annotation::Polygon(p) => {
                if p.is_closed {
                    "Polygon"
                } else {
                    "PolyLine"
                }
            }
            Annotation::Ink(_) => "Ink",
            Annotation::Stamp(_) => "Stamp",
            Annotation::Popup(_) => "Popup",
            Annotation::Link(_) => "Link",
            Annotation::Caret(_) => "Caret",
        };

        let mut dict = lopdf::Dictionary::new();
        dict.set("Type", lopdf::Object::Name(b"Annot".to_vec()));
        dict.set("Subtype", lopdf::Object::Name(subtype.as_bytes().to_vec()));
        Self::set_common_annotation_fields(&mut dict, annotation.base());
        dict
    }

    pub(in crate::pdf) fn build_annotation(
        &self,
        document: &mut lopdf::Document,
        annotation: &Annotation,
    ) -> Result<lopdf::Dictionary> {
        // 这里是“把一种注释翻译成 PDF 字典”的总入口。
        // 前面解析器已经告诉我们：这是一条 text / square / line / polygon ...
        // 现在要决定：PDF 里该写哪些字段，是否要补 AP，要不要带边框、坐标、文字等。
        let base = annotation.base();
        if !base.opacity.is_finite()
            || !(0.0..=1.0).contains(&base.opacity)
            || base.rect.as_ref().is_some_and(|r| {
                [r.left, r.bottom, r.right, r.top]
                    .iter()
                    .any(|v| !v.is_finite() || !(*v as f32).is_finite())
            })
        {
            return Err(PdfXmlError::PdfProcessing(
                "注释坐标/透明度必须是有效有限数".into(),
            ));
        }
        let mut dict = Self::build_base_annotation_dict(annotation);

        Self::validate_advanced_fields(annotation)?;
        match annotation {
            Annotation::Text(t) => {
                if t.open {
                    dict.set("Open", lopdf::Object::Boolean(true));
                }
                dict.set(
                    "Name",
                    lopdf::Object::Name(t.icon_type.clone().into_bytes()),
                );
            }
            Annotation::Highlight(h) => {
                if let Some(ref coords) = h.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::Underline(u) => {
                if let Some(ref coords) = u.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::StrikeOut(s) => {
                if let Some(ref coords) = s.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::Squiggly(sq) => {
                if let Some(ref coords) = sq.coords {
                    if let Some(qp) = Self::parse_quadpoints(coords) {
                        dict.set("QuadPoints", qp);
                    }
                }
            }
            Annotation::FreeText(f) => {
                dict = self.build_freetext_annotation(document, f)?;
            }
            Annotation::Square(sq) => {
                // square 不只是写“这是个矩形注释”，
                // 还会尽量补显式 AP，让阅读器直接看到我们画好的外观。
                let line_width = sq.width;
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", number(line_width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
                dict.set(
                    "Border",
                    lopdf::Object::Array(vec![
                        lopdf::Object::Integer(0),
                        lopdf::Object::Integer(0),
                        number(line_width),
                    ]),
                );
                dict.set(
                    "RD",
                    lopdf::Object::Array(vec![number(0.0), number(0.0), number(0.0), number(0.0)]),
                );
                Self::set_interior_color(&mut dict, sq.interior_color.as_deref());
                if let Some(ap_stream) = Self::build_square_ap_stream(sq) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Circle(c) => {
                // circle 的思路和 square 类似：
                // 除了基础字典字段，还会补边框、填充色和显式 AP。
                let line_width = c.width;
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", number(line_width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
                if let Some(ic) = &c.interior_color {
                    if let Some(clr) = Color::from_hex(ic) {
                        dict.set(
                            "IC",
                            lopdf::Object::Array(vec![number(clr.r), number(clr.g), number(clr.b)]),
                        );
                    }
                }
                if let Some(ap_stream) = Self::build_circle_ap_stream(c) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Line(l) => {
                // line 需要的关键数据是起点、终点，以及两端样式。
                // 如果补了显式 AP，线段和箭头在不同阅读器里会更稳定。
                let line_width = l.width;
                if let (Some(start_str), Some(end_str)) = (&l.start, &l.end) {
                    if let (Some(start), Some(end)) =
                        (Self::parse_point(start_str), Self::parse_point(end_str))
                    {
                        dict.set(
                            "L",
                            lopdf::Object::Array(vec![
                                number(start.0),
                                number(start.1),
                                number(end.0),
                                number(end.1),
                            ]),
                        );
                    }
                }
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", number(line_width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
                if !l.head_style.is_empty() || !l.tail_style.is_empty() {
                    dict.set(
                        "LE",
                        lopdf::Object::Array(vec![
                            lopdf::Object::Name(if l.head_style.is_empty() {
                                b"None".to_vec()
                            } else {
                                l.head_style.as_bytes().to_vec()
                            }),
                            lopdf::Object::Name(if l.tail_style.is_empty() {
                                b"None".to_vec()
                            } else {
                                l.tail_style.as_bytes().to_vec()
                            }),
                        ]),
                    );
                }
                // 直线的填充色用于填充实心的线端（闭合箭头、圆点、方块）。
                Self::set_interior_color(&mut dict, l.interior_color.as_deref());
                if let Some(ap_stream) = Self::build_line_ap_stream(l) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Polygon(p) => {
                // polygon / polyline 的核心数据是顶点列表。
                // closed=true 时按封闭图形处理，否则按折线处理。
                if let Some(ref vertices_str) = p.vertices {
                    if let Some(verts) = Self::parse_vertices(vertices_str) {
                        dict.set("Vertices", verts);
                    }
                }
                if !p.is_closed
                    && (p.head_style != LineEndingStyle::None
                        || p.tail_style != LineEndingStyle::None)
                {
                    dict.set(
                        "LE",
                        lopdf::Object::Array(vec![
                            lopdf::Object::Name(p.head_style.name().as_bytes().to_vec()),
                            lopdf::Object::Name(p.tail_style.name().as_bytes().to_vec()),
                        ]),
                    );
                }
                if p.is_closed {
                    Self::set_interior_color(&mut dict, p.interior_color.as_deref());
                }
                if let Some(ap_stream) = Self::build_polygon_ap_stream(p) {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Ink(ink) => {
                if !ink.ink_list.is_empty() {
                    let inklist_arrays: Vec<lopdf::Object> = ink
                        .ink_list
                        .iter()
                        .filter_map(|gesture| Self::parse_ink_gesture(gesture))
                        .map(lopdf::Object::Array)
                        .collect();
                    if !inklist_arrays.is_empty() {
                        dict.set("InkList", lopdf::Object::Array(inklist_arrays));
                    }
                }
                dict.set(
                    "BS",
                    lopdf::Dictionary::from_iter(vec![
                        ("W", number(ink.width)),
                        ("S", lopdf::Object::Name(b"S".to_vec())),
                    ]),
                );
            }
            Annotation::Stamp(s) => {
                if s.icon.is_empty() {
                    dict.set("Name", lopdf::Object::Name(b"Approved".to_vec()));
                } else {
                    dict.set("Name", lopdf::Object::Name(s.icon.clone().into_bytes()));
                }
                if let Some(ap_stream) = self.build_stamp_ap_stream(document, s)? {
                    let ap_stream_id = document.add_object(ap_stream);
                    dict.set(
                        "AP",
                        lopdf::Object::Dictionary({
                            let mut ap_dict = lopdf::Dictionary::new();
                            ap_dict.set("N", lopdf::Object::Reference(ap_stream_id));
                            ap_dict
                        }),
                    );
                }
            }
            Annotation::Link(link) => Self::build_link_fields(&mut dict, link)?,
            Annotation::Caret(caret) => {
                dict.set(
                    "Sy",
                    lopdf::Object::Name(match caret.symbol {
                        CaretSymbol::None => b"None".to_vec(),
                        CaretSymbol::P => b"P".to_vec(),
                    }),
                );
                if let Some(fringe) = &caret.fringe {
                    if [fringe.left, fringe.bottom, fringe.right, fringe.top]
                        .iter()
                        .any(|n| !n.is_finite() || *n < 0.0 || !(*n as f32).is_finite())
                    {
                        return Err(PdfXmlError::PdfProcessing("无效 Caret fringe".into()));
                    }
                    dict.set("RD", lopdf::Object::Array(fringe.to_pdf_array()));
                }
                if let Some(stream) = Self::build_caret_appearance(caret) {
                    let id = document.add_object(stream);
                    let mut appearance = lopdf::Dictionary::new();
                    appearance.set("N", lopdf::Object::Reference(id));
                    dict.set("AP", appearance);
                }
            }
            Annotation::Popup(p) => {
                if p.open {
                    dict.set("Open", lopdf::Object::Boolean(true));
                }
            }
        }

        if let Some(width) = Self::border_width(annotation) {
            Self::apply_border_fields(&mut dict, annotation.base(), width);
        }
        if matches!(
            annotation,
            Annotation::Square(_)
                | Annotation::Circle(_)
                | Annotation::Line(_)
                | Annotation::Polygon(_)
        ) {
            Self::apply_shape_appearance_properties(document, &dict, base)?;
        }
        Ok(dict)
    }

    /// 把十六进制填充色写成 PDF 的 `/IC`；颜色无效或没给时不写。
    pub(in crate::pdf) fn set_interior_color(dict: &mut lopdf::Dictionary, color: Option<&str>) {
        if let Some(color) = color.and_then(Color::from_hex) {
            dict.set(
                "IC",
                lopdf::Object::Array(vec![number(color.r), number(color.g), number(color.b)]),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_freetext_ap_should_use_requested_font() {
        let annotation = FreeTextAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 240.0,
                    top: 160.0,
                }),
                title: None,
                subject: None,
                contents: Some("Hello font".to_string()),
                creation_date: None,
                modification_date: None,
                color: None,
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            default_style: None,
            default_appearance: Some("/Courier 14 Tf".to_string()),
            text_color: None,
            align: 0,
            callout: None,
            fringe: None,
            head_style: LineEndingStyle::None,
            width: 0.0,
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_freetext_annotation(&mut document, &annotation)
            .unwrap();

        let ap = dict.get(b"AP").unwrap().as_dict().unwrap();
        let ap_id = match ap.get(b"N").unwrap() {
            lopdf::Object::Reference(id) => *id,
            other => panic!("Expected appearance stream reference, got {:?}", other),
        };
        let stream = document.get_object(ap_id).unwrap().as_stream().unwrap();
        let content = String::from_utf8_lossy(&stream.content);
        assert!(content.contains("/Courier 14 Tf"));

        let resources = stream.dict.get(b"Resources").unwrap().as_dict().unwrap();
        let fonts = resources.get(b"Font").unwrap().as_dict().unwrap();
        let font = fonts.get(b"Courier").unwrap().as_dict().unwrap();
        assert_eq!(
            font.get(b"BaseFont").unwrap().as_name().unwrap(),
            b"Courier"
        );
    }

    #[test]
    fn test_circle_annotation_should_emit_explicit_ap() {
        let circle = CircleAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 180.0,
                    top: 160.0,
                }),
                title: None,
                subject: None,
                contents: None,
                creation_date: None,
                modification_date: None,
                color: Some("#E44234".to_string()),
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            width: 2.0,
            interior_color: Some("#FFF2CC".to_string()),
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &Annotation::Circle(circle))
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "circle 应补显式 AP");
    }

    #[test]
    fn test_line_annotation_should_emit_explicit_ap() {
        let line = LineAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 220.0,
                    top: 180.0,
                }),
                title: None,
                subject: None,
                contents: None,
                creation_date: None,
                modification_date: None,
                color: Some("#E44234".to_string()),
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            start: Some("110,110".to_string()),
            end: Some("210,170".to_string()),
            head_style: "OpenArrow".to_string(),
            tail_style: "ClosedArrow".to_string(),
            width: 2.0,
            interior_color: None,
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &Annotation::Line(line.clone()))
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "line 应补显式 AP");
        let ap = PdfAnnotationExporter::build_line_ap_stream(&line).unwrap();
        let stream = ap.as_stream().unwrap();
        let content = String::from_utf8_lossy(&stream.content);
        assert!(
            content.contains("B\n") || content.matches("S\n").count() >= 2,
            "line 端点应写入 AP 图形"
        );
    }

    #[test]
    fn test_polygon_annotation_should_emit_explicit_ap() {
        let polygon = PolygonAnnotation {
            base: AnnotationBase {
                name: None,
                page: 0,
                rect: Some(Rect {
                    left: 100.0,
                    bottom: 100.0,
                    right: 220.0,
                    top: 220.0,
                }),
                title: None,
                subject: None,
                contents: None,
                creation_date: None,
                modification_date: None,
                color: Some("#E44234".to_string()),
                opacity: 1.0,
                flags: 0,
                intent: None,
                border_style: None,
                dashes: None,
                extra: HashMap::new(),
            },
            vertices: Some("110,110 210,120 180,210 120,200".to_string()),
            is_closed: true,
            width: 1.0,
            interior_color: None,
            head_style: LineEndingStyle::None,
            tail_style: LineEndingStyle::None,
        };

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &Annotation::Polygon(polygon))
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "polygon 应补显式 AP");
        assert_eq!(dict.get(b"Subtype").unwrap().as_name().unwrap(), b"Polygon");
    }

    #[test]
    fn test_polyline_xfdf_should_emit_polyline_ap() {
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>",
            "<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">",
            "  <annots>",
            "    <polyline page=\"0\" rect=\"100,100,220,220\" color=\"#E44234\" vertices=\"110,110 210,120 180,210\"/>",
            "  </annots>",
            "</xfdf>"
        );

        let doc = XfdfDocument::parse(xml).unwrap();
        assert_eq!(doc.annotations.len(), 1);

        let mut document = lopdf::Document::with_version("1.5");
        let exporter = PdfAnnotationExporter::new();
        let dict = exporter
            .build_annotation(&mut document, &doc.annotations[0])
            .unwrap();

        assert!(dict.get(b"AP").is_ok(), "polyline 应补显式 AP");
        assert_eq!(
            dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"PolyLine"
        );
    }
}
