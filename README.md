# pdfxml

[English](#english) | [中文](#中文)

---

## 中文

`pdfxml` 是一个 **Rust 库 crate**，用于在 XFDF/XML 与 PDF 注释之间进行转换。

注意：
- `pdfxml` **只提供库能力，不提供 CLI 可执行程序**
- 命令行工具请安装 **`pdfxml-cli`**

### 功能概览

- 解析 XFDF/XML 注释
- 将 XFDF/XML 注释导出到新 PDF
- 将 XFDF/XML 注释合并到现有 PDF
- 从 PDF 中提取注释并导出为 XFDF
- 支持常见注释类型：Text、Highlight、Underline、StrikeOut、Squiggly、FreeText、Square、Circle、Line、Polygon、PolyLine、Ink、Stamp、Popup、Link、Caret
- 0.2.0 新增 Link / Caret、XFDF 结构化诊断和严格模式，以及 Intent、FreeText 引出线/内边距、Border/Dash；XFDF 与 Apryse WebViewer 12.2.1 互通。完整范围见 `ANNOTATION_SUPPORT.md`
- 0.2.1 把三处行为对齐 Apryse WebViewer 12.2.1：链接目的地里的 `NaN`、自由文本的底色、读 PDF 时自由文本的文字色。公开接口没变，见下面“0.2.1 的变化”

### 0.2.1 的变化

公开接口和 0.2.0 一样，接入的代码不用改。有三处行为和 0.2.0 不同，都是照 Apryse WebViewer 12.2.1 的实际做法改的：

- **链接目的地里的 `NaN`。** WebViewer 在缩放比例没定时会写 `Zoom="NaN"`。现在它和空串一样处理：不写这个参数，阅读器沿用当前值。0.2.0 读到它会跳过整条链接。`Left`、`Top` 同样处理；无穷大和乱写的值照旧报错。
- **自由文本的底色。** XFDF 里自由文本的 `color` 是背景色。写 PDF 时外观流现在会把它铺满文本框，0.2.0 只存不画。所以 **`color="#000000"` 的自由文本会显示成黑底**，WebViewer 里本来就是这样。要黑字，把 `color` 删掉，或者换成浅色并另写 `TextColor`。
- **读 PDF 时的文字色。** 自由文本的文字色只从 `/TextColor`、默认样式串和默认外观串里取，不再退到注释的主色 `/C`（在自由文本上它是背景色）。都没有时文字色为空：导出的 XFDF 不带 `TextColor`，写 PDF 时按黑色。

依赖升了版本：`quick-xml` 0.36 → 0.42，`ttf-parser` 0.21 → 0.25，`base64` 0.22 → 0.23。自己的项目里如果也直接依赖这几个包，版本要求不用改：要求和 `pdfxml` 的合不到一起时，Cargo 会各留一份，多编译一份。想只留一份，把自己的要求也升上去。用 `--locked` 构建的项目要先更新锁文件。

### 0.2.0 的 XFDF 升级

可使用仓库中的 `examples/interactive.xfdf` 验证链接和插入符：

```bash
cargo run -p pdfxml-cli -- --strict -i examples/interactive.xfdf -o interactive.pdf
cargo run -p pdfxml-cli -- --from-pdf -i interactive.pdf -o interactive-roundtrip.xfdf
```

第二批高级属性示例包含 7 条注释，可验证引出线、箭头、虚线、细线宽和透明度：

```bash
cargo run -p pdfxml-cli -- --strict -i examples/advanced-annotations.xfdf -o advanced.pdf
cargo run -p pdfxml-cli -- --from-pdf -i advanced.pdf -o advanced-roundtrip.xfdf
cargo run -p pdfxml-cli -- --strict -i advanced-roundtrip.xfdf -o advanced-roundtrip.pdf
```

Intent 元数据往返不代表执行测量/云线；bevelled/inset/underline 目前仅写字典、由阅读器生成外观，转换会明确提示。

SDK 新增 `load_xfdf_with_options`、`XfdfDocument::parse_with_report` 和 `pdf_conversion_warnings()`。
严格模式校验当前支持的 XFDF 结构，不代表全部数据都能映射到 PDF。
本批有公开结构体/枚举变更，接入迁移见 `SDK_GUIDE.md` 第 9 节；发布状态与验证记录见 `XFDF_UPGRADE_PROGRESS.md`。

PDF 输入兼容修复：直接接收 `xref 0 175` 这类交叉引用表头共行的文件，库在内存中适配分隔符，不要求预处理或修改原 PDF。读取与合并使用同一入口；已用 `examples/samples/cnki-paper-annotations.xml` 和原始 `examples/samples/cnki-paper.pdf` 验证，具体边界见 `ANNOTATION_SUPPORT.md`。

**从 0.1.1 升级：** 页内链接目的地的 `Page` 默认从 1 起算（0.1.x 从 0 起算），和 Apryse WebViewer 一致。要读按 0.1.x 行为写出的文件，把 `XfdfParseOptions::link_page_numbering` 设成 `LinkPageNumbering::ZeroBased`（CLI 用 `--link-pages zero`）。注释自己的 `page` 属性不变，仍从 0 起算。另有几个公开结构体新增了字段，用字面量构造的代码要补齐，迁移步骤见 `SDK_GUIDE.md` 第 9 节。

### 安装

#### 作为库使用

```toml
[dependencies]
pdfxml = "0.2.1"
```

#### 安装 CLI

```bash
cargo install pdfxml-cli
```

### 库示例

#### XFDF -> PDF

```rust
use pdfxml::{export_annotations, load_xfdf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = load_xfdf("annotations.xfdf")?;
    export_annotations(&doc, Some("original.pdf"), "annotated.pdf")?;
    Ok(())
}
```

#### PDF -> XFDF

```rust
use pdfxml::{export_pdf_annotations_to_xfdf, load_annotations_from_pdf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = load_annotations_from_pdf("annotated.pdf")?;
    println!("注释数量: {}", doc.annotations.len());
    export_pdf_annotations_to_xfdf("annotated.pdf", "annotated.xfdf")?;
    Ok(())
}
```

### 文档

- API 文档（docs.rs）：<https://docs.rs/pdfxml>
- SDK 文档：`SDK_GUIDE.md`
- 注释支持范围：`ANNOTATION_SUPPORT.md`
- CLI 文档：`cli/README.md`

### 开发与测试

```bash
cargo test --workspace
```

### 中文 FreeText 字体

当导出包含中文的 FreeText 注释时，程序会尝试从系统中寻找可用 CJK 字体。
如需显式指定字体，可设置环境变量：

```bash
PDFXML_CJK_FONT=/path/to/font.ttf
```

### 许可证

本项目采用 MIT 许可证。详情见仓库中的 `LICENSE` 文件。

### 致谢

- Adobe XFDF 规范
- `lopdf`、`quick-xml`、`ttf-parser` 等 Rust 生态项目
- Rust 社区

---

## English

`pdfxml` is a **Rust library crate** for converting between XFDF/XML and PDF annotations.

Important:
- `pdfxml` provides **library APIs only; it does not ship a CLI binary**
- For command-line usage, install **`pdfxml-cli`**

### Features

- Parse XFDF/XML annotations
- Export XFDF/XML annotations into a new PDF
- Merge XFDF/XML annotations into an existing PDF
- Extract annotations from PDF and export them as XFDF
- Supports common annotation types: Text, Highlight, Underline, StrikeOut, Squiggly, FreeText, Square, Circle, Line, Polygon, PolyLine, Ink, Stamp, Popup, Link, Caret
- 0.2.0 adds Link/Caret, structured XFDF diagnostics, opt-in strict parsing, Intent, FreeText callouts/fringe, and Border/Dash, and interoperates with Apryse WebViewer 12.2.1
- 0.2.1 aligns three behaviours with Apryse WebViewer 12.2.1: `NaN` in link destinations, and the background and text colour of FreeText. The public API is unchanged; see “Changes in 0.2.1” below

### Changes in 0.2.1

The public API is the same as in 0.2.0, so calling code needs no changes. Three behaviours differ from 0.2.0, each matched to what Apryse WebViewer 12.2.1 actually does:

- **`NaN` in link destinations.** WebViewer writes `Zoom="NaN"` when the zoom level is not set. It is now handled like an empty string: the parameter is left out and the reader keeps its current value. 0.2.0 skipped the whole link. `Left` and `Top` are handled the same way; infinity and other invalid values are still errors.
- **FreeText background.** In XFDF the FreeText `color` is a background colour. When writing a PDF, the appearance stream now fills the text box with it; 0.2.0 stored it without painting it. So **a FreeText with `color="#000000"` now shows as a black box**, which is what WebViewer already did. For black text, remove `color`, or use a light colour and set `TextColor` separately.
- **Text colour when reading a PDF.** The FreeText text colour is taken only from `/TextColor`, the default style string and the default appearance string. It no longer falls back to the annotation's main colour `/C`, which is the background colour on a FreeText. When neither has one, the text colour is empty: the exported XFDF has no `TextColor`, and PDF output uses black.

Dependencies were upgraded: `quick-xml` 0.36 → 0.42, `ttf-parser` 0.21 → 0.25, `base64` 0.22 → 0.23. If your own project depends on these crates directly, its version requirements can stay as they are. Where they cannot be met by the same version as `pdfxml`'s, Cargo keeps one copy of each and compiles both. To keep a single copy, raise your own requirements. Projects that build with `--locked` need to update their lock file first.

### XFDF upgrade in 0.2.0

Try `examples/interactive.xfdf` with `cargo run -p pdfxml-cli -- --strict -i examples/interactive.xfdf -o interactive.pdf`.
Try the seven-annotation advanced sample with `cargo run -p pdfxml-cli -- --strict -i examples/advanced-annotations.xfdf -o advanced.pdf`.
Callout/solid/dashed appearances are generated explicitly; measurement/cloud intents remain metadata, and bevelled/inset/underline appearances are left to the reader with conversion warnings.
Use `load_xfdf_with_options` or `XfdfDocument::parse_with_report` to inspect diagnostics and `pdf_conversion_warnings()` before PDF export.
Strict parsing is not a lossless-PDF guarantee. Public struct/enum changes require migration; see `SDK_GUIDE.md` section 9 and `XFDF_UPGRADE_PROGRESS.md`.

PDF loading and merging now accept an inline classic xref header such as `xref 0 175` through a shared in-memory compatibility path. No source-file preprocessing is required. This has been verified with the original `examples/samples/cnki-paper.pdf`; see `ANNOTATION_SUPPORT.md` for the limits.

**Upgrading from 0.1.1:** internal link destinations now read `Page` as one-based by default (0.1.x read it as zero-based), matching Apryse WebViewer. To read files written for the 0.1.x behaviour set `XfdfParseOptions::link_page_numbering` to `LinkPageNumbering::ZeroBased` (`--link-pages zero` in the CLI). The `page` attribute of annotations is unchanged and still zero-based. A few public structs gained fields, so struct literals need updating; see `SDK_GUIDE.md` section 9.

### Installation

#### Use as a library

```toml
[dependencies]
pdfxml = "0.2.1"
```

#### Install the CLI

```bash
cargo install pdfxml-cli
```

### Library examples

#### XFDF -> PDF

```rust
use pdfxml::{export_annotations, load_xfdf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = load_xfdf("annotations.xfdf")?;
    export_annotations(&doc, Some("original.pdf"), "annotated.pdf")?;
    Ok(())
}
```

#### PDF -> XFDF

```rust
use pdfxml::{export_pdf_annotations_to_xfdf, load_annotations_from_pdf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = load_annotations_from_pdf("annotated.pdf")?;
    println!("annotation count: {}", doc.annotations.len());
    export_pdf_annotations_to_xfdf("annotated.pdf", "annotated.xfdf")?;
    Ok(())
}
```

### Documentation

- API docs (docs.rs): <https://docs.rs/pdfxml>
- SDK guide: `SDK_GUIDE.md`
- Annotation support matrix: `ANNOTATION_SUPPORT.md`
- CLI guide: `cli/README.md`

### Development

```bash
cargo test --workspace
```

### CJK FreeText fonts

When exporting Chinese or other CJK FreeText annotations, the crate will try to locate a usable system font.
You can also specify one explicitly:

```bash
PDFXML_CJK_FONT=/path/to/font.ttf
```

### License

This project is licensed under the MIT License. See the `LICENSE` file in the repository for details.

### Acknowledgements

- Adobe XFDF specification
- Rust ecosystem projects such as `lopdf`, `quick-xml`, and `ttf-parser`
- The Rust community
