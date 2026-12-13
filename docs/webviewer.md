# 和 WebViewer 互通

给谁看：要和 Apryse WebViewer 互换注释文件的人。
读完你能知道：pdfxml 照着 WebViewer 的哪些规则做。哪里和它不一样，怎么自己验证一遍。
适用版本：0.3.0 及以后。
更新：2026-12-13。

WebViewer 是 Apryse 公司做的网页版 PDF 阅读器。pdfxml 以 WebViewer 12.2.1 为准，目标是两个方向的文件都能互换：

- WebViewer 导出的 XFDF，pdfxml 能转成 PDF，属性不丢。
- pdfxml 从 PDF 导出的 XFDF，WebViewer 能读进去，属性逐项一致。

做法是读得宽、写得严。读的时候，新旧两种写法都认。写的时候，只写 WebViewer 认的名字。

## 读 XFDF：新旧写法都认

WebViewer 写出来的 XFDF，有几处和 Adobe 的规范不一样。pdfxml 两种都认：

| 内容 | 规范里的写法 | pdfxml 还认的写法 |
|---|---|---|
| 多边形、折线的顶点 | `<vertices>` 子元素 | `vertices` 属性 |
| 填充色 | `interior-color` | `interiorcolor` |
| 用途 | `intent` | `IT` |
| 边框样式 | `style` | `border-style` |
| 自由文本的对齐方式 | `justification`，值是 `left`、`center`、`right` | `centered` 也算居中。数字写法的 `align` 也认 |

两种写法同时出现、值又不一样时，用规范里的写法，并给出一条警告。

还有四处是照着 WebViewer 的实际做法放宽的：

- 参数可以是空的。`Zoom=""` 和 `Zoom="NaN"` 都表示沿用阅读器的值。`callout=""` 表示没有引出线。
- 链接可以简写成属性。`uri="…"` 表示网页地址，`dest="…"` 表示命名目的地。
- 命令格式也认。`<add>` 和 `<modify>` 里的注释照常读。`<delete>` 里的注释名收在 `deleted_annotation_ids` 里，导出 PDF 时不删注释。
- 自由文本没写 `width` 时按 1 算，和 WebViewer 一样。

## 写 XFDF：只写 WebViewer 认的名字

pdfxml 导出的 XFDF，有六处是特意为 WebViewer 定的：

| 内容 | pdfxml 写 | pdfxml 不写 |
|---|---|---|
| 用途 | `intent` 和 `IT` 两个都写 | |
| 对齐方式 | `justification` | `align` |
| 填充色 | `interior-color` | `interiorcolor` |
| 虚线边框 | `style="dashed"` | `dash` |
| 顶点 | `<vertices>x,y;x,y</vertices>` 子元素 | `vertices` 属性 |
| 跳转目标 | 包在 `<OnActivation><Action>` 里面 | 直接写在 `<link>` 下面的 `<Dest>` |

用途写两份，是因为规范里的名字是 `intent`，WebViewer 只读 `IT`。

另有三条规则：

- 弹窗嵌在父注释里面。WebViewer 不认顶层的 `<popup>` 元素，读到就丢掉。找不到父注释的弹窗留在顶层，带着 `parent`。
- 便签总是写 `icon`。不写的话，WebViewer 里这条便签的图标是空的。
- 从 PDF 读回来的坐标不带浮点误差。`75.62670135498047` 这样的一串，写成 `75.6267`。

## 页内链接的页码

WebViewer 的 `Page` 从 1 起算。`Page="0"` 的链接，它不导入。pdfxml 从 0.2.0 起照这个规则读写。pdfxml 0.1.x 是从 0 起算的。

