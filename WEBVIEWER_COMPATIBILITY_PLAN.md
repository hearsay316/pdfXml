# 与 Apryse WebViewer 完全兼容的改造方案

这是历史记录，说的是当时的状况，不再更新。

制定时间：2026-12-12
目标版本：0.1.x → 0.2.0
状态：**阶段 0–2 已实现（2026-12-12），包含在 0.2.0 里；阶段 3–7 未开始**

阶段 0–2 的结果：

- 2.1–2.3 的 23 个问题里，#1–#3、#5 的导入部分、#6–#23 已处理（#13 只做了读取和 XFDF 往返）；#4 的模型提升只做了填充色、折线端点、对齐三项，旋转/回复/状态/云线/测量仍在 `extra` 里（XFDF 往返不丢，PDF 映射在阶段 3、4）。
- #5（涂黑、附件、声音、`custom`、表单）、#13 里的回复和状态写回、云线、测量属于阶段 3–6，未做。`custom` 和 `arc` 读取时已按图章 / 墨迹处理。
- 阶段 0 的工具在 `tools/webviewer-check/`，金样本在 `tests/fixtures/webviewer/`，回归测试是 `tests/webviewer_compat_test.rs`。
- 实机验收：XFDF 往返 51 条逐属性一致；PDF 路线与基准相比 29/48 一致，差异清单见 `ANNOTATION_SUPPORT.md`。29/48 是修正自由文本之前测的，修正后没有重测。
- 第 7 节验收标准 1 按本文的基准口径（WebViewer 导入它自己的导出）衡量，而不是与原始创建对象比较。
- 第 11 节的 5 项按以下取值实施：页码默认从 1 起算并留 `--link-pages zero`；`intent` 和 `IT` 都写；`vertices` 属性不再输出；验证脚本进仓库（不含 npm 包）；表单等阶段 5、6 暂缓。
- 阶段 0–2 做完后做过一轮代码审查，审查出的 6 处里 5 处已改：写 PDF 时自由文本的边框色不再被文字色覆盖；清单测试原先只扫空值属性，现在扫全部；`replyType` 的分组写成 WebViewer 认的小写 `group`；`_width-explicit` 不再触发“未映射的扩展”提示；外观降级只针对“画不出文字区域”这一种情况。剩下 1 处（`Zoom="NaN"`）是 0.1.x 就有的设计，2026-12-13 已改成和空串、`null` 一样处理（第 11 节第 8 项）。
- 2026-12-13 又改了三处，已经提交（`a2628fc`、`8d7d4c5`、`27a1125`），包含在 0.2.1 里：`Zoom="NaN"` 和空串一样处理；自由文本的 `color` 画成底色；读 PDF 时不再把 `/C` 当文字色。图形界面的勾选项不记住，暂缓。实测和验证记在 `WEBVIEWER_REVIEW_FIXES.md` 第 11 节。
- 同一轮定了两件事并已实现：XFDF 没写 `width` 的自由文本写 PDF 时线宽按 1；图形界面加了“页内链接的页码从 0 起算”的勾选。

关联：实施后取代 `XFDF_CAPABILITY_UPGRADE_PLAN.md` 里关于注释类型和附件格式的部分。审查修正、API 文档补全和验证结果记在 `WEBVIEWER_REVIEW_FIXES.md`。

## 1. 目标

和 Apryse WebViewer 12.x 双向无损：

- WebViewer 导出的 XFDF，我们全部能转成 PDF，属性不丢。
- 我们从 PDF 导出的 XFDF，WebViewer 全部能读，属性逐项一致。
- 同一份注释在 WebViewer 里看到的样子，不因为经过我们而改变。

## 2. 现在差在哪

依据分四种：
- **跑样本**：用项目的命令行工具跑真实文件看到的。样本是 `examples/index.xml`（144 条注释）、`examples/cc.xml`（338 条），以及 WebViewer 自己导出的 XFDF 和保存出的 PDF。
- **实跑 WebViewer**：在浏览器里运行 WebViewer 12.2.1，把文件导进去看实际行为。
- **读 WebViewer 源码**：读 WebViewer 12.2.1 的导入导出代码确认的。
- **读我们的代码**：读本项目代码确认的，还没有构造用例跑过。

### 2.1 导入方向（WebViewer 的 XFDF 进来，我们转成 PDF）

