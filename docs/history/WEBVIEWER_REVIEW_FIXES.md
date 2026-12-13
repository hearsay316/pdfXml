# WebViewer 兼容工作：审查修正与 API 文档记录

这是历史记录，说的是当时的状况，不再更新。

日期：2026-12-12
分支：`gpui-0.1`，基于 `f969082`。改动已提交（`05878c0`），版本 0.2.0 已发布到 crates.io（标签 `0.2.0`，提交 `a49df5e`）。
补充（2026-12-13）：第 8 节的 1、2、4 已经改掉，3 暂缓，记在第 11 节。这三项已经提交（`a2628fc`、`8d7d4c5`、`27a1125`），随 0.2.1 发布了（标签 `0.2.1`，提交 `7950e10`）。
关联：`WEBVIEWER_COMPATIBILITY_PLAN.md`（方案、决定和实机记录）、`SDK_GUIDE.md` 9.7 节、`ANNOTATION_SUPPORT.md`。

## 1. 这一轮做了什么

阶段 0–2 的实现做完之后，这一轮做了两件事：

1. 审查这份实现，改掉查出的问题，落实两个决定。
2. 给库补齐给使用者看的文档：每个公开类型和函数的 rustdoc，加上代码里的注释。

## 2. 审查出的 6 处及处理

| # | 问题 | 处理 | 回归测试 |
|---|---|---|---|
| 1 | 写 PDF 时把文字色写进了默认外观串的 `rg`，而 WebViewer 把 `rg` 当边框色，所有自由文本的边框都变成了文字色 | 已改。默认外观串原样保留；文字色靠 `/DS` 的 `color:` 传给阅读器，和 `TextColor` 冲突时另写 `/TextColor` | `freetext_border_color_is_not_overwritten_by_the_text_color`、`freetext_text_color_reaches_the_pdf_without_borrowing_the_border_color` |
| 2 | 对照清单的测试只扫空值属性，非空属性和子标签没检查到 | 已改，扫全部属性和标签 | `every_exported_attribute_and_element_is_one_webviewer_reads` |
| 3 | 分组回复写成 `replyType="Group"`，WebViewer 用小写比较这个值 | 已改成 `group` | `grouped_reply_type_is_spelled_the_way_webviewer_checks_it` |
| 4 | 内部标记 `_width-explicit` 被当成“未映射的扩展”，`pdf_conversion_warnings()` 多报一条 | 已改，不再报 | `the_width_marker_is_not_an_unmapped_extension` |
| 5 | 自由文本的外观生成失败时降级范围过宽 | 已改。只有“内边距没留下文字区域”这一种情况不写外观并告警；找不到中文字体等错误照常报错 | `freetext_whose_appearance_cannot_be_drawn_keeps_its_properties_without_appearance` |
| 6 | 链接目的地里的 `Zoom="NaN"` | 2026-12-12 没改，等决定；2026-12-13 已改，`NaN` 和空串、`null` 一样处理，见第 11 节 | `nan_destination_parameters_mean_null` |

## 3. 两个决定及实现

| 决定 | 实现 |
|---|---|
| XFDF 没写 `width` 的自由文本，写 PDF 时线宽按 **1**，跟 WebViewer | 解析时 `width` 缺省为 1；写回 XFDF 时不替输入补这个属性（输入给了、或从 PDF 读回的才写）。显式 `width="0"` 仍是 0 |
| 图形界面加“页码从 0 起算”的开关 | 转换设置里的勾选项“页内链接的页码从 0 起算（兼容 0.1.x）”，只在 XFDF → PDF 方向显示。单元测试 `zero_based_link_pages_are_an_opt_in` |

## 4. 实测确认的 WebViewer 12.2.1 规则

不传 license key，在浏览器里加载 WebViewer 12.2.1。导入方向（它读 XFDF）和 PDF 方向（它读 PDF）都试过，规则相同。

