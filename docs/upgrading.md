# 升级与迁移

给谁看：从旧版本升级 pdfxml 的人。
读完你能知道：每个版本改了什么，自己的代码要怎么改。
适用版本：从 0.1.x 升到 0.2.1。
更新：2026-12-13。

0.2.1 没有改公开的接口，接入的代码不用改。只有行为上的三处变化，见下一节。
从 0.1.x 升上来，还要看“0.2.0”一节：公开的类型变了，有的代码要改。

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
