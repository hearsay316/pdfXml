# 升级与迁移

给谁看：从旧版本升级 pdfxml 的人。
读完你能知道：每个版本改了什么，自己的代码要怎么改。
适用版本：从 0.1.x 升到 0.3.1。
更新：2026-12-13。

0.3.1 只改了两份首页，代码和 0.3.0 一样，见“0.3.1”一节。
0.3.0 没有加新功能。转换的结果和 0.2.1 只有两处不同。调用库的代码有三处可能要改，见“0.3.0”一节。
0.2.1 没有改公开的接口，接入的代码不用改。只有行为上的三处变化，见“0.2.1”一节。
从 0.1.x 升上来，还要看“0.2.0”一节：公开的类型变了，有的代码要改。

## 0.3.1

0.3.1 和 0.3.0 的代码一样。转换的结果相同，公开的接口相同，用法也没变。升级不用改任何东西。

只改了两份首页。0.3.0 的首页只有中文，英文拆到了另一个文件里。crates.io 的页面上只显示一个文件，所以那里看不到英文。0.3.1 把中英文写回了同一个文件：`README.md` 和 `cli/README.md` 都是中文在前、英文在后。

## 0.3.0

0.3.0 做的是整理：大的文件拆成了小的，文档重写了，每次推送都自动跑一遍检查。没有加新功能。

### 转换结果的变化

| 改了什么 | 0.2.1 | 0.3.0 |
|---|---|---|
| 从 PDF 读出直线时，两端坐标的写法 | 带一串浮点的尾数，比如 `80.29409790039063` | 短的写法，`80.2941` |
| 读不了的注释写不写日志 | 两个读 PDF 的函数都写 | 只有 `load_annotations_from_pdf` 写，每条注释一行 |

第二行要说明一下。`load_annotations_from_pdf_with_report` 把读不了的注释列在返回的清单里。0.3.0 起它不再写日志，怎么提示由调用方决定。

除了第一行，同一份输入在两个版本里生成的文件逐字节相同。

### 代码要怎么改

调用库的代码有三处可能要改：

1. **删除对 5 个错误变体的匹配。** `PdfXmlError` 里的 `DateParse`、`ColorParse`、`CoordinateParse`、`InvalidPageObject`、`UpdatePageFailed` 删掉了。库从来没有返回过它们。匹配 `PdfXmlError` 时写到了它们的，删掉那几个分支。弃用标记没有随版本发出去，所以用 0.2.1 时编译器没有提示过。
2. **升级 lopdf。** 读写 PDF 的依赖 `lopdf` 从 0.35 升到了 0.48。`Rect::to_pdf_array()` 和 `Color::to_pdf_array()` 返回的类型跟着变，见下表。你的项目也用 lopdf 时，把版本要求改成 `0.48`。两边版本不一样时，Cargo 会各留一份，类型就对不上。
3. **升级 Rust。** 库和命令行工具要求 1.89 或更新的版本。

| | 0.2.1 | 0.3.0 |
|---|---|---|
| `to_pdf_array()` 返回的类型 | lopdf 0.35 的 `Object` | lopdf 0.48 的 `Object` |
| 整数值 | `Real(100.0)` | `Integer(100)` |

写出来的 PDF 不变。

`chrono` 不再跟着装进来。PDF 里的日期在这个库里一直是字符串，不受影响。

### 命令行工具的变化