| 项目 | 规则 |
|---|---|
| 自由文本的边框色 | 默认外观串里的第一个 `rg`；没有 `rg` 时取填充色 `color` / `/C`；都没有就是透明。`RG`、`g`、`k`、`sc` 都不认 |
| 自由文本的文字色 | 依次取 `TextColor` 属性 / `/TextColor`、默认样式的 `color:` / `/DS`、默认外观串的 `rg`，最后是黑色。`TextColor` 压过默认样式里的颜色 |
| 自由文本的线宽 | 没写 `width`、没有 `/BS` 时按 1；写 0 就是 0 |
| 自由文本的边框 | 没有边框色就不画，线宽再大也不画 |
| 自由文本的 `color` | 是背景色。没有边框色时它也是边框色。写成 `#000000` 就是不透明的黑底，没写文字色时文字也是黑的（2026-12-13 补测，见第 11 节） |
| 页内链接的页码 | `Page` 从 1 起算，`Page="0"` 的链接不导入 |

## 5. 和 WebViewer 不一致的一处（有意保留）

没有边框色的**引出线**：WebViewer 按透明处理，不画线。我们照画，颜色依次取文字色、填充色、黑色，并把这个颜色写进 `/DA`，这样 WebViewer 读我们的 PDF 时看到的边框色和外观一致。理由是引出线没有颜色就看不见了。

## 6. 使用者能看到的变化

**XFDF → PDF**

- 自由文本的边框色不再跟着文字色走；没有边框色就不画边框。
- 自由文本没写 `width` 时线宽是 1（以前按 0，等于没有边框）。
- 外观画不出来的自由文本只影响这一条，不再中止整次转换。

**PDF → XFDF**

- `/RT /Group` 写成 `replyType="group"`。

**XFDF 往返**

- `pdf_conversion_warnings()` 不再因为内部标记多报一条。

**文档**

- 库的每个公开类型、字段、函数都有 rustdoc 说明，`src/lib.rs` 加了 `#![warn(missing_docs)]`，漏写会在编译时报警。
- 库首页（`cargo doc` 打开的第一页）写了用途、可运行的快速上手、支持的注释类型、页码和坐标的约定、遇到问题时怎么拿诊断、资源与安全、兼容性。
- 文档里现在有 34 个会实际运行的示例（补文档之前是 25 个）。
- 文档注释行从 618 行增加到 1383 行（相对 `f969082`）。
- 代码内部：解析器、PDF 外观流、读 PDF 的小工具、链接读写这些不直观的地方都加了注释；删掉了重复的注释块，把英文注释换成了中文。

本地看文档：`cargo doc --no-deps -p pdfxml`，然后打开 `target/doc/pdfxml/index.html`。发布后在 <https://docs.rs/pdfxml>。

## 7. 验证

| 项目 | 结果 |
|---|---|
| `cargo test -p pdfxml -p pdfxml-cli` | 118 个测试通过 |
| `cargo test -p pdfxml --doc` | 34 个文档测试通过 |
| `cargo test -p pdfxml-gui` | 3 个测试通过 |
| `cargo doc --no-deps -p pdfxml`（`RUSTDOCFLAGS="-D warnings"`） | 0 个警告 |
| `cargo package -p pdfxml`（打完包再从包里编译一遍） | 通过，35 个文件，2.2 MB；打进包里的 `Cargo.lock` 没有被撤回的依赖 |
| 14 条写法各异的自由文本，我们写成 PDF 后让 WebViewer 读 | 13 条的边框色、文字色、填充色、线宽和 WebViewer 直接导入同一份 XFDF 一致，控制台 0 个报错；剩下 1 条是第 5 节的有意例外 |
| WebViewer 导出的 XFDF，修正后的工具转成 PDF | 48 条注释读入，控制台 0 个报错 |
| 真实样本 `cc.xml`（338 条）、`index.xml`（144 条）、`exported.xfdf`（103 条） | 都能转换，逐属性不变；`exported.xfdf` 的 14 条自由文本现在是 1 磅红边框，和 WebViewer 显示的一致 |
| 图形界面的勾选项 | 只确认了它在 XFDF → PDF 方向出现、能勾选，在 PDF → XFDF 方向不显示。没有在窗口里走完一次转换 |

