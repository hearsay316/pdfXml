//! 模型写成 XFDF。
//!
//! `XfdfDocument::to_xfdf_string` 写文档的骨架：根元素、`f`、`ids`、`fields`、`annots`。
//! 这里写一条注释：属性、子元素、嵌套的弹窗和链接目标。

use super::*;

// PDF 的对齐值转成写回 XFDF 的 `justification` 值。左对齐是默认值，返回 `None` 表示这个属性不用写。
fn align_justification(align: i32) -> Option<&'static str> {
    match align {
        1 => Some("centered"),
        2 => Some("right"),
        _ => None,
    }
}

// 转义 XML 文本节点里的 `&`、`<`、`>`。
pub(super) fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// 转义 XML 属性值：在文本转义的基础上，再把两种引号也转义掉。
pub(super) fn escape_xml_attr(value: &str) -> String {
    escape_xml_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

// 矩形写成 XFDF 的 `left,bottom,right,top`。
fn format_rect(rect: &Rect) -> String {
    format!(
        "{},{},{},{}",
        format_number(rect.left),
        format_number(rect.bottom),
        format_number(rect.right),
        format_number(rect.top)
    )
}

// 把 `f32` 写成十进制短文本。线宽和透明度都用它，写出来是 `2`、`0.4` 这样的形式。
fn format_opacity(opacity: f32) -> String {
    opacity.to_string()
}

/// 弹窗作为父注释的子元素时的写法：不带 `name` 和 `parent`，父子关系由嵌套位置表达。
fn nested_popup(popup: &PopupAnnotation) -> String {
    let mut attrs = Vec::new();
    push_base_attrs(&mut attrs, &popup.base, "popup");
    attrs.retain(|(key, _)| key != "name");
    if popup.open {
        attrs.push(("open".to_string(), "yes".to_string()));
    }
    let indent = "      ";
    let mut xml = format!("{indent}<popup{} />\n", attrs_to_string(&attrs));
    if let Some(contents) = &popup.base.contents {
        xml = format!(
            "{indent}<popup{}>\n{indent}  <contents>{}</contents>\n{indent}</popup>\n",
            attrs_to_string(&attrs),
            escape_xml_text(contents)
        );
    }
    xml
}

// 递归写出表单字段：`<field name="…">` 里先是各个 `<value>`，然后是嵌套的子字段。
pub(super) fn write_field(xml: &mut String, field: &XfdfField, indent: usize) {
    let pad = " ".repeat(indent);
    xml.push_str(&format!(
        "{pad}<field name=\"{}\">\n",
        escape_xml_attr(&field.name)
    ));
    for value in field.values() {
        xml.push_str(&format!(
            "{pad}  <value>{}</value>\n",
            escape_xml_text(value)
        ));
    }
    for child in &field.children {
        write_field(xml, child, indent + 2);
    }
    xml.push_str(&format!("{pad}</field>\n"));
}

// 把公共字段写成 XFDF 属性。没有值的字段不写；等于默认值的 `opacity`（1）和 `flags`（0）也不写。
// 没有映射到模型里的扩展属性原样写出（内部标记和 `_xml:` 开头的原始 XML 除外，后者另作子元素写出）。
fn push_base_attrs(
    attrs: &mut Vec<(String, String)>,
    base: &AnnotationBase,
    annotation_type: &str,
) {
    if let Some(name) = &base.name {
        attrs.push(("name".to_string(), name.clone()));
    }
    attrs.push(("page".to_string(), base.page.to_string()));
    if let Some(rect) = &base.rect {
        attrs.push(("rect".to_string(), format_rect(rect)));
    }
    if let Some(title) = &base.title {
        attrs.push(("title".to_string(), title.clone()));
    }
    if let Some(subject) = &base.subject {
        attrs.push(("subject".to_string(), subject.clone()));
    }
    if let Some(creation_date) = &base.creation_date {
        attrs.push(("creationdate".to_string(), creation_date.clone()));
    }
    if let Some(modification_date) = &base.modification_date {
        attrs.push(("date".to_string(), modification_date.clone()));
    }
    if let Some(color) = &base.color {
        attrs.push(("color".to_string(), color.clone()));
    }
    if (base.opacity - 1.0).abs() > f32::EPSILON {
        attrs.push(("opacity".to_string(), format_opacity(base.opacity)));
    }
    if base.flags != 0 {
        attrs.push(("flags".to_string(), parser::flags_string(base.flags)));
    }
    // `intent` 是规范里的名字；Apryse WebViewer 这类阅读器只读 `IT`，两个都写才都不会丢。
    if let Some(intent) = &base.intent {
        attrs.push(("intent".into(), intent.clone()));
        attrs.push(("IT".into(), intent.clone()));
    }
    if let Some(style) = base.border_style {
        attrs.push(("style".into(), style.xfdf_name().into()));
    }
    if let Some(dashes) = &base.dashes {
        attrs.push((
            "dashes".into(),
            dashes
                .iter()
                .map(f32::to_string)
                .collect::<Vec<_>>()
                .join(","),
        ));
    }
    let mut extra = base
        .extra
        .iter()
        .filter(|(key, value)| {
            !key.starts_with("_xml:")
                && !is_internal_extra_key(key)
                && (!is_known_attr(annotation_type, key)
                    || !is_consumed(annotation_type, key, value))
        })
        .collect::<Vec<_>>();
    extra.sort_by(|a, b| a.0.cmp(b.0));
    for (key, value) in extra {
        attrs.push((key.clone(), value.clone()));
    }
}

// 把属性列表写成 ` key="value" key="value"`，开头带一个空格，可以直接接在标签名后面。
pub(super) fn attrs_to_string(attrs: &[(String, String)]) -> String {
    attrs
        .iter()
        .map(|(key, value)| format!(" {}=\"{}\"", key, escape_xml_attr(value)))
        .collect::<String>()
}

// 每种注释的写法：标签名、属性和正文。正文就是公共字段里的 contents。
fn annotation_attributes(
    annotation: &Annotation,
) -> (&'static str, Vec<(String, String)>, Option<String>) {
    let annotation_type = annotation.annotation_type().to_ascii_lowercase();
    match annotation {
        Annotation::Text(text) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &text.base, &annotation_type);
            if text.open {
                attrs.push(("open".to_string(), "yes".to_string()));
            }
            if !text.icon_type.is_empty() {
                attrs.push(("icon".to_string(), text.icon_type.clone()));
            }
            ("text", attrs, text.base.contents.clone())
        }
        Annotation::Highlight(markup) => markup_element("highlight", &markup.base, &markup.coords),
        Annotation::Underline(markup) => markup_element("underline", &markup.base, &markup.coords),
        Annotation::StrikeOut(markup) => markup_element("strikeout", &markup.base, &markup.coords),
        Annotation::Squiggly(markup) => markup_element("squiggly", &markup.base, &markup.coords),
        Annotation::FreeText(freetext) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &freetext.base, &annotation_type);
            if let Some(text_color) = &freetext.text_color {
                attrs.push(("TextColor".to_string(), text_color.clone()));
            }
            // `justification` 是规范里的名字；旧的 `align` 属性只在读取时兼容。
            if let Some(justification) = align_justification(freetext.align) {
                attrs.push(("justification".to_string(), justification.to_string()));
            }
            if let Some(callout) = &freetext.callout {
                attrs.push((
                    "callout".into(),
                    callout
                        .coordinates()
                        .iter()
                        .map(|v| format_number(*v))
                        .collect::<Vec<_>>()
                        .join(","),
                ));
            }
            if let Some(fringe) = &freetext.fringe {
                attrs.push(("fringe".into(), format_rect(fringe)));
            }
            if freetext.head_style != LineEndingStyle::None {
                attrs.push(("head".into(), freetext.head_style.name().into()));
            }
            // 缺省的 width 就是阅读器的默认值 1：“无边框”必须显式写成 0。
            // 输入里给了 width 的照原样写回；没给的（恰好等于 1）不替输入补上这个属性。
            if freetext.width != 1.0 || freetext.base.extra.contains_key("_width-explicit") {
                attrs.push(("width".into(), freetext.width.to_string()));
            }
            ("freetext", attrs, freetext.base.contents.clone())
        }
        Annotation::Square(square) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &square.base, &annotation_type);
            if (square.width - 1.0).abs() > f32::EPSILON {
                attrs.push(("width".to_string(), format_opacity(square.width)));
            }
            if let Some(interior_color) = &square.interior_color {
                attrs.push(("interior-color".to_string(), interior_color.clone()));
            }
            ("square", attrs, square.base.contents.clone())
        }
        Annotation::Circle(circle) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &circle.base, &annotation_type);
            if (circle.width - 1.0).abs() > f32::EPSILON {
                attrs.push(("width".to_string(), format_opacity(circle.width)));
            }
            if let Some(interior_color) = &circle.interior_color {
                attrs.push(("interior-color".to_string(), interior_color.clone()));
            }
            ("circle", attrs, circle.base.contents.clone())
        }
        Annotation::Line(line) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &line.base, &annotation_type);
            if let Some(start) = &line.start {
                attrs.push(("start".to_string(), start.clone()));
            }
            if let Some(end) = &line.end {
                attrs.push(("end".to_string(), end.clone()));
            }
            if !line.head_style.is_empty() {
                attrs.push(("head".to_string(), line.head_style.clone()));
            }
            if !line.tail_style.is_empty() {
                attrs.push(("tail".to_string(), line.tail_style.clone()));
            }
            if (line.width - 1.0).abs() > f32::EPSILON {
                attrs.push(("width".to_string(), format_opacity(line.width)));
            }
            if let Some(interior_color) = &line.interior_color {
                attrs.push(("interior-color".to_string(), interior_color.clone()));
            }
            ("line", attrs, line.base.contents.clone())
        }
        Annotation::Polygon(polygon) => {
            let mut attrs = Vec::new();
            let tag = if polygon.is_closed {
                "polygon"
            } else {
                "polyline"
            };
            push_base_attrs(&mut attrs, &polygon.base, tag);
            if polygon.width != 1.0 {
                attrs.push(("width".into(), polygon.width.to_string()));
            }
            if let Some(interior_color) = &polygon.interior_color {
                attrs.push(("interior-color".to_string(), interior_color.clone()));
            }
            if polygon.is_closed {
                (tag, attrs, polygon.base.contents.clone())
            } else {
                if polygon.head_style != LineEndingStyle::None {
                    attrs.push(("head".into(), polygon.head_style.name().into()));
                }
                if polygon.tail_style != LineEndingStyle::None {
                    attrs.push(("tail".into(), polygon.tail_style.name().into()));
                }
                (tag, attrs, polygon.base.contents.clone())
            }
        }
        Annotation::Ink(ink) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &ink.base, &annotation_type);
            if (ink.width - 1.0).abs() > f32::EPSILON {
                attrs.push(("width".into(), format_opacity(ink.width)));
            }
            ("ink", attrs, ink.base.contents.clone())
        }
        Annotation::Stamp(stamp) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &stamp.base, &annotation_type);
            if !stamp.icon.is_empty() {
                attrs.push(("icon".to_string(), stamp.icon.clone()));
            }
            ("stamp", attrs, stamp.base.contents.clone())
        }
        Annotation::Link(link) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &link.base, &annotation_type);
            let mode = match link.highlight_mode {
                LinkHighlightMode::None => "None",
                LinkHighlightMode::Invert => "Invert",
                LinkHighlightMode::Outline => "Outline",
                LinkHighlightMode::Push => "Push",
            };
            if link.highlight_mode != LinkHighlightMode::Invert {
                attrs.push(("highlight".into(), mode.into()));
            }
            if let Some(coords) = &link.coords {
                attrs.push(("coords".into(), coords.clone()));
            }
            if link.border_width != 0.0 {
                attrs.push(("width".into(), format_opacity(link.border_width)));
            }
            ("link", attrs, link.base.contents.clone())
        }
        Annotation::Caret(caret) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &caret.base, &annotation_type);
            if caret.symbol == CaretSymbol::P {
                attrs.push(("symbol".into(), "P".into()));
            }
            if let Some(fringe) = &caret.fringe {
                attrs.push(("fringe".into(), format_rect(fringe)));
            }
            ("caret", attrs, caret.base.contents.clone())
        }
        Annotation::Popup(popup) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &popup.base, &annotation_type);
            if popup.open {
                attrs.push(("open".to_string(), "yes".to_string()));
            }
            if let Some(parent_name) = &popup.parent_name {
                attrs.push(("parent".to_string(), parent_name.clone()));
            }
            ("popup", attrs, popup.base.contents.clone())
        }
    }
}

