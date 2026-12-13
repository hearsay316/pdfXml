//! 命令行有哪些参数。每个字段上面的说明就是 `--help` 里印出来的那一行。

use clap::Parser;
use pdfxml::{LinkPageNumbering, XfdfParseMode, XfdfParseOptions};
use std::path::PathBuf;

/// 命令行参数定义。
///
/// 可以把它理解成：
/// “用户在终端里能传哪些选项，都在这里说明”。
#[derive(Parser, Debug)]
#[command(name = "pdfxml")]
#[command(about = "XFDF 与 PDF 注释互转工具", long_about = None)]
#[command(version)]
pub struct Args {
    /// 输入文件路径。
    #[arg(short, long, value_name = "FILE")]
    pub input: PathBuf,

    /// 输出文件路径。
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// 目标 PDF 文件路径。
    ///
    /// 只在 “XFDF -> PDF” 模式下生效。
    #[arg(short, long, value_name = "FILE")]
    pub target_pdf: Option<PathBuf>,

    /// 是否走 “PDF -> XFDF” 模式。
    #[arg(long)]
    pub from_pdf: bool,

    /// 页内跳转目的地 `Page` 的页码基数。`one`（默认，Apryse WebViewer 的写法）：`Page="1"` 是第一页；
    /// `zero`（本工具 0.1.x 的历史写法）：`Page="0"` 是第一页。
    #[arg(long, value_name = "one|zero", default_value = "one", value_parser = ["one", "zero"])]
    pub link_pages: String,

    /// 严格校验 XFDF；遇到无效属性、历史结构或不支持的注释时失败。
    #[arg(long, conflicts_with = "from_pdf")]
    pub strict: bool,

    /// 是否输出更详细的日志。
    #[arg(short, long)]
    pub verbose: bool,
}

impl Args {
    /// 读 XFDF 时交给库的选项：严格还是兼容，页内链接的页码从几起算。
    pub fn parse_options(&self) -> XfdfParseOptions {
        XfdfParseOptions {
            mode: if self.strict {
                XfdfParseMode::Strict
            } else {
                XfdfParseMode::Compatible
            },
            link_page_numbering: link_page_numbering(&self.link_pages),
            ..XfdfParseOptions::default()
        }
    }
}

fn link_page_numbering(value: &str) -> LinkPageNumbering {
    match value {
        "zero" => LinkPageNumbering::ZeroBased,
        _ => LinkPageNumbering::OneBased,
    }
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
