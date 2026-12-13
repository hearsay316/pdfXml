//! XFDF 文件和注释模型之间的转换。
//!
//! - [`XfdfDocument`] 是读进来的文档，也能再写成 XFDF。读入和写出的方法都在它上面
//! - `parser`：把 XFDF 读成模型
//! - `writer`：把模型写成 XFDF
//! - `options`：解析选项、诊断和页码基数
//! - `richtext`：富文本转纯文本
//!
//! 这两个方向都不碰 PDF。PDF 的读和写在 [`crate::pdf`]。

use crate::annotation::*;
use crate::error::{PdfXmlError, Result};
use log::warn;
use std::collections::HashMap;

mod options;
mod parser;
mod richtext;
mod writer;

pub use options::{
    LinkPageNumbering, XfdfDiagnostic, XfdfDiagnosticCode, XfdfDiagnosticSeverity, XfdfParseMode,
    XfdfParseOptions, XfdfParseReport,
};
// 子模块之间要互相用的函数，在这里导进来，子模块写 use super::* 就能拿到
use richtext::extract_plain_text_from_richtext;
use writer::{
    annotation_to_xfdf_element, attrs_to_string, escape_xml_attr, escape_xml_text, write_field,
};
// 写 PDF 时也要检查页内链接的目的地，所以这一项对整个库可见
pub(crate) use writer::validate_link_view;

/// XFDF 文档的 XML 命名空间：`http://ns.adobe.com/xfdf/`。
///
/// 导出时总是写上它；解析时根元素不带这个声明也能读（按历史兼容格式处理，并给一条提示）。
/// 手工拼 XFDF 字符串时可以直接用这个常量。
pub const XFDF_NAMESPACE: &str = "http://ns.adobe.com/xfdf/";

/// 一份解析好的 XFDF 文档。
///
/// 它里面通常会包含：
/// - 注释列表，这是最主要的内容
/// - 表单字段
/// - 文档级的信息：引用的 PDF、文档标识、根元素上的其他属性
///
/// 解析时读不进去的东西不会悄悄丢掉：还没实现的注释类型和文档级扩展原样留在
/// [`unsupported_annotations`](Self::unsupported_annotations) 和 [`extensions`](Self::extensions) 里，
/// 导出 XFDF 时会写回去。它们不会写进 PDF，可以用 [`pdf_conversion_warnings`](Self::pdf_conversion_warnings) 查出来。
///
/// 可以解析得到，也可以手工构造；两种来源都能导出 PDF 和 XFDF。
#[derive(Debug, Clone, Default)]
pub struct XfdfDocument {
    /// 根元素上的默认命名空间声明。只有等于 [`XFDF_NAMESPACE`] 时才能导出。
    pub xmlns: Option<String>,

    /// 表单字段（`<fields>`）。只在 XFDF 往返时保留，导出 PDF 不会填写表单。
    pub fields: Vec<XfdfField>,

    /// 注释列表，顺序和文档里的一致。弹窗也在里面，它靠 [`PopupAnnotation::parent_name`] 指向父注释。
    pub annotations: Vec<Annotation>,

    /// 根元素上除 `xmlns` 以外的属性，例如 `xml:space`。
    pub metadata: HashMap<String, String>,

    /// 标准 `<f href="..."/>` 文档引用：这份 XFDF 对应的是哪个 PDF。只是保存路径，解析时不会打开它。
    pub file_reference: Option<String>,
    /// `<ids>` 里的文档标识。只在 XFDF 往返时保留，不会改写 PDF 的标识。
    pub ids: Option<XfdfIds>,
    /// 没法转成 [`Annotation`] 的注释的原始 XML（例如还没实现的 redact、fileattachment、sound）。
    /// 只用于 XFDF 往返，不导出 PDF。
    pub unsupported_annotations: Vec<String>,
    /// 文档级的未知元素或扩展的原始 XML，只用于 XFDF 往返，不导出 PDF。
    pub extensions: Vec<String>,
    /// 命令格式 `<delete><id page="N">name</id></delete>` 里列出的注释名。
    /// 只是收集起来供调用方处理；导出 PDF 时不会删除任何注释。
    pub deleted_annotation_ids: Vec<String>,
}

