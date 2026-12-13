//! 这个文件专门负责“XFDF/XML 和 Rust 对象之间来回转换”。
//!
//! 你可以把它理解成项目里的“翻译层”：
//! - 一边负责把 XFDF/XML 读成 Rust 结构
//! - 另一边负责把 Rust 结构再写回 XFDF/XML
//!
//! 它不负责真正操作 PDF，那部分在 `pdf.rs`。
//! 它更像是在做：
//! “把外部文件格式，变成程序内部好处理的数据；
//!  再把内部数据重新变回标准交换格式。”
//!
//! 如果你第一次看这个文件，建议顺序是：
//! 1. 先看 [`XfdfDocument`]，知道最终会得到什么对象
//! 2. 再看 [`XfdfDocument::parse`]，理解 XFDF 是怎么读进来的
//! 3. 最后看 [`XfdfDocument::to_xfdf_string`]，理解对象是怎么再写回 XML 的

use crate::annotation::*;
use crate::error::{PdfXmlError, Result};
use log::warn;
use once_cell::sync::Lazy;
use regex::Regex;

mod parser;

/// XFDF 文档的 XML 命名空间：`http://ns.adobe.com/xfdf/`。
///
/// 导出时总是写上它；解析时根元素不带这个声明也能读（按历史兼容格式处理，并给一条提示）。
/// 手工拼 XFDF 字符串时可以直接用这个常量。
pub const XFDF_NAMESPACE: &str = "http://ns.adobe.com/xfdf/";
use std::collections::HashMap;

// 正则表达式缓存 - 用于富文本解析
static HTML_BREAKS_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<\s*br\s*/?\s*>").unwrap());

static HTML_BLOCKS_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)</\s*(p|div|li|tr|h[1-6])\s*>").unwrap());

static HTML_TAGS_PATTERN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<[^>]+>").unwrap());

/// 把 `&#x8FD8;` / `&#24584;` 这类数字字符引用还原成真实字符。
fn decode_numeric_entities(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("&#") {
        result.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let Some(end) = tail.find(';') else {
            // 没有分号，说明不是字符引用，原样保留。
            result.push_str("&#");
            rest = tail;
            continue;
        };

        let entity = &tail[..end];
        let parsed = if let Some(hex) = entity.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            entity.parse::<u32>().ok()
        };

        match parsed.and_then(char::from_u32) {
            Some(character) => {
                result.push(character);
                rest = &tail[end + 1..];
            }
            None => {
                result.push_str("&#");
                rest = tail;
            }
        }
    }

    result.push_str(rest);
    result
}

