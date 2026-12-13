//! 这是命令行程序的入口文件。
//!
//! 可以把它理解成一层“很薄的命令行外壳”：
//! - 负责读终端参数
//! - 负责判断用户是要做 `XFDF -> PDF`，还是 `PDF -> XFDF`
//! - 负责调用底层库 `pdfxml` 的公开 API
//! - 负责把结果、日志、错误打印给用户看
//!
//! 它本身不负责真正解析 XFDF，也不负责真正操作 PDF。
//! 真正干活的是库里的这些能力：
//! - [`pdfxml::load_xfdf`]
//! - [`pdfxml::load_annotations_from_pdf`]
//! - [`pdfxml::export_annotations`]
//! - [`pdfxml::export_pdf_annotations_to_xfdf`]
//!
//! 所以如果你在排查 CLI 问题，可以这样分：
//! - 参数、路径、输出格式问题：先看这里
//! - XFDF / PDF 真正处理逻辑：去看库里的 `src/` 模块

use anyhow::Result;
use clap::Parser;
use log::{info, warn};
use pdfxml::{
    export_annotations, export_pdf_annotations_to_xfdf, load_annotations_from_pdf_with_report,
    load_xfdf_with_options, LinkPageNumbering, XfdfDiagnosticSeverity, XfdfParseMode,
    XfdfParseOptions,
};
use std::env;
use std::path::{Path, PathBuf};

#[cfg(windows)]
fn enable_utf8_console() {
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCP(65001);
        windows_sys::Win32::System::Console::SetConsoleOutputCP(65001);
    }
}

#[cfg(not(windows))]
fn enable_utf8_console() {}

/// 命令行参数定义。
///
/// 可以把它理解成：
/// “用户在终端里能传哪些选项，都在这里说明”。
#[derive(Parser, Debug)]
#[command(name = "pdfxml")]
#[command(about = "XFDF 与 PDF 注释互转工具", long_about = None)]
#[command(version)]
struct Args {
    /// 输入文件路径。
    #[arg(short, long, value_name = "FILE")]
    input: PathBuf,

    /// 输出文件路径。
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,

    /// 目标 PDF 文件路径。
    ///
    /// 只在 “XFDF -> PDF” 模式下生效。
    #[arg(short, long, value_name = "FILE")]
    target_pdf: Option<PathBuf>,

    /// 是否走 “PDF -> XFDF” 模式。
    #[arg(long)]
    from_pdf: bool,

    /// 页内跳转目的地 `Page` 的页码基数。`one`（默认，Apryse WebViewer 的写法）：`Page="1"` 是第一页；
    /// `zero`（本工具 0.1.x 的历史写法）：`Page="0"` 是第一页。
    #[arg(long, value_name = "one|zero", default_value = "one", value_parser = ["one", "zero"])]
    link_pages: String,

    /// 严格校验 XFDF；遇到无效属性、历史结构或不支持的注释时失败。
    #[arg(long, conflicts_with = "from_pdf")]
    strict: bool,

    /// 是否输出更详细的日志。
    #[arg(short, long)]
    verbose: bool,
}

fn link_page_numbering(value: &str) -> LinkPageNumbering {
    match value {
        "zero" => LinkPageNumbering::ZeroBased,
        _ => LinkPageNumbering::OneBased,
    }
}

fn resolve_existing_path(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return Some(path.to_path_buf());
    }

    if path.is_absolute() {
        return None;
    }

    let cwd = env::current_dir().ok()?;
    let direct = cwd.join(path);
    if direct.exists() {
        return Some(direct);
    }

    let parent = cwd.parent()?.join(path);
    if parent.exists() {
        return Some(parent);
    }

    None
}

fn resolve_output_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }

    let cwd = match env::current_dir() {
        Ok(dir) => dir,
        Err(_) => return path.to_path_buf(),
    };

    let direct_parent = cwd.join(path).parent().map(|p| p.to_path_buf());
    if direct_parent.as_ref().is_some_and(|p| p.exists()) {
        return cwd.join(path);
    }

    if let Some(parent_dir) = cwd.parent() {
        let parent_based = parent_dir.join(path);
        if parent_based.parent().is_some_and(|p| p.exists()) {
            return parent_based;
        }
    }

    cwd.join(path)
}

