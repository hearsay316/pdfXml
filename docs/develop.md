# 开发指南

给谁看：想改这个项目的代码，或者想发一个新版本的人。
读完你能做成这些事：在本地把代码编出来，跑测试，改完代码做一遍检查，按步骤发一个新版本。
适用版本：0.3.0 的源码及以后。更新：2026-12-13。

只想使用的话，不用看这一份。安装和用法见[快速上手](quickstart.md)。

## 三个包

仓库是一个工作区，里面有三个包：

| 包 | 名字 | 做什么 | 发不发布到 crates.io |
|---|---|---|---|
| 库（crate） | `pdfxml` | 读 XFDF、写 XFDF，把注释写进 PDF，从 PDF 读注释 | 发布 |
| 命令行工具（CLI） | `pdfxml-cli`，程序名是 `pdfxml` | 在终端里调用库 | 发布 |
| 图形界面 | `pdfxml-gui` | 带窗口的程序，调用的也是库 | 不发布 |

三个包共用一个版本号，写在 `Cargo.toml` 的 `[workspace.package]` 里。
库和命令行工具要求 Rust 1.89 或更新的版本。图形界面要求 1.95。

## 目录结构

```text
pdfXml/
├── Cargo.toml              工作区的设置，库 pdfxml 的清单。版本号只在这里改
├── src/                    库
│   ├── lib.rs              对外的函数。常用的类型从这里导出
│   ├── error.rs            错误类型
│   ├── annotation/         注释的模型，每种注释一个文件
│   ├── xfdf/               XFDF 文本和模型之间转换
│   │   ├── parser/         XFDF 文本读成模型
│   │   ├── writer.rs       模型写成 XFDF 文本
│   │   ├── options.rs      解析选项和诊断信息
│   │   ├── richtext.rs     富文本转成纯文本
│   │   └── attributes.rs   每种注释有哪些属性
│   └── pdf/                模型和 PDF 之间转换
│       ├── read/           PDF 里的注释读成模型
│       ├── write/          模型写成 PDF 里的注释字典
│       ├── appearance/     给注释画的外观
│       ├── export.rs       新建 PDF、追加到已有 PDF 两条流程
│       ├── page.rs         页面和页面树
│       └── …               默认外观串、文字编码、颜色、字体
├── cli/                    命令行工具
│   ├── src/                args.rs 是参数，run.rs 是流程，report.rs 是打印的文字
│   └── tests/              cli.rs 把程序真的跑起来测
├── gui/                    图形界面：状态、动作、界面
├── tests/                  集成测试，按转换的哪一步分文件。common/ 是共用的辅助函数
├── examples/               样例和三个示例程序
├── docs/                   给人看的文档。history/ 是历史记录
└── tools/                  检查工具
```

`tools/` 里每个工具是干什么的，见[tools/ 里有什么](../tools/README.md)。

## 找一个东西在哪

| 想改什么 | 去哪里 |
|---|---|
| XFDF 里某个属性怎么读 | `src/xfdf/parser/`。哪些属性算数，在 `src/xfdf/attributes.rs` |
| 写出来的 XFDF 文字 | `src/xfdf/writer.rs` |
| 注释在 PDF 里的字典 | `src/pdf/write/` |
| 从 PDF 读注释 | `src/pdf/read/` |
| 注释画出来的样子 | `src/pdf/appearance/` |
| 命令行工具打印的文字 | `cli/src/report.rs` |
| 某一个行为的测试 | `tests/` 下对应的文件。每个文件的开头写了它管什么 |

## 把代码编出来

下面的命令都在仓库根目录运行。

1. 下载仓库，进到目录：

   ```bash
   git clone https://github.com/hearsay316/pdfXml.git
   cd pdfXml
   ```

2. 编译命令行工具。库是它的依赖，会一起编译：

   ```bash
   cargo build -p pdfxml-cli
   ```

   最后一行是：

   ```text
   Finished `dev` profile …
   ```

编出来的程序在 `target/debug/` 里，Windows 上的文件名是 `pdfxml.exe`。用法见[命令行手册](../cli/README.md)。