// 从富文本里提取纯文本，用在注释只有富文本、没有正文的场合。
// 换行标签和块级标签的结束标签变成换行，其余标签去掉，再解码实体；每行里的连续空白压成一个空格。
fn extract_plain_text_from_richtext(input: &str) -> String {
    // 有些 XFDF 会把内容放在富文本里，里面带 HTML 标签。
    // 这里尽量保留换行/段落语义，再做基础实体解码。
    let normalized_breaks = HTML_BREAKS_PATTERN.replace_all(input, "\n").to_string();
    let normalized_blocks = HTML_BLOCKS_PATTERN
        .replace_all(&normalized_breaks, "\n")
        .to_string();
    let no_tags = HTML_TAGS_PATTERN
        .replace_all(&normalized_blocks, "")
        .to_string();
    let decoded = decode_numeric_entities(&no_tags)
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");

    // 上游工具可能把换行写成字面 `\n`；先还原成真实换行再按行整理。
    let decoded = parser::decode_escaped_text(&decoded).unwrap_or(decoded);

    decoded
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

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

// PDF 的对齐值转成写回 XFDF 的 `justification` 值。左对齐是默认值，返回 `None` 表示这个属性不用写。
fn align_justification(align: i32) -> Option<&'static str> {
    match align {
        1 => Some("centered"),
        2 => Some("right"),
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

/// 解析 XFDF 时遇到问题的处理方式。
///
/// 默认是兼容模式：能保留的都保留，问题记进诊断，继续往下解析。
/// 严格模式适合要求“数据必须干净”的场合：只要出现一条警告级的诊断，整个解析就失败。
///
/// 两种模式下，畸形 XML（没闭合、重复属性等）都会直接报错，不会“尽量读出来”。
///
/// ```
/// use pdfxml::{XfdfDocument, XfdfParseMode, XfdfParseOptions};
///
/// // 这条链接没有写目标
/// let xml = r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
///   <link page="0" rect="0,0,10,10"/>
/// </annots></xfdf>"#;
///
/// // 兼容模式：读得出来，并带一条警告
/// let compatible = XfdfDocument::parse_with_report(xml).unwrap();
/// assert_eq!(compatible.document.annotations.len(), 1);
/// assert!(!compatible.diagnostics.is_empty());
///
/// // 严格模式：直接失败
/// let strict = XfdfParseOptions { mode: XfdfParseMode::Strict, ..Default::default() };
/// assert!(XfdfDocument::parse_with_options(xml, &strict).is_err());
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum XfdfParseMode {
    /// 兼容模式：警告级的诊断只是记录下来，解析继续。默认值。
    #[default]
    Compatible,
    /// 严格模式：遇到第一条警告级的诊断就返回错误。
    Strict,
}

/// 页内跳转目的地 `Page` 属性的页码基数。
///
/// 内部模型（[`LinkTarget::Page`]）始终是从 0 开始的页索引，所以这个选项只影响**读取**：
/// 导出 XFDF 时一律按从 1 起算写出，和 WebViewer 的写法一致。
///
/// 默认从 1 起算，和 Apryse WebViewer 一致；pdfxml 0.1.x 是从 0 起算。
/// 只有读 0.1.x 版写出的 XFDF，或者确认来源就是从 0 起算时，才需要换成从 0 起算。
///
/// ```
/// use pdfxml::{Annotation, LinkPageNumbering, LinkTarget, XfdfDocument, XfdfParseOptions};
///
/// let xml = r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
///   <link page="0" rect="0,0,10,10"><OnActivation><Action Trigger="U"><GoTo>
///     <Dest><XYZ Page="1"/></Dest>
///   </GoTo></Action></OnActivation></link>
/// </annots></xfdf>"#;
///
/// let page_of = |numbering| {
///     let options = XfdfParseOptions { link_page_numbering: numbering, ..Default::default() };
///     let report = XfdfDocument::parse_with_options(xml, &options).unwrap();
///     match &report.document.annotations[0] {
///         Annotation::Link(link) => match &link.target {
///             Some(LinkTarget::Page { page, .. }) => Some(*page),
///             _ => None,
///         },
///         _ => None,
///     }
/// };
///
/// // 默认（WebViewer 的写法）：Page="1" 是第一页
/// assert_eq!(page_of(LinkPageNumbering::OneBased), Some(0));
/// // 0.1.x 的写法：Page="0" 才是第一页，所以 Page="1" 是第二页
/// assert_eq!(page_of(LinkPageNumbering::ZeroBased), Some(1));
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LinkPageNumbering {
    /// `Page="1"` 是第一页。Apryse WebViewer 按这种方式读写。
    #[default]
    OneBased,
    /// `Page="0"` 是第一页。pdfxml 0.1.x 的历史行为。
    ZeroBased,
}

impl LinkPageNumbering {
    // XFDF 属性里的页码转成模型里的页索引。从 1 起算时 `Page="0"` 不合法，返回 `None`。
    fn page_to_index(self, page: usize) -> Option<usize> {
        match self {
            Self::OneBased => page.checked_sub(1),
            Self::ZeroBased => Some(page),
        }
    }

    // 模型里的页索引转成 XFDF 属性里的页码。
    fn index_to_page(self, page: usize) -> usize {
        match self {
            Self::OneBased => page + 1,
            Self::ZeroBased => page,
        }
    }
}

/// 解析 XFDF 时的选项：资源上限、兼容策略和页码基数。
///
/// 默认值对绝大多数文件够用。通常只需要改其中一两项，其余保持默认：
///
/// ```
/// use pdfxml::{LinkPageNumbering, XfdfParseMode, XfdfParseOptions};
///
/// let options = XfdfParseOptions {
///     mode: XfdfParseMode::Strict,
///     link_page_numbering: LinkPageNumbering::ZeroBased,
///     ..Default::default()
/// };
/// assert_eq!(options.max_input_bytes, 64 * 1024 * 1024);
/// ```
///
/// 这些上限只管解析 XFDF 这一步；读 PDF、解码图片不在这里限制。
#[derive(Debug, Clone)]
pub struct XfdfParseOptions {
    /// 兼容模式还是严格模式，默认兼容模式。见 [`XfdfParseMode`]。
    pub mode: XfdfParseMode,
    /// 输入的最大字节数，默认 64 MiB。从文件加载时超过这个数直接报错，不会先把整个文件读进内存。
    pub max_input_bytes: usize,
    /// XML 嵌套的最大深度，默认 128。
    pub max_depth: usize,
    /// XML 元素总数的上限，默认 250 000。
    pub max_nodes: usize,
    /// 注释条数的上限，默认 100 000。
    pub max_annotations: usize,
    /// 注释的 `page` 和链接目标页允许的最大页索引，默认 10 000。
    pub max_page_index: usize,
    /// 页内跳转目的地 `Page` 的页码基数，默认按 WebViewer 的规则从 1 起算。见 [`LinkPageNumbering`]。
    pub link_page_numbering: LinkPageNumbering,
}

impl Default for XfdfParseOptions {
    fn default() -> Self {
        Self {
            mode: XfdfParseMode::Compatible,
            max_input_bytes: 64 * 1024 * 1024,
            max_depth: 128,
            max_nodes: 250_000,
            max_annotations: 100_000,
            max_page_index: 10_000,
            link_page_numbering: LinkPageNumbering::OneBased,
        }
    }
}

/// 诊断的严重级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XfdfDiagnosticSeverity {
    /// 只是说明：库里保留了一段扩展数据。严格模式下也不会因为这类诊断失败。
    Info,
    /// 警告：有数据被改写、忽略，或者没能转换。严格模式下遇到它就失败。
    Warning,
}

/// 诊断的类别，方便程序按类处理（比如只挑出某几类提示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XfdfDiagnosticCode {
    /// 根元素缺少 XFDF 命名空间声明，已按历史兼容格式解析。
    MissingNamespace,
    /// 遇到历史版本的包装结构（例如 `f` 里包着 `fields`），已按新结构理解。
    LegacyStructure,
    /// 某个属性无效或互相矛盾：已改用默认值，或者忽略其中一个。
    InvalidAttribute,
    /// 缺少必需的属性，已改用默认值或留空。
    MissingAttribute,
    /// 遇到还没实现的注释类型（redact、fileattachment、sound、widget 等），
    /// 或者一条注释的数据有问题、建不成模型（例如链接同时写了两个目标）。
    /// 两种情况下原始 XML 都保存在 [`XfdfDocument::unsupported_annotations`] 里，不导出 PDF。
    UnsupportedAnnotation,
    /// 一段扩展数据原样保留了下来（Info 级）。
    PreservedExtension,
    /// 某种结构库不支持，没有转换（例如表单区域里不认识的元素）。
    UnsupportedStructure,
}