| # | 问题 | 后果 | 依据 |
|---|---|---|---|
| 1 | 多边形、折线的顶点写在子元素 `<vertices>` 里（分号分隔），我们只认属性写法 | 顶点丢失，图形画不出来。只报一条提示，严格模式也拦不住 | 跑样本 |
| 2 | 填充色的名字是 `interior-color`，我们只认 `interiorcolor` | 矩形、椭圆读不到填充色 | 跑样本 |
| 3 | 参数可以是空串。链接写成 `Left="" Top="" Zoom=""`，自由文本写成 `callout=""` | 带空参数的链接整条被丢弃；带 `callout=""` 时严格模式下整个文件失败 | 跑样本 |
| 4 | `justification`、`FontSize`、`rotation`、`inreplyto`/`replyType`、`state`/`statemodel`、`style="cloudy"` 加 `intensity`、折线的 `head`/`tail`、`<measure>` 没有进数据模型 | 对齐、字号、旋转、回复关系、状态、云线、端点样式、测量在 PDF 里丢失 | 跑样本 |
| 5 | 涂黑、附件、声音、`custom` 和表单没有实现 | 只原样保留 XML，报一条警告 | 跑样本、读 WebViewer 源码 |
| 6 | 页内链接的目标页，WebViewer 从 1 起算，我们从 0 起算 | 读 WebViewer 的 XFDF 时每条链接都指到前一页，没有任何提示 | 实跑 WebViewer |
| 7 | 命令格式（`<add>`、`<modify>`、`<delete>`）不认识，当成未知元素 | 解析出 0 条注释 | 跑样本 |
| 8 | 一条注释的外观画不出来，整次转换就中止。触发过的例子：自由文本的引出线内边距比矩形还大（`src/pdf/advanced.rs:159`） | 一条坏注释拖垮整个文件 | 跑样本 |

### 2.2 导出方向（PDF 进来，我们导出 XFDF，WebViewer 读）

| # | 问题 | 后果 | 依据 |
|---|---|---|---|
| 9 | 意图写成 `intent`（`src/xfdf.rs:704`），WebViewer 读的是 `IT` | 测量、箭头、引出线、打字机、手绘高亮等类型全部退化成普通注释 | 读 WebViewer 源码 |
| 10 | 对齐写成 `align`（`src/xfdf.rs:772`），WebViewer 读的是 `justification` | 自由文本的对齐丢失 | 读 WebViewer 源码 |
| 11 | 填充色写成 `interiorcolor`（`src/xfdf.rs:795`），WebViewer 读的是 `interior-color` | 填充色丢失 | 读 WebViewer 源码 |
| 12 | 弹窗写成顶层 `<popup>` 元素（`src/xfdf.rs:860`） | WebViewer 报 `Unsupported annotation type: popup` 并丢弃 | 读 WebViewer 源码 |
| 13 | 页内跳转和命名目的地直接写成 `<link>` 下的 `<Dest>`（`src/xfdf.rs:911`），没有包进 `<Action>` | 导入后链接没有任何跳转动作，也不报错。实测 4 条全部没有动作 | 实跑 WebViewer |
| 14 | 目标页按 0 起算写出 | `Page="0"` 的链接 WebViewer 直接不导入，其余都差一页 | 实跑 WebViewer |
| 15 | 自由文本的 `width` 为 0 时不写出（`src/xfdf.rs:778`） | WebViewer 默认按 1 画，多出一圈边框。两份真实样本里 45 条自由文本全是 `width="0"` | 读 WebViewer 源码 |
| 16 | 便签的 `icon="Note"` 被当成默认值省略（`src/xfdf.rs:729`） | WebViewer 里这条便签的图标是空值，不等于原来的 `Note` | 实跑 WebViewer |
| 17 | 坐标数字带浮点噪声，例如 `75.62670135498047` | 能读，但和原文件不一致 | 跑样本 |

网址链接不带 `Trigger="U"` 也能被 WebViewer 读出动作（实跑确认），加上只是为了和它的写法一致。

### 2.3 PDF 读写

