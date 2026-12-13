# pdfxml-cli

[English](#english) | [中文](#中文)

---

## 中文

给谁看：用命令行转换文件的人。
读完你能做成这些事：装好命令行工具，完成三种转换，知道每个参数的意思，看懂常见的报错。
适用版本：0.3.0 及以后。
更新：2026-12-13。

命令行工具的名字是 `pdfxml`，安装用的包名是 `pdfxml-cli`。
第一次用，先照着[快速上手](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/quickstart.md)走一遍。

### 安装

1. 安装 Rust。打开 <https://www.rust-lang.org/tools/install>，按页面上的说明做。

2. 打开终端，运行下面的命令。在哪个目录运行都行：

   ```bash
   cargo install pdfxml-cli
   ```

   要先下载、再编译，得等几分钟。

3. 检查装好了没有：

   ```bash
   pdfxml --version
   ```

   打印出 `pdfxml 0.3.0` 这样的版本号，就是装好了。

想用仓库里最新的代码，先下载仓库，再从源码安装：

```bash
git clone https://github.com/hearsay316/pdfXml.git
cd pdfXml
cargo install --path cli
```

### 三种转换

下面的命令都在仓库根目录运行，用的是仓库里的样例。换成你自己的文件，把路径改掉就行。

每条命令都会打印几行带时间戳的日志。下面只写最后几行。

#### 把 XFDF 转成新的 PDF

```bash
pdfxml -i examples/minimal.xfdf -o minimal.pdf
```

```text
注释已成功导出到: …/minimal.pdf

导出摘要:
  - 注释总数: 2
```

`-i` 后面是输入的 XFDF 文件，`-o` 后面是输出的 PDF 文件。
不写 `-o` 时，输出文件和输入文件同名，后缀换成 `.pdf`。

新 PDF 的每一页都是空白的，大小是 A4。一条注释在第几页，由它的 `page` 属性决定。

#### 把 XFDF 合并进已有的 PDF

```bash
pdfxml -i examples/samples/cnki-paper-annotations.xml -t examples/samples/cnki-paper.pdf -o my-paper.pdf
```

```text
注释已成功导出到: …/my-paper.pdf

导出摘要:
  - 注释总数: 338
```

`-t` 后面是那份已有的 PDF。结果是新文件 `my-paper.pdf`，原来的 `cnki-paper.pdf` 没有被改动。

这份 PDF 里原有的注释都保留，新注释排在后面。
XFDF 里有注释放在这份 PDF 之外的页上时，后面会补上空白页。

#### 把 PDF 转回 XFDF

```bash
pdfxml --from-pdf -i my-paper.pdf -o exported.xfdf
```

```text
XFDF 已成功导出到: …/exported.xfdf

导出摘要:
  - 注释总数: 338
```

`--from-pdf` 表示方向反过来：`-i` 后面是 PDF，`-o` 后面是 XFDF。

PDF 里读不了的注释不会悄悄丢掉。每一条在日志里有一行 `WARN`，写着在第几页、是什么类型、为什么读不了。摘要里多出一行 `- 跳过: N 条`。

想看看跳过是什么样子，用 `examples/skipped-annotations.pdf` 试。它里面有三条 pdfxml 读不了的注释：

```bash
pdfxml --from-pdf -i examples/skipped-annotations.pdf -o skipped.xfdf
```

```text
XFDF 已成功导出到: …/skipped.xfdf

导出摘要:
  - 注释总数: 1
  - 跳过: 3 条（不支持的类型或读不了的字段，见上方警告）
```

### 参数

| 参数 | 意思 | 不写的话 |
|---|---|---|
| `-i, --input <FILE>` | 输入文件 | 必须写 |
| `-o, --output <FILE>` | 输出文件 | 和输入文件同名，后缀换成 `.pdf` 或 `.xfdf` |
| `-t, --target-pdf <FILE>` | 要合并进去的那份已有的 PDF。只在 XFDF 转 PDF 时用 | 新建一个 PDF |
| `--from-pdf` | 方向反过来：读 PDF，写出 XFDF | 读 XFDF，写出 PDF |
| `--link-pages <one\|zero>` | 页内链接的页码从几起算，见[页内链接的页码](#页内链接的页码) | `one` |
| `--strict` | 严格模式，见[严格模式](#严格模式) | 兼容模式 |
| `-v, --verbose` | 打印更详细的日志 | 只打印一般级别的日志 |
| `-h, --help` | 打印参数说明 | |
| `-V, --version` | 打印版本号 | |

输入文件写相对路径时，先按你运行命令的目录找，找不到再按上一级目录找。所以在仓库的 `cli/` 目录里，也能直接写 `examples/sample.xfdf`。

### 严格模式

默认是兼容模式。XFDF 文件里有不规范的写法时，只警告，不中断。
严格模式下，遇到第一个警告就停下，不生成输出文件。

```bash
pdfxml --strict -i examples/sample.xfdf -o strict.pdf  # 预期失败
```

输出的最后一行是：

```text
Error: 无效的 XFDF 格式: LegacyStructure <f> at byte …: 兼容历史 f/fields 包装：不再将 f 当作表单字段；输出时规范化为根级 fields
```

`examples/sample.xfdf` 里有一组表单字段，外面多包了一层旧写法的标签。兼容模式下这一行只是警告，严格模式下算错误。
`…` 处是一个数，是 `f` 标签在文件里的字节位置。
Windows 上克隆下来的文件行尾是 CRLF，同一个标签的位置会往后挪。

严格模式管两件事：文件写得不规范，出现了还不支持的注释类型。它不管转换的结果。表单字段、富文本排版这些写不进 PDF 的内容，严格模式下照样不写，只是另外提示。

严格模式不能和 `--from-pdf` 一起用。

### 页内链接的页码

页内链接是一条链接注释，点了跳到同一份 PDF 的另一页。XFDF 里用 `Page` 写明跳到第几页。

- 默认从 1 起算：`Page="1"` 是第一页，`Page="2"` 是第二页。这是 Apryse WebViewer 的写法。
- 加上 `--link-pages zero` 就从 0 起算：`Page="0"` 是第一页。这是本工具 0.1.x 的写法。

注释自己的 `page` 属性一直是 0 起算，不受这个参数影响。把 PDF 转回 XFDF 时，页码固定按 1 起算写。

用 `examples/interactive.xfdf` 试一下。它里面有一条链接，写着 `Page="2"`，意思是跳到第二页：

```bash
pdfxml -i examples/interactive.xfdf -o interactive.pdf
pdfxml -i examples/interactive.xfdf -o interactive-old.pdf --link-pages zero  # 预期失败
```

第一条命令成功。第二条命令失败，输出的最后一行是：

```text
Error: PDF 处理错误: Link 目标页 2 不存在（零基页码）；不会写入失效的页面引用
```

按 0 起算，`Page="2"` 指的是第三页，可是这份 PDF 只有两页。链接指向不存在的页时，工具会报错，不会写出一个点了没反应的链接。

### 日志

每条命令都会打印几行带时间戳的文字，这是日志。一行日志长这样：

```text
[2026-12-13T09:41:58Z WARN  pdfxml::report] 跳过第 1 页的 Redact 注释 "secret": 不支持的注释类型: Redact
```

方括号里是时间和级别，后面是内容。级别有三种：

| 级别 | 意思 |
|---|---|
| `INFO` | 进度。开始处理哪个文件，读到了多少条注释，输出写到了哪里 |
| `WARN` | 提醒。有内容没有转换，比如读不了的注释、写不进 PDF 的表单字段 |
| `ERROR` | 出错。后面紧跟着报错 |

`WARN` 不是出错。转换照常完成，退出码是 0。`WARN` 说的是哪几条内容没有转换，要不要处理由你决定。

默认打印这三种级别。加 `-v` 会多打印 `DEBUG` 级的内容，也不再关掉下面说的 lopdf 的日志。

想自己定打印哪些，用环境变量 `RUST_LOG`。设了它，`-v` 就不起作用。常用的写法：

| 写法 | 打印什么 |
|---|---|
| `RUST_LOG=off` | 不打印日志。导出摘要和报错照常打印 |
| `RUST_LOG=warn` | 只有 `WARN` 和 `ERROR` |
| `RUST_LOG=lopdf=debug` | lopdf 的日志 |

lopdf 是 pdfxml 用来读 PDF 的库。它的日志默认不打印。PDF 读不了时，pdfxml 会用自己的话报错；lopdf 的日志是英文的技术细节，只会把报错挤到上面去。排查 PDF 文件本身的问题时，才需要看它。

`RUST_LOG` 在三种终端里的写法和 `PDFXML_CJK_FONT` 一样，见[找不到中文字体](#找不到中文字体)。
在 bash 里，`RUST_LOG=off` 的效果是这样：

```bash
RUST_LOG=off pdfxml --from-pdf -i examples/skipped-annotations.pdf -o skipped.xfdf
```

```text
XFDF 已成功导出到: …/skipped.xfdf

导出摘要:
  - 注释总数: 1
  - 跳过: 3 条（不支持的类型或读不了的字段，见上方警告）
```

摘要里说跳过了 3 条，上面却找不到那 3 行 `WARN`。想知道跳过的是哪 3 条，去掉 `RUST_LOG=off` 再运行一次。

### 找不到中文字体

自由文本里有中文时，pdfxml 要从系统里找一份中文字体，照着字形把字画出来。

Windows 和 macOS 自带中文字体，不用管。Linux 上要装一份，比如 Noto Sans CJK 或者文泉驿。都找不到时报错，最后一行是：

```text
Error: PDF 处理错误: 未找到可用的中文字体文件；可通过环境变量 PDFXML_CJK_FONT 指定字体路径
```

解决办法是用环境变量 `PDFXML_CJK_FONT` 指定一份字体文件。写法看用的是哪种终端。

bash（Linux、macOS、Windows 上的 Git Bash）：

```bash
export PDFXML_CJK_FONT=/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc
```

PowerShell：

```powershell
$env:PDFXML_CJK_FONT = "C:\Windows\Fonts\simsun.ttc"
```

cmd：

```bat
set PDFXML_CJK_FONT=C:\Windows\Fonts\simsun.ttc
```

设好以后，在同一个终端里运行 `pdfxml`。bash 里也可以只对一条命令生效，把变量写在命令的前面：

```bash
PDFXML_CJK_FONT=/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc pdfxml -i input.xfdf -o output.pdf
```

### 退出码

在脚本里一条接一条地转换时，可以按退出码判断成功还是失败。

| 退出码 | 意思 |
|---|---|
| 0 | 转换成功。有警告也是 0 |
| 1 | 转换失败。输入文件找不到，文件读不了，严格模式下有问题 |
| 2 | 参数写错了。比如少了 `--input`，或者两个冲突的参数一起用 |

### 常见的报错

| 报错 | 原因 | 怎么办 |
|---|---|---|
| `输入文件不存在` | 路径写错了，或者不在那个目录里 | 检查路径。报错里写着你运行命令的目录 |
| `未找到可用的中文字体文件` | 系统里找不到中文字体 | 见[找不到中文字体](#找不到中文字体) |
| `无效的 XFDF 格式` | 严格模式下遇到了不规范的写法，或者不支持的注释类型 | 去掉 `--strict`，或者按提示改文件 |
| `XML 超过输入字节限制` | 输入文件超过了 64 MiB | 命令行工具改不了这个上限。要改，在自己的程序里调用库 |
| `交叉引用表的位置写错了`、`交叉引用表读不出来` | PDF 文件的目录部分是坏的 | 用阅读器打开，另存一份再试 |
| `读取引用对象失败` | PDF 文件里缺了对象，别的对象还在引用它 | 同上 |
| `cannot be used with` | 两个冲突的参数一起用了 | 按提示去掉其中一个 |
| `写入 XFDF 文件失败`、`保存PDF失败` | `-o` 后面的目录不存在，或者没有写的权限 | 检查输出文件的路径。报错的第一行里写着它 |

`交叉引用表` 和 `读取引用对象失败` 这两类报错，可以用仓库里的样例试出来。`examples/samples/word-report-damaged.pdf` 就是一份坏掉的 PDF：

```bash
pdfxml --from-pdf -i examples/samples/word-report-damaged.pdf -o damaged.xfdf  # 预期失败
```

输出的最后一行是：

```text
Error: PDF 处理错误: 读取引用对象失败: object ID 622 0 not found
```

工具不会跳过坏掉的部分接着读。那样读出来的注释可能不全，读出来也不知道少了什么。

---

## English

For: people who convert files from the command line.
After reading you can do these things: install the command-line tool, run the three conversions, know what each option means, and understand the common errors.
Applies to: 0.3.0 and later.
Updated: 2026-12-13.

The command is called `pdfxml`. The package you install is `pdfxml-cli`.
If this is your first time, follow the [quick start](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/quickstart.md) once. It is written in Chinese.
The messages of the tool are in Chinese too. This manual quotes them as they are.

### Install

1. Install Rust. Open <https://www.rust-lang.org/tools/install> and follow the instructions on the page.

2. Open a terminal and run the command below. You can run it in any directory:

   ```bash
   cargo install pdfxml-cli
   ```

   The tool is downloaded and then compiled. That takes a few minutes.

3. Check that the tool is installed:

   ```bash
   pdfxml --version
   ```

   If it prints a version such as `pdfxml 0.3.0`, the tool is installed.

To use the latest code in the repository, download the repository and install the tool from the source:

```bash
git clone https://github.com/hearsay316/pdfXml.git
cd pdfXml
cargo install --path cli
```

### Three conversions

The commands below run in the root directory of the repository. They use the samples in the repository.
To use your own files, change the paths.

Every command prints a few lines of logging with a time stamp. Only the last lines are shown here.

#### Turn an XFDF file into a new PDF

```bash
pdfxml -i examples/minimal.xfdf -o minimal.pdf
```

```text
注释已成功导出到: …/minimal.pdf

导出摘要:
  - 注释总数: 2
```

`-i` is followed by the input XFDF file, `-o` by the output PDF file.
Without `-o`, the output file has the name of the input file, with the extension `.pdf`.

Every page of the new PDF is blank and has the size A4. The `page` attribute of an annotation decides on which page it goes.

#### Merge an XFDF file into an existing PDF

```bash
pdfxml -i examples/samples/cnki-paper-annotations.xml -t examples/samples/cnki-paper.pdf -o my-paper.pdf
```

```text
注释已成功导出到: …/my-paper.pdf

导出摘要:
  - 注释总数: 338
```

`-t` is followed by the existing PDF. The result is the new file `my-paper.pdf`. The original `cnki-paper.pdf` is not changed.

The annotations that were already in this PDF are kept. The new ones come after them.
When the XFDF puts an annotation on a page beyond the last page of this PDF, blank pages are added at the end.

#### Turn a PDF back into XFDF

```bash
pdfxml --from-pdf -i my-paper.pdf -o exported.xfdf
```

```text
XFDF 已成功导出到: …/exported.xfdf

导出摘要:
  - 注释总数: 338
```

`--from-pdf` reverses the direction: `-i` is followed by a PDF, `-o` by an XFDF file.

Annotations that pdfxml cannot read are not dropped silently. Each one gets a `WARN` line in the log.
It says on which page it is, what type it has, and why it cannot be read. The summary has one more line, `- 跳过: N 条`.

To see what a skipped annotation looks like, try `examples/skipped-annotations.pdf`. It holds three annotations that pdfxml cannot read:

```bash
pdfxml --from-pdf -i examples/skipped-annotations.pdf -o skipped.xfdf
```

```text
XFDF 已成功导出到: …/skipped.xfdf

导出摘要:
  - 注释总数: 1
  - 跳过: 3 条（不支持的类型或读不了的字段，见上方警告）
```

### Options

| Option | Meaning | If you leave it out |
|---|---|---|
| `-i, --input <FILE>` | The input file | You must write it |
| `-o, --output <FILE>` | The output file | The name of the input file, with the extension `.pdf` or `.xfdf` |
| `-t, --target-pdf <FILE>` | The existing PDF to merge into. Only used when converting XFDF to PDF | A new PDF is created |
| `--from-pdf` | Reverse the direction: read a PDF, write an XFDF file | Read an XFDF file, write a PDF |
| `--link-pages <one\|zero>` | The number that page numbers of links start from, see [Page numbers of links](#page-numbers-of-links) | `one` |
| `--strict` | Strict mode, see [Strict mode](#strict-mode) | Compatible mode |
| `-v, --verbose` | Print more detailed logging | Only the normal level of logging |
| `-h, --help` | Print the description of the options | |
| `-V, --version` | Print the version | |

When the input file is a relative path, the tool first looks in the directory where you ran the command.
If the file is not there, it looks one directory higher.
So inside the `cli/` directory of the repository you can also write `examples/sample.xfdf`.

### Strict mode

The default is compatible mode. When the XFDF file has something that is not well formed, the tool only warns and does not stop.
In strict mode the tool stops at the first warning and writes no output file.

```bash
pdfxml --strict -i examples/sample.xfdf -o strict.pdf  # expected to fail
```

The last line of the output is:

```text
Error: 无效的 XFDF 格式: LegacyStructure <f> at byte …: 兼容历史 f/fields 包装：不再将 f 当作表单字段；输出时规范化为根级 fields
```

`examples/sample.xfdf` holds a group of form fields, wrapped in a tag that is an old way of writing.
In compatible mode this line is only a warning. In strict mode it is an error.
The `…` is a number: the position of the `f` tag in the file, counted in bytes.
On Windows, files checked out from git have CRLF line endings, so the position of the same tag moves.

Strict mode covers two things: a file that is not well formed, and annotation types that are not supported yet.
It does not cover the result of the conversion.
Content that cannot be written into a PDF, such as form fields and rich-text layout, is still not written in strict mode. The tool only prints a hint.

Strict mode cannot be combined with `--from-pdf`.

### Page numbers of links

A link to another page is a link annotation. Clicking it jumps to another page of the same PDF.
In XFDF, `Page` says which page it jumps to.

- By default the count starts at 1: `Page="1"` is the first page, `Page="2"` the second. This is how Apryse WebViewer writes it.
- With `--link-pages zero` the count starts at 0: `Page="0"` is the first page. This is how this tool wrote it in 0.1.x.

The `page` attribute of an annotation always starts at 0. This option does not affect it.
When a PDF is converted back to XFDF, page numbers are always written starting from 1.

Try it with `examples/interactive.xfdf`. It holds one link with `Page="2"`. That means: jump to the second page:

```bash
pdfxml -i examples/interactive.xfdf -o interactive.pdf
pdfxml -i examples/interactive.xfdf -o interactive-old.pdf --link-pages zero  # expected to fail
```

The first command succeeds. The second command fails. The last line of its output is:

```text
Error: PDF 处理错误: Link 目标页 2 不存在（零基页码）；不会写入失效的页面引用
```

Counting from 0, `Page="2"` means the third page. But this PDF has only two pages.
When a link points to a page that does not exist, the tool reports an error. It does not write a link that does nothing when you click it.

### Logging

Every command prints a few lines with a time stamp. This is the log. One line of the log looks like this:

```text
[2026-12-13T09:41:58Z WARN  pdfxml::report] 跳过第 1 页的 Redact 注释 "secret": 不支持的注释类型: Redact
```

The brackets hold the time and the level. What follows is the message. There are three levels:

| Level | Meaning |
|---|---|
| `INFO` | Progress. Which file is being processed, how many annotations were read, where the output was written |
| `WARN` | A hint. Some content was not converted, for example an annotation that cannot be read, or form fields that cannot be written into a PDF |
| `ERROR` | An error. The error message follows right after it |

`WARN` is not an error. The conversion finishes, and the exit code is 0.
`WARN` tells you which content was not converted. Whether to deal with it is up to you.

By default these three levels are printed. With `-v` the tool also prints `DEBUG` messages.
It also stops silencing the log of lopdf, see below.

To choose yourself what is printed, use the environment variable `RUST_LOG`. When it is set, `-v` has no effect. Common settings:

| Setting | What is printed |
|---|---|
| `RUST_LOG=off` | No log. The export summary and the errors are printed as usual |
| `RUST_LOG=warn` | Only `WARN` and `ERROR` |
| `RUST_LOG=lopdf=debug` | The log of lopdf |

lopdf is the library pdfxml uses to read PDF. Its log is not printed by default.
When a PDF cannot be read, pdfxml reports the error in its own words.
The log of lopdf holds technical details in English. It only pushes the error message up.
You need it only when you look into a problem of the PDF file itself.

`RUST_LOG` is set the same way in the three terminals as `PDFXML_CJK_FONT`. See [Chinese font not found](#chinese-font-not-found).
In bash, `RUST_LOG=off` has this effect:

```bash
RUST_LOG=off pdfxml --from-pdf -i examples/skipped-annotations.pdf -o skipped.xfdf
```

```text
XFDF 已成功导出到: …/skipped.xfdf

导出摘要:
  - 注释总数: 1
  - 跳过: 3 条（不支持的类型或读不了的字段，见上方警告）
```

The summary says that 3 annotations were skipped. But the 3 `WARN` lines cannot be found above.
To see which 3 they are, run the command again without `RUST_LOG=off`.

### Chinese font not found

When a free text annotation contains Chinese characters, pdfxml has to find a Chinese font on the system.
It draws the characters with the shapes of the font.

Windows and macOS come with a Chinese font, so you have nothing to do.
On Linux you have to install one, for example Noto Sans CJK or WenQuanYi.
When no font is found, the tool reports an error. The last line is:

```text
Error: PDF 处理错误: 未找到可用的中文字体文件；可通过环境变量 PDFXML_CJK_FONT 指定字体路径
```

The solution is to point to a font file with the environment variable `PDFXML_CJK_FONT`. How to write it depends on the terminal you use.

bash (Linux, macOS, Git Bash on Windows):

```bash
export PDFXML_CJK_FONT=/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc
```

PowerShell:

```powershell
$env:PDFXML_CJK_FONT = "C:\Windows\Fonts\simsun.ttc"
```

cmd:

```bat
set PDFXML_CJK_FONT=C:\Windows\Fonts\simsun.ttc
```

Then run `pdfxml` in the same terminal.
In bash you can also set the variable for one command only. Write it in front of the command:

```bash
PDFXML_CJK_FONT=/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc pdfxml -i input.xfdf -o output.pdf
```

### Exit codes

When a script converts files one after another, it can tell success from failure by the exit code.

| Exit code | Meaning |
|---|---|
| 0 | The conversion succeeded. With warnings too, the code is 0 |
| 1 | The conversion failed. The input file was not found, a file could not be read, or there was a problem in strict mode |
| 2 | The options are wrong. For example `--input` is missing, or two conflicting options are used together |

### Common errors

| Message | Cause | What to do |
|---|---|---|
| `输入文件不存在` | The path is wrong, or the file is not in that directory | Check the path. The message tells you the directory where you ran the command |
| `未找到可用的中文字体文件` | No Chinese font was found on the system | See [Chinese font not found](#chinese-font-not-found) |
| `无效的 XFDF 格式` | In strict mode: the file is not well formed, or an annotation type is not supported | Remove `--strict`, or change the file as the message says |
| `XML 超过输入字节限制` | The input file is larger than 64 MiB | The command-line tool cannot change this limit. To change it, call the library from your own program |
| `交叉引用表的位置写错了`、`交叉引用表读不出来` | The table of contents of the PDF file is broken | Open the file in a viewer, save a copy, and try the copy |
| `读取引用对象失败` | An object is missing from the PDF file, and other objects still refer to it | Same as above |
| `cannot be used with` | Two conflicting options are used together | Remove one of them, as the message says |
| `写入 XFDF 文件失败`、`保存PDF失败` | The directory after `-o` does not exist, or you have no permission to write | Check the path of the output file. The first line of the message tells you the path |

You can trigger the errors `交叉引用表` and `读取引用对象失败` with a sample in the repository.
`examples/samples/word-report-damaged.pdf` is a broken PDF:

```bash
pdfxml --from-pdf -i examples/samples/word-report-damaged.pdf -o damaged.xfdf  # expected to fail
```

The last line of the output is:

```text
Error: PDF 处理错误: 读取引用对象失败: object ID 622 0 not found
```

The tool does not skip the broken parts and read on.
The annotations read that way might be incomplete. And you could not tell what is missing.
