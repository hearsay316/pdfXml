# 快速上手

给谁看：想马上把 pdfxml 用起来的人。
读完你能做成三件事：装好命令行工具，三个方向各转一次，在自己的 Rust 项目里调用库。
适用版本：0.2.1 及以后。
更新：2026-12-13。

还不知道 XFDF 和注释是什么，先看[首页](../README.md#它能做什么)。

文中的命令都可以直接复制。命令前面写着在哪个目录运行，后面写着运行完会看到什么。

## 安装命令行工具

1. 安装 Rust。打开 <https://www.rust-lang.org/tools/install>，按页面上的说明做。

2. 打开终端，安装命令行工具：

   ```bash
   cargo install pdfxml-cli
   ```

   要先下载、再编译，得等几分钟。

3. 检查装好了没有：

   ```bash
   pdfxml --version
   ```

   打印出 `pdfxml 0.2.1` 这样的版本号，就是装好了。

## 拿到样例

后面的命令要用仓库里的样例文件。先把仓库下载下来：

```bash
git clone https://github.com/hearsay316/pdfXml.git
cd pdfXml
```

后面的命令都在 `pdfXml` 这个目录里运行。

## 三个方向各转一次

### 把 XFDF 转成新的 PDF

```bash
pdfxml -i examples/sample.xfdf -o sample.pdf
```

屏幕上会滚过几行带时间戳的日志，最后几行是这样：

```text
注释已成功导出到: …/sample.pdf

导出摘要:
  - 注释总数: 12
```

`导出摘要` 的下面还列着每种注释各有多少条。

打开 `sample.pdf`。第一页有一段黄色的高亮、一条下划线、一条删除线、一个便签图标、一个方框、一个圆和一段文字。第二页有一个箭头、一个图章和一个多边形。

日志里带 `WARN` 的行是提示，不是出错。这个样例里有一组表单字段，表单不会写进 PDF。还有一个弹窗找不到它的父注释，这条关联也不写。其余的注释照常转换。

`sample.pdf` 是生成的文件，看完可以删掉。

### 把 XFDF 合并进已有的 PDF

```bash
pdfxml -i examples/samples/cnki-paper-annotations.xml -t examples/samples/cnki-paper.pdf -o my-paper.pdf
```

`-t` 后面是那份已有的 PDF。注释写进的是新文件 `my-paper.pdf`，原来的 `cnki-paper.pdf` 没有被改动。

打开 `my-paper.pdf`。第一页上多了高亮、下划线、波浪线、手绘的线和几个文本框。

这份注释一共 338 条，日志的最后写着 `- 注释总数: 338`。

### 把 PDF 转回 XFDF

```bash
pdfxml --from-pdf -i my-paper.pdf -o exported.xfdf
```

`exported.xfdf` 是文本文件，可以用文本编辑器打开。里面是刚才那 338 条注释。每一条都写着在第几页、放在页面的什么位置。

## 在自己的 Rust 项目里调用库

1. 回到上一级目录，新建一个项目，加上 pdfxml 这个依赖：

   ```bash
   cd ..
   cargo new annotate
   cd annotate
   cargo add pdfxml
   ```

   `cargo add` 会在 `Cargo.toml` 里加上 pdfxml 这个依赖。

2. 把 `src/main.rs` 换成：

   ```rust
   use pdfxml::{load_xfdf, PdfAnnotationExporter};
   use std::path::Path;

   fn main() -> Result<(), Box<dyn std::error::Error>> {
       // 读一份 XFDF 文件
       let document = load_xfdf("../pdfXml/examples/sample.xfdf")?;
       println!("读到 {} 条注释", document.annotations.len());

       // 把注释写进一个新建的 PDF
       PdfAnnotationExporter::new().export_to_new_pdf(&document, Path::new("annotated.pdf"))?;
       println!("生成了 annotated.pdf");
       Ok(())
   }
   ```

3. 运行：

   ```bash
   cargo run
   ```

   第一次要编译，得等几分钟。最后两行是：

   ```text
   读到 12 条注释
   生成了 annotated.pdf
   ```

   `annotate` 目录里多了一个 `annotated.pdf`。打开它，内容和 `sample.pdf` 一样。

## 接下来

- 每个参数是什么意思，见[命令行手册](../cli/README.md)。
- 读 PDF、看诊断信息、用严格模式，见[使用指南](../SDK_GUIDE.md)。
- 哪种注释支持到什么程度，见[支持清单](../ANNOTATION_SUPPORT.md)。

## 遇到问题

### 提示找不到中文字体

自由文本里有中文时，pdfxml 要从系统里找一份中文字体。Windows 和 macOS 自带，不用管。Linux 上没装中文字体时报错，错误信息里会提到 `PDFXML_CJK_FONT`。解决办法见[命令行手册](../cli/README.md#找不到中文字体)。

### 转换时出现 WARN

`WARN` 是提示，不是出错。它说明文件里有一些内容没有写进 PDF，比如还不支持的注释类型。其余的注释照常转换。

想让它遇到问题就停下，用严格模式，见[命令行手册](../cli/README.md#严格模式)。