/// XFDF 里的一个表单字段（`<field name="...">`），可以有多个值，也可以嵌套子字段。
///
/// 库只原样保存字段数据，让 XFDF 能原样往返；**不会**填写或导出 PDF 的表单（AcroForm）。
#[derive(Debug, Clone, Default)]
pub struct XfdfField {
    /// 字段名（`name` 属性）。缺少 `name` 时是空字符串。
    #[allow(dead_code)]
    pub name: String,
    /// 第一个值（`<value>`）。`None`（没有这个元素）和 `Some("")`（有，但是空的）含义不同。
    pub value: Option<String>,
    /// 同一字段的第二个及后续 `<value>`，用于多选表单。
    pub additional_values: Vec<String>,
    /// 嵌套的子字段（`<field>` 里的 `<field>`）。
    pub children: Vec<XfdfField>,
}

/// 坐标数字的统一写法。
///
/// 从 PDF 读回的坐标多是 32 位浮点数（`75.62670135498047`），这样的值按最短的 32 位写法输出（`75.6267`）；
/// 其余值保持 64 位精度，不会为了好看而截断。
pub(crate) fn format_number(value: f64) -> String {
    if value.is_finite() {
        let single = value as f32;
        if single.is_finite() && single as f64 == value {
            return single.to_string();
        }
    }
    value.to_string()
}

/// `extra` 里由程序自己记的内部标记：不是输入里的扩展，不导出，也不算“未映射的扩展”。
/// 输入里不认识的属性和子元素（`_xml:N`、任意属性名）才是扩展。
fn is_internal_extra_key(key: &str) -> bool {
    key == "contents-richtext" || key == "_width-explicit"
}

