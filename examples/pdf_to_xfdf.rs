//! 读出一份 PDF 里的注释，写成 XFDF 文件。
//!
//! 运行：`cargo run --example pdf_to_xfdf`
//! 生成的文件：`target/pdfxml-example-exported.xfdf`

use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/samples/cnki-paper-annotated.pdf"
    );
    // 构建目录挪到别处时，仓库里的 target/ 可能不存在，先建出来。
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&folder)?;
    let output = folder.join("pdfxml-example-exported.xfdf");

    // 读不了的注释不会让整个文件读不了：能读的照常返回，读不了的列在 skipped 里。
    let report = pdfxml::load_annotations_from_pdf_with_report(input)?;
    println!(
        "读到 {} 条注释，跳过 {} 条",
        report.document.annotations.len(),
        report.skipped.len()
    );
    for skipped in &report.skipped {
        println!(
            "  第 {} 页的 {}：{}",
            skipped.page + 1,
            skipped.subtype,
            skipped.reason
        );
    }

    std::fs::write(&output, report.document.to_xfdf_string()?)?;
    println!("生成了 {}", output.display());

    Ok(())
}
