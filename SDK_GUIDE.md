# 使用指南

给谁看：在自己的 Rust 程序里调用 pdfxml 库的人。
读完你能做成这些事：加上依赖，完成三种转换，按需要设置选项，把解析时发现的问题拿给用户看。
适用版本：0.2.1 及以后。
更新：2026-12-13。

第一次接触这个项目，先看[快速上手](docs/quickstart.md)。
每种注释支持到什么程度，见[支持清单](ANNOTATION_SUPPORT.md)。每个类型和函数的细节，见 [API 文档](https://docs.rs/pdfxml)。

文中的程序都是完整的，可以直接运行。运行之前有两件事要做：

- 在仓库根目录运行。程序读的是仓库里的样例，生成的文件也放在仓库根目录。
- 把程序放进一个依赖 pdfxml 的项目。怎么建这样的项目，见[快速上手](docs/quickstart.md#在自己的-rust-项目里调用库)。

## 加上依赖

在项目的 `Cargo.toml` 里加上：

```toml
[dependencies]
pdfxml = "0.2.1"
```

也可以运行 `cargo add pdfxml`。库要求 Rust 1.89 或更新的版本。

常用的类型和函数都放在库的根上，不用记模块路径。比如 `pdfxml::load_xfdf`、`pdfxml::XfdfDocument`、`pdfxml::PdfAnnotationExporter`。

## 几条约定

- 页码从 0 开始。`page` 是 0，就是第一页。
- 坐标的单位是磅，原点在页面的左下角，向右、向上为正。1 磅是 1/72 英寸，A4 的页面是 595 × 842 磅。
- 矩形写成四个数：左、下、右、上。
- 颜色写成 `#RRGGBB`，存在字符串里。

## XFDF 转 PDF

### 从文件读，生成新的 PDF

```rust
use pdfxml::{export_annotations, load_xfdf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let document = load_xfdf("examples/sample.xfdf")?;
    export_annotations(&document, Option::<&str>::None, "sample.pdf")?;
    println!("生成了 sample.pdf");
    Ok(())
}
```

```text
生成了 sample.pdf
```

`export_annotations` 的第二个参数是原来那份 PDF。写 `None` 表示新建一个 PDF，注释放在空白页上。直接写 `None` 编译不过，要写成 `Option::<&str>::None`。

新 PDF 的页面是空白的，大小是 A4，每页左上角有一行 `Annotations - Page N`。页数由注释决定：注释所在的最大的页码，再加 1。输出文件已经存在时，会被覆盖。

### XFDF 的内容在内存里

```rust
use pdfxml::{PdfAnnotationExporter, XfdfDocument};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let xml = r##"<?xml version="1.0" encoding="UTF-8" ?>
<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">
  <annots>
    <text page="0" rect="100,700,250,730" color="#FFFF00">别忘了看这里</text>
    <highlight page="0" rect="50,600,250,620" color="#FFFF00"/>
  </annots>
</xfdf>"##;

    let document = XfdfDocument::parse(xml)?;
    println!("读到 {} 条注释", document.annotations.len());

    PdfAnnotationExporter::new().export_to_new_pdf(&document, Path::new("from-string.pdf"))?;
    println!("生成了 from-string.pdf");
    Ok(())
}
```

```text
读到 2 条注释
生成了 from-string.pdf
```

### 改页面大小

```rust
use pdfxml::{load_xfdf, PdfAnnotationExporter};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let document = load_xfdf("examples/minimal.xfdf")?;
    let mut exporter = PdfAnnotationExporter::with_page_size(616.0, 792.0);
    exporter.export_to_new_pdf(&document, Path::new("letter.pdf"))?;
    println!("生成了 letter.pdf");
    Ok(())
}
```

```text
生成了 letter.pdf
```

`with_page_size` 的两个数是页面的宽和高，单位是磅。这里是 616 × 792，美式的 Letter 纸。

## 合并到已有的 PDF

```rust
use pdfxml::{export_annotations, load_xfdf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let document = load_xfdf("examples/samples/cnki-paper-annotations.xml")?;
    export_annotations(
        &document,
        Some("examples/samples/cnki-paper.pdf"),
        "my-paper.pdf",
    )?;
    println!("生成了 my-paper.pdf");
    Ok(())
}
```

```text
生成了 my-paper.pdf
```

第二个参数写了原来那份 PDF，注释就合并进去。合并有三条规则：

- 原 PDF 的内容和已有的注释都保留。新注释排在每一页原有注释的后面。
- XFDF 里的页码超出了原 PDF 的页数时，在后面补上空白页。
- 原 PDF 只读不写。输出要写另一个文件。写成同一个文件时，保存中途出错会把原文件弄坏。

## PDF 转 XFDF

```rust
use pdfxml::load_annotations_from_pdf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let document = load_annotations_from_pdf("examples/samples/cnki-paper-annotated.pdf")?;
    println!("读到 {} 条注释", document.annotations.len());

    let xml = document.to_xfdf_string()?;
    std::fs::write("exported.xfdf", xml)?;
    println!("生成了 exported.xfdf");
    Ok(())
}
```

```text
读到 338 条注释
生成了 exported.xfdf
```

只要写文件、不需要中间结果时，一个函数就够了：

```rust
use pdfxml::export_pdf_annotations_to_xfdf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    export_pdf_annotations_to_xfdf("examples/samples/cnki-paper-annotated.pdf", "exported.xfdf")?;
    println!("生成了 exported.xfdf");
    Ok(())
}
```

```text
生成了 exported.xfdf
```

### 读不了的注释

读不了的注释有三种：不支持的类型，比如涂黑和表单控件；字段坏了，比如颜色写成了数字；链接的跳转目标写了两份。它们不会让整个文件读不了。

想知道跳过了哪些，用带 `with_report` 的函数。它返回读出来的注释，也返回跳过的注释。

```rust
use pdfxml::load_annotations_from_pdf_with_report;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report = load_annotations_from_pdf_with_report("examples/skipped-annotations.pdf")?;
    for skipped in &report.skipped {
        println!(
            "第 {} 页的 {} 没有读出来：{}",
            skipped.page + 1,
            skipped.subtype,
            skipped.reason
        );
    }
    println!("读到 {} 条注释", report.document.annotations.len());
    Ok(())
}
```

```text
第 1 页的 Redact 没有读出来：不支持的注释类型: Redact
…
读到 1 条注释
```

`skipped.page` 是从 0 开始的页码，`skipped.subtype` 是 PDF 里的类型名，`skipped.reason` 是一句说明。`skipped.name` 是注释的名字，只有“类型不支持”这一种情况才有。

## 先看看会丢什么

有两样东西可以提前查出来。一样是诊断信息：读 XFDF 时发现的问题。另一样是转换提示：写进 PDF 时会丢的内容。

### 查看转换时的提示

```rust
use pdfxml::{load_xfdf_with_options, XfdfDiagnosticSeverity, XfdfParseOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report = load_xfdf_with_options("examples/sample.xfdf", &XfdfParseOptions::default())?;
    for diagnostic in &report.diagnostics {
        if diagnostic.severity == XfdfDiagnosticSeverity::Warning {
            println!("警告：{}", diagnostic.message);
        }
    }
    for message in report.document.pdf_conversion_warnings() {
        println!("转换提示：{}", message);
    }
    Ok(())
}
```

```text
警告：兼容历史 f/fields 包装：不再将 f 当作表单字段；输出时规范化为根级 fields
转换提示：表单字段仅支持 XFDF 往返；当前 PDF 注释导出不会填写 AcroForm
```

这个样例只有一条警告、一条转换提示。样例里有一组表单字段，外面多包了一层旧写法的标签：读的时候能认出来，所以是警告；写进 PDF 时不写表单，所以有转换提示。

`load_xfdf` 和 `XfdfDocument::parse` 也读诊断信息，但是只写进日志，不返回。要把问题拿给用户看，就用带 `report` 或者带 `options` 的写法。

诊断信息分两级。警告说明有数据被改写、忽略，或者没能转换。说明级的只是一句备注，比如保留了一段扩展数据。严格模式下，遇到警告就失败，遇到说明不受影响。

## 选项和上限

选项放在 `XfdfParseOptions` 里。平时只改其中一两项，其余用默认值。

默认是兼容模式：文件里有不规范的写法时，只记下诊断信息，继续读。要求文件必须规范时，用严格模式。严格模式下遇到第一个警告就返回错误。

```rust
use pdfxml::{load_xfdf_with_options, XfdfDocument, XfdfParseMode, XfdfParseOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = XfdfParseOptions {
        mode: XfdfParseMode::Strict,
        max_input_bytes: 8 * 1024 * 1024,
        ..XfdfParseOptions::default()
    };

    let report = load_xfdf_with_options("examples/minimal.xfdf", &options)?;
    println!("严格模式下读到 {} 条注释", report.document.annotations.len());

    let messy = std::fs::read_to_string("examples/sample.xfdf")?;
    match XfdfDocument::parse_with_options(&messy, &options) {
        Ok(_) => println!("读出来了"),
        Err(error) => println!("严格模式报错：{}", error),
    }
    Ok(())
}
```

```text
严格模式下读到 2 条注释
严格模式报错：无效的 XFDF 格式: LegacyStructure <f> at byte 106: 兼容历史 f/fields 包装：不再将 f 当作表单字段；输出时规范化为根级 fields
```

上面的程序里 `max_input_bytes` 把文件大小的上限改成了 8 MiB。五个上限的默认值见[支持清单](ANNOTATION_SUPPORT.md#安全和上限)。

严格模式只管 XFDF 写得规不规范。它不管转换的结果，表单字段照样不会写进 PDF。严格模式不是完整的格式校验：标签拼错这类问题，它查不出来。

### 页内链接的页码

页内链接是跳到同一份 PDF 另一页的链接。XFDF 里用 `Page` 写明跳到第几页。默认从 1 起算，这是 Apryse WebViewer 的写法。pdfxml 0.1.x 是从 0 起算的，要读那个版本写出的文件，得改一个选项。

```rust
use pdfxml::{Annotation, LinkPageNumbering, LinkTarget, XfdfDocument, XfdfParseOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let xml = std::fs::read_to_string("examples/interactive.xfdf")?;
    let options = XfdfParseOptions {
        link_page_numbering: LinkPageNumbering::ZeroBased,
        ..XfdfParseOptions::default()
    };
    let report = XfdfDocument::parse_with_options(&xml, &options)?;
    for annotation in &report.document.annotations {
        if let Annotation::Link(link) = annotation {
            if let Some(LinkTarget::Page { page, .. }) = &link.target {
                println!("链接 {} 指向第 {} 页（页码从 0 起算）", link.base.name.clone().unwrap_or_default(), page);
            }
        }
    }
    Ok(())
}
```

```text
链接 next-page 指向第 2 页（页码从 0 起算）
```

这个选项只影响读。注释自己的 `page` 属性一直是 0 起算的。写回 XFDF 时，`Page` 固定按 1 起算。

## 常见问题

### 看不到日志

库的提示都通过 `log` 输出。程序里没有接入日志库时，看不到这些信息。想看，加上 `env_logger`，在 `main` 的开头调用 `env_logger::init()`。

### 第二个参数写 `None` 编译不过

`export_annotations` 的第二个参数是 `Option<impl AsRef<Path>>`。直接写 `None`，编译器不知道里面是什么类型。写成 `Option::<&str>::None`，或者用 `load_xfdf` 加 `PdfAnnotationExporter::export_to_new_pdf`。

### 找不到中文字体

自由文本里有中文时，要从系统里找一份中文字体。找不到就报错。可以用环境变量 `PDFXML_CJK_FONT` 指定字体文件，在你的程序运行之前设好。写法见[找不到中文字体](cli/README.md#找不到中文字体)。

### 写出来的 XFDF 和原来的不完全一样

库不做逐字节的往返。内容和结构都在，但是有五处可能不同：

- 属性的顺序、缩进和空白。
- 弹窗。能在文档里找到父注释的弹窗，会嵌到父注释里面。
- 页内链接的 `Page`，固定从 1 起算。
- 命令格式里的 `<delete>`。它列出的注释名存在 `deleted_annotation_ids` 里，写回时不写。
- 不认识的注释和扩展。它们的原始内容原样写回。

### 怎么处理错误

所有函数都返回 `pdfxml::Result`。出错时得到一个 `PdfXmlError`，它的说明是一句中文，可以直接给用户看。想按类别处理，匹配它的变体，见 [API 文档](https://docs.rs/pdfxml/latest/pdfxml/enum.PdfXmlError.html)。

数据上的问题都在写文件之前查出来，这类错误不会留下输出文件。只有写文件本身出错时例外，比如磁盘满了。
