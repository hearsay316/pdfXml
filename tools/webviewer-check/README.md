# webviewer-check：和 WebViewer 互通的验收工具

给谁看：改了导入导出的逻辑，要在 WebViewer 里实机验证的人。
读完你能做成这些事：把工具跑起来，采一份 WebViewer 的导出，比较两份结果。
适用的版本：WebViewer 12.2.1。更新：2026-12-13。

这个工具把 XFDF 或 PDF 送进一个真实的 Apryse WebViewer。它导出每条注释的属性，再逐项比较。
它只用于开发：不参与 Rust 的工作区，不随库一起发布。

日常回归不用打开它，跑 `cargo test --test webviewer_compat_test` 就行。
互通的规则和实测的结果，见[和 WebViewer 互通](../../docs/webviewer.md)。

<!-- 检查脚本：不在仓库里的路径：work/jobs.json -->

## 准备

需要 Node.js 和本机的 Chrome。

```bash
cd tools/webviewer-check
npm install
```

`npm install` 装两样东西：WebViewer 12.2.1 和 puppeteer-core。不需要密钥。
Chrome 不在常见位置时，设环境变量 `CHROME`，写成 Chrome 可执行文件的路径。

启动本地服务。它会一直运行，所以另开一个终端：

```bash
npm run serve
```

服务默认在 <http://127.0.0.1:18765>。`node_modules/` 和 `work/` 不进仓库。

## 用法

所有文件都放在 `work/` 下。输入放 `work/in/`，输出在 `work/out/`，任务清单是 `work/jobs.json`。

```bash
node make-blank.js 3 work/in/blank.pdf
node run.js work/jobs.json
node compare.js "说明" a.json b.json
```

- 第一条做一份 3 页的空白 PDF，给 WebViewer 当底稿。
- 第二条按任务清单依次执行。
- 第三条比较两份结果。末尾还可以写上要忽略的属性，用逗号分开，比如 `zoom,rect`。

### 任务类型

`jobs.json` 是一个数组，每一项是一个任务。

| `op` | 做什么 | 产物 |
|---|---|---|
| `createAndExport` | 用 WebViewer 自己的类造 61 条注释，覆盖全部类型。导出 XFDF 和带注释的 PDF | `wv-export-full.xfdf`、`wv-export-command.xfdf`、`wv-created.pdf`、`golden.annotations.json` |
| `importVerify` | 把 `in/<file>` 导入 WebViewer | `<id>.imported.json`。带 `linkProbe` 时，还会逐条触发页内跳转，记下落在第几页 |
| `loadPdf` | 让 WebViewer 打开 `in/<file>` | `<id>.loaded.json`、`<id>.exported.xfdf` |
| `cjk` | 造带非英文字符的注释 | `<id>.xfdf`、`<id>.pdf` |
| `inventory` | 列出 WebViewer 的注释类和元素名 | `inventory.json` |

`compare.js` 按注释的 Id 对齐两份结果，逐属性输出差异。它比较的是公开的属性。

## 验收方法

基准不是原始的注释，而是 WebViewer 导入它自己的导出。原因：WebViewer 自己导出再导入，都不是恒等的。圆弧变成手绘，矩形被重算。

一共比三条路线：

| 路线 | 比较什么 | 通过标准 |
|---|---|---|
| XFDF 往返 | `importVerify(wv-export-full.xfdf)` 和 `importVerify(pdfxml 往返后的同一文件)` | 逐属性一致 |
| XFDF 转 PDF | 同上的基准和 `loadPdf(pdfxml 生成的 PDF)` | 只有 WebViewer 自己读 PDF 时也会变的属性不同 |
| PDF 转 XFDF | `loadPdf(wv-created.pdf)` 和 `importVerify(pdfxml 从同一 PDF 导出的 XFDF)` | 同上 |

比 PDF 这条路线有一个前提：注释要合并到和金样本页面大小相同的 PDF 上。`make-blank.js` 做的是 612 × 792。页面大小不同，坐标整体平移，没有可比性。

## 更新金样本

金样本是 WebViewer 自己导出的文件，当作标准答案用。它放在 `tests/fixtures/webviewer/`。

```bash
node trim.js work/out/wv-export-full.xfdf ../../tests/fixtures/webviewer/webviewer-export.xfdf
```

`trim.js` 把 base64 图片和内嵌的外观流换成占位符，其余字节不变。

## 试用期

WebViewer 从浏览器第一次运行开始，可以试用 7 天。试用模式每页有一个水印。水印只在页面内容里，不影响注释对象。

试用期到了，查看器启动不了。要到 dev.apryse.com 申请试用的密钥。密钥只能用环境变量 `APRYSE_LICENSE_KEY` 传进来，不写进任何文件。
这份工具只在试用模式下跑过。接密钥的代码还没有写：要改 `app/test.js` 里创建查看器的那一段，从环境变量读。