**测试是怎么跑的：** 这台机器的工作区目录带着低完整性标签（见第 9 节），在工作区里编出来的程序写不了系统临时目录。所以测试的构建目录放在工作区外（`CARGO_TARGET_DIR` 指到临时目录）；图形界面的测试程序是编译后复制到工作区外运行的。

**没有重测的：** 方案文档里的“PDF 路线 29/48 一致”是**修正之前**测的，修正后没有重测，这个数字现在偏低。

## 8. 没改、等你定的

> 2026-12-13 更新：1、2、4 已经按决定改掉，见第 11 节；3 暂缓，因为图形界面还没有发布。下面是当时的原文。

1. **`Zoom="NaN"`。** WebViewer 会写出这种值。现在整条链接不转换并提示，严格模式下报错。要不要改成和空串一样，当作“沿用阅读器当前值”？
2. **自由文本的背景色（#24）。** WebViewer 把 `color` 当背景色画出来；我们的 PDF 不画。跟它一致就要补上背景，不画的话带底色的文本框在 WebViewer 里少一块颜色。
3. **图形界面的勾选项不会记住。** 每次启动都是从 1 起算，要用 0.1.x 的行为得每次手动勾。
4. **读 PDF 时文字色的最后一级回退（写文档时发现，没有实机验证）。** 我们在 `/TextColor`、`/DS`、默认外观串的 `rg` 都没有时，会取注释主色 `/C` 当文字色；WebViewer 没有这一级，它按黑色。触发条件是自由文本只带了 `/C`、没写任何文字色。这时我们导出的 XFDF 会多一个 `TextColor`，WebViewer 导入后文字颜色和它直接读原 PDF 不一样。要不要把这一级回退去掉？

## 9. 顺带修的一处，和查清的一个环境问题

**打包漏了测试用的样本。** `Cargo.toml` 的 `include` 没有带上 `tests/fixtures/`。打包时 `tests/webviewer_compat_test.rs` 会进包，它要读的样本却不进，发布出去的包跑 `cargo test` 会失败。已经加上，一共 77 KB。

**测试在这台机器上时好时坏，是环境问题，不是代码问题。** 工作区目录 `D:\code2026\pdfXml` 被打了低完整性标签（`Mandatory Label\Low Mandatory Level:(OI)(CI)(NW)`；同级的 `gpui-pdf-reader` 没有），里面编出来的 exe 都继承它，Windows 启动它们时按 Low 完整性运行。Low 完整性进程往系统临时目录写文件会被系统拒绝，报 `拒绝访问 (os error 5)`。

证据：

- 同一个图形界面测试程序，复制到工作区外运行是 High 完整性，3 个测试全过；留在 `target\` 里运行是 Low 完整性，写临时目录失败。
- 对照实验：把图形界面程序复制到临时目录，运行是 High 完整性；给这份副本打上 Low 标签后再运行，就变成 Low 完整性。
- 核心集成测试用仓库默认的 `target\` 时同样失败，报的是同一个错误。

我之前加的重试没有用，只是把失败拖慢 30 秒，已经撤掉，测试恢复成普通写法。要绕开有两种办法：把构建目录放到工作区外（`CARGO_TARGET_DIR` 指到临时目录），或者去掉这个标签。标签和那几条 `CodexSandboxUsers` 权限看起来是某个沙箱工具留下的，我没有动。

注释部分只动注释、不动代码，这一点核对过：`src/pdf/reader.rs` 和 `src/pdf/interactive.rs` 相对 `f969082` 只有新增的注释行；其余文件逐个看了“删了代码却没有对应新增”的改动，都是有意为之（去掉多余的 `#[allow(dead_code)]`、把一段逻辑抽成函数等）。

