//! 解析 XFDF 的选项和诊断信息。
//!
//! - `XfdfParseOptions`：资源上限、兼容还是严格、页码基数
//! - `XfdfParseMode`、`LinkPageNumbering`：两个选项的取值
//! - `XfdfDiagnostic` 等几个类型：解析过程中记下的问题；`XfdfParseReport` 是文档加诊断信息

use super::*;

/// 解析 XFDF 时遇到问题的处理方式。
///
/// 默认是兼容模式：能保留的都保留，问题记进诊断信息，继续往下解析。
/// 严格模式适合要求“数据必须干净”的场合。只要出现一条警告级的诊断信息，整个解析就失败。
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
    /// 兼容模式：警告级的诊断信息只是记录下来，解析继续。默认值。
    #[default]
    Compatible,
    /// 严格模式：遇到第一条警告级的诊断信息就返回错误。
    Strict,
}

/// 页内跳转目的地 `Page` 属性的页码基数。
///
/// 内部模型（[`LinkTarget::Page`]）始终是从 0 开始的页索引。所以这个选项只影响**读取**。
/// 导出 XFDF 时一律从 1 起算，和 WebViewer 的写法一致。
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
    pub(super) fn page_to_index(self, page: usize) -> Option<usize> {
        match self {
            Self::OneBased => page.checked_sub(1),
            Self::ZeroBased => Some(page),
        }
    }

    // 模型里的页索引转成 XFDF 属性里的页码。
    pub(super) fn index_to_page(self, page: usize) -> usize {
        match self {
            Self::OneBased => page + 1,
            Self::ZeroBased => page,
        }
    }
}

/// 解析 XFDF 时的选项：资源上限、兼容策略和页码基数。
///
/// 默认值对绝大多数文件够用。多数时候只要改一两项：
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

/// 诊断信息的严重级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XfdfDiagnosticSeverity {
    /// 只是说明：库里保留了一段扩展数据。严格模式下也不会因为这类诊断信息失败。
    Info,
    /// 警告：有数据被改写、忽略，或者没能转换。严格模式下遇到它就失败。
    Warning,
}

/// 诊断信息的类别，方便程序按类处理（比如只挑出某几类提示）。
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
    /// 遇到还没实现的注释类型。例如 redact、fileattachment、sound。表单控件 widget 也算。
    /// 或者一条注释的数据有问题，建不成模型。例如链接同时写了两个目标。
    /// 两种情况下原始 XML 都保存在 [`XfdfDocument::unsupported_annotations`] 里，不导出 PDF。
    UnsupportedAnnotation,
    /// 一段扩展数据原样保留了下来（Info 级）。
    PreservedExtension,
    /// 某种结构库不支持，没有转换（例如表单区域里不认识的元素）。
    UnsupportedStructure,
}

/// 解析过程中的一条诊断信息：出了什么问题、在哪里。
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

/// 解析结果：文档本身，加上解析过程中产生的诊断信息。
///
/// 兼容模式下，有诊断信息不代表失败。能读的数据都在 [`document`](Self::document) 里。
/// 诊断信息只说明哪些地方被改写、忽略，或者保留成了扩展。要不要提示用户，由调用方决定。
#[derive(Debug, Clone)]
pub struct XfdfParseReport {
    /// 解析出来的文档。
    pub document: XfdfDocument,
    /// 解析过程中的诊断信息，按出现的先后排列。
    pub diagnostics: Vec<XfdfDiagnostic>,
}
