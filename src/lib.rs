//! `pdfxml` 是一个在 XFDF 注释和 PDF 注释之间做转换的 Rust 库。
//!
//! 它能做三件事：
//!
//! - 把 XFDF 读成 Rust 结构，也能再写回 XFDF。XFDF 是一种 XML 格式。Apryse WebViewer、
//!   Acrobat 等工具用它保存注释。
//! - 把 XFDF 里的注释写成 PDF 注释：导出到一个新 PDF，或者合并进已有的 PDF
//! - 把已有 PDF 里的注释读出来，转成 XFDF
//!
//! 常用的类型和函数都在库的根上，不用记模块路径。例如 [`XfdfDocument`]、[`Annotation`]、
//! [`PdfAnnotationExporter`]、[`PdfXmlError`]。
//!
//! # 快速上手
//!
//! 读一份 XFDF，写出带注释的 PDF，再从 PDF 读回来：
//!
//! ```
//! use pdfxml::PdfAnnotationExporter;
//! use pdfxml::XfdfDocument;
//!
//! let doc = XfdfDocument::parse(r##"<xfdf xmlns="http://ns.adobe.com/xfdf/">
//!   <annots>
//!     <highlight page="0" rect="100,700,300,720" color="#FFFF00">note</highlight>
//!     <square page="0" rect="100,500,300,650" width="2" color="#FF0000"/>
//!   </annots>
//! </xfdf>"##)?;
//! # let output = std::env::temp_dir().join(format!("pdfxml-quick-start-{}.pdf", std::process::id()));
//! # let output = output.as_path();
//!
//! // XFDF -> PDF（新建一个 PDF）
//! PdfAnnotationExporter::new().export_to_new_pdf(&doc, output)?;
//!
//! // PDF -> XFDF
//! let read_back = PdfAnnotationExporter::new().load_annotations_from_pdf(output)?;
//! assert_eq!(read_back.annotations.len(), 2);
//! let xfdf = read_back.to_xfdf_string()?;
//! # let _ = std::fs::remove_file(output);
//! # Ok::<(), pdfxml::PdfXmlError>(())
//! ```
//!
//! 从文件读见 [`load_xfdf_with_options`]。往已有 PDF 里合并见 [`export_annotations`]。
//! 查看诊断信息见 [`XfdfDocument::parse_with_report`]。
//!
//! # 支持的注释类型
//!
//! 支持的注释类型，括号里是 XFDF 里的元素名。便签（`text`），四类标记（`highlight`、`underline`、
//! `strikeout`、`squiggly`）。自由文本（`freetext`），方框和圆（`square`、`circle`），直线（`line`）。
//! 多边形和折线（`polygon`、`polyline`），墨迹（`ink`），图章（`stamp`）。插入符（`caret`），
//! 链接（`link`）和弹窗（`popup`）。
//!
//! 还没实现的类型有四个：`redact`、`fileattachment`、`sound`、表单控件 `widget`。读 XFDF 时，
//! 它们的 XML 原样保留。写回 XFDF 时不丢，但不会写进 PDF。表单字段（`<fields>`）同样只做往返，
//! 不会填写 PDF 表单。转换成 PDF 之前可以用 [`XfdfDocument::pdf_conversion_warnings`]
//! 查一下会丢什么。
//!
//! # 几个约定
//!
//! - **页码从 0 开始。** XFDF 注释的 `page` 属性就是从 0 起算的，`page="0"` 是第一页。
//!   例外是页内链接目的地的 `Page` 属性。读取时默认从 1 起算，可以用 [`LinkPageNumbering`] 改。
//!   写出时固定从 1 起算，和 WebViewer 一致。
//! - **坐标是 PDF 磅，原点在页面左下角**，向右、向上为正。矩形写成 `left,bottom,right,top`，
//!   1 磅等于 1/72 英寸，A4 是 595 × 842 磅。
//! - **颜色写成 `#RRGGBB`**（`RRGGBB` 也行），保存在字符串字段里，用 [`Color::from_hex`] 解析。
//! - **带中文的自由文本**写进 PDF 时需要中文字体。库在 Windows、macOS、Linux 的常见位置查找。
//!   也可以用环境变量 `PDFXML_CJK_FONT` 指定字体文件。
//!
//! # 解析遇到问题时
//!
//! 默认是兼容模式。属性无效、缺少必需属性，这类问题不会让解析失败。数据按默认值处理，
//! 问题记在 [`XfdfDiagnostic`] 里返回。要求输入必须干净时，把 [`XfdfParseMode::Strict`] 打开，
//! 这样遇到第一个警告就返回错误。
//!
//! 读 PDF 时同理：不支持的注释类型不会让整个文件读不了，而是列在
//! [`PdfReadReport::skipped`] 里交给调用方。
//!
//! # 资源与安全
//!
//! - XML 解析不允许 DTD 和外部实体，库不会访问任何外部地址。
//! - XFDF 里引用的 PDF（`<f href="...">`）只是保存路径，库不会去打开它。
//! - 链接动作只转成数据：支持网页地址、页内跳转和命名目的地。JavaScript、Launch、
//!   远程动作既不会被识别，也不会被执行。
//! - 解析 XFDF 有默认的输入大小和数量上限，见 [`XfdfParseOptions`]。
//! - 解析和读取过程中的提示通过 [`log`] 输出。程序里没有接入日志实现时，看不到这些信息。
//!
//! # 兼容性
//!
//! 库的行为以 Apryse WebViewer 12.2.1 为对照。照着它的哪些规则做、已知的差异，
//! 记录在仓库里的 `docs/webviewer.md`；每种注释支持到什么程度见 `ANNOTATION_SUPPORT.md`；
//! 各项功能的用法和限制见 `SDK_GUIDE.md`。