| # | 问题 | 后果 | 依据 |
|---|---|---|---|
| 18 | 日文、韩文、带重音的字母写进 PDF 时没转成 UTF-16。`src/pdf.rs:638-666` 只判断了中文 | 实测 "café" 被写成原始的 UTF-8 字节，按 PDF 规范读出来是乱码 | 跑样本 |
| 19 | 合并到已有 PDF 时，如果对方的注释列表是间接引用，原有的注释会被替换掉（`src/pdf.rs:2834`）。GUI 的 XFDF 转 PDF 固定走合并 | 实测合并后原有注释消失，2 条变 1 条 | 跑样本 |
| 20 | PDF 里读不了的注释只在日志里写一行，汇总里不体现（`src/pdf.rs:1777`） | 实测 45 条只导出 40 条，摘要只写"40 条"，不说少了 5 条 | 跑样本 |
| 21 | WebViewer 写的 PDF 里，虚线边框的样式名是空的（`/BS << /S / /D [4 2] >>`）。我们报"不支持的 PDF BS/S"并跳过整条注释（`src/pdf/advanced.rs:112`） | 实测 4 条虚线注释被跳过 | 跑样本 |
| 22 | 自由文本的文字颜色取的是默认外观串 `DA` 里的填充色。WebViewer 写的 PDF 里那是边框色，文字颜色在 `/TextColor` 和 `/DS` 的 `color:` 里（`src/pdf.rs:1687`） | 读 WebViewer 的 PDF 时文字颜色错 | 跑样本 |
| 24 | 自由文本的 `color` 是背景色，WebViewer 自己导入时会画出带底色的文本框。我们把它写进了 PDF `/C`，但外观流不画背景（审查时新发现；2026-12-13 已处理，外观流先铺底色，包含在 0.2.1 里） | 在 WebViewer 里看我们转出的 PDF，文本框没有底色 | 实跑 WebViewer，同屏截图对照 |
| 23 | 没带 BOM 的字符串只按 UTF-8 解码（`src/pdf.rs:2032`）。PDF 规范规定这种字符串是 PDFDocEncoding | `é ü ñ ° ©` 这类字符读出来是乱码 | 读我们的代码 |

## 3. 已确认的决定

| 事项 | 决定 |
|---|---|
| 范围 | 全部注释类型加表单。WebViewer 能导入的元素名共 21 个：`line`、`circle`、`square`、`freetext`、`stamp`、`text`、`ink`、`arc`、`polyline`、`polygon`、`strikeout`、`highlight`、`redact`、`underline`、`squiggly`、`caret`、`link`、`fileattachment`、`custom`、`sound`，以及表单控件 `widget`（文本框、日期、下拉、列表、按钮、勾选框、单选框、签名共 8 类）。弹窗 `popup` 不在其中，只作为别的注释的子元素出现 |
| 交付方式 | 分阶段，每个阶段做完都可以停 |
| 外观目标 | 以在 WebViewer 里显示一致为准。其他阅读器只要求能看 |
| 新旧写法 | 导入时两种都认。导出写什么名字见第 11 节的第 2 项 |
| 验收环境 | WebViewer 试用模式，不需要 license key |

我们现在有 15 种注释类型：便签、高亮、下划线、删除线、波浪线、自由文本、矩形、椭圆、直线、多边形、折线、手绘、图章、弹窗、链接、插入符（多边形和折线共用一个类型）。还缺的是 `redact`、`fileattachment`、`sound`、`arc`、`custom` 和表单控件 `widget`。

## 4. 试用模式带来的约束

以下前四项是 2026-12-12 在浏览器里实跑 WebViewer 12.2.1 得到的，记录见附录。

| 事实 | 对方案的影响 |
|---|---|
| 不传 license key 可以正常使用：启动、创建 14 种注释、导入 327 条、导出、带注释保存都成功 | 验收不需要 key |
| 试用期 7 天，从浏览器第一次运行开始算。本次是 12 月 12 日 10:12 开始，12 月 19 日 10:12 到期 | 金样本要在阶段 0 一次采齐。之后各阶段的回归测试只跑 `cargo test`，不依赖 WebViewer 在线 |
| 有水印：每页中部一个很淡的蓝色图形，查看器里能看到，保存时写进每一页的内容。注释对象不受影响 | 外观比对用查看器截图，水印在对比双方完全相同。WebViewer 保存出的 PDF 只用来读注释对象，不当页面内容的基准 |
| `getFileData()` 不传参数时，返回的 PDF 不含注释，要把 XFDF 一起传进去 | 采金样本时传入 XFDF |
| 到期后会抛出 "Your 7-day trial has expired"，查看器启动不了 | 这一条是读源码得出的，没有实际跑到期。到期后不会用清浏览器存储的办法续期；还要重新采集或做最终验收时，需要到 dev.apryse.com 申请 trial key |

## 5. 设计原则

1. **读得宽，写得严。** 导入同时接受新旧写法，标准名优先，两者同时出现且冲突时报警告。
2. **用清单约束导出。** 把 WebViewer 12.2.1 每种元素读取的属性和子元素整理成清单，加一条测试：我们导出的每个属性都必须在清单里。
3. **外观靠属性，不靠外观流。** WebViewer 按属性自己重绘注释，所以重点是 PDF 里的注释对象写对、属性写全。我们自己画的外观只保证在其他阅读器里能看。
4. **模型沿用现有做法。** 需要映射的属性提升为类型化字段，和之前处理意图、引出线的方式一致。
5. **不静默丢数据，也不因一条注释拖垮整份文件。** 认识但暂时转不了的内容报警告，严格模式下会拦住。单条注释的外观画不出来时，降级为不写外观并告警。

