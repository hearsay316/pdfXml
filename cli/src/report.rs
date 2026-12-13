//! 打印给用户看的文字：哪儿有问题、哪些没转成，以及最后的导出摘要。
//!
//! 这里只有两种输出。提示走日志（`WARN`），受 `RUST_LOG` 控制；摘要是普通输出，每次都打印。

use log::warn;
use pdfxml::{SkippedAnnotation, XfdfDiagnosticSeverity, XfdfDocument, XfdfParseReport};
use std::collections::BTreeMap;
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
        warn!("{}", skipped_line(skipped));
    }
}

// 例如 `跳过第 1 页的 Redact 注释 "secret": 不支持的注释类型: Redact`。
// 注释名只有类型不支持时才读得到，读得到就带上，方便回原文件里找这一条。
fn skipped_line(skipped: &SkippedAnnotation) -> String {
    let name = skipped
        .name
        .as_deref()
        .map(|name| format!(" {name:?}"))
        .unwrap_or_default();
    format!(
        "跳过第 {} 页的 {} 注释{}: {}",
        skipped.page + 1,
        skipped.subtype,
        name,
        skipped.reason
    )
}

/// XFDF 转 PDF 结束时的摘要。
///
/// 各种注释的数量按类型名排序，所以每次运行打印的顺序都一样。
pub fn pdf_summary(xfdf_doc: &XfdfDocument, output: &Path) -> String {
    let mut type_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for annotation in &xfdf_doc.annotations {
        *type_counts.entry(annotation.annotation_type()).or_insert(0) += 1;
    }

    let mut summary = format!(
        "注释已成功导出到: {}\n\n导出摘要:\n  - 注释总数: {}",
        output.display(),
        xfdf_doc.annotations.len()
    );
    for (annotation_type, count) in &type_counts {
        summary.push_str(&format!("\n  - {annotation_type}: {count} 条"));
    }
    summary.push('\n');
    summary
}

/// PDF 转 XFDF 结束时的摘要。有跳过的注释时多一行，写明一共几条。
pub fn xfdf_summary(
    xfdf_doc: &XfdfDocument,
    skipped: &[SkippedAnnotation],
    output: &Path,
) -> String {
    let mut summary = format!(
        "XFDF 已成功导出到: {}\n\n导出摘要:\n  - 注释总数: {}",
        output.display(),
        xfdf_doc.annotations.len()
    );
    if !skipped.is_empty() {
        summary.push_str(&format!(
            "\n  - 跳过: {} 条（不支持的类型或读不了的字段，见上方警告）",
            skipped.len()
        ));
    }
    summary.push('\n');
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skipped(page: usize, subtype: &str, name: Option<&str>, reason: &str) -> SkippedAnnotation {
        SkippedAnnotation {
            page,
            subtype: subtype.to_string(),
            name: name.map(str::to_string),
            reason: reason.to_string(),
        }
    }

    #[test]
    fn skipped_line_tells_where_what_and_why() {
        assert_eq!(
            skipped_line(&skipped(
                0,
                "Redact",
                Some("secret"),
                "不支持的注释类型: Redact"
            )),
            "跳过第 1 页的 Redact 注释 \"secret\": 不支持的注释类型: Redact"
        );
        assert_eq!(
            skipped_line(&skipped(1, "Circle", None, "字段 \"IC\" 不是数组")),
            "跳过第 2 页的 Circle 注释: 字段 \"IC\" 不是数组"
        );
    }

    #[test]
    fn summary_lists_annotation_types_in_name_order() {
        let doc = XfdfDocument::parse(
            r##"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
                <ink page="0"><gesture>10,10;20,20</gesture></ink>
                <square page="0" rect="0,0,10,10"/>
                <caret page="0" rect="0,0,10,10"/>
                <polyline page="0"><vertices>10,10;20,20</vertices></polyline>
                <polygon page="0"><vertices>10,10;20,20</vertices></polygon>
                <text page="0" rect="0,0,10,10">便签</text>
                <square page="0" rect="0,0,10,10"/>
            </annots></xfdf>"##,
        )
        .unwrap();

        assert_eq!(
            pdf_summary(&doc, Path::new("out.pdf")),
            lines([
                "注释已成功导出到: out.pdf",
                "",
                "导出摘要:",
                "  - 注释总数: 7",
                "  - Caret: 1 条",
                "  - Ink: 1 条",
                "  - PolyLine: 1 条",
                "  - Polygon: 1 条",
                "  - Square: 2 条",
                "  - Text: 1 条",
            ])
        );
    }

    #[test]
    fn xfdf_summary_mentions_skipped_annotations_only_when_there_are_any() {
        let doc = XfdfDocument::parse(
            r##"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots>
                <text page="0" rect="0,0,10,10">便签</text>
            </annots></xfdf>"##,
        )
        .unwrap();

        assert_eq!(
            xfdf_summary(&doc, &[], Path::new("out.xfdf")),
            lines([
                "XFDF 已成功导出到: out.xfdf",
                "",
                "导出摘要:",
                "  - 注释总数: 1",
            ])
        );
        assert_eq!(
            xfdf_summary(
                &doc,
                &[skipped(2, "Widget", None, "x")],
                Path::new("out.xfdf")
            ),
            lines([
                "XFDF 已成功导出到: out.xfdf",
                "",
                "导出摘要:",
                "  - 注释总数: 1",
                "  - 跳过: 1 条（不支持的类型或读不了的字段，见上方警告）",
            ])
        );
    }

    // 期望的输出按行写，读起来和屏幕上看到的一样。
    fn lines<const N: usize>(lines: [&str; N]) -> String {
        let mut text = lines.join("\n");
        text.push('\n');
        text
    }
}