#![warn(missing_docs)]

/// 注释数据结构模块。
///
/// 这里定义了文本注释、高亮、线条、图章等 Rust 类型。在代码里直接查看或修改注释内容时，
/// 用这里导出的类型。
pub mod annotation;

/// 统一错误类型模块。
///
/// 读取文件、解析 XML、处理 PDF 失败时，
/// 最后都会尽量统一收口到这里定义的错误类型。
pub mod error;

/// PDF 读写模块。
///
/// 这里放的是把注释真正写进 PDF、或者从 PDF 里读回注释的核心逻辑。
pub mod pdf;

/// XFDF/XML 解析模块。
///
/// 它负责两件事：把 XFDF 字符串读成 Rust 结构，把 Rust 结构写回 XFDF 字符串。
pub mod xfdf;

pub use annotation::*;
pub use error::{PdfXmlError, Result};
pub use pdf::{PdfAnnotationExporter, PdfReadReport, SkippedAnnotation};
pub use xfdf::{
    LinkPageNumbering, XfdfDiagnostic, XfdfDiagnosticCode, XfdfDiagnosticSeverity, XfdfDocument,
    XfdfField, XfdfIds, XfdfParseMode, XfdfParseOptions, XfdfParseReport, XFDF_NAMESPACE,
};

use std::fs;
use std::io::Read;
use std::path::Path;

/// 从磁盘读取一个 XFDF 文件，并解析成 [`XfdfDocument`]。
///
/// 相当于 [`load_xfdf_with_options`] 用默认（兼容）选项解析，只返回文档。
/// 文件大小上限是默认的 64 MiB。解析过程中的警告只写日志，不返回给调用方。
///
/// 文件必须是 UTF-8 编码。XFDF 里 `<f href>` 引用的 PDF 不会被打开。
///
/// # 示例
///
/// ```no_run
/// use pdfxml::load_xfdf;
///
/// let doc = load_xfdf("examples/sample.xfdf")?;
/// assert!(!doc.annotations.is_empty());
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub fn load_xfdf(path: impl AsRef<Path>) -> Result<XfdfDocument> {
    let report = load_xfdf_with_options(path, &XfdfParseOptions::default())?;
    for diagnostic in &report.diagnostics {
        if diagnostic.severity == XfdfDiagnosticSeverity::Warning {
            log::warn!(
                "XFDF {:?} at byte {}: {}",
                diagnostic.code,
                diagnostic.byte_offset,
                diagnostic.message
            );
        }
    }
    Ok(report.document)
}

