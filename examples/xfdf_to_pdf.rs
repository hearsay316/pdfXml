//! 读一份 XFDF，把注释写进一个新建的 PDF。
//!
//! 运行：`cargo run --example xfdf_to_pdf`
//! 生成的文件：`target/pdfxml-example-sample.pdf`

use pdfxml::PdfAnnotationExporter;
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 样例在仓库里。按仓库的根目录去找，在哪个目录下运行都可以。
    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/sample.xfdf");
    // 构建目录挪到别处时，仓库里的 target/ 可能不存在，先建出来。
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    std::fs::create_dir_all(&folder)?;
    let output = folder.join("pdfxml-example-sample.pdf");

    let document = pdfxml::load_xfdf(input)?;
    println!("读到 {} 条注释", document.annotations.len());

    // 新建的 PDF 每页是 A4，页数和 XFDF 里的注释用到的页数一样。
    PdfAnnotationExporter::new().export_to_new_pdf(&document, &output)?;
    println!("生成了 {}", output.display());

    Ok(())
}
