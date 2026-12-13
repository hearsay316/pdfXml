//! 从一条注释的属性字典建出模型。
//!
//! `annotation_from_attrs` 按标签名分派，公共字段由 `base_from_attrs` 整理。

use super::*;

/// 按标签名把属性字典建成 [`Annotation`]。公共字段由 `base_from_attrs` 整理。
pub(super) fn annotation_from_attrs(
    annotation_type: &str,
    attrs: &HashMap<String, String>,
    content: &str,
) -> Result<Annotation> {
    let base = base_from_attrs(annotation_type, attrs, content)?;
    // 填充色：标准写法是带连字符的 `interior-color`，历史上我们也接受过 `interiorcolor`。
    let interior_color = |key: &str| -> Option<String> {
        match (attrs.get("interior-color"), attrs.get(key)) {
            (Some(standard), _) => Some(standard.clone()),
            (None, Some(legacy)) => Some(legacy.clone()),
            (None, None) => None,
        }
    };
    let line_ending = |key: &str| {
        attrs
            .get(key)
            .and_then(|v| LineEndingStyle::from_name(v))
            .unwrap_or_default()
    };

    Ok(match annotation_type {
        "text" => Annotation::Text(TextAnnotation {
            base,
            open: attrs.get("open").map(|v| v == "yes").unwrap_or(false),
            icon_type: attrs
                .get("icon")
                .cloned()
                .unwrap_or_else(|| "Note".to_string()),
        }),
        "highlight" => Annotation::Highlight(HighlightAnnotation {
            base,
            coords: attrs.get("coords").cloned(),
        }),
        "underline" => Annotation::Underline(UnderlineAnnotation {
            base,
            coords: attrs.get("coords").cloned(),
        }),
        "strikeout" => Annotation::StrikeOut(StrikeOutAnnotation {
            base,
            coords: attrs.get("coords").cloned(),
        }),
        "squiggly" => Annotation::Squiggly(SquigglyAnnotation {
            base,
            coords: attrs.get("coords").cloned(),
        }),
        "freetext" => {
            // 记住 width 是不是显式给的：没给时按阅读器的缺省值 1 处理（WebViewer 如此），
            // 但导出 XFDF 时不替输入补上这个属性。从 PDF 读回的注释总是显式的。
            let mut base = base;
            if attrs.contains_key("width") {
                base.extra.insert("_width-explicit".into(), "1".into());
            }
            Annotation::FreeText(FreeTextAnnotation {
                base,
                default_style: attrs.get("defaultstyle").cloned(),
                default_appearance: attrs.get("defaultappearance").cloned(),
                text_color: attrs.get("TextColor").cloned(),
                align: attrs
                    .get("justification")
                    .and_then(|v| justification_align(v))
                    .or_else(|| attrs.get("align").and_then(|v| v.parse().ok()))
                    .unwrap_or(0),
                callout: attrs
                    .get("callout")
                    .and_then(|v| CalloutLine::from_string(v)),
                fringe: attrs.get("fringe").and_then(|v| Rect::from_string(v)),
                head_style: line_ending("head"),
                width: attrs
                    .get("width")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1.0),
            })
        }
        "square" => Annotation::Square(SquareAnnotation {
            base,
            width: attrs
                .get("width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0),
            interior_color: interior_color("interiorcolor"),
        }),
        "circle" => Annotation::Circle(CircleAnnotation {
            base,
            width: attrs
                .get("width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0),
            interior_color: interior_color("interiorcolor"),
        }),
        "line" => Annotation::Line(LineAnnotation {
            base,
            start: attrs.get("start").cloned(),
            end: attrs.get("end").cloned(),
            head_style: attrs.get("head").cloned().unwrap_or_default(),
            tail_style: attrs.get("tail").cloned().unwrap_or_default(),
            width: attrs
                .get("width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0),
            interior_color: interior_color("interiorcolor"),
        }),
        "polygon" | "polyline" => Annotation::Polygon(PolygonAnnotation {
            base,
            // 子元素 <vertices> 优先于属性写法；两种都统一成空格分隔的规范形式。
            vertices: attrs
                .get("_vertices")
                .or_else(|| attrs.get("vertices"))
                .and_then(|v| normalize_vertices(v))
                .or_else(|| attrs.get("vertices").cloned()),
            is_closed: annotation_type == "polygon",
            width: attrs
                .get("width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0),
            interior_color: interior_color("interiorcolor"),
            head_style: if annotation_type == "polyline" {
                line_ending("head")
            } else {
                LineEndingStyle::None
            },
            tail_style: if annotation_type == "polyline" {
                line_ending("tail")
            } else {
                LineEndingStyle::None
            },
        }),
        "ink" => {
            // 每一笔是 attrs 里 `_inklist` 的一段，各笔之间用 \x1b 分隔（见 annotation.rs）。
            let ink_list_data = attrs
                .get("_inklist")
                .map(|s| s.split('\x1b').map(String::from).collect())
                .unwrap_or_default();
            Annotation::Ink(InkAnnotation {
                base,
                ink_list: ink_list_data,
                width: attrs
                    .get("width")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1.0),
            })
        }
        "stamp" => Annotation::Stamp(StampAnnotation {
            base,
            icon: attrs.get("icon").cloned().unwrap_or_default(),
            image_data: attrs.get("imagedata").cloned(),
        }),
        "link" => Annotation::Link(LinkAnnotation {
            base,
            target: None, // 由结构化子元素解析器填写。
            highlight_mode: highlight_mode(attrs.get("highlight").map(String::as_str))?,
            coords: attrs.get("coords").cloned(),
            border_width: attrs
                .get("width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
        }),
        "caret" => Annotation::Caret(CaretAnnotation {
            base,
            symbol: match attrs.get("symbol").map(String::as_str).unwrap_or("None") {
                "None" => CaretSymbol::None,
                "P" => CaretSymbol::P,
                other => {
                    return Err(PdfXmlError::InvalidXfdfFormat(format!(
                        "未知 Caret symbol: {other}"
                    )))
                }
            },
            fringe: attrs.get("fringe").and_then(|v| Rect::from_string(v)),
        }),
        "popup" => Annotation::Popup(PopupAnnotation {
            base,
            open: attrs.get("open").map(|v| v == "yes").unwrap_or(false),
            parent_name: attrs.get("parent").cloned(),
        }),
        other => {
            return Err(PdfXmlError::UnsupportedAnnotationType(other.to_string()));
        }
    })
}
/// 公共字段：每种注释都有的名字、页码、位置、颜色、日期这些，再加上没进模型的扩展属性。
fn base_from_attrs(
    annotation_type: &str,
    attrs: &HashMap<String, String>,
    content: &str,
) -> Result<AnnotationBase> {
    // 没有正文、也没写 <contents> 时，退回到富文本里的纯文本（去掉标签后的结果）。
    let contents = if content.trim().is_empty() && !attrs.contains_key("_contents-present") {
        attrs
            .get("contents-richtext")
            .map(|rich| extract_plain_text_from_richtext(rich))
            .filter(|text| !text.trim().is_empty())
            .or_else(|| (!content.is_empty()).then(|| content.to_string()))
    } else {
        Some(content.to_string())
    };

    Ok(AnnotationBase {
        name: attrs.get("name").cloned(),
        page: attrs
            .get("page")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0),
        rect: attrs.get("rect").and_then(|r| Rect::from_string(r)),
        title: attrs.get("title").cloned(),
        subject: attrs.get("subject").cloned(),
        contents,
        creation_date: attrs.get("creationdate").cloned(),
        modification_date: attrs.get("date").cloned(),
        color: attrs.get("color").cloned(),
        opacity: attrs
            .get("opacity")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(1.0),
        flags: attrs
            .get("flags")
            .and_then(|v| parse_flags(v))
            .unwrap_or_default(),
        intent: attrs.get("intent").or_else(|| attrs.get("IT")).cloned(),
        border_style: supports_border(annotation_type)
            .then(|| {
                attrs
                    .get("style")
                    .or_else(|| attrs.get("border-style"))
                    .and_then(|v| BorderStyle::from_name(v))
            })
            .flatten(),
        dashes: supports_border(annotation_type)
            .then(|| attrs.get("dashes").and_then(|v| parse_dashes(v)))
            .flatten(),
        extra: attrs
            .iter()
            .filter(|(k, v)| {
                !is_known_attr(annotation_type, k) || !is_consumed(annotation_type, k, v)
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    })
}
