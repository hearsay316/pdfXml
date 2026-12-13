//! 读一份 XFDF，把注释合并进一份已有的 PDF。
//!
//! 原来的 PDF 不会被修改，结果写成一个新的文件。
//!
//! 运行：`cargo run --example merge_into_pdf`
//! 生成的文件：`target/pdfxml-example-merged.pdf`

use pdfxml::PdfAnnotationExporter;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let annotations = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/samples/cnki-paper-annotations.xml"
    );
    let paper = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/samples/cnki-paper.pdf"
    );
    // 构建目录挪到别处时，仓库里的 target/ 可能不存在，先建出来。
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&folder)?;
    let output = folder.join("pdfxml-example-merged.pdf");

    let document = pdfxml::load_xfdf(annotations)?;
    println!("读到 {} 条注释", document.annotations.len());

    // 结果写进 output，paper 原样不动。
    PdfAnnotationExporter::new().export_to_existing_pdf(&document, Path::new(paper), &output)?;
    println!("生成了 {}", output.display());

    Ok(())
}