## 跑测试

```bash
cargo test -p pdfxml -p pdfxml-cli
```

0.3.0 的源码一共 172 个测试。库里有 15 个单元测试、110 个集成测试和 34 个文档测试。命令行工具有 13 个。最后一行是：

```text
test result: ok. 34 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in …
```

图形界面的测试要单独跑。它的依赖多，编译得慢：

```bash
cargo test -p pdfxml-gui  # 不运行
```

```text
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in …
```

这一条标了“不运行”：图形界面编译得慢，文档检查每次推送都要跑，等不了。

测试会画带中文的自由文本，字形取自系统的中文字体。Linux 上要先装一份，比如 Noto Sans CJK。在 Ubuntu 上：

```bash
sudo apt-get install -y fonts-noto-cjk  # 不运行
```

这一条标了“不运行”：它只在 Linux 上用得上。

### 测试报“写不了临时目录”

症状是 `cargo test` 失败，报错里有 `permission denied`，写的是临时目录里的文件。
原因多半是仓库的目录带着低完整性标签。低完整性是 Windows 给进程和文件分的一档权限，比普通的低。
在这个目录里编出来的程序也是低完整性的，写不了系统临时目录，而测试要往那里写文件。

办法是把构建目录放到仓库外面，用环境变量 `CARGO_TARGET_DIR` 指定。设好以后，在同一个终端里运行 `cargo` 命令。

bash（Linux、macOS、Windows 上的 Git Bash）：

```bash
export CARGO_TARGET_DIR="$HOME/pdfxml-target"
```

PowerShell：

```powershell
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\pdfxml-target"
```

cmd：

```bat
set CARGO_TARGET_DIR=%USERPROFILE%\pdfxml-target
```

## 改代码要守的规矩

