# pdfxml

[English](#english) | [中文](#中文)

---

## 中文

把 PDF 里的注释单独存成文件，或者把这样的文件合并回 PDF。

给谁看：第一次来的人。
适用版本：0.3.0 及以后。
更新：2026-12-13。

### 它能做什么

读 PDF 的时候，你会在页面上做标记：高亮一段话、贴一张便签、画一个箭头。
这些标记叫**注释**。

注释可以单独存成一个文件，和 PDF 分开保存。
这种文件的格式叫 XFDF，后缀是 `.xfdf`。

pdfxml 能做三件事：

1. 把 XFDF 文件里的注释写进一个新建的 PDF。
2. 把 XFDF 文件里的注释合并进一份已有的 PDF。原来的 PDF 不动。
3. 把 PDF 里已有的注释读出来，存成 XFDF 文件。

pdfxml 的做法以 Apryse WebViewer 12.2.1 为准。
WebViewer 是 Apryse 公司做的网页版 PDF 阅读器。

![一篇论文的第一页，上面有高亮、下划线、手绘的线和几段文字](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/images/annotated-paper.png?raw=true)

上图是把 327 条注释合并进一篇论文以后的样子。

### 三分钟试用

1. 安装命令行工具。先装好 [Rust](https://www.rust-lang.org/tools/install)，再运行：

   ```bash
   cargo install pdfxml-cli
   ```

2. 下载本仓库，把里面的一个样例转成 PDF：

   ```bash
   git clone https://github.com/hearsay316/pdfXml.git
   cd pdfXml
   pdfxml -i examples/sample.xfdf -o sample.pdf
   ```

3. 打开 `sample.pdf`。第一页多了三样标记：一段黄色的高亮、一条下划线、一条删除线。还有一个便签图标、一个方框、一个圆和一段文字。第二页多了一个箭头、一个图章和一个多边形。

第 2 步会打印几行带时间戳的日志，最后几行是这样：

```text
注释已成功导出到: …/sample.pdf

导出摘要:
  - 注释总数: 12
```

中间带 `WARN` 的行是提示，不是出错。这个样例里有一组表单字段，它们不会写进 PDF。

`sample.pdf` 是生成的文件，看完可以删掉。

### 能做和做不了的事

| 能做 | 做不了 |
|---|---|
| 读 XFDF 文件，也读用 XML 写的注释文件（后缀是 `.xml`） | 读 FDF 这种不用 XML 写的格式 |
| 把注释写进新建的 PDF，或者合并进已有的 PDF | 往 PDF 里填表单 |
| 把 PDF 里的注释读出来，存成 XFDF 文件 | 读出附件、声音、涂黑这三类注释 |
| 便签、高亮、自由文本、图形、墨迹、图章、链接等 16 种注释 | 自由文本的富文本排版，文字按纯文本画 |

每种注释支持到什么程度，见[支持清单](https://github.com/hearsay316/pdfXml/blob/0.3.1/ANNOTATION_SUPPORT.md)。

### 两个包

pdfxml 分成两个包。

- **命令行工具**：包名是 `pdfxml-cli`，安装后的命令叫 `pdfxml`。适合直接转换文件。
- **库**：包名是 `pdfxml`。适合在自己的 Rust 程序里调用。

在自己的项目里用库，在 `Cargo.toml` 里写上：

```toml
[dependencies]
pdfxml = "0.3.1"
```

### 更多文档

- [快速上手](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/quickstart.md)：从安装到三个方向各转一次，再到调用库的第一个程序
- [命令行手册](https://github.com/hearsay316/pdfXml/blob/0.3.1/cli/README.md)：每个任务怎么做，每个参数是什么意思，常见的报错
- [使用指南](https://github.com/hearsay316/pdfXml/blob/0.3.1/SDK_GUIDE.md)：在自己的程序里调用库
- [支持清单](https://github.com/hearsay316/pdfXml/blob/0.3.1/ANNOTATION_SUPPORT.md)：每种注释支持到什么程度，哪些内容还不支持
- [和 WebViewer 互通](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/webviewer.md)：照着 WebViewer 的哪些规则做，哪里不一样
- [升级与迁移](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/upgrading.md)：每个版本改了什么，代码要怎么改
- [开发指南](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/develop.md)：怎么编译、怎么跑测试、怎么发版
- [样例说明](https://github.com/hearsay316/pdfXml/blob/0.3.1/examples/README.md)：仓库里的样例文件和示例程序
- [API 文档](https://docs.rs/pdfxml)

### 参与开发

想改代码，或者想发一个新版本，看[开发指南](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/develop.md)。它写了目录结构、怎么编和怎么测、改完要做哪些检查、怎么发版。

和 WebViewer 互通还剩几个阶段没做。写在[后续计划](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/webviewer-plan.md)里。

### 许可证

MIT。声明在 `Cargo.toml` 的 `license` 一栏。

### 致谢

注释的格式遵循 Adobe 的 XFDF 规范。pdfxml 的底层用了三个开源项目：读写 PDF 的 `lopdf`，解析 XML 的 `quick-xml`，读字体文件的 `ttf-parser`。

---

## English

Save the annotations of a PDF into a separate file, or merge such a file back into a PDF.

For: first-time visitors.
Applies to: 0.3.0 and later.
Updated: 2026-12-13.

### What it does

While reading a PDF you mark up the page: you highlight a sentence, add a sticky note, draw an arrow.
These marks are called **annotations**.

Annotations can be saved in a file of their own, separate from the PDF.
The format is called XFDF and the file name ends in `.xfdf`.

pdfxml does three things:

1. It writes the annotations of an XFDF file into a new PDF.
2. It merges the annotations of an XFDF file into an existing PDF. The original PDF is left untouched.
3. It reads the annotations of a PDF and saves them as an XFDF file.

pdfxml follows the behaviour of Apryse WebViewer 12.2.1.
WebViewer is a PDF viewer for web pages, made by Apryse.

![The first page of a paper with highlights, underlines, drawn lines and a few text boxes](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/images/annotated-paper.png?raw=true)

The picture shows a paper after 327 annotations were merged into it.

### Try it in three minutes

1. Install the command-line tool. Install [Rust](https://www.rust-lang.org/tools/install) first, then run:

   ```bash
   cargo install pdfxml-cli
   ```

2. Download this repository and convert one of its samples:

   ```bash
   git clone https://github.com/hearsay316/pdfXml.git
   cd pdfXml
   pdfxml -i examples/sample.xfdf -o sample.pdf
   ```

3. Open `sample.pdf`. The first page has a yellow highlight, an underline, a strike-through, a sticky-note icon, a box, a circle and a text box. The second page has an arrow, a stamp and a polygon.

Step 2 prints a few lines of logging. The output of the tool is in Chinese. The last lines look like this:

```text
注释已成功导出到: …/sample.pdf

导出摘要:
  - 注释总数: 12
```

They say that the file was exported and that it holds 12 annotations. Lines marked `WARN` are hints, not errors. The sample contains form fields, and they are not written into the PDF.

### What it can and cannot do

| It can | It cannot |
|---|---|
| Read XFDF files, including annotation files written as XML | Read formats that are not XML, such as FDF |
| Write annotations into a new PDF, or merge them into an existing PDF | Fill in PDF forms |
| Read the annotations of a PDF and save them as XFDF | Read file attachments, sounds and redactions |
| 16 annotation types: sticky notes, highlights, free text, shapes, ink, stamps, links and more | Lay out rich text: free text is drawn as plain text |

The details are in the support list, which is written in Chinese: [ANNOTATION_SUPPORT.md](https://github.com/hearsay316/pdfXml/blob/0.3.1/ANNOTATION_SUPPORT.md).

### Two packages

- **Command-line tool**: the package is `pdfxml-cli`, the command is `pdfxml`.
- **Library**: the package is `pdfxml`. Use it from your own Rust program.

To use the library, add this to `Cargo.toml`:

```toml
[dependencies]
pdfxml = "0.3.1"
```

### More documentation

The documents below are written in Chinese.

- [Quick start](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/quickstart.md)
- [Command-line manual](https://github.com/hearsay316/pdfXml/blob/0.3.1/cli/README.md)
- [Guide to the library](https://github.com/hearsay316/pdfXml/blob/0.3.1/SDK_GUIDE.md)
- [Support list](https://github.com/hearsay316/pdfXml/blob/0.3.1/ANNOTATION_SUPPORT.md)
- [Interoperability with WebViewer](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/webviewer.md)
- [Upgrading](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/upgrading.md)
- [Developer guide](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/develop.md)
- [Samples and example programs](https://github.com/hearsay316/pdfXml/blob/0.3.1/examples/README.md)
- [API documentation](https://docs.rs/pdfxml)

### Contributing

To change the code or to publish a new release, read the developer guide. It is written in Chinese: [docs/develop.md](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/develop.md).

A few stages of the WebViewer work are still open. They are listed in the follow-up plan, also in Chinese: [docs/webviewer-plan.md](https://github.com/hearsay316/pdfXml/blob/0.3.1/docs/webviewer-plan.md).

### Licence

MIT. The declaration is in the `license` field of `Cargo.toml`.

### Acknowledgements

The annotation format follows Adobe's XFDF specification. pdfxml builds on three open-source projects: `lopdf` reads and writes PDF, `quick-xml` parses XML, and `ttf-parser` reads font files.