## 10. 改动清单

| 文件 | 内容 |
|---|---|
| `src/pdf.rs`、`src/pdf/advanced.rs` | 自由文本边框色、文字色、线宽的写法；外观降级范围 |
| `src/xfdf.rs`、`src/xfdf/parser.rs` | `width` 缺省值与显式标记；`_width-explicit` 不算扩展 |
| `gui/src/app.rs`、`gui/src/service.rs` | 页码从 0 起算的勾选项 |
| `tests/webviewer_compat_test.rs` | 新增 6 个回归测试，清单测试扫全部属性 |
| `src/annotation.rs`、`src/error.rs`、`src/lib.rs`，以及上面各个文件 | rustdoc 和代码注释；`#![warn(missing_docs)]` |
| `src/pdf/interactive.rs`、`src/pdf/reader.rs` | 只加了注释，代码没有变 |
| `Cargo.toml` | `include` 加上 `tests/fixtures/**/*` |
| `Cargo.toml`、`cli/Cargo.toml`、`gui/Cargo.toml`、`Cargo.lock` | 版本号改成 0.2.0 |
| `Cargo.lock` | 两个已被 crates.io 撤回的依赖换成未撤回的版本：测试依赖 `fastrand` 2.4.0 → 2.4.1；`pin-project-lite` 0.2.17 → 0.2.19（`chrono` 在 wasm 目标上带进来的）。锁文件里另有 3 个被撤回的包（`async-executor`、两个 `spin`）只属于图形界面的依赖链，不进发布包，没有动 |
| `README.md`、`SDK_GUIDE.md`、`ANNOTATION_SUPPORT.md`、`cli/README.md`、`INSTALL_AND_PUBLISH_STATUS.md` | “当前源码、尚未发布”的说明改成 0.2.0，README 加了从 0.1.1 升级的说明 |
| `SDK_GUIDE.md`、`ANNOTATION_SUPPORT.md`、`WEBVIEWER_COMPATIBILITY_PLAN.md` | 同步以上变化 |

## 11. 2026-12-13 补充：第 8 节的 1、2、4

三项都已改完并验证，分三个提交：`a2628fc`（`NaN`）、`8d7d4c5`（文字色）、`27a1125`（背景色）。**0.2.1 已发布到 crates.io**（标签 `0.2.1`，提交 `7950e10`）。

| 第 8 节 | 决定 | 怎么改的 | 回归测试 |
|---|---|---|---|
| 1 `Zoom="NaN"` | 和空串、`null` 一样处理 | 目的地参数的值是 `NaN` 时不写这个参数，留给阅读器沿用当前值。`Zoom`、`Left`、`Top` 都适用。无穷大、超出单精度能表示的范围、其他乱写的值照旧报错 | `nan_destination_parameters_mean_null` |
| 2 自由文本的背景色 | 跟 WebViewer 一致，画 | 写 PDF 时，外观流先把 `color` 铺满文本框，再画边框和文字。正文为空但写了颜色时，单独生成一块只有底色的外观。带引出线、内边距或透明度的复杂外观里底色只铺一次（在外层），内层的文字不再铺，免得半透明时叠深 | `freetext_background_is_painted_under_the_text`、`freetext_background_covers_the_whole_box_and_is_painted_once`、`freetext_without_text_still_gets_its_background`、`freetext_background_is_painted_under_cjk_glyphs` |
| 4 文字色的最后一级回退 | 去掉 | 读 PDF 时不再把注释主色 `/C` 当文字色。`/TextColor`、`/DS` 的 `color:`、`/DA` 的 `rg` 都没有时文字色为空：写 PDF 按黑色，写 XFDF 不带 `TextColor` | `freetext_text_color_does_not_fall_back_to_the_annotation_colour` |
| 3 图形界面的勾选项不记住 | 暂缓，图形界面还没发布 | 没改 | — |

### 这一天在 WebViewer 12.2.1 里实测的

