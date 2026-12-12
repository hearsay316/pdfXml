# pdfxml-cli

[English](#english) | [中文](#中文)

---

## 中文

`pdfxml-cli` 是 `pdfxml` 项目的命令行工具。

注意：
- 命令行工具包名是 **`pdfxml-cli`**
- 安装后可执行文件名是 **`pdfxml`**
- 库能力由 **`pdfxml`** crate 提供

### 安装

```bash
cargo install pdfxml-cli
```

### 功能

- XFDF/XML -> 新 PDF
- XFDF/XML -> 合并到现有 PDF
- PDF -> XFDF
- 支持常见注释类型导入/导出

### 用法

#### XFDF -> PDF

```bash
pdfxml -i annotations.xfdf -o output.pdf
```

#### XFDF -> 现有 PDF

```bash
pdfxml -i annotations.xfdf -t original.pdf -o annotated.pdf
```

#### PDF -> XFDF

```bash
pdfxml --from-pdf -i annotated.pdf -o exported.xfdf
```

#### 详细日志

```bash
pdfxml -i annotations.xfdf -t original.pdf -o annotated.pdf -v
```

#### 严格 XFDF 校验（当前源码，尚未发布）

```bash
cargo run -p pdfxml-cli -- --strict -i examples/interactive.xfdf -o interactive.pdf
```

默认兼容模式显示警告并转换支持的数据。`--strict` 遇到无效属性、历史结构或未实现的注释时失败，不可与 `--from-pdf` 同时使用。
表单、富文本样式等 PDF 转换限制仍会另外提示；严格解析不等于无损转换。

#### 页内跳转的页码基数

```bash
pdfxml -i links.xfdf -o out.pdf                     # Page="1" 是第一页（Apryse WebViewer 的写法）
pdfxml -i links.xfdf -o out.pdf --link-pages zero   # Page="0" 是第一页（0.1.x 的历史写法）
```

默认从 1 起算。注释自己的 `page` 属性不受影响，始终从 0 起算。导出 XFDF 时页内跳转也按从 1 起算写。

#### PDF -> XFDF 时被跳过的注释

PDF 里读不了的注释（不支持的类型，例如涂黑；或字段损坏）不会静默消失：每一条都有一条警告，
摘要里写明“跳过 N 条”。其余注释照常导出。

### 参数

- `-i, --input <FILE>`：输入文件
- `-o, --output <FILE>`：输出文件
- `-t, --target-pdf <FILE>`：目标 PDF
- `--from-pdf`：从 PDF 导出 XFDF
- `--link-pages <one|zero>`：页内跳转 `Page` 的页码基数，默认 `one`
- `--strict`：严格校验 XFDF 输入（当前源码新增）
- `-v, --verbose`：详细日志

### 路径解析

CLI 支持在 workspace 根目录或 `cli/` 子目录中运行。
对于相对路径，会优先按当前目录解析；如果找不到，也会尝试按上一级目录解析。

### 中文 FreeText 字体

如需显式指定 CJK 字体，可设置：

```bash
PDFXML_CJK_FONT=/path/to/font.ttf
```

### 许可证

本项目采用 MIT 许可证。详情见仓库中的 `LICENSE` 文件。

### 相关项目

- 库 crate：`pdfxml`
- API 文档：<https://docs.rs/pdfxml>
- CLI API 文档：<https://docs.rs/pdfxml-cli>
- 仓库：<https://github.com/hearsay316/pdfXml.git>

---

## English

`pdfxml-cli` is the command-line tool for the `pdfxml` project.

Important:
- The package name is **`pdfxml-cli`**
- The installed executable name is **`pdfxml`**
- Library APIs are provided by the **`pdfxml`** crate

### Installation

```bash
cargo install pdfxml-cli
```

### Features

- XFDF/XML -> new PDF
- XFDF/XML -> existing PDF
- PDF -> XFDF
- Import/export support for common annotation types

### Usage

#### XFDF -> PDF

```bash
pdfxml -i annotations.xfdf -o output.pdf
```

#### XFDF -> existing PDF

```bash
pdfxml -i annotations.xfdf -t original.pdf -o annotated.pdf
```

#### PDF -> XFDF

```bash
pdfxml --from-pdf -i annotated.pdf -o exported.xfdf
```

#### Verbose logging

```bash
pdfxml -i annotations.xfdf -t original.pdf -o annotated.pdf -v
```

#### Strict XFDF validation (unreleased source)

```bash
cargo run -p pdfxml-cli -- --strict -i examples/interactive.xfdf -o interactive.pdf
```

Compatibility mode reports warnings and converts supported annotations. `--strict` rejects invalid attributes, legacy structures, and unsupported annotations; it conflicts with `--from-pdf`.
Conversion limitations are reported separately: strict parsing does not guarantee lossless PDF output.

#### Page numbering of internal links

```bash
pdfxml -i links.xfdf -o out.pdf                     # Page="1" is the first page (Apryse WebViewer)
pdfxml -i links.xfdf -o out.pdf --link-pages zero   # Page="0" is the first page (the 0.1.x behaviour)
```

The default starts at 1. The `page` attribute of annotations is not affected and always starts at 0.
Exported XFDF also writes internal link destinations starting at 1.

#### Skipped annotations when exporting XFDF from a PDF

Annotations that cannot be read (unsupported types such as redactions, or damaged fields) do not
disappear silently: each one produces a warning and the summary states how many were skipped.

### Arguments

- `-i, --input <FILE>`: input file
- `-o, --output <FILE>`: output file
- `-t, --target-pdf <FILE>`: target PDF
- `--from-pdf`: export XFDF from PDF
- `--link-pages <one|zero>`: page numbering of internal link `Page`, default `one`
- `--strict`: validate XFDF input strictly (new in current source)
- `-v, --verbose`: verbose logging

### Path resolution

The CLI can be run from the workspace root or from the `cli/` subdirectory.
For relative paths, it first resolves against the current directory, then falls back to the parent directory when needed.

### CJK FreeText fonts

To explicitly specify a CJK font:

```bash
PDFXML_CJK_FONT=/path/to/font.ttf
```

### License

This project is licensed under the MIT License. See the `LICENSE` file in the repository for details.

### Related crates

- Library crate: `pdfxml`
- API docs: <https://docs.rs/pdfxml>
- CLI API docs: <https://docs.rs/pdfxml-cli>
- Repository: <https://github.com/hearsay316/pdfXml.git>