/// 解析过程中的一条诊断：出了什么问题、在哪里。
#[derive(Debug, Clone)]
pub struct XfdfDiagnostic {
    /// 严重级别。
    pub severity: XfdfDiagnosticSeverity,
    /// 类别。
    pub code: XfdfDiagnosticCode,
    /// 问题元素在输入里的起始字节偏移，可以用来定位到源文件。
    pub byte_offset: u64,
    /// 问题所在的元素名，例如 `link`、`field`。
    pub element: String,
    /// 问题元素的 `name` 属性；元素没有 `name` 时是 `None`。
    pub annotation_name: Option<String>,
    /// 给人看的说明。
    pub message: String,
}

/// 解析结果：文档本身，加上解析过程中产生的诊断。
///
/// 兼容模式下，有诊断不代表失败：能读的数据都在 [`document`](Self::document) 里，
/// 诊断只是说明哪些地方被改写、忽略或者保留成了扩展。要不要提示用户，由调用方决定。
#[derive(Debug, Clone)]
pub struct XfdfParseReport {
    /// 解析出来的文档。
    pub document: XfdfDocument,
    /// 解析过程中的诊断，按出现的先后排列。
    pub diagnostics: Vec<XfdfDiagnostic>,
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

// 转义 XML 文本节点里的 `&`、`<`、`>`。
fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// 转义 XML 属性值：在文本转义的基础上，再把两种引号也转义掉。
fn escape_xml_attr(value: &str) -> String {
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
fn write_field(xml: &mut String, field: &XfdfField, indent: usize) {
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
                && (!XfdfDocument::is_known_attr(annotation_type, key)
                    || !XfdfDocument::is_consumed(annotation_type, key, value))
        })
        .collect::<Vec<_>>();
    extra.sort_by(|a, b| a.0.cmp(b.0));
    for (key, value) in extra {
        attrs.push((key.clone(), value.clone()));
    }
}