不传 license key，在浏览器里加载 WebViewer 12.2.1，同一个页面。

| 测什么 | 结果 |
|---|---|
| 导入 7 条自由文本：只带颜色、另带文字色、另带默认外观串、正文为空、带引出线、中文（这 6 条带浅色的 `color`），外加一条不带颜色的对照 | 颜色进了 `FillColor`，也就是背景色。没有边框色时 `StrokeColor` 也是它。带默认外观串 `rg` 的那条，边框色和文字色都是 `rg` 的颜色。不带颜色的那条，填充色和边框色都是透明的 |
| 导入 `color="#000000"` 的自由文本，分三种：不带文字色、带白色文字色、带红色默认外观串 | 三条都是不透明的黑底。文字色依次是黑、白、红 |
| 看 WebViewer 自己保存的 PDF 里带底色的自由文本 | 背景色在 `/C`，没有 `/IC`。`/DA` 的 `rg` 是边框色，文字色在 `/TextColor` 和 `/DS` 的 `color:`。外观流先用底色填、再用边框色描整个框（`re` 加 `B*`），然后写文字 |
| 看 WebViewer 自己导出的 XFDF 里的自由文本 | 要么不写 `color`、只写 `TextColor`，要么 `color` 是浅色再加 `TextColor`。没有写成黑色 `color` 的 |
| 同一份带底色的 XFDF，用修改前、修改后的命令行工具各转一次，再让 WebViewer 读这两个 PDF | 7 条的填充色、边框色、文字色读出来一样，说明这次改动没有影响 WebViewer 从 PDF 读到的属性。和 WebViewer 直接导入同一份 XFDF 相比有两处不同，都是原来就有的：红色差 1（`#E44234` 对 `#E34234`）；没有边框色的引出线，我们写的边框色是黑（第 5 节的有意例外） |

### 验证

| 项目 | 结果 |
|---|---|
| `cargo test -p pdfxml -p pdfxml-cli` | 124 个测试通过（第 7 节是 118 个，这次新增 6 个） |
| `cargo test -p pdfxml --doc` | 34 个通过 |
| `cargo test -p pdfxml-gui` | 3 个通过 |
| `cargo doc --no-deps -p pdfxml`（`RUSTDOCFLAGS="-D warnings"`） | 0 个警告 |
| `cargo clippy --workspace --all-targets` | 6 个警告，和修改前相同，都在旧代码里：`src/pdf.rs` 4 个、`tests/advanced_annotation_test.rs` 1 个、`gui/src/service.rs` 1 个 |
| 15 个样例用修改前、修改后的命令行工具各转一次，逐条比较注释字典和外观流 | 0 个问题。带 `color` 的自由文本只多了一段底色填充，其余注释的字典和外观流完全相同 |
| 用 poppler 的 `pdftoppm`（和本项目无关的另一个渲染器）把修改前后的 PDF 画成图，看了 `examples/exported.xfdf` 和 `examples/sample.xfdf` 的第 1 页 | 带浅色 `color` 的文本框修改后有了底色，修改前没有。`sample.xfdf` 里 `color="#000000"` 的那条修改后变成黑框（见下面“带来的一个变化”） |
| `cargo fmt --check` | 没通过，但修改前也没通过：这个仓库没有整体格式化过（修改前 365 处差异，修改后 380 处）。新代码照着周围的原样写，没有单独格式化，免得格式改动和功能改动混在一起 |

多出底色的条数，和每个样例里带 `color` 的自由文本条数相同：

| 样例 | 多出底色的条数 |
|---|---|
| `examples/cc.xml` | 7 |
| `examples/exported.xfdf`（单独转换，以及合并到 `examples/mwnodbDo.pdf`） | 14 |
| `examples/exported34.xfdf`、`examples/exported345.xfdf`（以及合并到 `examples/cc.pdf`） | 各 28 |
| `examples/sample.xfdf` | 1 |
| `tests/fixtures/webviewer/canon.xfdf` | 4 |
| `tests/fixtures/webviewer/latin1-text.xfdf` | 1 |
| `tests/fixtures/webviewer/webviewer-command.xfdf`、`webviewer-export.xfdf` | 各 1 |

