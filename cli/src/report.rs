//! 打印给用户看的文字：哪儿有问题、哪些没转成，以及最后的导出摘要。
//!
//! 这里只有两种输出。提示走日志（`WARN`），受 `RUST_LOG` 控制；摘要是普通输出，每次都打印。

use log::warn;
use pdfxml::{SkippedAnnotation, XfdfDiagnosticSeverity, XfdfDocument, XfdfParseReport};
use std::collections::HashMap;
use std::path::Path;

/// 解析 XFDF 时发现的问题：警告级的诊断，和转成 PDF 时会丢的内容。
pub fn warn_xfdf_problems(report: &XfdfParseReport) {
    for diagnostic in &report.diagnostics {
        if diagnostic.severity == XfdfDiagnosticSeverity::Warning {
            warn!(
                "XFDF {:?} <{}> at byte {}: {}",
                diagnostic.code, diagnostic.element, diagnostic.byte_offset, diagnostic.message
            );
        }
    }
    for message in report.document.pdf_conversion_warnings() {
        warn!("转换限制: {}", message);
    }
}

/// 读 PDF 时跳过的注释，每条一行。
pub fn warn_skipped(skipped: &[SkippedAnnotation]) {
    for skipped in skipped {
        warn!(
            "跳过第 {} 页的 {} 注释{}: {}",
            skipped.page + 1,
            skipped.subtype,
            skipped
                .name
                .as_deref()
                .map(|name| format!(" {name:?}"))
                .unwrap_or_default(),
            skipped.reason
        );
    }
}

/// XFDF 转 PDF 结束时打印的摘要。
pub fn print_pdf_summary(xfdf_doc: &XfdfDocument, output: &Path) {
    println!("注释已成功导出到: {}", output.display());
    println!("\n导出摘要:");
    println!("  - 注释总数: {}", xfdf_doc.annotations.len());

    let mut type_counts: HashMap<&str, usize> = HashMap::new();
    for annotation in &xfdf_doc.annotations {
        *type_counts.entry(annotation.annotation_type()).or_insert(0) += 1;
    }
    for (annotation_type, count) in &type_counts {
        println!("  - {}: {} 条", annotation_type, count);
    }
}

/// PDF 转 XFDF 结束时打印的摘要。有跳过的注释时多一行，写明一共几条。
pub fn print_xfdf_summary(xfdf_doc: &XfdfDocument, skipped: &[SkippedAnnotation], output: &Path) {
    println!("XFDF 已成功导出到: {}", output.display());
    println!("\n导出摘要:");
    println!("  - 注释总数: {}", xfdf_doc.annotations.len());
    if !skipped.is_empty() {
        println!(
            "  - 跳过: {} 条（不支持的类型或读不了的字段，见上方警告）",
            skipped.len()
        );
    }
}