/// XFDF 顶点列表的规范形式：空格分隔的 `x,y` 对。输入的分隔符可以是空格或分号。
pub(crate) fn normalize_vertices(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let numbers: Vec<f64> = value
        .split(|c: char| c == ';' || c.is_whitespace())
        .flat_map(|pair| pair.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<f64>())
        .collect::<std::result::Result<_, _>>()
        .ok()?;
    if numbers.len() < 4
        || !numbers.len().is_multiple_of(2)
        || numbers.iter().any(|n| !n.is_finite())
    {
        return None;
    }
    Some(
        numbers
            .chunks(2)
            .map(|pair| format!("{},{}", format_number(pair[0]), format_number(pair[1])))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

// `justification` 属性转成 PDF 的对齐值：`left` 是 0，`center`（也认 `centered`）是 1，`right` 是 2。不分大小写。
fn justification_align(value: &str) -> Option<i32> {
    match value.trim().to_ascii_lowercase().as_str() {
        "left" => Some(0),
        "center" | "centered" => Some(1),
        "right" => Some(2),
        _ => None,
    }
}

/// `<ids>` 里的文档标识：这份 XFDF 是基于哪个版本的 PDF 做的。
///
/// 只在 XFDF 往返时保留；库不会用它去改写 PDF 的文档标识。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XfdfIds {
    /// 原始文档的标识（`original` 属性）。
    pub original: Option<String>,
    /// 修改后文档的标识（`modified` 属性）。
    pub modified: Option<String>,
}

impl XfdfField {
    /// 按顺序遍历这个字段的全部值：先是第一个值，再接后续的值。没有值时不产生任何元素。
    pub fn values(&self) -> impl Iterator<Item = &str> {
        self.value
            .iter()
            .chain(self.additional_values.iter())
            .map(String::as_str)
    }
}

impl XfdfDocument {
    /// 解析 XFDF/XML 字符串，得到统一的文档对象。
    ///
    /// 这是 `parse_with_report` 的简便写法：用默认（兼容）选项解析，只返回文档。
    /// 解析中产生的警告只会写进日志（`log` 的 warn 级别），不会返回给调用方。
    /// 需要在界面上展示“哪些数据被改写或忽略”时，请改用 [`parse_with_report`](Self::parse_with_report)。
    ///
    /// 只有畸形 XML、根元素不是 `xfdf`、超出资源上限这类问题才会返回错误。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::XfdfDocument;
    ///
    /// let xml = r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#;
    ///
    /// let doc = XfdfDocument::parse(xml)?;
    /// assert_eq!(doc.annotations.len(), 1);
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn parse(xml_str: &str) -> Result<Self> {
        let report = Self::parse_with_report(xml_str)?;
        for diagnostic in &report.diagnostics {
            if diagnostic.severity == XfdfDiagnosticSeverity::Warning {
                warn!(
                    "XFDF {:?} at byte {}: {}",
                    diagnostic.code, diagnostic.byte_offset, diagnostic.message
                );
            }
        }
        Ok(report.document)
    }

    /// 用默认（兼容）选项解析，并把解析过程中产生的诊断一起返回。
    ///
    /// 诊断不代表失败：文档里的数据都可以照常使用，诊断只是说明哪些地方被改写、忽略或者保留成了扩展。
    /// 需要自定义选项（严格模式、资源上限、页码基数）时用 [`parse_with_options`](Self::parse_with_options)。
    ///
    /// ```
    /// use pdfxml::{XfdfDocument, XfdfDiagnosticCode};
    ///
    /// let report = XfdfDocument::parse_with_report(
    ///     r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots><fileattachment page="0" rect="0,0,20,20"/></annots></xfdf>"#,
    /// )?;
    /// assert!(report.document.annotations.is_empty());
    /// assert_eq!(report.document.unsupported_annotations.len(), 1);
    /// assert_eq!(report.diagnostics[0].code, XfdfDiagnosticCode::UnsupportedAnnotation);
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn parse_with_report(xml_str: &str) -> Result<XfdfParseReport> {
        Self::parse_with_options(xml_str, &XfdfParseOptions::default())
    }

    /// 按给定的选项解析，并把诊断一起返回。
    ///
    /// 严格模式下，遇到第一条警告级的诊断就返回 [`InvalidXfdfFormat`](PdfXmlError::InvalidXfdfFormat)，
    /// 错误信息里有诊断类别、元素名和字节偏移。兼容模式下同样的输入会成功返回，诊断在 [`report.diagnostics`](XfdfParseReport::diagnostics) 里。
    ///
    /// 输入只接受 UTF-8 字符串。XML 声明里写了别的编码会报错，需要调用方先转成 UTF-8。
    /// 不允许 DTD 和外部实体，库不会去访问任何外部地址。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::{XfdfDocument, XfdfParseMode, XfdfParseOptions};
    ///
    /// let xml = r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
    ///   <link page="0" rect="0,0,10,10"/>
    /// </annots></xfdf>"#;
    /// let strict = XfdfParseOptions { mode: XfdfParseMode::Strict, ..Default::default() };
    ///
    /// let error = XfdfDocument::parse_with_options(xml, &strict).unwrap_err();
    /// assert!(error.to_string().contains("link"));
    /// ```
    pub fn parse_with_options(
        xml_str: &str,
        options: &XfdfParseOptions,
    ) -> Result<XfdfParseReport> {
        parser::parse(xml_str, options)
    }

    /// 根据标签名判断：它是不是我们支持的注释类型。
    ///
    /// 比如 `text`、`highlight`、`square`、`polyline` 都算。
    /// 如果不是这里列出的标签，解析器就不会把它当成注释对象来构建。
    fn is_annotation_tag(tag: &str) -> bool {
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

    /// 把“注释类型 + 属性字典 + 文本内容”组装成真正的 `Annotation`。
    ///
    /// 可以把它理解成解析阶段的“最后一道装配工序”。
    /// 前面的 `parse` 负责把 XML 里的字符串先收集起来，
    /// 这里再根据标签类型决定应该创建哪一种注释结构体。
    fn build_annotation(
        annotation_type: &str,
        attrs: &HashMap<String, String>,
        content: &str,
    ) -> Result<Annotation> {
        let base = Self::build_base(annotation_type, attrs, content)?;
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
                // 处理 inklist 数据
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
                highlight_mode: parser::highlight_mode(attrs.get("highlight").map(String::as_str))?,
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

    /// 构建注释对象（包含子元素数据）
    fn build_annotation_with_children(
        annotation_type: &str,
        attrs: &HashMap<String, String>,
        content: &str,
    ) -> Result<Annotation> {
        // 直接复用 build_annotation，因为子元素数据已经通过 _inklist 等特殊 key 传入 attrs
        Self::build_annotation(annotation_type, attrs, content)
    }
    /// 把“零散的字符串属性”整理成统一的基础字段。
    /// 例如 page、rect、title、color 这些，
    /// 不管最终是 Text 还是 Highlight，都会先经过这里。
    fn build_base(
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
                .and_then(|v| parser::parse_flags(v))
                .unwrap_or_default(),
            intent: attrs.get("intent").or_else(|| attrs.get("IT")).cloned(),
            border_style: Self::supports_border(annotation_type)
                .then(|| {
                    attrs
                        .get("style")
                        .or_else(|| attrs.get("border-style"))
                        .and_then(|v| BorderStyle::from_name(v))
                })
                .flatten(),
            dashes: Self::supports_border(annotation_type)
                .then(|| attrs.get("dashes").and_then(|v| parser::parse_dashes(v)))
                .flatten(),
            extra: attrs
                .iter()
                .filter(|(k, v)| {
                    !Self::is_known_attr(annotation_type, k)
                        || !Self::is_consumed(annotation_type, k, v)
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
    }

    /// 属性名属于这个类型，但取值不认识时留在 `extra` 里，不丢。
    fn is_consumed(annotation_type: &str, key: &str, value: &str) -> bool {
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
    fn is_known_attr(annotation_type: &str, key: &str) -> bool {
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
        if Self::supports_border(annotation_type)
            && matches!(key, "style" | "border-style" | "dashes")
        {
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
    fn supports_border(annotation_type: &str) -> bool {
        matches!(
            annotation_type,
            "freetext" | "square" | "circle" | "line" | "polygon" | "polyline" | "ink" | "link"
        )
    }

    /// 返回落在某一页上的全部注释，顺序和文档里的一致。`page` 是从 0 开始的页索引。
    ///
    /// 这一页没有注释（或者 `page` 超出范围）时返回空的 `Vec`。弹窗也算注释，按它自己的 `page` 归属。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::XfdfDocument;
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///     <text page="1" rect="100,650,250,680">World</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// assert_eq!(doc.get_annotations_for_page(0).len(), 1);
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn get_annotations_for_page(&self, page: usize) -> Vec<&Annotation> {
        self.annotations
            .iter()
            .filter(|a| a.page() == page)
            .collect()
    }

    /// 这份 XFDF 覆盖的页数：注释所在的最大的 `page` 加 1。没有任何注释时返回 `1`。
    ///
    /// 这是从注释里推算出来的，**不是**原 PDF 的真实页数（XFDF 里没有这个信息）：
    /// 只有第 5 页有一条注释的 XFDF，这里返回 `6`。链接的目标页不计入。
    ///
    /// 导出到新 PDF 时就按这个页数建空白页，所以导出前要确认它和你的预期一致。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::XfdfDocument;
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="2" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// assert_eq!(doc.total_pages(), 3);
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn total_pages(&self) -> usize {
        self.annotations
            .iter()
            .map(|a| a.page())
            .max()
            .map(|p| p.saturating_add(1))
            .unwrap_or(1)
    }
    /// 把当前文档重新序列化成 XFDF 字符串。
    ///
    /// 结果是带缩进的 UTF-8 文本，换行符固定为 `\n`。几条和输入可能不一样的地方：
    ///
    /// - 属性顺序、缩进和空白不保证和输入一致，不做逐字节往返。
    /// - 能在文档里找到父注释的弹窗会嵌到父注释里面（阅读器靠这种嵌套识别弹窗）；找不到的留在顶层。
    /// - 页内链接的 `Page` 一律按从 1 起算写出，见 [`LinkPageNumbering`]。
    /// - [`unsupported_annotations`](Self::unsupported_annotations) 和 [`extensions`](Self::extensions) 里的原始 XML 原样写回。
    /// - [`deleted_annotation_ids`](Self::deleted_annotation_ids) 不导出：输出的是普通 XFDF，不是增量命令格式。
    ///
    /// # 错误
    ///
    /// 返回错误的情况：根元素的命名空间不是 [`XFDF_NAMESPACE`]；页内链接的目的地参数无效
    /// （例如 FitR 缺少矩形参数）；文档大到超过默认的解析上限。写出之前库会把自己的输出重新读一遍，
    /// 读不回来同样返回错误，所以不会把坏 XML 交出去。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::XfdfDocument;
    ///
    /// let doc = XfdfDocument::parse(r#"<?xml version="1.0" encoding="UTF-8" ?>
    /// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
    ///   <annots>
    ///     <text page="0" rect="100,700,250,730">Hello</text>
    ///   </annots>
    /// </xfdf>"#)?;
    ///
    /// let xml = doc.to_xfdf_string()?;
    /// assert!(xml.contains("<xfdf"));
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn to_xfdf_string(&self) -> Result<String> {
        if self.xmlns.as_deref().is_some_and(|ns| ns != XFDF_NAMESPACE) {
            return Err(PdfXmlError::InvalidXfdfFormat(
                "不支持的 XFDF 命名空间".into(),
            ));
        }
        let mut root_attrs = vec![("xmlns".into(), XFDF_NAMESPACE.into())];
        let mut metadata = self
            .metadata
            .iter()
            .filter(|(k, _)| k.as_str() != "xmlns")
            .collect::<Vec<_>>();
        metadata.sort_by(|a, b| a.0.cmp(b.0));
        if !self.metadata.contains_key("xml:space") {
            root_attrs.push(("xml:space".into(), "preserve".into()));
        }
        root_attrs.extend(metadata.into_iter().map(|(k, v)| (k.clone(), v.clone())));
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<xfdf{}>\n",
            attrs_to_string(&root_attrs)
        );
        if let Some(href) = &self.file_reference {
            xml.push_str(&format!("  <f href=\"{}\"/>\n", escape_xml_attr(href)));
        }
        if let Some(ids) = &self.ids {
            let mut attrs = Vec::new();
            if let Some(original) = &ids.original {
                attrs.push(("original".into(), original.clone()));
            }
            if let Some(modified) = &ids.modified {
                attrs.push(("modified".into(), modified.clone()));
            }
            xml.push_str(&format!("  <ids{}/>\n", attrs_to_string(&attrs)));
        }
        if !self.fields.is_empty() {
            xml.push_str("  <fields>\n");
            for field in &self.fields {
                write_field(&mut xml, field, 4);
            }
            xml.push_str("  </fields>\n");
        }
        if !self.annotations.is_empty() || !self.unsupported_annotations.is_empty() {
            // 弹窗只作为父注释的子元素出现时才会被 WebViewer 这类阅读器识别；
            // 能在文档里找到父注释的弹窗嵌进去，找不到的留在顶层。
            let mut nested: HashMap<usize, &Annotation> = HashMap::new();
            let mut top_level = Vec::new();
            for (index, annotation) in self.annotations.iter().enumerate() {
                let parent = match annotation {
                    Annotation::Popup(p) => p.parent_name.as_ref().and_then(|parent| {
                        self.annotations.iter().position(|candidate| {
                            !matches!(candidate, Annotation::Popup(_))
                                && candidate.base().name.as_deref() == Some(parent.as_str())
                        })
                    }),
                    _ => None,
                };
                match parent {
                    Some(parent) if !nested.contains_key(&parent) => {
                        nested.insert(parent, annotation);
                    }
                    _ => top_level.push((index, annotation)),
                }
            }
            xml.push_str("  <annots>\n");
            for (index, annotation) in top_level {
                let popup = nested.get(&index).copied();
                xml.push_str(&annotation_to_xfdf_element(annotation, popup)?);
            }
            for raw in &self.unsupported_annotations {
                xml.push_str("    ");
                xml.push_str(raw);
                xml.push('\n');
            }
            xml.push_str("  </annots>\n");
        }
        for raw in &self.extensions {
            xml.push_str("  ");
            xml.push_str(raw);
            xml.push('\n');
        }
        xml.push_str("</xfdf>\n");
        parser::read_xml(&xml, &XfdfParseOptions::default())?;
        Ok(xml)
    }

    /// 列出把这份文档导出成 PDF 时会丢失或改变的内容，每条是一句给人看的说明。
    ///
    /// 只做检查，不修改文档，也不保证覆盖全部差异；没有可报的内容时返回空的 `Vec`。
    /// 适合在转换前展示给用户，例如“表单字段不会写进 PDF”。返回的是中文句子，不要拿来做程序判断。
    ///
    /// 会提示的情况：表单字段；未实现的注释类型（redact、fileattachment 等）；文档级扩展；
    /// 没有映射到 PDF 的扩展属性或子元素；命名目的地；富文本内容；bevelled / inset / underline 边框；
    /// FreeText 以外的 intent。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::XfdfDocument;
    ///
    /// let doc = XfdfDocument::parse(r#"<xfdf xmlns="http://ns.adobe.com/xfdf/">
    ///   <fields><field name="count"><value>1</value></field></fields>
    ///   <annots><square page="0" rect="0,0,100,100"/></annots>
    /// </xfdf>"#)?;
    ///
    /// let warnings = doc.pdf_conversion_warnings();
    /// assert_eq!(warnings.len(), 1);
    /// assert!(warnings[0].contains("表单字段"));
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn pdf_conversion_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        if !self.fields.is_empty() {
            warnings.push("表单字段仅支持 XFDF 往返；当前 PDF 注释导出不会填写 AcroForm".into());
        }
        if !self.unsupported_annotations.is_empty() {
            warnings.push(format!(
                "{} 条未实现的注释只保留在 XFDF 中，不写入 PDF",
                self.unsupported_annotations.len()
            ));
        }
        if !self.extensions.is_empty() {
            warnings.push("文档级 XML 扩展不写入 PDF".into());
        }
        if self.file_reference.is_some() || self.ids.is_some() {
            warnings.push("f/ids 仅用于 XFDF 文档引用，不会自动打开文档或改写 PDF 标识".into());
        }
        if self
            .annotations
            .iter()
            .any(|a| a.base().extra.keys().any(|k| !is_internal_extra_key(k)))
        {
            warnings.push("部分注释包含未映射的扩展属性/子元素：XFDF 保留不等于 PDF 保真".into());
        }
        if self.annotations.iter().any(|a| {
            matches!(
                a,
                Annotation::Link(LinkAnnotation {
                    target: Some(LinkTarget::Named { .. }),
                    ..
                })
            )
        }) {
            warnings.push(
                "命名目的地只保留名称引用：新 PDF 不创建名称树，合并时需目标 PDF 已有同名目的地"
                    .into(),
            );
        }
        if self
            .annotations
            .iter()
            .any(|a| a.base().extra.contains_key("contents-richtext"))
        {
            warnings.push("富文本 XML 会保留为 PDF RC，但当前外观流仍按纯文本绘制".into());
        }
        if self.annotations.iter().any(|a| {
            matches!(
                a.base().border_style,
                Some(BorderStyle::Bevelled | BorderStyle::Inset | BorderStyle::Underline)
            )
        }) {
            warnings.push("bevelled/inset/underline 边框写入 PDF BS；当前不生成这些样式的显式外观，由阅读器决定显示".into());
        }
        if self.annotations.iter().any(|a| {
            a.base().intent.as_deref().is_some_and(|i| {
                !matches!(i, "FreeText" | "FreeTextCallout" | "FreeTextTypeWriter")
            })
        }) {
            warnings.push(
                "Intent 名称会写入 PDF IT；不据此执行测量、云线或高亮型墨迹等专用绘制".into(),
            );
        }
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_xfdf() {
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>",
            "<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">",
            "  <annots>",
            "    <text subject=\"Test Comment\" page=\"0\" rect=\"100,600,300,650\"",
            "          title=\"Author\" date=\"D:20240101120000\" color=\"#FFFF00\">",
            "      This is a test comment",
            "    </text>",
            "  </annots>",
            "</xfdf>"
        );

        let doc = XfdfDocument::parse(xml).unwrap();
        assert_eq!(doc.annotations.len(), 1);

        match &doc.annotations[0] {
            Annotation::Text(text) => {
                assert_eq!(text.base.subject.as_deref(), Some("Test Comment"));
                assert_eq!(text.base.page, 0);
                assert_eq!(
                    text.base.contents.as_deref(),
                    Some("This is a test comment")
                );
            }
            _ => panic!("Expected Text annotation"),
        }
    }

    #[test]
    fn test_parse_multiple_annotations() {
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>",
            "<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">",
            "  <annots>",
            "    <highlight page=\"0\" rect=\"50,700,200,720\" color=\"#FFFF00\"/>",
            "    <underline page=\"1\" rect=\"50,500,150,520\"/>",
            "    <square page=\"0\" rect=\"300,400,450,550\" width=\"2\" color=\"#0000FF\"/>",
            "  </annots>",
            "</xfdf>"
        );

        let doc = XfdfDocument::parse(xml).unwrap();
        assert_eq!(doc.annotations.len(), 3);
        assert_eq!(doc.total_pages(), 2); // 页码 0 和 1
    }

    #[test]
    fn test_rect_parsing() {
        let rect = Rect::from_string("100,200,300,400").unwrap();
        assert!((rect.left - 100.0).abs() < f64::EPSILON);
        assert!((rect.bottom - 200.0).abs() < f64::EPSILON);
        assert!((rect.right - 300.0).abs() < f64::EPSILON);
        assert!((rect.top - 400.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_to_xfdf_string() {
        let doc = XfdfDocument {
            xmlns: Some("http://ns.adobe.com/xfdf/".to_string()),
            fields: Vec::new(),
            annotations: vec![Annotation::Text(TextAnnotation {
                base: AnnotationBase {
                    name: Some("annot-1".to_string()),
                    page: 0,
                    rect: Some(Rect {
                        left: 100.0,
                        bottom: 600.0,
                        right: 300.0,
                        top: 650.0,
                    }),
                    title: Some("Author".to_string()),
                    subject: Some("Test Comment".to_string()),
                    contents: Some("Hello <XFDF> & PDF".to_string()),
                    creation_date: None,
                    modification_date: Some("D:20240101120000".to_string()),
                    color: Some("#FFFF00".to_string()),
                    opacity: 1.0,
                    flags: 0,
                    intent: None,
                    border_style: None,
                    dashes: None,
                    extra: HashMap::new(),
                },
                open: false,
                icon_type: "Note".to_string(),
            })],
            metadata: HashMap::new(),
            ..XfdfDocument::default()
        };

        let xml = doc.to_xfdf_string().unwrap();
        assert!(xml.contains("<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">"));
        assert!(xml.contains("<annots>"));
        assert!(xml.contains("<contents>Hello &lt;XFDF&gt; &amp; PDF</contents>"));
        assert!(xml.contains("<text name=\"annot-1\" page=\"0\" rect=\"100,600,300,650\" title=\"Author\" subject=\"Test Comment\" date=\"D:20240101120000\" color=\"#FFFF00\" icon=\"Note\">"));
    }
}
