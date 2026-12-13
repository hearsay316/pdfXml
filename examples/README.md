# examples：样例和示例程序

给谁看：第一次用 pdfxml 的人，想在仓库里找个文件练手。
适用的版本：0.3.0 及以后。更新：2026-12-13。

读完这份说明，你能知道每个样例是什么、适合试哪一件事，并且能自己转一遍。

下面的命令都在仓库的根目录运行。还没有安装命令行工具的话，先看[快速上手](../docs/quickstart.md)。

## 小样例

这些文件都很小，可以用文本编辑器直接打开。

XFDF 是一种用 XML 写的文件，后缀是 `.xfdf`。它把一份 PDF 的注释单独存下来。

| 文件 | 内容 |
|---|---|
| `minimal.xfdf` | 2 条注释：一张便签、一条高亮 |
| `sample.xfdf` | 12 条，常见类型各一条：便签、高亮、下划线、删除线、自由文本、方框、圆、直线、图章、多边形、墨迹、弹窗 |
| `advanced-annotations.xfdf` | 7 条：自由文本 2 条，方框、圆、直线、多边形、折线各 1 条 |
| `interactive.xfdf` | 4 条：链接 2 条、插入符 2 条 |
| `skipped-annotations.pdf` | 两页的 PDF，里面有 4 条注释。一条便签读得出来。另外 3 条读不出来：一条涂黑、一个表单控件、一个填充色写坏的圆 |

## 示例程序

`examples/` 下的三个 `.rs` 文件是完整的程序。它们演示怎么在自己的 Rust 项目里调用库。

| 文件 | 做什么 | 生成的文件 |
|---|---|---|
| `xfdf_to_pdf.rs` | 读 `sample.xfdf`，把注释写进一个新建的 PDF | `target/pdfxml-example-sample.pdf` |
| `merge_into_pdf.rs` | 读 `samples/cnki-paper-annotations.xml`，把注释合并进 `samples/cnki-paper.pdf` | `target/pdfxml-example-merged.pdf` |
| `pdf_to_xfdf.rs` | 读出 `samples/cnki-paper-annotated.pdf` 里的注释，写成 XFDF | `target/pdfxml-example-exported.xfdf` |

运行其中一个，在仓库的根目录执行：

```bash
cargo run --example xfdf_to_pdf
```

运行的最后两行是：

```text
读到 12 条注释
生成了 …/target/pdfxml-example-sample.pdf
```

第二行是生成文件的完整路径。你的机器上，仓库所在的位置不一样，路径也不一样。

## 大样例：`samples/`

这里是两份真实的文档，还有围绕它们做的注释。

它们比较大（0.5 到 22 MB），只放在仓库里，不随发布的库一起打包。

注释文件分两种。名字带 `annotations` 的，是在 WebViewer 里做的注释。WebViewer 是 Apryse 公司做的网页版 PDF 阅读器。名字带 `read-back` 的，是 pdfxml 从带注释的 PDF 里读出来的注释。

### 知网论文

一份 23 页的论文，从中国知网下载。下载下来的文件没有注释。

| 文件 | 是什么 | 大小 |
|---|---|---|
| `cnki-paper.pdf` | 论文本身，没有注释 | 1.6 MB |
| `cnki-paper-annotations.xml` | 在 WebViewer 里给这篇论文做的注释：327 条，另有 11 个弹窗 | 0.9 MB |
| `cnki-paper-annotated.pdf` | 把上面这些注释写进论文以后的 PDF，共 338 条。它由旧版本的工具生成 | 5.5 MB |

`cnki-paper.pdf` 有一处不规范的写法，pdfxml 能直接读它。读取时有一条警告，原文件不会被修改。规则写在 [ANNOTATION_SUPPORT.md](../ANNOTATION_SUPPORT.md) 里。

### Word 报告

一份 71 页的报告，用 Word 导出。导出的文件没有注释。

| 文件 | 是什么 | 大小 |
|---|---|---|
| `word-report.pdf` | 报告本身，没有注释 | 16 MB |
| `word-report-annotations.xml` | 在 WebViewer 里给这份报告做的注释：103 条，另有 41 个弹窗 | 0.5 MB |
| `word-report-annotated.pdf` | 把上面这些注释写进报告以后的 PDF，共 103 条。它由旧版本的工具生成 | 22 MB |
| `word-report-roundtrip.pdf` | 把注释读出来，再合并回报告的结果。它由旧版本的工具生成 | 22 MB |
| `word-report-read-back.xfdf` | 从 `word-report-annotated.pdf` 里读出来的注释，共 103 条 | 0.5 MB |
| `word-report-read-back-doubled.xfdf` | 从一份把注释写了两遍的报告里读出来的注释，共 206 条 | 0.9 MB |
| `word-report-damaged.pdf` | 一份早期的输出文件，内部缺了一个对象。pdfxml 读它时会报错 | 16 MB |

### 用这些样例试三件事

下面的命令直接写 `pdfxml`。没有安装命令行工具的话，把每条命令开头的 `pdfxml` 换成 `cargo run -p pdfxml-cli --`。

```bash
# 从带注释的 PDF 里读出注释，写成 XFDF
pdfxml --from-pdf -i examples/samples/cnki-paper-annotated.pdf -o exported.xfdf

# 把 XFDF 里的注释合并进一份已有的 PDF。原文件不变，结果写成新文件
pdfxml -i examples/samples/cnki-paper-annotations.xml -t examples/samples/cnki-paper.pdf -o merged.pdf

# 读一份内部损坏的 PDF：会报错，不会生成文件
pdfxml --from-pdf -i examples/samples/word-report-damaged.pdf -o never-created.xfdf  # 预期失败
```

前两条命令各在仓库的根目录生成一个文件：`exported.xfdf` 和 `merged.pdf`。它们是用来看结果的，看完可以删掉。

### 旧名字

2026-12-13 以前，这些文件直接放在 `examples/` 下，名字是下载时留下的。旧文档和旧的提交记录用的还是左边的名字。

| 旧名字 | 新名字 |
|---|---|
| `mwnodbDo.pdf` | `samples/cnki-paper.pdf` |
| `cc.xml` | `samples/cnki-paper-annotations.xml` |
| `cc.pdf` | `samples/cnki-paper-annotated.pdf` |
| `WTchbOFP.pdf` | `samples/word-report.pdf` |
| `index.xml` | `samples/word-report-annotations.xml` |
| `out.pdf` | `samples/word-report-annotated.pdf` |
| `out2.pdf` | `samples/word-report-roundtrip.pdf` |
| `exported.xfdf` | `samples/word-report-read-back.xfdf` |
| `exported34.xfdf` | `samples/word-report-read-back-doubled.xfdf` |
| `output.pdf` | `samples/word-report-damaged.pdf` |