要读 0.1.x 写出的文件，得改一个设置。命令行工具的写法见[--link-pages](../cli/README.md#页内链接的页码)，调用库的写法见[选项和上限](../SDK_GUIDE.md#页内链接的页码)。

## 自由文本的颜色

WebViewer 读 XFDF 和读 PDF 时，取颜色的规则是一样的。pdfxml 照着做：

| 项目 | WebViewer 的规则 | pdfxml 的做法 |
|---|---|---|
| 文字色 | 依次找 `TextColor`、默认样式里的 `color:`、默认外观串里的填色命令。都没有就是黑色 | 一样 |
| 边框色 | 默认外观串里的第一个填色命令。没有时，写了 `color` 就用 `color` | 只看第一个填色命令，没有就不画边框 |
| 底色 | `color` 是背景色，铺满文本框 | 一样 |
| 线宽 | 没写时按 1 | 一样 |
| 没有边框色的引出线 | 不画 | 照画，颜色依次取文字色、`color`、黑色 |

边框色这一行，两种做法画出来一样。WebViewer 这时用的 `color`，和底色是同一个颜色。

引出线是故意不一样的。引出线没有颜色就看不见了。pdfxml 把取到的颜色也写进 PDF。这样 WebViewer 读这个 PDF 时，看到的边框色和 pdfxml 画的一样。

## PDF 文件里的几条规则

- 作者、主题、名字、内容里有中文，或者别的非英文字符时，写进 PDF 用 UTF-16 编码，开头带标记。读的时候没有标记，先看是不是合法的 UTF-8。是就按 UTF-8 读，不是就按 PDFDocEncoding 读。
- WebViewer 写的 PDF 里，虚线边框的样式名有时是空的，只留了虚线参数。pdfxml 按虚线处理。
- 图形的填充色读 `/IC`，折线的两端样式读 `/LE`。
- 回复关系 `/IRT`、回复类型 `/RT`、状态 `/State`、旋转 `/Rot` 都读出来，存在 `extra` 里。写回 PDF 时不写。
- 合并进已有的 PDF 时，原有的注释都保留，新注释排在后面。

## 还做不到的

| 内容 | 情况 |
|---|---|
| 回复关系和状态 | 从 PDF 读得出来，写不回 PDF |
| 图章的 `ViewState` | 存在 WebViewer 的自定义数据里，pdfxml 不写 |
| 弹窗 | WebViewer 保存的 PDF 里，弹窗不在页面的注释列表里，读不到 |
| 云线边框，测量 | 只保留数据，不画 |
| 涂黑，附件，声音 | 不支持 |
| 表单 | 不填 |

这几项排在[后续计划](webviewer-plan.md)里，每一项写了怎么做、做到什么算完。

## 实测结果

2026-12-12 在 WebViewer 12.2.1 里造了 61 条注释，覆盖全部类型。然后导出 XFDF 和 PDF，和 pdfxml 双向互导。

比较的基准是 WebViewer 导入它自己的导出。WebViewer 自己读一遍也会变：圆弧变成手绘，直线和墨迹的矩形被重算。所以不能拿原始的注释当标准答案。

| 路线 | 结果 |
|---|---|
| WebViewer 的 XFDF → pdfxml 往返一次 → WebViewer | 51 条逐项一致 |
| WebViewer 的 XFDF → pdfxml | 56 条里读出 53 条。另外 3 条是涂黑、附件、声音 |
| WebViewer 的 XFDF → pdfxml 转成 PDF → WebViewer | 读进来 48 条。和基准比，29 条一致 |
| WebViewer 的 PDF → pdfxml 转成 XFDF → WebViewer | 45 条读出 44 条。合并回这个 PDF，原有的注释都在 |

后两行是 2026-12-12 测的。2026-12-13 改了自由文本以后，这两行没有重测。

剩下的差异分两类。一类是 WebViewer 自己读 PDF 时也会变的，不是 pdfxml 的问题。另一类是上一节的“还做不到的”。

2026-12-13 改了三处，每一处都在 WebViewer 里对过。一处是链接目的地里的 `NaN`，改成和空串一样处理。另一处是自由文本的 `color`，改成画成底色。还有一处是读 PDF 时的文字色，不再把注释的主色当文字色。

同一天把读写 PDF 的依赖升了级，`lopdf` 从 0.35 到 0.48。导出的 XFDF 里只有直线的端点坐标变了，见[升级与迁移](upgrading.md#转换结果的变化)。新旧两版工具各从同一份 PDF 导出一次。两份结果在 WebViewer 里各导入一次，读出的属性逐项相同。

## 怎么验证

日常改动不用打开 WebViewer。那次实测的结果固定成了回归测试，输入就是 `tests/fixtures/webviewer/` 里的文件。只跑这几个：

```bash
cargo test --test webviewer
```

照着 WebViewer 的规则写的其他测试，按行为放在别的测试文件里。全跑一遍用 `cargo test`。

改了导入导出的逻辑，要重新实机验证时，用 `tools/webviewer-check/` 里的脚本。它把文件送进一个真实的 WebViewer，导出每条注释的属性，再逐项比较。做法见[它的说明](../tools/webviewer-check/README.md)。

WebViewer 不用密钥也能试用，从浏览器第一次运行开始算 7 天。试用期过了，查看器启动不了。要重新验证，得去 dev.apryse.com 申请试用的密钥。
