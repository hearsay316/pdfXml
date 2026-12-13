//! 两条转换流程：XFDF 转 PDF，PDF 转 XFDF。日志的初始化和输入、输出路径的查找也在这里。

use crate::args::Args;
use crate::report;
use anyhow::{anyhow, Context, Result};
use log::{info, warn};
use pdfxml::{export_annotations, load_annotations_from_pdf_with_report, load_xfdf_with_options};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// 按参数走一遍转换。出错时返回错误，由 `main` 打印出来。
pub fn run(args: &Args) -> Result<()> {
    init_logging(args.verbose);

    let input_path = resolve_existing_path(&args.input)
        .ok_or_else(|| missing_path("输入文件不存在", &args.input))?;
    let output_path = match &args.output {
        Some(path) => resolve_output_path(path),
        None => default_output(&input_path, args.from_pdf),
    };

    if args.from_pdf {
        pdf_to_xfdf(&input_path, &output_path)
    } else {
        xfdf_to_pdf(args, &input_path, &output_path)
    }
}

// `--verbose` 打开时，日志会更详细，适合排查问题。不打开时，默认只输出比较简洁的信息。
//
// 没设 `RUST_LOG` 时用下面的默认值，设了就按它来。默认值里把 lopdf（读 PDF 的库）的日志关掉：
// 读不了的 PDF，pdfxml 会用中文报错，lopdf 那十几行英文日志只会把报错挤到上面去。
// 要看的时候用 `RUST_LOG=lopdf=debug`，或者 `-v`。
fn init_logging(verbose: bool) {
    let default_filter = if verbose { "debug" } else { "info,lopdf=off" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_filter))
        .init();
}

fn missing_path(what: &str, path: &Path) -> anyhow::Error {
    anyhow!(
        "{}: {:?}（当前目录: {}）",
        what,
        path,
        env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "<unknown>".to_string())
    )
}

// 没给 `-o` 时，输出文件和输入文件放在一起，名字相同，后缀换成 `.pdf` 或 `.xfdf`。
fn default_output(input_path: &Path, from_pdf: bool) -> PathBuf {
    let mut default_output = input_path.to_path_buf();
    default_output.set_extension(if from_pdf { "xfdf" } else { "pdf" });
    default_output
}

fn xfdf_to_pdf(args: &Args, input_path: &Path, output_path: &Path) -> Result<()> {
    info!("开始处理 XFDF 文件: {:?}", input_path);
    info!(
        "页内跳转的 Page 按 {} 起算（--link-pages 可改）",
        if args.link_pages == "one" { 1 } else { 0 }
    );

    let report = load_xfdf_with_options(input_path, &args.parse_options())?;
    report::warn_xfdf_problems(&report);
    let xfdf_doc = report.document;
    info!("解析完成，发现 {} 条注释", xfdf_doc.annotations.len());
    if xfdf_doc.annotations.is_empty() {
        warn!("警告：未找到任何注释");
    }

    // 给了 `--target-pdf`，就把注释合并进已有的 PDF；没给，就新建一个 PDF 来放这些注释。
    let target_pdf = args
        .target_pdf
        .as_deref()
        .map(|path| {
            resolve_existing_path(path).ok_or_else(|| missing_path("目标 PDF 文件不存在", path))
        })
        .transpose()?;
    if let Some(target_path) = &target_pdf {
        info!("将注释合并到现有 PDF: {:?}", target_path);
    } else {
        info!("创建新的 PDF 文件: {:?}", output_path);
    }

    export_annotations(&xfdf_doc, target_pdf, output_path)?;

    info!("导出成功，输出文件: {:?}", output_path);
    print!("{}", report::pdf_summary(&xfdf_doc, output_path));
    Ok(())
}

fn pdf_to_xfdf(input_path: &Path, output_path: &Path) -> Result<()> {
    info!("开始从 PDF 导出 XFDF: {:?}", input_path);

    // PDF 只读这一遍，读出来的注释直接写成 XFDF。
    let report = load_annotations_from_pdf_with_report(input_path)?;
    let xfdf_doc = report.document;
    info!("读取完成，发现 {} 条注释", xfdf_doc.annotations.len());
    if xfdf_doc.annotations.is_empty() {
        warn!("警告：未找到任何注释");
    }
    // 库不为跳过的注释写日志：清单已经交回来了，由这里每条写一行。
    report::warn_skipped(&report.skipped);

    fs::write(output_path, xfdf_doc.to_xfdf_string()?)
        .with_context(|| format!("写入 XFDF 文件失败: {}", output_path.display()))?;

    info!("导出成功，输出文件: {:?}", output_path);
    print!(
        "{}",
        report::xfdf_summary(&xfdf_doc, &report.skipped, output_path)
    );
    Ok(())
}

// 相对路径先按当前目录找，找不到再按上一级目录找。
// 所以在仓库的 cli/ 目录里运行，也能直接写 examples/sample.xfdf。这条规则写在命令行手册里。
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

// 和 `resolve_existing_path` 同样的规则，只是输出文件还不存在，所以看它所在的目录在不在。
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