**没有重测的：** 方案里“PDF 路线 29/48 一致”这个数字还是修正自由文本之前测的，这次也没有重测。

### 带来的一个变化，需要你定

底色画出来以后，`color="#000000"` 的自由文本会显示成黑底。它没写 `TextColor` 时文字也是黑的，就看不见了。这和 WebViewer 的显示一致（上面实测过），WebViewer 自己导出的 XFDF 里没有这种写法。但仓库里有 6 条手写的样例是这样写的，以前看着正常，现在转成 PDF 是黑框：

- `examples/sample.xfdf` 里 1 条。库的文档测试、集成测试和图形界面的测试都用这个样例，就是 `title="孙七"` 的那条。
- `tests/fixtures/webviewer/canon.xfdf` 里 4 条：`c-freetext-center`、`c-callout-intent`、`c-callout-IT`、`c-typewriter`。
- `tests/fixtures/webviewer/latin1-text.xfdf` 里 1 条：`l2`。

要不要把这 6 条改掉（去掉 `color`，或者换成浅色底并补上 `TextColor`），等你定。不改的话，代码的行为是对的，只是这几个样例转出来不好看。

2026-12-13 已改：去掉了这 6 条的 `color`。WebViewer 自己导出的 XFDF 里也是这样写的：没有底色时不写 `color`。用到这些样例的测试不用改，161 个全过。

### 改动清单

| 文件 | 内容 |
|---|---|
| `src/xfdf/parser.rs` | 目的地参数是 `NaN` 时当作没写 |
| `src/pdf.rs`、`src/pdf/advanced.rs` | 读 PDF 时文字色不再回退到 `/C`；外观流铺底色 |
| `src/annotation.rs` | rustdoc：链接目的地参数、自由文本颜色的说明 |
| `tests/webviewer_compat_test.rs`、`tests/xfdf_upgrade_test.rs` | 新增 6 个回归测试。`Zoom="NaN"` 从“非法目的地”的那个测试里拿出来，放进新的测试 |
| `SDK_GUIDE.md`、`ANNOTATION_SUPPORT.md`、`WEBVIEWER_COMPATIBILITY_PLAN.md`、本文 | 同步以上变化 |

## 12. 2026-12-13：0.2.1 的发布准备

0.2.1 装两样东西：第 11 节的三项修复，和依赖升级（`663a4fd`：`quick-xml` 0.36 → 0.42，`ttf-parser` 0.21 → 0.25，`base64` 0.22 → 0.23）。公开接口和 0.2.0 相同：相对 `0.2.0` 的标签，`src`、`cli/src`、`gui/src` 里没有增删任何 `pub` 项。

| 文件 | 内容 |
|---|---|
| `Cargo.toml`、`cli/Cargo.toml`、`gui/Cargo.toml`、`Cargo.lock` | 版本号改成 0.2.1，命令行和图形界面依赖 `pdfxml = "0.2.1"` |
| `README.md` | 中英文各加一段“0.2.1 的变化”：三处行为变化、黑底文本框、依赖的版本 |
| `SDK_GUIDE.md`、`ANNOTATION_SUPPORT.md`、`INSTALL_AND_PUBLISH_STATUS.md`、`WEBVIEWER_COMPATIBILITY_PLAN.md`、`CODE_CLEANUP_PLAN.md`、本文 | “下一版、尚未发布”的说明改成 0.2.1 |
| `Cargo.toml`、`cli/Cargo.toml` 的 `include` | 根目录的文件名前面加斜杠，见下面 |