## 6. 分阶段计划

先搭验收工具，再修导入和导出这两个当前最痛的环节，然后按依赖关系做回复关系、测量、新类型、表单。

| 阶段 | 内容 | 工作量 |
|---|---|---|
| 0 | 验收底座 | 中 |
| 1 | 导入不丢数据 | 中 |
| 2 | 导出标准名，补齐 PDF 读写 | 中偏大 |
| 3 | 回复、分组、状态 | 大 |
| 4 | 测量、云线 | 大 |
| 5 | 涂黑、附件、声音、`custom` | 大 |
| 6 | 表单与签名字段 | 最大 |
| 7 | 实机验收与收尾 | 中 |

### 阶段 0：验收底座

后面每个阶段都靠它验证，所以最先做。

- 新建 `tools/webviewer-check/`，只用于开发，不加入 Rust workspace。从 npm 安装 `@pdftron/webviewer@12.2.1`，不传 license key。包文件和 `node_modules` 加进 `.gitignore`。脚本进仓库，换一台机器也能重跑。
- 本地静态服务要带跨页隔离的响应头（COOP、COEP），否则 WebViewer 会退回单线程版本。
- 三种运行模式：
  - `golden`：用 WebViewer 自己的类创建每种注释和表单控件，导出它的 XFDF 和属性快照，并保存 PDF。
  - `import-check`：把我们的 XFDF 导入 WebViewer，输出属性快照和全部控制台报错。
  - `diff`：逐属性比较两份快照。
- 用保存出的 PDF 确定每个属性在 PDF 里的名字。已经从 WebViewer 保存出的 PDF 里确认的有：测量是 `/Measure`，云线是 `/BE`（`/S /C` 加 `/I`），自定义数据是 `/TrnCustomData`，回复是 `/IRT`、`/RT`、`/State`、`/StateModel`，端点样式是 `/LE`。还要实测的有：旋转、引线、表单控件。
- 现成的样本用 `examples/cc.xml` 配 `examples/cc.pdf`。`cc.xml` 里有 `apref` 外观引用，要用 `setCustomAppearanceHandler` 提供对应的外观文档，否则 WebViewer 会报 `No matching annotation in appearance document`。
- 整理 WebViewer 每种元素的读取清单（第 5 节第 2 条）。
- 给后面每个阶段写好测试，先确认测试在当前代码上失败。

产出：金样本（由 WebViewer 自己生成、当作标准答案的文件）存到 `tests/fixtures/webviewer/`；读取清单；`ANNOTATION_SUPPORT.md` 新增一节"属性在 PDF 里的对应关系"。

完成标志：三种模式能跑通；对当前代码跑 `import-check`，拿到基线报错列表。

### 阶段 1：导入不丢数据

- 读取（`src/xfdf/parser.rs`、`src/xfdf.rs`）：
  - `<vertices>` 子元素，同时保留对属性写法的支持。
  - `interior-color`，用于矩形、椭圆、多边形、折线、直线。
  - `justification`、`FontSize`、`rotation`、`inreplyto`/`replyType`、`state`/`statemodel`、`style="cloudy"` 加 `intensity`、折线的 `head`/`tail`、`<measure>`。
  - 空串参数按"没给"处理（`src/xfdf/parser.rs:1009`，以及 `validate_attrs` 里的 `callout`）。
  - 命令格式：`<add>`、`<modify>` 里的注释按普通注释解析，`<delete>` 里的 ID 收集成一个独立列表。
- 页内链接的页码：按 WebViewer 的规则从 1 起算读，同时提供开关兼容从 0 起算的旧文件（见第 11 节第 1 项）。
- 数据模型（`src/annotation.rs`）：公共部分增加旋转、回复对象、回复类型；便签增加状态和状态模型；折线增加两端样式；边框样式增加云线；新增测量数据结构。
- 写入 PDF（`src/pdf.rs`）：矩形、多边形、折线、直线写填充色 `/IC`；折线写端点样式 `/LE`；`parse_vertices`（`src/pdf.rs:2793`）支持分号分隔的写法。
- 诊断：新增"认识但没转换"的警告。`apref`、`appearance` 暂时保持提示级别，等阶段 0 确认它们能不能进 PDF。
- 一条注释的外观画不出来时，不再中止整次转换，改为不写这条的外观并告警（`src/pdf/advanced.rs:159`）。

完成标志：WebViewer 导出的 XFDF 在严格模式下解析通过；多边形和折线有顶点，图形有填充色，链接指向正确的页。

### 阶段 2：导出标准名，补齐 PDF 读写