/// 从磁盘读取 XFDF 文件并解析。可以自定义选项，并把解析过程中的诊断信息返回给调用方。
///
/// 和 [`load_xfdf`] 的区别：
///
/// - 可以改选项：严格模式、页内链接的页码基数、资源上限，见 [`XfdfParseOptions`]。
/// - 诊断信息会返回，不只是写日志。
/// - 文件大小按 [`max_input_bytes`](XfdfParseOptions::max_input_bytes) 限制，超限时在读完之前就报错，
///   不会把超大文件整个读进内存。
///
/// 文件必须是 UTF-8 编码。XFDF 里 `<f href>` 引用的 PDF、链接里的地址都不会被访问。
///
/// # 错误
///
/// - 文件打不开或读不了：[`PdfXmlError::PdfProcessing`]。
/// - 文件超过大小限制、不是 UTF-8、内容不符合 XFDF 的预期：[`PdfXmlError::InvalidXfdfFormat`]。
///   严格模式下出现警告级的诊断信息也是这一类。
/// - 不是合法的 XML：[`PdfXmlError::XmlParse`]。
///
/// # 示例
///
/// ```no_run
/// use pdfxml::{load_xfdf_with_options, XfdfDiagnosticSeverity, XfdfParseOptions};
///
/// let report = load_xfdf_with_options("annotations.xfdf", &XfdfParseOptions::default())?;
/// for diagnostic in report.diagnostics.iter().filter(|d| d.severity == XfdfDiagnosticSeverity::Warning) {
///     println!("第 {} 字节处：{}", diagnostic.byte_offset, diagnostic.message);
/// }
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub fn load_xfdf_with_options(
    path: impl AsRef<Path>,
    options: &XfdfParseOptions,
) -> Result<XfdfParseReport> {
    let file = fs::File::open(path)
        .map_err(|error| PdfXmlError::PdfProcessing(format!("读取 XFDF 文件失败: {error}")))?;
    let mut bytes = Vec::new();
    file.take((options.max_input_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| PdfXmlError::PdfProcessing(format!("读取 XFDF 文件失败: {error}")))?;
    if bytes.len() > options.max_input_bytes {
        return Err(PdfXmlError::InvalidXfdfFormat(format!(
            "XML 超过输入字节限制 {}",
            options.max_input_bytes
        )));
    }
    let content = String::from_utf8(bytes).map_err(|error| {
        PdfXmlError::InvalidXfdfFormat(format!("XFDF 必须是有效 UTF-8 文本: {error}"))
    })?;
    XfdfDocument::parse_with_options(&content, options)
}

/// 从 PDF 中读取注释，并转换成项目统一使用的 [`XfdfDocument`]。
///
/// 相当于 [`PdfAnnotationExporter::load_annotations_from_pdf`] 的简便写法：不支持的注释类型
/// 只写日志。需要把跳过了哪些告诉用户时，用 [`load_annotations_from_pdf_with_report`]。
///
/// # 示例
///
/// ```no_run
/// use pdfxml::load_annotations_from_pdf;
///
/// let doc = load_annotations_from_pdf("annotated.pdf")?;
/// println!("{}", doc.annotations.len());
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub fn load_annotations_from_pdf(path: impl AsRef<Path>) -> Result<XfdfDocument> {
    let mut exporter = PdfAnnotationExporter::new();
    exporter.load_annotations_from_pdf(path.as_ref())
}

/// 读 PDF 注释，并报告哪些注释被跳过及原因。
///
/// 遇到不支持的类型或读不了的字段时，不会悄悄丢掉。能读的注释照常返回。
/// 其余的列在 [`PdfReadReport::skipped`] 里，由调用方决定怎么提示。
///
/// # 示例
///
/// ```no_run
/// use pdfxml::load_annotations_from_pdf_with_report;
///
/// let report = load_annotations_from_pdf_with_report("annotated.pdf")?;
/// println!("读到 {} 条，跳过 {} 条", report.document.annotations.len(), report.skipped.len());
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub fn load_annotations_from_pdf_with_report(path: impl AsRef<Path>) -> Result<PdfReadReport> {
    let mut exporter = PdfAnnotationExporter::new();
    exporter.load_annotations_from_pdf_with_report(path.as_ref())
}

/// 把 PDF 里的注释直接导出成一个 XFDF 文件，相当于“读出注释”加“写出 XFDF”两步。
///
/// 读不了的注释会被跳过，只写日志。导出的 XFDF 里没有它们。
/// 原来的 PDF 不会被修改；`output_xfdf` 已有文件时会被覆盖。
///
/// # 示例
///
/// ```no_run
/// use pdfxml::export_pdf_annotations_to_xfdf;
///
/// export_pdf_annotations_to_xfdf("annotated.pdf", "exported.xfdf")?;
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub fn export_pdf_annotations_to_xfdf(
    input_pdf: impl AsRef<Path>,
    output_xfdf: impl AsRef<Path>,
) -> Result<()> {
    let xfdf_doc = load_annotations_from_pdf(input_pdf)?;
    let xml = xfdf_doc.to_xfdf_string()?;
    fs::write(output_xfdf, xml)
        .map_err(|e| PdfXmlError::PdfProcessing(format!("写入 XFDF 文件失败: {}", e)))?;
    Ok(())
}

/// 把已经解析好的注释导出成 PDF，不需要自己创建导出器。
///
/// 规则有两条：
/// - 给了 `target_pdf`：把注释合并进这个已有的 PDF，原文件不会被修改
/// - 没给 `target_pdf`：新建一个 PDF 来放这些注释
///
/// 两种方式分别见 [`PdfAnnotationExporter::export_to_existing_pdf`] 和
/// [`PdfAnnotationExporter::export_to_new_pdf`]。页面大小和出错条件也写在里面。要改页面大小，
/// 或者要重复使用导出器，直接用 [`PdfAnnotationExporter`]。
///
/// # 示例
///
/// ```no_run
/// use pdfxml::{export_annotations, XfdfDocument};
///
/// let doc = XfdfDocument::parse(r#"
/// <?xml version="1.0" encoding="UTF-8" ?>
/// <xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
///   <annots>
///     <text page="0" rect="100,700,250,730">Hello</text>
///   </annots>
/// </xfdf>
/// "#)?;
/// export_annotations(&doc, Option::<&str>::None, "output.pdf")?;
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub fn export_annotations(
    xfdf_doc: &XfdfDocument,
    target_pdf: Option<impl AsRef<Path>>,
    output_path: impl AsRef<Path>,
) -> Result<()> {
    let mut exporter = PdfAnnotationExporter::new();
    match target_pdf {
        Some(target_pdf) => {
            exporter.export_to_existing_pdf(xfdf_doc, target_pdf.as_ref(), output_path.as_ref())
        }
        None => exporter.export_to_new_pdf(xfdf_doc, output_path.as_ref()),
    }
}