// 四种标记（高亮、下划线、删除线、波浪线）的写法相同：公共属性，再加上 coords。
fn markup_element(
    tag: &'static str,
    base: &AnnotationBase,
    coords: &Option<String>,
) -> (&'static str, Vec<(String, String)>, Option<String>) {
    let mut attrs = Vec::new();
    push_base_attrs(&mut attrs, base, tag);
    if let Some(coords) = coords {
        attrs.push(("coords".to_string(), coords.clone()));
    }
    (tag, attrs, base.contents.clone())
}

// 一条注释写成 XFDF 元素，带 4 个空格的缩进。子元素的顺序是：正文、富文本、这种注释自己的子元素、
// 嵌在里面的弹窗、没有映射到模型的子元素。
// `nested` 是嵌进来的弹窗，由 [`to_xfdf_string`](XfdfDocument::to_xfdf_string) 决定。
pub(super) fn annotation_to_xfdf_element(
    annotation: &Annotation,
    nested: Option<&Annotation>,
) -> Result<String> {
    let (tag, attrs, contents) = annotation_attributes(annotation);
    let mut children = String::new();
    if let Some(contents) = contents {
        children.push_str(&format!(
            "      <contents>{}</contents>\n",
            escape_xml_text(&contents)
        ));
    }
    if let Some(rich) = annotation.base().extra.get("contents-richtext") {
        // 富文本能读成 XML 时原样写；读不成（比如标签没闭合）时放进 CDATA，保证写出去的文件读得回来
        let wrapped = format!("<fragment>{rich}</fragment>");
        let payload = if parser::check_xml(&wrapped, &XfdfParseOptions::default()).is_ok() {
            rich.clone()
        } else {
            format!("<![CDATA[{}]]>", rich.replace("]]>", "]]]]><![CDATA[>"))
        };
        children.push_str(&format!(
            "      <contents-richtext>{payload}</contents-richtext>\n"
        ));
    }
    children.push_str(&own_children(annotation)?);
    if let Some(Annotation::Popup(popup)) = nested {
        children.push_str(&nested_popup(popup));
    }
    // `extra` 里以 `_xml:` 开头的键是原样保留的子元素，按字典序写回去
    let mut extra = annotation
        .base()
        .extra
        .iter()
        .filter(|(k, _)| k.starts_with("_xml:"))
        .collect::<Vec<_>>();
    extra.sort_by(|a, b| a.0.cmp(b.0));
    for (_, raw) in extra {
        children.push_str("      ");
        children.push_str(raw);
        children.push('\n');
    }
    let attrs = attrs_to_string(&attrs);
    if children.is_empty() {
        Ok(format!("    <{tag}{attrs}/>\n"))
    } else {
        Ok(format!("    <{tag}{attrs}>\n{children}    </{tag}>\n"))
    }
}