- 导出名（`src/xfdf.rs`）：写 `IT`、`interior-color`、`justification`、`<vertices>` 子元素、嵌套的 `<popup>`、`rotation`、`inreplyto`/`replyType`。
- 链接（`src/xfdf.rs:911`）：
  - 页内跳转和命名目的地包进 `<OnActivation><Action Trigger="U"><GoTo><Dest>`。这一步必须做，否则 WebViewer 不认。
  - 目标页按 WebViewer 的规则从 1 起算写。
- 自由文本没写 `width` 时按 1 处理，导出 XFDF 时不替输入补 `width`；便签始终写 `icon`。
- 数字格式：加一个统一的格式化函数，替换现有的三处。能被 32 位浮点精确表示的值按最短写法输出（`75.6267`），其余保持 64 位精度。
- 读 PDF（`annotation_from_pdf_dict`）：
  - 所有图形的填充色 `/IC`、旋转 `/Rot`、回复 `/IRT` 和 `/RT`、状态 `/State` 和 `/StateModel`。
  - 边框样式名为空、带虚线参数时按虚线处理（`src/pdf/advanced.rs:112`）。
  - 自由文本的文字颜色按 `/TextColor`、`/DS` 里的 `color:`、`DA` 的顺序取（`src/pdf.rs:1687`）。都没有时为空。原计划最后再取 `color`，2026-12-13 实测 WebViewer 没有这一级，已经去掉。
  - 没带 BOM 的字符串按 PDFDocEncoding 解码（`src/pdf.rs:2032`）。
  - 整数页码写的目的地。
- 写 PDF：所有非 ASCII 文本一律用 UTF-16BE 加 BOM（`src/pdf.rs:638`）。
- 合并（`src/pdf.rs:2834`）：先解引用再读注释列表。
- 报告：新增 `load_annotations_from_pdf_with_report`，列出被跳过的注释（页、类型、原因），命令行和 GUI 都显示，汇总里写明"跳过几条"。
- 测试：加上第 5 节第 2 条的清单测试；改掉钉住旧写法的断言（`tests/advanced_annotation_test.rs:84`、`tests/integration_test.rs:103`、`tests/xfdf_upgrade_test.rs:576`）；改正 `SDK_GUIDE.md` 9.4 节里"`intent` 是标准名"的说法。

完成标志：清单测试通过；把我们导出的 XFDF 导入 WebViewer，控制台 0 条 `Unsupported annotation type`、0 条 `Error parsing annotation`，页内链接能跳到正确的页。

### 阶段 3：回复、分组、状态

- PDF 里写入并读回回复关系、分组标记、状态、旋转。WebViewer 写的 `/IRT` 可能是一份内嵌的副本而不是引用，所以按名字找父注释更可靠。
- 回复关系分两遍解析：先收集整个文档里注释的名字，再解析谁回复谁。没有名字的父注释生成一个稳定的名字。
- 弹窗改为按 PDF 对象引用关联，支持跨页和父注释没有名字的情况。
- `Annotation::Popup` 仍是独立对象，公开接口不变，只在写出 XFDF 时嵌进父注释。找不到父注释的留在顶层并告警。
- `trn-custom-data` 和 PDF 里的 `/TrnCustomData` 互转，格式按阶段 0 的实测确定。
- 意图按元素限定合法取值；不认识的意图保留原值并告警。

### 阶段 4：测量、云线

- `<measure>` 和 PDF 里的 `/Measure` 互转。
- 尺寸标注的标注文字和引线：`/Cap`、`/CO`、`/LL`、`/LLE`，以及边框里的 `/CW`、`/HW`、`/SW`。
- 写出 `<measure>` 时保证 `axis`、`distance`、`area` 三个子元素齐全。缺任何一个，WebViewer 会把整条注释丢掉。
- 云线：`style="cloudy"` 加 `intensity` 对应 PDF 的 `/BE`（`/S /C` 加 `/I`）。矩形、多边形、自由文本都要处理，并画出云形外观。
- 圆弧在 WebViewer 导出的 XFDF 里就是带 `IT="ArcDimension"` 的手绘，在 PDF 里是带 `/IT /ArcDimension` 的墨迹，按意图处理。`<arc>` 这个元素名只在导入时出现，读取时认它。
- 手绘高亮在 PDF 里是带 `/IT /InkHighlight` 的墨迹。
- 外观：尺寸线和测量文字、旋转后的自由文本、图形和图章、手绘高亮。

### 阶段 5：涂黑、附件、声音、`custom`

