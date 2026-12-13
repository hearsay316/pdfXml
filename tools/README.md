# tools/ 里有什么

给谁看：改这个项目代码的人。
这里放的是开发和发版时用的检查工具，不属于库本身。更新：2026-12-13，适用于 0.3.0 以后的源码。

| 工具 | 它回答的问题 |
|---|---|
| `output_baseline.py` | 我这次改动有没有顺带改掉输出？ |
| `compare_parsers.py` | 换了解析用的依赖以后，解析行为有没有变？ |
| `compare_pdfs.py` | 改了写 PDF 的代码以后，每条注释的字典和外观流有没有变？ |
| `pdfpeek/` | 一个 PDF 里每条注释的字典和外观流是什么样的？`compare_pdfs.py` 要用它 |
| `check_quotes.py` | 代码里有没有被编辑器悄悄换成的弯引号？ |
| `check_docs.py` | 文档有没有写错：命令跑不通，链接是死的，用词不统一？ |
| `scan_yanked.py` | 锁文件里有没有被撤回的依赖？ |
| `webviewer-check/` | 和 Apryse WebViewer 能不能互相读懂对方的文件？说明在它自己的 README 里 |

Python 脚本只用标准库，需要 Python 3.8 或更新的版本。下面的命令都在仓库根目录运行。
文中的 `pdfxml` 指命令行工具的可执行文件，先运行 `cargo build -p pdfxml-cli` 编出来。
它在构建目录的 `debug` 子目录里，Windows 上的文件名是 `pdfxml.exe`。

## 改代码前后比对输出

PDF 的输出是确定的：同样的输入，每次生成的文件逐字节相同。所以只要改动前后各收集一份清单，比较清单就知道输出有没有变。

1. 改代码之前，收集一份清单：

   ```bash
   python tools/output_baseline.py collect <pdfxml> -o before.txt
   ```

2. 改完代码，重新编译，再收集一份：

   ```bash
   python tools/output_baseline.py collect <pdfxml> -o after.txt
   ```

3. 比较两份清单：

   ```bash
   python tools/output_baseline.py compare before.txt after.txt
   ```

   输出的最后一行是“相同多少，不同多少，少了多少”。只移动代码、不改行为的改动，“不同”和“少了”都应该是 0。

清单覆盖仓库里所有被跟踪的 XFDF、XML 和 `examples/` 下的 PDF。每个文件记四个方向：转成新的 PDF，转回 XFDF，以及这两种结果再各自转回 XFDF。
XFDF 合并进已有的 PDF 比较慢，只取四个代表，写在脚本的 `MERGE_CASES` 里。所以每个克隆里跑的是同一批样例。

仓库里还提交了一份清单 `tools/baseline/outputs.txt`。不收集临时清单，直接和它比：

```bash
python tools/output_baseline.py check <pdfxml>  # 不运行
```

清单只在一处收集：`tools/baseline/outputs.txt`。只有有意改了行为才重做它，并且和那次行为改动放在同一个提交里。

三处要注意：

- 带中文的输出取决于系统里的中文字体。Windows、Linux、macOS 上收集的清单不能互相比较，`compare` 发现平台不同会提示。已提交的清单是在 Windows 上收集的。
- 带多行文字的样例，输出跟着文件的换行符变，比如 `tests/fixtures/webviewer/` 里的 `webviewer-command.xfdf` 和 `webviewer-export.xfdf`。已提交的清单是在换行符为 LF 的文件上收集的。Git for Windows 默认把换行转成 CRLF（`core.autocrlf=true`），在这样的克隆里 `check` 有 4 行对不上。改代码前后在同一个克隆里收集的两份清单不受影响。
- 仓库带着低完整性标签时，编在它里面的命令行工具写不了系统临时目录。比如编在仓库自己的 `target` 目录里。这时把构建目录放到仓库外面（设置环境变量 `CARGO_TARGET_DIR`），或者给脚本加上 `--work-dir <一个它写得进去的目录>`。

## 换了解析用的依赖

`compare_parsers.py` 让新旧两版工具各解析 88 个小文件。每个文件试一种写法：实体引用、CDATA、编码声明、不规范的标签等。它比较四样东西：退出码、生成的 PDF、再转回来的 XFDF、报错信息。

```bash
python tools/compare_parsers.py <旧的 pdfxml> <新的 pdfxml>
```

改之前先把旧的工具复制一份到别处。有一处不同，脚本就返回 1，并列出是哪个文件、哪里不同。加上 `--verbose` 会把 88 个文件的结果都列出来。

## 改了写 PDF 的代码

有些改动会让输出变化，比如有意改了一条注释的画法。这时逐字节比对只能告诉你“变了”，说不出变在哪里。改用 `compare_pdfs.py`。它让新旧两版工具各生成一份 PDF，逐条比较注释的字典和外观流。数字按 6 位有效数字比较，所以 `40` 和 `40.0` 算相同。

反过来，有的改动看着一定会让输出变化，结果没有。2026-12-13 把 `lopdf` 从 0.35 升到 0.48。新版写数字的格式变了。库里加了一个统一的写数字的函数以后，新旧两版生成的 PDF 仍然逐字节相同。

先编出 `pdfpeek`。它是一个单独的小程序，不属于这个仓库的工作区：

```bash
cargo build --release --manifest-path tools/pdfpeek/Cargo.toml
```

编出来的程序在 `tools/pdfpeek/target/release/` 里，Windows 上的文件名是 `pdfpeek.exe`。

```bash
python tools/compare_pdfs.py <旧的 pdfxml> <新的 pdfxml> <pdfpeek>
```

输出的最后一行是“注释多少条，不同多少条”。只改了写法的改动，“不同”应该是 0。加上 `--verbose` 会列出每一条不同的内容。

## 检查文档

```bash
python tools/check_docs.py
```

它检查每一份文档，一共查五样：

- 用词统一吗？
- 句子长不长？
- 说的状态带不带版本号？
- 链接点得开吗？
- 写的路径在仓库里吗？

九条标准写在[开发指南](../docs/develop.md#写文档)里。

```bash
python tools/check_docs.py --run  # 不运行
```

加上 `--run`，它把文档里的命令和程序真的运行一遍，再和文档里写的输出对比。做法是拷贝一份仓库到临时目录，在里面逐条运行。所以要先编出命令行工具。Rust 示例要编译，第一次要等几分钟。两种写法都进 CI，改坏了文档里的命令，推送以后会收到通知。
上面的命令带着 `# 不运行`，因为这一条自己不能在里面运行，否则会没完没了地调用自己。

文档里有两处写法是给它看的。命令的末尾写 `# 预期失败`，表示这条命令应该报错。写 `# 不运行`，表示这条命令只在某台机器上能运行，比如和基线文件比的那一条。英文段落里写 `# expected to fail` 和 `# not run`。

## 检查弯引号

有的编辑器和工具会把直引号（`"`）悄悄换成弯引号，也就是中文的引号。这在注释里没问题，在代码和文档里的代码部分就是错的。

```bash
python tools/check_quotes.py
```

找到就返回 1，并列出文件和行号。

## 发布前检查依赖

```bash
python tools/scan_yanked.py  # 不运行
```

它对照本机缓存的注册表索引，列出 `Cargo.lock` 里已经被撤回的包。缓存可能不是最新的，所以先运行一次 `cargo fetch`。有被撤回的包，或者有包查不到，就返回 1。
