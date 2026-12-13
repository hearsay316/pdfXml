//! 在注释的模型和 PDF 之间转换：把注释写进 PDF，或者从 PDF 里把注释读出来。
//!
//! 对外的入口是 [`PdfAnnotationExporter`]。内部按方向分：
//!
//! - `write`：模型写成 PDF 的注释字典；`appearance`：给注释配上的外观，也就是 pdfxml 自己画的那张图
//! - `read`：把 PDF 里的注释读成模型
//! - `page`、`export`：页面和页面树；新建 PDF、追加到已有 PDF 两条流程
//! - `da`、`text`、`color`、`font`：默认外观串、文字编码、颜色、字体
//!
//! PDF 的输出是确定的：同样的输入，每次生成的文件逐字节相同。改这里的代码前后，
//! 用 `tools/output_baseline.py` 比对输出有没有变。

// 注释模型、错误类型和 XFDF 文档是每个子模块都要用的，在这里导进来，子模块用 use super::* 就能拿到。
use crate::annotation::*;
use crate::error::{PdfXmlError, Result};
use crate::xfdf::XfdfDocument;
use log::{debug, info, warn};
use lopdf;
use std::collections::{hash_map::Entry, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

mod appearance;
mod color;
mod da;
mod export;
mod font;
mod page;
mod read;
mod text;
mod write;
// 各个子模块之间要互相用的函数和类型，在这里导进来，子模块用 use super::* 就能拿到
use appearance::FreeTextRenderSpec;
use color::{color_close, color_hex};
use da::{
    apply_text_color_to_da, border_color_from_da, extract_fill_color_from_da,
    parse_alignment_from_style, parse_color_from_style, parse_font_resource_name_from_da,
    parse_font_size_from_da, parse_text_color_from_da_hex, replace_font_in_da,
};
use font::normalize_base_font_name;
use read::reader;
use text::{contains_chinese, decode_pdf_text_bytes, pdf_text_string};

// 把一句说明做成“PDF 处理”这一类的错误。
fn processing(message: impl Into<String>) -> PdfXmlError {
    PdfXmlError::PdfProcessing(message.into())
}

// 把坐标、线宽、颜色分量这样的数写成 PDF 里的数字对象。写法和 0.2.x 相同，`lopdf` 升级以后输出里的数字不用变：
// - 先按单精度取整，大约 7 位有效数字。计算带来的浮点误差不会写进文件；
// - 再用最短的十进制写法：`0.65` 不会写成 `0.6499999761581421`；
// - 整数写成整数（`40`），其余写成实数（`0.65`）。
pub(crate) fn number(value: impl Into<f64>) -> lopdf::Object {
    let rounded = value.into() as f32;
    // 32 位整数范围以内的整数写成整数。范围以外的写成实数，`lopdf` 会给它补上小数点。
    if rounded.fract() == 0.0 && rounded.abs() < 2_147_483_648.0 {
        return lopdf::Object::Integer(rounded as i64);
    }
    let shortest = rounded.to_string().parse::<f64>().unwrap_or(rounded as f64);
    lopdf::Object::Real(shortest)
}

/// 把注释写进 PDF、从 PDF 读出注释的类型。
///
/// 它能做三件事：
/// - 从 PDF 中读取注释
/// - 把 XFDF 注释导出到新的 PDF
/// - 把 XFDF 注释合并到现有 PDF
///
/// 创建它不需要任何参数，也不占文件句柄；一次调用结束后不保留状态，同一个实例可以反复使用。
/// 导出时涉及的页面大小只在 [`with_page_size`](Self::with_page_size) 里设置。
///
/// # 示例
///
/// 写出一个带注释的 PDF，再读回来：
///
/// ```
/// use pdfxml::{PdfAnnotationExporter, XfdfDocument};
///
/// let doc = XfdfDocument::parse(r##"<xfdf xmlns="http://ns.adobe.com/xfdf/">
///   <annots><square page="0" rect="100,600,300,750" color="#FF0000"/></annots>
/// </xfdf>"##)?;
/// # let output = std::env::temp_dir().join(format!("pdfxml-doctest-{}.pdf", std::process::id()));
/// # let output = output.as_path();
///
/// let mut exporter = PdfAnnotationExporter::new();
/// exporter.export_to_new_pdf(&doc, output)?;
///
/// let report = exporter.load_annotations_from_pdf_with_report(output)?;
/// assert_eq!(report.document.annotations.len(), 1);
/// assert!(report.skipped.is_empty());
/// # let _ = std::fs::remove_file(output);
/// # Ok::<(), pdfxml::PdfXmlError>(())
/// ```
pub struct PdfAnnotationExporter {
    // 默认页面大小。创建“新 PDF”时会用到它。
    // 目前默认值接近 A4（595 x 842 point）。
    page_size: (f64, f64),
    pending_link_destinations: Vec<(lopdf::ObjectId, usize)>,
}

/// 读 PDF 时被跳过的一条注释。
///
/// 跳过不代表整个文件读不了：其他注释照常返回，这里逐条列出没读进来的那些和原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedAnnotation {
    /// 这条注释所在的页，从 0 开始。
    pub page: usize,
    /// PDF 注释字典里的 `/Subtype`，读不到时是 `"未知"`。
    pub subtype: String,
    /// 注释名（`/NM`），只有类型不支持时才读。
    pub name: Option<String>,
    /// 跳过原因，一句给人看的中文说明。
    pub reason: String,
}