- 新增 `Annotation::Redact`、`FileAttachment`、`Sound`，解析器不再把它们归为"不支持"。
- 涂黑对应 PDF 的 `/Redact`。
- 附件对应 `/FileAttachment`，文件内容放进 `/FS` 和 `/EF`。XFDF 按 WebViewer 的真实写法：`file`、`mimetype` 属性加十六进制的 `<data>`，不是旧方案设想的 base64 `<filedata>`。设大小上限，处理文件名。
- 声音对应 `/Sound`，带采样参数和声音数据。
- `custom` 是 WebViewer 的自定义注释，导出时按图章保存，数据在 `trn-custom-data` 里。导入时按图章处理，`trn-custom-data` 原样保留。
- 以上几种读 PDF 的方向同步实现。

### 阶段 6：表单与签名字段

- WebViewer 的表单在 XFDF 里分两块：`<pdf-info>` 是字段定义和控件，`<fields>` 是字段值。现在 `pdf-info` 只是被当成未知元素原样保留。
- 把 `<pdf-info>` 解析成字段树和控件，写出时还原。
- 写入 PDF：表单字典 AcroForm 和控件注释。外观只画文本框和勾选框两种，其余交给阅读器重绘。
- 签名：创建空的签名字段，保留手写签名的图像外观。不做密码学签名。
- 读 PDF：把表单导出成 `<pdf-info>` 和 `<fields>`。

### 阶段 7：实机验收与收尾

- 用阶段 0 的工具跑双向差分，修到通过第 7 节的标准。
- 文档：更新 `ANNOTATION_SUPPORT.md`、`SDK_GUIDE.md`（含迁移说明）、`README.md`、`cli/README.md`；在 `XFDF_CAPABILITY_UPGRADE_PLAN.md` 顶部标注已被本方案取代。
- 版本：`Cargo.toml`、`cli/Cargo.toml`、`gui/Cargo.toml` 一起升到 0.2.0。

## 7. 验收标准

1. 金样本双向差分一致。比较项：类型、页码、位置（误差 ±0.01）、颜色、线宽、不透明度、标志位、文本、作者、日期、意图、测量、回复和分组关系、表单值。
2. 我们的 XFDF 导入 WebViewer 时，控制台 0 条 `Unsupported annotation type`，0 条 `Error parsing annotation`。
3. 清单测试通过：导出的每个属性和子元素都在 WebViewer 的读取清单里。
4. 严格模式下没有静默丢失，认识但没转换的内容都有警告。
5. 现有测试全部通过；`index.xml`（144 条）和 `cc.xml`（338 条）的转换结果不回退。

## 8. 验证方式

- `cargo test --workspace` 和 `cargo clippy --workspace --all-targets`。GPUI 依赖拉不下来时，用 `target/core-check/Cargo.toml` 离线跑库、命令行和测试。
- 命令行冒烟：对每个金样本跑一遍 XFDF 转 PDF，再用 `--from-pdf` 反向跑一遍。
- 实机：`node tools/webviewer-check/run.mjs import-check <我们的.xfdf>` 和 `node tools/webviewer-check/run.mjs diff <快照A> <快照B>`。

## 9. 风险与依赖

| 风险 | 应对 |
|---|---|
| 试用到期。这个浏览器里 12 月 19 日到期 | 阶段 0 在这之前做完，金样本就都在手里。到期后还要重新采集时，需要 dev.apryse.com 的 trial key 或商业 key |
| 属性在 PDF 里怎么存，有几项只能实测 | 阶段 0 先做，已经确认的键名见阶段 0 |
| 页内链接的页码基数。WebViewer 从 1 起算已经实测确认，但 Acrobat 从几起算没有查到可靠的出处。一个 PDF-XChange 论坛的帖子显示别的软件可能是从 0 起算 | 做成明确的选项，不靠猜。默认值见第 11 节第 1 项 |
| 公开接口有破坏性变更，所有用结构体字面量构造注释的调用方都要改 | 版本升到 0.2.0，迁移说明写进 `SDK_GUIDE.md` |
| 下游依赖旧写法 | 见第 11 节第 2、3 项 |
| WebViewer 升级后读取清单变化 | 版本锁定 12.2.1，升级时重新采集金样本 |

## 10. 明确不做

- 密码学签名。
- 涂黑的"应用"，即真正删除页面内容。
- 其他阅读器（Acrobat、PDFium、MuPDF）里的观感一致。
- 完整的富文本排版引擎。

## 11. 还需要你定的事

这几项两份方案的建议不同，或者需要你拍板。