打印出来的文字有四处变了。用法见[命令行手册](../cli/README.md)，日志的写法见[日志](../cli/README.md#日志)。

| 变化 | 0.2.1 | 0.3.0 |
|---|---|---|
| 导出摘要里的注释类型 | 每次运行的顺序可能不同 | 按名字排 |
| `RUST_LOG` 环境变量 | 设了不起作用 | 生效 |
| 读坏掉的 PDF | 打出十几行英文的内部日志 | 默认不打，`-v` 或 `RUST_LOG=lopdf=debug` 才打 |
| 写 XFDF 文件失败 | 报“PDF 处理错误” | 报“写入 XFDF 文件失败”，后面带着路径 |

有脚本在分析这些文字的，要跟着改。

### 仓库里的变化

- 大的样例文件移到了 `examples/samples/`，名字改成了看得懂的。见[样例说明](../examples/README.md)。
- 发布包只带小的样例文件，不再带大的样例。
- 文档按[写文档的标准](develop.md#写文档)重写了。新加了快速上手、开发指南、和 WebViewer 互通的后续计划，入口在首页的[更多文档](../README.md#更多文档)。

## 0.2.1

有三处行为和 0.2.0 不一样。三处都是照 WebViewer 12.2.1 的实际做法改的。

| 改了什么 | 0.2.0 | 0.2.1 |
|---|---|---|
| 链接目的地里的 `NaN` | 读到 `Zoom="NaN"` 就跳过整条链接 | 和空串一样处理，阅读器沿用原来的值 |
| 自由文本的底色 | `color` 只存进 PDF，不画出来 | 把 `color` 铺满文本框 |
| 读 PDF 时的文字色 | 三处都取不到时，退到注释的主色 | 只从三处取。都取不到就是空 |

三处的细节：

- `NaN`：`Left`、`Top` 也一样。无穷大和乱写的值照旧报错。
- 底色：`color="#000000"` 的自由文本显示成黑底，WebViewer 里本来就是这样。要黑字，把 `color` 删掉。或者换成浅色，再另写 `TextColor`。
- 文字色：文字色是空的时候，导出的 XFDF 不带 `TextColor`，写 PDF 时按黑色画。

依赖的版本也变了。`quick-xml` 从 0.36 升到 0.42，`ttf-parser` 从 0.21 升到 0.25，`base64` 从 0.22 升到 0.23。
你的项目里如果也直接用这几个包，版本要求不用改。要求和 pdfxml 的合不到一起时，Cargo 会各留一份，多编译一份。
想只留一份，把你的版本要求也升上去。用 `--locked` 构建的项目，要先更新锁文件。

## 0.2.0

0.2.0 新增了两类注释、诊断信息和严格模式，还有一批高级属性。XFDF 和 Apryse WebViewer 12.2.1 能互相读懂对方的文件。

### 行为上的变化

页内链接的 `Page` 默认从 1 起算，0.1.x 是从 0 起算。这是 WebViewer 的写法。
要读按 0.1.x 写出的文件，把 `link_page_numbering` 设成 `LinkPageNumbering::ZeroBased`。命令行工具用 `--link-pages zero`。
注释自己的 `page` 不变，还是从 0 起算。

另外有六处：

- 没闭合的多边形，`annotation_type()` 返回 `PolyLine`，以前返回 `Polygon`。
- 注释的文字统一写成 `<contents>` 子元素。旧式的直接文字还认，但不要依赖导出的写法。
- `flags` 导出时写成名字，比如 `print,readonly`。只写数字时按十六进制理解，`flags="10"` 是 16。
- 用途 `intent`、引出线 `callout`、内边距 `fringe`、线宽 `width`、边框 `style` 和 `dashes`，从 `extra` 里搬了出来，各有自己的字段。
- 读到不认识的注释类型时，原样留在 `unsupported_annotations` 里，不再当成认识的注释。
- 读 PDF 时读不了的注释，列在 `skipped` 里，交给调用方。

### 代码要怎么改

用结构体字面量构造注释的地方，要补上新增的字段：

- `XfdfDocument` 和 `XfdfField`：补上新字段，或者加上 `..Default::default()`。
- `AnnotationBase`：补上 `intent`、`border_style`、`dashes`。它没有默认值，其余的字段要照旧写全。
- `FreeTextAnnotation`：补上 `callout`、`fringe`、`head_style`、`width`。普通的文本框写 `None`、`None`、`LineEndingStyle::None`、`0.0`。
- `PolygonAnnotation`：补上 `width`，通常写 `1.0`。它和 `SquareAnnotation`、`LineAnnotation` 都多了 `interior_color`。
- 折线：多了 `head_style` 和 `tail_style`，不要箭头就写 `LineEndingStyle::None`。

还有三处：

- 匹配 `Annotation` 时写全了所有分支的地方，补上 `Link` 和 `Caret`。
- 从 `extra` 里读用途、引出线、内边距、边框的代码，改成读字段。
- 表单字段有多个值时，`value` 是第一个值，后面的在 `additional_values` 里。用 `values()` 能一次读出全部。

下面是一个补齐以后的自由文本，每个字段都写出来了：

```rust
use pdfxml::{
    Annotation, AnnotationBase, BorderStyle, FreeTextAnnotation, LineEndingStyle, PdfAnnotationExporter,
    Rect, XfdfDocument,
};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = FreeTextAnnotation {
        base: AnnotationBase {
            name: Some("note-1".into()),
            page: 0,
            rect: Some(Rect { left: 100.0, bottom: 600.0, right: 400.0, top: 680.0 }),
            title: Some("审稿人".into()),
            subject: None,
            contents: Some("这里要改".into()),
            creation_date: None,
            modification_date: None,
            color: None,
            opacity: 1.0,
            flags: 0,
            intent: None,
            border_style: Some(BorderStyle::Dashed),
            dashes: Some(vec![6.0, 3.0]),
            extra: Default::default(),
        },
        default_style: None,
        default_appearance: Some("/Helvetica 14 Tf".into()),
        text_color: Some("#1A4A80".into()),
        align: 0,
        callout: None,
        fringe: None,
        head_style: LineEndingStyle::None,
        width: 1.0,
    };
    let document = XfdfDocument {
        xmlns: Some("http://ns.adobe.com/xfdf/".to_string()),
        annotations: vec![Annotation::FreeText(text)],
        ..Default::default()
    };

    PdfAnnotationExporter::new().export_to_new_pdf(&document, Path::new("hand-made.pdf"))?;
    println!("生成了 hand-made.pdf");
    Ok(())
}
```

```text
生成了 hand-made.pdf
```

`values()` 的用法：

```rust
use pdfxml::{XfdfDocument, XfdfField};

fn main() {
    let document = XfdfDocument {
        fields: vec![XfdfField {
            name: "choices".into(),
            value: Some("first".into()),
            additional_values: vec!["second".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    for field in &document.fields {
        println!("{}: {}", field.name, field.values().collect::<Vec<_>>().join(", "));
    }
}
```

```text
choices: first, second
```

### 新增的函数

- `load_xfdf_with_options`：可以设置选项，并把诊断信息返回。见[选项和上限](../SDK_GUIDE.md#选项和上限)。
- `XfdfDocument::parse_with_report` 和 `parse_with_options`：和上面一样，读的是内存里的字符串。
- `pdf_conversion_warnings()`：列出写进 PDF 时会丢的内容。见[查看转换时的提示](../SDK_GUIDE.md#查看转换时的提示)。
- `load_annotations_from_pdf_with_report`：读 PDF 时返回跳过了哪些注释。见[读不了的注释](../SDK_GUIDE.md#读不了的注释)。

### 读 PDF 时放宽了一处

交叉引用表的标题和第一行数据写在同一行的 PDF，0.2.0 起能直接读。规则见[支持清单](../ANNOTATION_SUPPORT.md#读-pdf-时的规则)。