**打包多收了文件，已经改掉。** 第一次打包预演打出 108 个文件（下面说的个数都算上 cargo 自己加的 `.cargo_vcs_info.json`），0.2.0 的包里是 35 个。多出来的 73 个都在 `tools/webviewer-check/node_modules/` 里，是 2026-12-13 装的 npm 包各自带的 `README.md`，一共 621 KB。原因在 `Cargo.toml` 的 `include`：`"README.md"` 这样不带斜杠的写法，cargo 会连子目录里同名的文件一起收。0.2.0 的包里就因此多带了一个 `tools/webviewer-check/README.md`。现在根目录的四个文件名前面加了斜杠（`/README.md` 表示只匹配根目录），`cli/Cargo.toml` 里同样改了。改完是 34 个，比 0.2.0 少一个，少的就是那个多带的。

**依赖这一句先做了实验。** 下游项目如果自己直接依赖 `quick-xml`、`ttf-parser`、`base64`，版本要求不用改。在仓库外建了一个项目，把三个包钉死在 `=0.36.2`、`=0.21.1`、`=0.22.1`，同时依赖 pdfxml 0.2.1：`cargo generate-lockfile` 和 `cargo check` 都通过，锁文件里新旧两个版本并存，代价是多编译一份。按范围写（`"0.36"` 等）的也解析通过。整理方案第 17 项原先写“钉死会解析失败”，是错的，已更正。

### 验证

| 项目 | 结果 |
|---|---|
| `cargo test --workspace` | 127 个通过：库和命令行 124 个（和第 11 节相同），图形界面 3 个。文档测试另有 34 个通过 |
| `cargo clippy --workspace --all-targets` | 6 个警告，和第 11 节相同，都在旧代码里：`src/pdf.rs` 4 个、`tests/advanced_annotation_test.rs` 1 个、`gui/src/service.rs` 1 个 |
| `cargo doc --no-deps -p pdfxml`（`RUSTDOCFLAGS="-D warnings"`） | 0 个警告 |
| `cargo publish -p pdfxml --dry-run --allow-dirty --registry crates-io` | 通过。打出 34 个文件，4.2 MiB（压缩后 2.2 MiB）。包里的 `Cargo.lock` 有 117 个包，对照本地缓存的注册表索引，没有被撤回的 |
| `cargo package -p pdfxml-cli --allow-dirty --list` | 6 个文件：`Cargo.toml`、`README.md`、`src/main.rs`，加 cargo 自己加的 `Cargo.lock`、`Cargo.toml.orig`、`.cargo_vcs_info.json` |
| `cargo publish -p pdfxml-cli --dry-run --allow-dirty --registry crates-io` | 失败，这是预期内的：它依赖的 `pdfxml = "0.2.1"`，要等库发到 crates.io 以后才选得到。库发出去以后再跑一遍 |

cargo 另外提示一条清单警告，0.2.0 的清单也有：`homepage` 和 `repository` 写的是同一个地址。它不影响发布，清理清单的时候一起去掉。

### 发布

2026-12-13 发布。提交 `7950e10`（`chore(release): 准备 0.2.1`），标签 `0.2.1` 打在这个提交上，`master` 快进到同一个提交。

| 步骤 | 结果 |
|---|---|
| `cargo publish -p pdfxml --registry crates-io` | 成功。34 个文件，4.2 MiB（压缩后 2.2 MiB） |
| 等官方索引和 rsproxy 镜像都能查到 `pdfxml` 0.2.1 | 发完库第一次查，两个都有了 |
| `cargo publish -p pdfxml-cli --dry-run --registry crates-io` | 通过。6 个文件，47.8 KiB（压缩后 15.3 KiB） |
| `cargo publish -p pdfxml-cli --registry crates-io` | 成功 |
| `git push --atomic origin master refs/tags/0.2.1` | 成功 |

中间卡了一次：本机 `cargo login` 存的令牌是 4 月的旧令牌，crates.io 返回 `403 authentication failed`，试了两次都一样。重新登录以后才发出去。分支在这之前已经推送；标签和 `master` 等两个包都发出去以后才推。