fn main() -> Result<()> {
    enable_utf8_console();
    let args = Args::parse();

    // `--verbose` 打开后，日志会更详细，适合排查问题。
    // 不打开时，默认只输出比较简洁的信息。
    if args.verbose {
        env_logger::Builder::from_default_env()
            .filter_level(log::LevelFilter::Debug)
            .init();
    } else {
        env_logger::Builder::from_default_env()
            .filter_level(log::LevelFilter::Info)
            .init();
    }

    let input_path = resolve_existing_path(&args.input).ok_or_else(|| {
        anyhow::anyhow!(
            "输入文件不存在: {:?}（当前目录: {}）",
            args.input,
            env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "<unknown>".to_string())
        )
    })?;

    let output_path = match &args.output {
        Some(path) => resolve_output_path(path),
        None => {
            let mut default_output = input_path.clone();
            default_output.set_extension(if args.from_pdf { "xfdf" } else { "pdf" });
            default_output
        }
    };

    // 如果 `from_pdf = true`，表示方向反过来：
    // 不是 “XFDF -> PDF”，而是 “PDF -> XFDF”。
    if args.from_pdf {
        info!("开始从 PDF 导出 XFDF: {:?}", input_path);

        let report = load_annotations_from_pdf_with_report(&input_path)?;
        let xfdf_doc = report.document;
        info!("读取完成，发现 {} 条注释", xfdf_doc.annotations.len());

        if xfdf_doc.annotations.is_empty() {
            warn!("警告：未找到任何注释");
        }
        // 读不了的注释不能只在日志里一闪而过：每一条都列出来，摘要里也写明总数。
        for skipped in &report.skipped {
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

        export_pdf_annotations_to_xfdf(&input_path, &output_path)?;

        info!("导出成功，输出文件: {:?}", output_path);
        println!("XFDF 已成功导出到: {}", output_path.display());
        println!("\n导出摘要:");
        println!("  - 注释总数: {}", xfdf_doc.annotations.len());
        if !report.skipped.is_empty() {
            println!(
                "  - 跳过: {} 条（不支持的类型或读不了的字段，见上方警告）",
                report.skipped.len()
            );
        }
        return Ok(());
    }

    // 走到这里，就表示当前方向是 “XFDF -> PDF”。
    info!("开始处理 XFDF 文件: {:?}", input_path);
    info!(
        "页内跳转的 Page 按 {} 起算（--link-pages 可改）",
        if args.link_pages == "one" { 1 } else { 0 }
    );

    let options = XfdfParseOptions {
        mode: if args.strict {
            XfdfParseMode::Strict
        } else {
            XfdfParseMode::Compatible
        },
        link_page_numbering: link_page_numbering(&args.link_pages),
        ..XfdfParseOptions::default()
    };
    let report = load_xfdf_with_options(&input_path, &options)?;
    for diagnostic in &report.diagnostics {
        if diagnostic.severity == XfdfDiagnosticSeverity::Warning {
            warn!(
                "XFDF {:?} <{}> at byte {}: {}",
                diagnostic.code, diagnostic.element, diagnostic.byte_offset, diagnostic.message
            );
        }
    }
    let xfdf_doc = report.document;
    for message in xfdf_doc.pdf_conversion_warnings() {
        warn!("转换限制: {}", message);
    }
    info!("解析完成，发现 {} 条注释", xfdf_doc.annotations.len());

    if xfdf_doc.annotations.is_empty() {
        warn!("警告：未找到任何注释");
    }

    // 如果给了 `target_pdf`，就把注释合并进已有 PDF。
    // 如果没给，就新建一个 PDF 来放这些注释。
    let resolved_target_pdf = args
        .target_pdf
        .as_ref()
        .map(|path| {
            resolve_existing_path(path).ok_or_else(|| {
                anyhow::anyhow!(
                    "目标 PDF 文件不存在: {:?}（当前目录: {}）",
                    path,
                    env::current_dir()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|_| "<unknown>".to_string())
                )
            })
        })
        .transpose()?;

    if let Some(target_path) = &resolved_target_pdf {
        info!("将注释合并到现有 PDF: {:?}", target_path);
    } else {
        info!("创建新的 PDF 文件: {:?}", output_path);
    }

    export_annotations(&xfdf_doc, resolved_target_pdf.as_ref(), &output_path)?;

    info!("导出成功，输出文件: {:?}", output_path);
    println!("注释已成功导出到: {}", output_path.display());
    println!("\n导出摘要:");
    println!("  - 注释总数: {}", xfdf_doc.annotations.len());

    let mut type_counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for annot in &xfdf_doc.annotations {
        *type_counts.entry(annot.annotation_type()).or_insert(0) += 1;
    }
    for (typ, count) in type_counts.iter() {
        println!("  - {}: {} 条", typ, count);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_is_opt_in_and_available_for_xfdf_input() {
        assert!(
            !Args::try_parse_from(["pdfxml", "--input", "input.xfdf"])
                .unwrap()
                .strict
        );
        assert!(
            Args::try_parse_from(["pdfxml", "--input", "input.xfdf", "--strict"])
                .unwrap()
                .strict
        );
    }

    #[test]
    fn strict_does_not_claim_to_validate_pdf_input() {
        assert!(
            Args::try_parse_from(["pdfxml", "--input", "input.pdf", "--from-pdf", "--strict"])
                .is_err()
        );
    }
}