1. **页内链接的页码，默认从几起算。** WebViewer 从 1 起算是实测确认的。如果默认保持从 0 起算、只加一个开关，那么不加开关时读 WebViewer 的文件会静默差一页。我建议默认改成从 1 起算，留一个开关给从 0 起算的旧文件。如果你的文件还要给别的软件读，先告诉我那是哪个软件。
2. **意图写一个名字还是两个。** 之前定的是只写 `IT`。另一份方案建议 `intent` 和 `IT` 都写。两种 WebViewer 都能读。我现在倾向两个都写：Acrobat 认哪个没有查到可靠的出处，两个都写就不会丢。代价是输出多一个属性，而且做 XSD 校验的下游会报 `IT` 是未知属性。
3. **`vertices` 属性不再输出，只兼容读取。** 两份方案一致。如果有旧版本的下游只认属性写法，需要告诉我。
4. **表单、涂黑、附件、声音做不做。** 另一份方案把它们放在"可选"或"建议单独立项"。按之前定的范围，本文把它们列为阶段 5、6。如果近期只和 WebViewer 互通注释、暂不碰表单，可以做完阶段 4 先停。
5. **验证脚本要不要进仓库。** 另一份方案的脚本在系统临时目录，可能被清理。我建议进仓库（不放 npm 包），否则验收结果没法复现。

前 5 项都已按建议实施。审查之后又定了两项，也已实现：

6. **XFDF 没写线宽的自由文本，写进 PDF 时线宽按几。** 已定：按 1，跟 WebViewer。显式 `width="0"` 仍是 0。
7. **图形界面要不要加“页码从 0 起算”的开关。** 已定：加，在转换设置里，只在 XFDF → PDF 方向显示。

还没定的：

8. **链接目的地里 `Zoom="NaN"` 怎么处理。** WebViewer 会写出这种值。现在（0.1.x 起）是整条链接不转换并提示，严格模式下报错。要不要改成和空串一样当作“沿用阅读器当前值”？
9. **自由文本的背景色画不画（#24）。** WebViewer 把 `color` 当背景色画出来，`color="#000000"` 的文本框在它那里是黑底。我们现在的 PDF 不画背景。跟 WebViewer 一致就要画；不画的话带底色的文本框在 WebViewer 里少一块颜色。

第 8、9 两项在 2026-12-13 定下并实现了，已经提交，包含在 0.2.1 里：

- 第 8 项：`NaN` 和空串、`null` 一样，不写这个参数，`Left`、`Top` 同样处理；无穷大和乱写的值照旧报错。
- 第 9 项：画。写 PDF 时外观流先把 `color` 铺满文本框，再画边框和文字，和 WebViewer 自己写 PDF 的做法一致。
- 顺带去掉了读 PDF 时“文字色取不到就取 `/C`”的一级。实测 WebViewer 没有这一级：在自由文本上 `/C` 是背景色。

实测记录见文末“2026-12-13 补充实机记录”，验证结果见 `WEBVIEWER_REVIEW_FIXES.md` 第 11 节。

## 附：2026-12-12 实机记录

不传 license key，在浏览器里加载 WebViewer 12.2.1，打开 `examples/mwnodbDo.pdf`。

| 步骤 | 结果 |
|---|---|
| 启动并加载 23 页文档 | 成功，2 秒。控制台打印 "During the 7-day trial, there are no feature limitations, except for a watermark on output documents." |
| 用代码创建注释 | 14 种全部成功：便签、高亮、下划线、删除线、波浪线、手绘、自由文本、矩形、椭圆、直线、多边形、折线、插入符、图章 |
| 导入 `examples/cc.xml` | 成功，327 条，0.2 秒 |
| 导出 XFDF | 成功，341 条，约 0.86 MB |
| 保存 PDF（传入 XFDF） | 成功，341 条注释都在；用本项目的命令行工具反向读取也是 341 条 |
| 导入 4 条页内链接探针，页码写 0、1、2、3 | 只导入 3 条。写 1 的跳到第 1 页，写 2 的跳到第 2 页，写 3 的跳到第 3 页。写 0 的那条没有导入 |
| 导入我们导出的 4 条页内链接 | 4 条都导入了，但都没有跳转动作，控制台也没有报错 |
| 导入网址链接，带和不带 `Trigger="U"` | 两种都有动作 |
| 导入不带 `icon` 的便签 | 图标是空值；带 `icon="Check"` 的是 `Check` |

用项目命令行工具跑出来的：

| 操作 | 结果 |
|---|---|
| WebViewer 导出的 XFDF，严格模式 | 失败，原因是 `callout=""` |
| WebViewer 导出的 XFDF，普通模式 | 失败，原因是某条自由文本 "fringe 未留下有效文字区域"，整次转换中止 |
| WebViewer 导出的命令格式 XFDF | 解析出 0 条注释 |
| 写入内容为 "café"、作者为 "Müller" 的便签 | PDF 里是原始 UTF-8 字节，按规范读出来是乱码 |
| 往注释列表是直接数组的 PDF 里合并 | 原有 1 条加新 1 条，共 2 条 |
| 往注释列表是间接引用的 PDF 里合并 | 只剩新的 1 条，原有那条丢失 |
| 读 WebViewer 保存出的含涂黑注释的 PDF | 45 条只导出 40 条，跳过的只有日志，摘要里不体现 |