// 把属性列表写成 ` key="value" key="value"`，开头带一个空格，可以直接接在标签名后面。
fn attrs_to_string(attrs: &[(String, String)]) -> String {
    attrs
        .iter()
        .map(|(key, value)| format!(" {}=\"{}\"", key, escape_xml_attr(value)))
        .collect::<String>()
}

/// `nested_popup`：由 [`to_xfdf_string`](XfdfDocument::to_xfdf_string) 决定嵌进来的弹窗。
fn annotation_to_xfdf_element(
    annotation: &Annotation,
    nested: Option<&Annotation>,
) -> Result<String> {
    let annotation_type = annotation.annotation_type().to_ascii_lowercase();
    let (tag, attrs, contents) = match annotation {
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
        Annotation::Highlight(highlight) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &highlight.base, &annotation_type);
            if let Some(coords) = &highlight.coords {
                attrs.push(("coords".to_string(), coords.clone()));
            }
            ("highlight", attrs, highlight.base.contents.clone())
        }
        Annotation::Underline(underline) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &underline.base, &annotation_type);
            if let Some(coords) = &underline.coords {
                attrs.push(("coords".to_string(), coords.clone()));
            }
            ("underline", attrs, underline.base.contents.clone())
        }
        Annotation::StrikeOut(strikeout) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &strikeout.base, &annotation_type);
            if let Some(coords) = &strikeout.coords {
                attrs.push(("coords".to_string(), coords.clone()));
            }
            ("strikeout", attrs, strikeout.base.contents.clone())
        }
        Annotation::Squiggly(squiggly) => {
            let mut attrs = Vec::new();
            push_base_attrs(&mut attrs, &squiggly.base, &annotation_type);
            if let Some(coords) = &squiggly.coords {
                attrs.push(("coords".to_string(), coords.clone()));
            }
            ("squiggly", attrs, squiggly.base.contents.clone())
        }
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
    };

    let mut children = String::new();
    if let Some(contents) = contents {
        children.push_str(&format!(
            "      <contents>{}</contents>\n",
            escape_xml_text(&contents)
        ));
    }
    if let Some(rich) = annotation.base().extra.get("contents-richtext") {
        let wrapped = format!("<fragment>{rich}</fragment>");
        let payload = if parser::read_xml(&wrapped, &XfdfParseOptions::default()).is_ok() {
            rich.clone()
        } else {
            format!("<![CDATA[{}]]>", rich.replace("]]>", "]]]]><![CDATA[>"))
        };
        children.push_str(&format!(
            "      <contents-richtext>{payload}</contents-richtext>\n"
        ));
    }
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
    if let Some(Annotation::Popup(popup)) = nested {
        children.push_str(&nested_popup(popup));
    }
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

    #[test]
    fn test_extract_plain_text_from_richtext_preserves_line_breaks() {
        let rich = "<body><p>Hello&nbsp;world</p><div>Second<br/>line &amp; more</div></body>";
        let text = extract_plain_text_from_richtext(rich);
        assert_eq!(text, "Hello world\nSecond\nline & more");
    }
}