// 这种注释自己的子元素：自由文本的默认样式、图章的图片、墨迹的笔画、多边形的顶点、链接的目标。
fn own_children(annotation: &Annotation) -> Result<String> {
    let mut children = String::new();
    match annotation {
        Annotation::FreeText(text) => {
            for (tag, value) in [
                ("defaultstyle", &text.default_style),
                ("defaultappearance", &text.default_appearance),
            ] {
                if let Some(value) = value {
                    children.push_str(&format!(
                        "      <{tag}>{}</{tag}>\n",
                        escape_xml_text(value)
                    ));
                }
            }
        }
        Annotation::Stamp(stamp) => {
            if let Some(image) = &stamp.image_data {
                children.push_str(&format!(
                    "      <imagedata>{}</imagedata>\n",
                    escape_xml_text(image)
                ));
            }
        }
        Annotation::Ink(ink) if !ink.ink_list.is_empty() => {
            children.push_str("      <inklist>\n");
            for gesture in &ink.ink_list {
                children.push_str(&format!(
                    "        <gesture>{}</gesture>\n",
                    escape_xml_text(gesture)
                ));
            }
            children.push_str("      </inklist>\n");
        }
        Annotation::Polygon(polygon) => {
            if let Some(vertices) = &polygon.vertices {
                // 顶点写成子元素（分号分隔），这是规范和 WebViewer、Acrobat 共同认的形式。
                let text = normalize_vertices(vertices)
                    .unwrap_or_else(|| vertices.clone())
                    .replace(' ', ";");
                children.push_str(&format!(
                    "      <vertices>{}</vertices>\n",
                    escape_xml_text(&text)
                ));
            }
        }
        Annotation::Link(link) => {
            if let Some(target) = &link.target {
                children.push_str(&link_target_xml(target)?);
            }
        }
        _ => {}
    }
    Ok(children)
}