没有验证到的几点：

- "PDFNet is running in demo mode." 这一句没有抓到。日志钩子只能看到页面主线程，这一句应该是 PDF 引擎在后台线程里打印的。
- 试用到期后的行为只读了源码，没有实际跑到期。
- Acrobat 怎么读写 `Page` 和 `IT` 没有验证。

当时用的验证脚本放在系统临时目录 `wvtrial/harness` 下，可能被系统清理。阶段 0 会在仓库里重建正式版本。

## 附：审查后的实机记录（2026-12-12 晚）

不传 license key，WebViewer 12.2.1，同一台机器、同一个页面。

| 操作 | 结果 |
|---|---|
| 让 WebViewer 打开一份 25 条自由文本的 PDF，默认外观串分别带 `rg`、只带 `RG`、`g`、`k`、`sc`、多个 `rg`，有或没有 `/TextColor`、`/DS`、`/BS`、`/C` | 边框色只取默认外观串的第一个 `rg`，没有 `rg` 时取 `/C`，再没有就是透明；`RG`、`g`、`k`、`sc` 都不认。文字色依次取 `/TextColor`、`/DS` 的 `color:`、默认外观串的 `rg`，最后是黑色。没有 `/BS` 时线宽按 1 |
| 让 WebViewer 直接导入 9 条写法各异的自由文本 XFDF | 规则相同；`TextColor` 属性和默认样式里的颜色冲突时 `TextColor` 赢；没写 `width` 按 1；`RG` 不算边框色 |
| 用修正后的命令行工具把 14 条自由文本写成 PDF，再让 WebViewer 读 | 14 条里 13 条的边框色、文字色、填充色、线宽与 WebViewer 直接导入同一份 XFDF 一致，控制台 0 个报错；剩下 1 条是没有边框色的引出线，是有意保留的例外 |
| 同一份 XFDF 同屏截图对照（WebViewer 直接导入 vs 我们转出的 PDF） | 边框和文字的颜色、粗细一致。带 `color` 的文本框在 WebViewer 自己导入时有底色，我们的 PDF 没有（#24） |
| WebViewer 导出的 XFDF 经修正后的工具转成 PDF | 48 条注释读入，控制台 0 个报错；自由文本的边框色 `#E44234`、线宽 1（修正前是文字色 `#216EDC`、线宽 0） |

## 附：2026-12-13 补充实机记录

背景：处理第 11 节的第 8、9 两项，顺带去掉读 PDF 时文字色回退到 `/C` 的一级。不传 license key，WebViewer 12.2.1，同一台机器、同一个页面。详细的验证结果和改动清单见 `WEBVIEWER_REVIEW_FIXES.md` 第 11 节。

| 操作 | 结果 |
|---|---|
| 导入 7 条自由文本：只带颜色、另带文字色、另带默认外观串、正文为空、带引出线、中文（这 6 条带浅色的 `color`），外加一条不带颜色的对照 | 颜色落在 `FillColor`（背景色）。没有边框色时 `StrokeColor` 也是它；带默认外观串 `rg` 的那条，边框色和文字色都是 `rg` 的颜色。不带颜色的那条，填充色和边框色都是透明的 |
| 导入 `color="#000000"` 的自由文本，分不带文字色、带白色文字色、带红色默认外观串三种 | 三条都是不透明的黑底。文字色依次是黑、白、红 |
| 看 WebViewer 自己保存的 PDF 里带底色的自由文本 | 背景色在 `/C`，没有 `/IC`；`/DA` 的 `rg` 是边框色；文字色在 `/TextColor` 和 `/DS` 的 `color:`。外观流先用底色填、再用边框色描整个框，然后写文字 |
| 看 WebViewer 自己导出的 XFDF 里的 4 条自由文本 | 3 条不写 `color`、只写 `TextColor`；1 条是浅色 `color` 加 `TextColor`。没有把 `color` 写成黑色的 |
| 同一份带底色的 XFDF，用修改前、修改后的命令行工具各转成 PDF，再让 WebViewer 读 | 7 条的填充色、边框色、文字色读出来一样。和 WebViewer 直接导入相比有两处不同，都是原来就有的：红色差 1（`#E44234` 对 `#E34234`）；没有边框色的引出线，我们写的边框色是黑（有意的例外，见 `WEBVIEWER_REVIEW_FIXES.md` 第 5 节） |