- **PDF 的输出是确定的。** 同样的输入，每次生成的文件逐字节相同。不要让时间、随机数、没有排序的遍历结果进入输出。
- **只移动代码的改动，输出不能变。** 改完和改动前的输出比一遍，做法见[改代码前后比对输出](../tools/README.md#改代码前后比对输出)。
- **对外的接口能不改就不改。** `src/lib.rs` 导出的东西，改名字、改参数、删掉，用库的程序就编不过了。一定要改，就升一个次版本号，并在[升级与迁移](upgrading.md)里写清楚怎么改。
- **公开的类型和函数都要写文档注释。** 库开着 `missing_docs` 检查，缺了 `cargo doc` 会报错。
- **文档注释写短，说清楚为什么。** 不写成给初学者的讲解，也不复述代码。
- **提交分成小步。** 一个提交只做一件事，并且能编译、测试能过。出了问题能单独回退。

## 改完以后要做的检查

下面每一条都在仓库根目录运行。持续集成跑的也是这几条，见后面“持续集成”一节。

1. 格式：

   ```bash
   cargo fmt --all --check
   ```

   没有任何输出就是通过。

2. clippy。有警告就算失败：

   ```bash
   cargo clippy -p pdfxml -p pdfxml-cli --all-targets -- -D warnings
   ```

   改了图形界面，再运行 `cargo clippy -p pdfxml-gui --all-targets -- -D warnings`。

3. 测试：运行前面“跑测试”里的命令。

4. 库的文档。有警告就算失败：

   ```bash
   RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p pdfxml
   ```

   这是 bash 的写法。PowerShell 和 cmd 里设置环境变量的写法不一样，见[命令行手册里的例子](../cli/README.md#找不到中文字体)。

5. 输出基线。改了读 XFDF、写 PDF 的代码才需要：

   ```bash
   python tools/output_baseline.py check target/debug/pdfxml  # 不运行
   ```

   Windows 上把最后的路径换成 `target/debug/pdfxml.exe`。最后一行应该是：

   ```text
   相同 40，不同 0，少了 0，新增 0
   ```

   这一条标了“不运行”，因为带中文的输出和机器上的中文字体有关，换一台机器就对不上基线。

6. 文档。改了文档，或者改了文档里写到的命令和输出：

   ```bash
   cargo build -p pdfxml-cli
   python tools/check_docs.py --run  # 不运行
   ```

   先要编出命令行工具，因为检查会把文档里的命令真的运行一遍。
   这一条标了“不运行”，因为它在文档检查里运行，会又调用自己，没完没了。

## 持续集成

每次推送、每个合并请求，GitHub 都自动跑一遍检查。配置在 `.github/workflows/ci.yml`，结果在仓库页面的 Actions 里。

| 检查 | 在哪些系统上跑 | 做什么 |
|---|---|---|
| 格式检查 | Linux | `cargo fmt --all --check` |
| 弯引号检查 | Linux | 代码里有没有被编辑器换成的中文引号 |
| clippy | Linux、Windows、macOS | 警告算失败 |
| 测试 | Linux、Windows、macOS | 测试全过，库的文档没有警告 |
| 图形界面 | Linux、Windows、macOS | clippy 和测试 |
| 输出是不是确定的 | Linux、Windows、macOS | 同一个程序连跑两遍，输出逐字节相同 |
| 文档 | Linux | 文档检查，外加把文档里的命令真的运行一遍 |

新的一次推送开始时，同一个分支上还没跑完的旧的一次会被取消。

## 写文档

写文档的人照下面九条写。标了“脚本”的五条，`tools/check_docs.py` 每次推送都会查。

| # | 规则 | 怎么查 |
|---|---|---|
| 1 | **开头交代三件事。** 第一屏写明给谁看、读完能做成什么、适用的版本和更新日期 | 脚本查开头 |
| 2 | **一篇只讲一件事，按读者要做的事排序。** 先讲怎么安装，再讲怎么用，最后讲不支持什么 | 看目录 |
| 3 | **用词统一，行话先解释。** 用词以术语表为准，见下一节 | 脚本查异体词 |
| 4 | **句子短。** 一句不超过 40 个字，一段不超过 5 句。称呼读者用“你”。不用`即可``予以``其``该` | 脚本查长句和书面词 |
| 5 | **每一步都能照着做。** 命令要完整，写明在哪个目录运行，写明运行完看到什么。示例读的文件要在仓库里 | 脚本把命令真的运行一遍 |
| 6 | **一个事实只写一处。** 别的地方放链接。规则类的表只放在一份文档里 | 人工检查 |
| 7 | **状态带版本号。** 每条变化都写明是哪个版本发布的。`当前``现在``目前``尚未`这四个词，要和版本号或日期写在同一句里 | 脚本查这四个词 |
| 8 | **能做什么和不能做什么一起写。** 不支持的东西集中列一张表 | 人工检查 |
| 9 | **一个文件一种语言。** 中文和英文各写一份。例外是两份首页：`README.md` 和 `cli/README.md`。crates.io 的页面上只显示一个文件，所以这两份里中文在前、英文在后。两种语言用二级标题 `## 中文` 和 `## English` 分开 | 脚本按语言分段查 |

以前的方案和报告不按这些标准改。它们记录的是当时的情况，放在 `docs/history/`，开头加一行“这是历史记录”。

有三处写法是写给检查脚本看的：

- 命令的末尾写 `# 预期失败`，表示这条命令应该报错。英文段落里写 `# expected to fail`。
- 命令的末尾写 `# 不运行`，表示这条命令只在某台机器上才能运行，或者不能在检查里运行。英文段落里写 `# not run`。
- 命令运行以后生成的文件不在仓库里。把它写进一行以“检查脚本”开头的 HTML 注释，脚本就不查它。写法见 `tools/check_docs.py` 开头的说明。

## 术语表

写文档和文档注释都用这一张表。表里的词第一次出现时带上解释，之后只用这一种说法。

| 统一用的词 | 第一次出现时的解释 | 不再用的说法 |
|---|---|---|
| 注释 | PDF 页面上附加的标记，比如高亮、便签、箭头、自由文本 | `批注`、`标注` |
| 代码注释、文档注释 | 写在源码里、给人看的说明文字。文档注释还会被 `cargo doc` 生成网页 | 不单说“注释” |
| XFDF | 一种用 XML 写的文件，后缀是 `.xfdf`，由 Adobe 定义，用来单独保存一份 PDF 的注释 | |
| 阅读器 | 打开和显示 PDF 的软件。比如 Adobe Acrobat、Chrome 浏览器、WebViewer | |
| WebViewer | Apryse 公司做的网页版 PDF 阅读器。本项目以它为兼容的对象 | |
| 外观 | 阅读器为一条注释画出来的图，存在 PDF 里 | `AP` |
| 命令行工具 | 在终端里输入命令来使用的程序，本项目的叫 `pdfxml` | `CLI` |
| 库 | 给别的 Rust 程序调用的那一部分，本项目的叫 `pdfxml` | `SDK`、`crate` |
| 严格模式 | 遇到有问题的写法就报错，不继续转换 | |
| 往返 | XFDF 转成 PDF，再转回 XFDF | `round-trip` |
| 中文字体 | 画出中文需要的字体文件 | `CJK` 字体 |
| 诊断信息 | 解析 XFDF 时发现的问题，分警告和错误两级 | `诊断` |

## 发版

库和命令行工具发布到 crates.io。图形界面不发布。下面的命令都在仓库根目录运行。

发布以后不能撤销：包删不掉，同一个版本号也不能重发。所以每一步都先空跑，看清楚了再真的做。

1. 确认要发的代码是对的。在一个干净的克隆里做，本机没提交的文件就不会混进包里：

   ```bash
   git clone https://github.com/hearsay316/pdfXml.git
   cd pdfXml
   cargo test --workspace  # 不运行
   ```

   GitHub 上的检查也应该全部通过。最后一条标了“不运行”，因为它要把图形界面也编译一遍。

2. 改版本号。`Cargo.toml` 里有两处，要改成一样：`[workspace.package]` 的 `version`，和 `[workspace.dependencies]` 里 `pdfxml` 的 `version`。
   下面以 0.4.0 为例。改完运行一次 `cargo check -p pdfxml-cli`，`Cargo.lock` 里的版本号会跟着变。

3. 改文档。四件事：

   - 在[升级与迁移](upgrading.md)里加上新版本的一节：改了什么，用库的程序要怎么改。
   - 每份文档开头的“适用版本”和“更新”。
   - 两份首页、命令行手册里指向别的文档的相对链接，换成带版本号的绝对链接。首页的中英文两段都要换。crates.io 的页面上，相对链接点不开。链接的写法是 `https://github.com/hearsay316/pdfXml/blob/<版本号>/<路径>`。
   - 运行一遍文档检查：`python tools/check_docs.py --run`。

4. 看一眼包里有哪些文件：

   ```bash
   cargo package -p pdfxml --allow-dirty --list
   cargo package -p pdfxml-cli --allow-dirty --list
   ```

   列出来的只应该是被 git 跟踪的文件。多出来本机的文件，就回去查 `Cargo.toml` 里的 `include`。

5. 空跑一遍发布。它会检查包能不能编译：

   ```bash
   cargo publish -p pdfxml --registry crates-io --dry-run  # 不运行
   ```

6. 发布库：

   ```bash
   cargo publish -p pdfxml --registry crates-io  # 不运行
   ```

7. 等库在 crates.io 上能找到了，再发布命令行工具。它依赖刚发布的那个版本。隔一两分钟再发，报找不到就再等一会儿：

   ```bash
   cargo publish -p pdfxml-cli --registry crates-io --dry-run  # 不运行
   cargo publish -p pdfxml-cli --registry crates-io  # 不运行
   ```

8. 给这次发布打标签。标签名就是版本号：

   ```bash
   git tag 0.4.0  # 不运行
   git push origin 0.4.0  # 不运行
   ```

9. 检查结果。在 crates.io 上找到两个包的新版本，装一次：

   ```bash
   cargo install pdfxml-cli  # 不运行
   pdfxml --version  # 不运行
   ```

关于第 5 步到第 7 步的 `--registry crates-io`：`cargo` 里配了镜像时，`cargo publish` 遇到被替换的源会报错退出，所以要带上它。没配镜像也可以带，没有影响。
