# webviewer-check

开发用的互通验收工具：把 XFDF / PDF 送进一个真实的 Apryse WebViewer（12.2.1，试用模式，不需要 license key），
导出属性快照，再逐属性比较。**不参与 Rust workspace，不随 crate 发布。**

日常回归只跑 `cargo test --test webviewer_compat_test`；这里的脚本只在需要重新采集金样本、
或改了导入导出逻辑之后做实机验收时用。

## 准备

```sh
cd tools/webviewer-check
npm install                      # @pdftron/webviewer 12.2.1 + puppeteer-core
npm run serve                    # 另开一个终端；默认 http://127.0.0.1:18765
```

`node_modules/` 和 `work/` 不进仓库。浏览器用本机 Chrome；路径不同时设 `CHROME` 环境变量。

## 用法

所有文件都放在 `work/` 下：输入放 `work/in/`，输出在 `work/out/`，任务清单是 `work/jobs.json`。

```sh
node make-blank.js 3 work/in/blank.pdf          # 空白 PDF，给 WebViewer 当底稿
node run.js work/jobs.json                      # 依次执行任务
node compare.js "说明" a.json b.json [忽略的属性,逗号分隔]
```

任务类型（`jobs.json` 是一个数组）：

| `op` | 作用 | 产物 |
| --- | --- | --- |
| `createAndExport` | 用 WebViewer 自己的类造 61 条注释（覆盖全部类型），导出 XFDF 和带注释的 PDF | `wv-export-full.xfdf`、`wv-export-command.xfdf`、`wv-created.pdf`、`golden.annotations.json` |
| `importVerify` | 把 `in/<file>` 导入 WebViewer | `<id>.imported.json`；带 `linkProbe` 时还会逐条触发页内跳转并记录落在第几页 |
| `loadPdf` | 让 WebViewer 打开 `in/<file>` | `<id>.loaded.json`、`<id>.exported.xfdf` |
| `cjk` | 造带非 ASCII 文字的注释 | `<id>.xfdf`、`<id>.pdf` |
| `inventory` | 列出 WebViewer 的注释类和元素名 | `inventory.json` |

`compare.js` 按注释 Id 对齐两份快照，逐属性输出差异。它比较的是公开属性，所以“创建时”和“导入后”可以直接比。

## 验收方法

WebViewer 自己导出再导入都不是恒等（圆弧变手绘、矩形被重算等），所以基准不能是“原始对象”，
而是 **WebViewer 导入它自己的导出**。三条路线：

| 路线 | 比较 | 通过标准 |
| --- | --- | --- |
| XFDF 往返 | `importVerify(wv-export-full.xfdf)` vs `importVerify(pdfxml 往返后的同一文件)` | 逐属性一致 |
| XFDF → PDF | 同上的基准 vs `loadPdf(pdfxml 生成的 PDF)` | 只有 WebViewer 自己读 PDF 时也会变的属性不同 |
| PDF → XFDF | `loadPdf(wv-created.pdf)` vs `importVerify(pdfxml 从同一 PDF 导出的 XFDF)` | 同上 |

比较 PDF 这条路线时要把注释合并到和金样本相同页面大小的 PDF 上（`make-blank.js` 生成的是 612×792），
否则坐标整体平移，没有可比性。

## 更新金样本

```sh
node trim.js work/out/wv-export-full.xfdf ../../tests/fixtures/webviewer/webviewer-export.xfdf
```

`trim.js` 把 base64 图片和内嵌外观流换成占位符，其余字节不变。试用模式每页有水印，但水印只在页面内容里，不影响注释对象。
试用期从浏览器第一次运行开始算 7 天；到期后需要到 dev.apryse.com 申请 trial key，并在 `server.js` 的 WebViewer 参数里加上 `licenseKey`。