/// 链接目标的写法。动作必须包在 `<OnActivation><Action Trigger="U">` 里，
/// 否则 Apryse WebViewer 导入后链接没有任何跳转动作。
///
/// 页内跳转的 `Page` 按从 1 起算写出（[`LinkPageNumbering::OneBased`]），和 WebViewer 一致。
fn link_target_xml(target: &LinkTarget) -> Result<String> {
    let action = |inner: String| {
        format!("      <OnActivation><Action Trigger=\"U\">{inner}</Action></OnActivation>\n")
    };
    Ok(match target {
        LinkTarget::Uri { uri, is_map } => action(format!(
            "<URI Name=\"{}\" IsMap=\"{}\"/>",
            escape_xml_attr(uri),
            is_map
        )),
        LinkTarget::Named { name } => action(format!(
            "<GoTo><Dest><Named Name=\"{}\"/></Dest></GoTo>",
            escape_xml_attr(name)
        )),
        LinkTarget::Page { page, view } => {
            validate_link_view(view)?;
            let mut attrs = vec![(
                "Page".into(),
                LinkPageNumbering::OneBased.index_to_page(*page).to_string(),
            )];
            for (name, value) in view.mode.parameter_names().iter().zip(&view.parameters) {
                if let Some(value) = value {
                    attrs.push(((*name).into(), format_number(*value)));
                }
            }
            action(format!(
                "<GoTo><Dest><{}{}/></Dest></GoTo>",
                view.mode.name(),
                attrs_to_string(&attrs)
            ))
        }
    })
}

// 检查页内链接目的地的参数和模式对不对得上：个数一致、都是有限数、FitR 的四个参数一个都不能缺。
// 写出 PDF 和写出 XFDF 之前都会过这一关。
pub(crate) fn validate_link_view(view: &LinkDestinationView) -> Result<()> {
    if view.parameters.len() != view.mode.parameter_names().len()
        || view
            .parameters
            .iter()
            .flatten()
            .any(|n| !n.is_finite() || !(*n as f32).is_finite())
        || (view.mode == LinkDestinationMode::FitR && view.parameters.iter().any(Option::is_none))
    {
        return Err(PdfXmlError::InvalidXfdfFormat(
            "无效 Link 目的地参数".into(),
        ));
    }
    Ok(())
}
