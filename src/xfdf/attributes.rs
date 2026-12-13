//! 每种注释在 XFDF 里有哪些属性。
//!
//! 解析时用它决定哪些属性进模型、哪些留在 `extra` 里；写出时用它决定 `extra` 里的哪些要写回去。

use super::*;

/// 根据标签名判断：它是不是我们支持的注释类型。
///
/// 比如 `text`、`highlight`、`square`、`polyline` 都算。
/// 如果不是这里列出的标签，解析器就不会把它当成注释对象来构建。
pub(super) fn is_annotation_tag(tag: &str) -> bool {
    matches!(
        tag,
        "text"
            | "highlight"
            | "underline"
            | "strikeout"
            | "squiggly"
            | "freetext"
            | "square"
            | "circle"
            | "line"
            | "polygon"
            | "polyline"
            | "ink"
            | "stamp"
            | "caret"
            | "fileattachment"
            | "sound"
            | "link"
            | "popup"
            | "widget"
    )
}
/// 属性名属于这个类型，但取值不认识时留在 `extra` 里，不丢。
pub(super) fn is_consumed(annotation_type: &str, key: &str, value: &str) -> bool {
    match key {
        "style" | "border-style" => BorderStyle::from_name(value).is_some(),
        "justification" => justification_align(value).is_some(),
        "head" | "tail" if matches!(annotation_type, "polygon" | "polyline") => {
            // 只有折线把端点样式放进模型；多边形和不认识的样式名留在 extra。
            annotation_type == "polyline" && LineEndingStyle::from_name(value).is_some()
        }
        _ => true,
    }
}
/// 只消费当前类型实际建模的属性，避免同名扩展被其他类型吞掉。
pub(super) fn is_known_attr(annotation_type: &str, key: &str) -> bool {
    if matches!(
        key,
        "name"
            | "page"
            | "rect"
            | "title"
            | "subject"
            | "creationdate"
            | "date"
            | "color"
            | "opacity"
            | "flags"
            | "intent"
            | "IT"
            | "_contents-present"
            | "_width-explicit"
    ) {
        return true;
    }
    if supports_border(annotation_type) && matches!(key, "style" | "border-style" | "dashes") {
        return true;
    }
    match annotation_type {
        "text" => matches!(key, "open" | "icon"),
        "highlight" | "underline" | "strikeout" | "squiggly" => key == "coords",
        "freetext" => matches!(
            key,
            "defaultstyle"
                | "defaultappearance"
                | "TextColor"
                | "align"
                | "justification"
                | "callout"
                | "fringe"
                | "head"
                | "width"
        ),
        "square" => matches!(key, "width" | "interior-color" | "interiorcolor"),
        "circle" => matches!(key, "width" | "interior-color" | "interiorcolor"),
        "line" => matches!(
            key,
            "start" | "end" | "head" | "tail" | "width" | "interior-color" | "interiorcolor"
        ),
        "polygon" | "polyline" => matches!(
            key,
            "vertices"
                | "_vertices"
                | "width"
                | "interior-color"
                | "interiorcolor"
                | "head"
                | "tail"
        ),
        "ink" => matches!(key, "_inklist" | "width"),
        "stamp" => matches!(key, "icon" | "imagedata"),
        "link" => matches!(key, "uri" | "dest" | "highlight" | "coords" | "width"),
        "caret" => matches!(key, "symbol" | "fringe"),
        "popup" => matches!(key, "open" | "parent"),
        _ => false,
    }
}
/// 边框属性（`style`、`dashes`）只对画线的注释类型有意义；其他类型上同名属性按扩展保留。
pub(super) fn supports_border(annotation_type: &str) -> bool {
    matches!(
        annotation_type,
        "freetext" | "square" | "circle" | "line" | "polygon" | "polyline" | "ink" | "link"
    )
}

// `justification` 属性转成 PDF 的对齐值：`left` 是 0，`center`（也认 `centered`）是 1，`right` 是 2。不分大小写。
pub(super) fn justification_align(value: &str) -> Option<i32> {
    match value.trim().to_ascii_lowercase().as_str() {
        "left" => Some(0),
        "center" | "centered" => Some(1),
        "right" => Some(2),
        _ => None,
    }
}