/// [`PdfAnnotationExporter::load_annotations_from_pdf_with_report`] 的结果。
#[derive(Debug, Clone)]
pub struct PdfReadReport {
    /// 读出来的注释在 [`annotations`](XfdfDocument::annotations) 里。页码已经换算成从 0 开始。
    pub document: XfdfDocument,
    /// 没读进来的注释，按在 PDF 里出现的顺序排列。全部读进来时是空的。
    pub skipped: Vec<SkippedAnnotation>,
}

impl Default for PdfAnnotationExporter {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfAnnotationExporter {
    /// 创建一个导出器，页面大小为 A4（595 × 842 磅）。
    ///
    /// 这个大小只用于导出器**自己新建**的页面；合并到已有 PDF 时，原有页面保持原来的大小。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let exporter = PdfAnnotationExporter::new();
    /// let _ = exporter;
    /// ```
    pub fn new() -> Self {
        Self {
            page_size: (595.0, 842.0),
            pending_link_destinations: Vec::new(),
        }
    }

    /// 创建一个自定义页面大小的导出器。单位是 PDF 磅：1 磅等于 1/72 英寸。Letter 是 616 × 792。
    ///
    /// 和 [`new`](Self::new) 一样，只影响导出器自己新建的页面。一种是导出到新 PDF 时的全部页面。
    /// 另一种是合并时补建的页面：XFDF 的页码超出了原 PDF 的页数。原 PDF 已有的页面不会被缩放或改写。
    ///
    /// # 示例
    ///
    /// ```
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let exporter = PdfAnnotationExporter::with_page_size(616.0, 792.0);
    /// let _ = exporter;
    /// ```
    pub fn with_page_size(width: f64, height: f64) -> Self {
        Self {
            page_size: (width, height),
            pending_link_destinations: Vec::new(),
        }
    }

    /// 从指定 PDF 中读取注释并转换为 [`XfdfDocument`]。读不了的注释只写日志；
    /// 需要把跳过的条目交给用户时用 [`Self::load_annotations_from_pdf_with_report`]。
    ///
    /// 只读注释：页面内容、表单字段都不转换。整个文件读进内存，原文件不会被修改。
    ///
    /// # 错误
    ///
    /// 文件打不开、PDF 结构读不了（例如页面对象或 `/Annots` 数组有问题）时返回错误。
    /// 单条注释有问题不算错误：那条被跳过，其余照常返回。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// let doc = exporter.load_annotations_from_pdf(std::path::Path::new("annotated.pdf"))?;
    /// println!("{}", doc.annotations.len());
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn load_annotations_from_pdf(&mut self, input_path: &Path) -> Result<XfdfDocument> {
        let report = self.load_annotations_from_pdf_with_report(input_path)?;
        // 这个方法不把跳过的条目交给调用方，所以每条写一条日志。
        // 带清单的那个方法不写，免得调用方提示一遍、日志里再有一遍。
        for skipped in &report.skipped {
            warn!(
                "跳过第 {} 页的一条注释: {}",
                skipped.page + 1,
                skipped.reason
            );
        }
        Ok(report.document)
    }

    /// 读 PDF 注释，同时返回被跳过的注释（页、类型、原因）。
    ///
    /// 和 [`load_annotations_from_pdf`](Self::load_annotations_from_pdf) 读的是同一批数据。
    /// 区别是把跳过的条目交给调用方。这样界面上能提示“有几条注释没有导入”。
    /// 表单控件（`Widget`）和不支持的类型（`FileAttachment`、`Redact` 等）都在 `skipped` 里。
    /// 这个方法不为跳过的注释写日志，怎么提示由调用方决定。
    ///
    /// 个别 PDF 把交叉引用表的关键字和第一行数据写在同一行，严格按规范读会失败；
    /// 库会在内存里兼容这种写法，不改动原文件，并写一条日志。
    ///
    /// # 示例
    ///
    /// ```no_run
    /// use pdfxml::PdfAnnotationExporter;
    ///
    /// let mut exporter = PdfAnnotationExporter::new();
    /// let report = exporter.load_annotations_from_pdf_with_report(std::path::Path::new("annotated.pdf"))?;
    /// for skipped in &report.skipped {
    ///     println!("第 {} 页的 {} 没有导入：{}", skipped.page + 1, skipped.subtype, skipped.reason);
    /// }
    /// # Ok::<(), pdfxml::PdfXmlError>(())
    /// ```
    pub fn load_annotations_from_pdf_with_report(
        &mut self,
        input_path: &Path,
    ) -> Result<PdfReadReport> {
        let document = reader::load_document(input_path)?;

        let mut xfdf_doc = XfdfDocument {
            xmlns: Some("http://ns.adobe.com/xfdf/".to_string()),
            fields: Vec::new(),
            annotations: Vec::new(),
            metadata: HashMap::new(),
            ..XfdfDocument::default()
        };
        let mut skipped = Vec::new();

        for (page_number, page_id) in document.get_pages() {
            let page_annotations = Self::read_annotations_from_page(
                &document,
                page_id,
                (page_number - 1) as usize,
                &mut skipped,
            )?;
            xfdf_doc.annotations.extend(page_annotations);
        }

        Ok(PdfReadReport {
            document: xfdf_doc,
            skipped,
        })
    }
}
