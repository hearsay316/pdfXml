use anyhow::{Context, Result};
use pdfxml::{
    export_annotations, load_annotations_from_pdf, load_annotations_from_pdf_with_report,
    load_xfdf_with_options, Annotation, LinkPageNumbering, XfdfDiagnosticSeverity, XfdfDocument,
    XfdfParseOptions, XfdfParseReport,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConversionMode {
    #[default]
    XfdfToPdf,
    PdfToXfdf,
}

impl ConversionMode {
    pub fn output_extension(self) -> &'static str {
        match self {
            Self::XfdfToPdf => "pdf",
            Self::PdfToXfdf => "xfdf",
        }
    }
}

/// 转换时由用户在界面上选择的选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConvertSettings {
    /// 页内链接目的地 `<Dest Page="…">` 的页码从几起算。
    /// 默认从 1 起算（WebViewer 的约定）；0.1.x 版把它当作从 0 起算，那样的旧文件要选从 0 起算才不会跳错页。
    pub link_page_numbering: LinkPageNumbering,
}

impl ConvertSettings {
    fn parse_options(self) -> XfdfParseOptions {
        XfdfParseOptions {
            link_page_numbering: self.link_page_numbering,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AnnotationRow {
    pub index: usize,
    pub annotation_type: String,
    pub page: usize,
    pub contents: String,
}

#[derive(Debug, Clone, Default)]
pub struct AnnotationOverview {
    pub rows: Vec<AnnotationRow>,
    pub total_annotations: usize,
    pub total_pages: usize,
    pub type_counts: Vec<(String, usize)>,
}

#[derive(Debug, Clone)]
pub struct OperationResult {
    pub overview: AnnotationOverview,
    pub message: String,
}

pub fn suggest_output_path(input: impl AsRef<Path>, mode: ConversionMode) -> PathBuf {
    let mut path = input.as_ref().to_path_buf();
    path.set_extension(mode.output_extension());
    path
}

// 输出文件放在 `dir` 里，文件名照着输入文件的名字推出来。没有输入时叫 output.pdf 或 output.xfdf。
pub fn output_file_path(mode: ConversionMode, input: Option<&str>, dir: &str) -> PathBuf {
    let name = input
        .filter(|s| !s.trim().is_empty())
        .map(|s| suggest_output_path(Path::new(s), mode))
        .and_then(|p| p.file_name().map(|n| n.to_os_string()))
        .unwrap_or_else(|| {
            std::ffi::OsString::from(match mode {
                ConversionMode::XfdfToPdf => "output.pdf",
                ConversionMode::PdfToXfdf => "output.xfdf",
            })
        });
    Path::new(dir).join(name)
}

// Windows 上，PDF 阅读器打开着的文件不能覆盖。先试着以写方式打开输出文件，
// 打不开就把原因告诉用户，而不是等到导出的时候在很深的地方报一个 “os error 5”。
pub fn check_output_writable(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => Ok(()),
        Err(e) => Err(format!(
            "输出文件不可写，可能正被 PDF 阅读器占用。请关闭该文件后重试：{}（{}）",
            path.display(),
            e
        )),
    }
}

// 推出来的输出文件和源 PDF 是同一个时，换一个名字，不覆盖源文件。
pub fn avoid_overwriting(output: PathBuf, target: &Path) -> PathBuf {
    if output == target {
        let stem = output
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let ext = output.extension().and_then(|s| s.to_str()).unwrap_or("pdf");
        output.with_file_name(format!("{stem}_annotated.{ext}"))
    } else {
        output
    }
}

pub fn load_annotation_overview(
    mode: ConversionMode,
    input_path: impl AsRef<Path>,
    settings: ConvertSettings,
) -> Result<AnnotationOverview> {
    let document = match mode {
        ConversionMode::XfdfToPdf => read_xfdf(input_path.as_ref(), settings)?.document,
        ConversionMode::PdfToXfdf => load_annotations_from_pdf(&input_path)
            .with_context(|| format!("读取 PDF 注释失败: {}", input_path.as_ref().display()))?,
    };

    Ok(build_overview(&document))
}

/// 预览和转换都从这里读 XFDF，两处对页码基数等选项的理解才一致。
fn read_xfdf(input_path: &Path, settings: ConvertSettings) -> Result<XfdfParseReport> {
    load_xfdf_with_options(input_path, &settings.parse_options())
        .with_context(|| format!("读取 XFDF 失败: {}", input_path.display()))
}

pub fn convert(
    mode: ConversionMode,
    input_path: impl AsRef<Path>,
    output_path: impl AsRef<Path>,
    target_pdf: Option<&Path>,
    settings: ConvertSettings,
) -> Result<OperationResult> {
    match mode {
        ConversionMode::XfdfToPdf => {
            let report = read_xfdf(input_path.as_ref(), settings)?;
            let mut warnings = report
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.severity == XfdfDiagnosticSeverity::Warning)
                .map(|diagnostic| diagnostic.message.clone())
                .collect::<Vec<_>>();
            let document = report.document;
            warnings.extend(document.pdf_conversion_warnings());
            let warning_summary = if warnings.is_empty() {
                String::new()
            } else {
                format!("\n注意：{}", warnings.join("；"))
            };
            // 选了非常规的页码基数时在结果里说一声，用户才知道这个设置生效了。
            let link_pages_note = if settings.link_page_numbering == LinkPageNumbering::ZeroBased {
                "（页内链接的页码按从 0 起算解读）"
            } else {
                ""
            };
            export_annotations(&document, target_pdf, &output_path)
                .with_context(|| format!("导出 PDF 失败: {}", output_path.as_ref().display()))?;

            Ok(OperationResult {
                overview: build_overview(&document),
                message: format!(
                    "已导出 PDF：{}（{} 条注释）{}{}",
                    output_path.as_ref().display(),
                    document.annotations.len(),
                    link_pages_note,
                    warning_summary
                ),
            })
        }
        ConversionMode::PdfToXfdf => {
            let report = load_annotations_from_pdf_with_report(&input_path)
                .with_context(|| format!("读取 PDF 注释失败: {}", input_path.as_ref().display()))?;
            let document = report.document;
            let xml = document.to_xfdf_string().context("序列化 XFDF 失败")?;
            fs::write(&output_path, xml)
                .with_context(|| format!("写入 XFDF 失败: {}", output_path.as_ref().display()))?;

            // 被跳过的注释逐条列出来，用户才知道少了什么。
            let skipped_summary = if report.skipped.is_empty() {
                String::new()
            } else {
                let mut summary = format!("\n注意：跳过 {} 条读不了的注释：", report.skipped.len());
                summary.push_str(
                    &report
                        .skipped
                        .iter()
                        .map(|skipped| {
                            format!(
                                "第 {} 页 {}（{}）",
                                skipped.page + 1,
                                skipped.subtype,
                                skipped.reason
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("；"),
                );
                summary
            };

            Ok(OperationResult {
                overview: build_overview(&document),
                message: format!(
                    "已导出 XFDF：{}（{} 条注释）{}",
                    output_path.as_ref().display(),
                    document.annotations.len(),
                    skipped_summary
                ),
            })
        }
    }
}

fn build_overview(document: &XfdfDocument) -> AnnotationOverview {
    let mut type_counts = BTreeMap::new();
    let mut rows = Vec::with_capacity(document.annotations.len());

    for (index, annotation) in document.annotations.iter().enumerate() {
        *type_counts
            .entry(annotation.annotation_type().to_string())
            .or_insert(0usize) += 1;
        rows.push(annotation_to_row(index + 1, annotation));
    }

    AnnotationOverview {
        total_annotations: document.annotations.len(),
        total_pages: document.total_pages(),
        rows,
        type_counts: type_counts.into_iter().collect(),
    }
}

fn annotation_to_row(index: usize, annotation: &Annotation) -> AnnotationRow {
    let base = annotation.base();

    AnnotationRow {
        index,
        annotation_type: annotation.annotation_type().to_string(),
        page: annotation.page() + 1,
        contents: preview_text(base.contents.as_deref().unwrap_or_default()),
    }
}

fn preview_text(text: &str) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = compact.chars().count();
    if count <= 60 {
        compact
    } else {
        let truncated = compact.chars().take(60).collect::<String>();
        format!("{}...", truncated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdfxml::LinkTarget;

    #[test]
    fn suggests_output_extension_from_mode() {
        let output = suggest_output_path("demo.pdf", ConversionMode::PdfToXfdf);
        assert_eq!(
            output.extension().and_then(|ext| ext.to_str()),
            Some("xfdf")
        );
    }

    #[test]
    fn loads_sample_xfdf_into_rows() {
        let document = XfdfDocument::parse(include_str!("../../examples/sample.xfdf"))
            .expect("sample xfdf should load");
        let overview = build_overview(&document);

        assert!(overview.total_annotations >= 1);
        assert_eq!(overview.rows.len(), overview.total_annotations);
    }

    #[test]
    fn output_name_falls_back_when_there_is_no_input() {
        let output = output_file_path(ConversionMode::PdfToXfdf, None, "out");
        assert_eq!(output, Path::new("out").join("output.xfdf"));
        let output = output_file_path(ConversionMode::XfdfToPdf, Some("notes.xfdf"), "out");
        assert_eq!(output, Path::new("out").join("notes.pdf"));
    }

    #[test]
    fn output_never_overwrites_the_source_pdf() {
        let source = Path::new("docs").join("report.pdf");
        let moved = avoid_overwriting(source.clone(), &source);
        assert_eq!(moved, Path::new("docs").join("report_annotated.pdf"));

        let other = Path::new("out").join("report.pdf");
        assert_eq!(avoid_overwriting(other.clone(), &source), other);
    }

    #[test]
    fn a_missing_output_file_counts_as_writable() {
        let missing = std::env::temp_dir().join("pdfxml-gui-test-no-such-file.pdf");
        assert_eq!(check_output_writable(&missing), Ok(()));
    }

    #[test]
    fn zero_based_link_pages_are_an_opt_in() {
        // `<Dest Page="1">` 默认是第一页（WebViewer 的读法）；打开兼容开关后是第二页，也就是 pdfxml 0.1.x 的读法。
        let dir = std::env::temp_dir().join(format!("pdfxml-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir should be writable");
        let input = dir.join("links.xfdf");
        std::fs::write(
            &input,
            r#"<xfdf xmlns="http://ns.adobe.com/xfdf/"><annots><link page="0" rect="0,0,10,10"><OnActivation><Action Trigger="U"><GoTo><Dest><XYZ Page="1" Top="500"/></Dest></GoTo></Action></OnActivation></link><text page="1" rect="0,0,10,10">second page</text></annots></xfdf>"#,
        )
        .expect("test xfdf should be writable");
        let link_pages: Vec<usize> = [
            ConvertSettings::default(),
            ConvertSettings {
                link_page_numbering: LinkPageNumbering::ZeroBased,
            },
        ]
        .iter()
        .map(|settings| {
            let output = dir.join(format!("links-{:?}.pdf", settings.link_page_numbering));
            let result = convert(ConversionMode::XfdfToPdf, &input, &output, None, *settings)
                .expect("conversion should succeed");
            assert_eq!(
                result.message.contains("从 0 起算"),
                settings.link_page_numbering == LinkPageNumbering::ZeroBased,
                "{}",
                result.message
            );
            match read_xfdf(&input, *settings).unwrap().document.annotations[0] {
                Annotation::Link(pdfxml::LinkAnnotation {
                    target: Some(LinkTarget::Page { page, .. }),
                    ..
                }) => page + 1,
                ref other => panic!("expected a page link, got {other:?}"),
            }
        })
        .collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(link_pages, [1, 2]);
    }
}
