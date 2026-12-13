"""文档检查：按写文档的标准，检查仓库里的文档。

标准一共有 9 条，写在 docs/develop.md 的“写文档”一节。这里能用脚本查的占 5 条：

  用词    不用“批注”“标注”这类异体词，行话只用术语表里的说法
  句子    一句话不超过 40 个字，一段不超过 5 句；不用“即可”“予以”“其”“该”
  状态词  “当前”“现在”“目前”“尚未”必须和版本号或日期出现在同一句里
  链接    链接指向的文件和标题都在；反引号里写的路径在仓库里也在；
          文档之间写链接，不写在反引号里
  开头    第一屏写明给谁看、适用的版本、更新日期

仓库里每个 Markdown 文件（没被跟踪、也没被忽略的也算）都要归入下面两类之一，否则算问题：

  - 现行文档：开头带“给谁看”“适用”“更新”三样，按上面的标准检查。
    英文文档（文件名以 .en.md 结尾）只查链接和开头
    两份首页是中文和英文写在同一个文件里的，用二级标题“## 中文”“## English”分开。
    “## English”后面的一段只查链接和开头，命令照样运行
  - 历史记录：开头带一句“这是历史记录”，不检查。docs/history/ 下的都算

用法（在仓库根目录运行）：

  python tools/check_docs.py                   检查所有文档
  python tools/check_docs.py <文件> [<文件>…]    只检查这几个文件
  python tools/check_docs.py --run             另外把文档里的命令和程序实际运行一遍

--run 查的是标准第 5 条：每一步都能照着做。做法是：

  - 把仓库拷贝到系统临时目录的 pdfxml-docs/pdfXml/ 里。每份文档的命令在这一份拷贝里
    从根目录开始逐条运行，同一份文档里 cd 进去的目录一直有效
  - 命令里的 pdfxml 就是编出来的命令行工具。装软件的命令（cargo install、rustup、
    git clone、npm、node）和带占位符的命令（比如 <旧的 pdfxml>）不运行，只打印“跳过”
  - “把 `src/main.rs` 换成：”后面紧跟的代码段，照着写进这个文件
  - Rust 代码段是完整的程序：放进一个临时的项目里编译，在文档当时所在的目录里运行
  - 命令或程序后面紧跟的 text 代码段是预期的输出。里面的每一行都要在真实的输出里
    找到，“…”表示中间省略了一部分
  - 文档里写明会失败的命令，在那一行末尾加注释“# 预期失败”，英文段落里写“# expected to fail”。
    只在某台机器上才能运行的命令，在那一行末尾加注释“# 不运行”，英文段落里写“# not run”

要先运行 cargo build -p pdfxml-cli 编出命令行工具。编在别处的话，用环境变量 PDFXML_CLI
指定可执行文件。Rust 程序要编译，所以 --run 第一次运行要等几分钟。

反引号里写的路径（比如 `examples/sample.xfdf`）必须存在于仓库。命令运行时生成的文件
不在仓库里，把路径写进文档里的一行注释：
  <!-- 检查脚本：不在仓库里的路径：sample.pdf, out/exported.xfdf -->

发现一处问题就打印一行。返回 1 表示有问题，返回 0 表示都通过。
"""
import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# 文档里写的是“git clone 以后 cd pdfXml”，所以拷贝也叫这个名字
REPO_DIR_NAME = "pdfXml"
HISTORY_MARKER = "这是历史记录"
# 中文和英文写在同一个文件里的文档，用这两个二级标题分开
LANGUAGE_HEADING = re.compile(r"##\s+(中文|English)\s*#*\s*$")
# 执行中的方案写在这里。它记录的是分析过程，不按使用文档的标准写。
# 归档时加上历史记录那一行，移进 docs/history/，再从这里拿掉。
NOT_CHECKED = set()
STATE_WORDS = ("当前", "现在", "目前", "尚未")
VERSION_OR_DATE = re.compile(r"\d+\.\d+(\.\d+)?|\d{4}-\d{1,2}-\d{1,2}")
BOOK_WORDS = ("即可", "予以")
# “其”“该”单独用作代词时才算；“其他”“尤其”“应该”这些词不算。
PRONOUNS = re.compile(r"(?<!应)该|(?<![尤极与])其(?![他它实余间后次中])")
MAX_SENTENCE = 40
MAX_SENTENCES_PER_PARAGRAPH = 5
# (正则, 怎么改)。先扣掉 ALLOWED_TERM_FORMS 里允许的写法，再找剩下的。
TERMS = [
    (re.compile(r"批注|标注"), "统一叫“注释”"),
    (re.compile(r"(?<![A-Za-z])CLI(?![A-Za-z])"), "叫“命令行工具”"),
    (re.compile(r"(?<![A-Za-z])SDK(?![A-Za-z])|(?<![A-Za-z])crate(?![A-Za-z])"), "叫“库”"),
    (re.compile(r"(?<![A-Za-z])CJK(?![A-Za-z])"), "叫“中文字体”"),
    (re.compile(r"(?<![A-Za-z])AP(?![A-Za-z])"), "叫“外观”"),
    (re.compile(r"(?i)round-?trip"), "叫“往返”"),
    (re.compile(r"诊断(?!信息)"), "叫“诊断信息”"),
]
# 允许的写法：行话第一次出现时的解释，以及带缩写的专有名词
ALLOWED_TERM_FORMS = ("命令行工具（CLI）", "库（crate）", "Sans CJK", "Serif CJK")
CODE_SPAN = re.compile(r"`[^`\n]*`")
LINK = re.compile(r"(!?)\[([^\]]*)\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
URL = re.compile(r"https?://\S+|mailto:\S+")
# 终端的颜色代码。编译器的提示里带着它，比较输出以前要去掉
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
# 反引号里像仓库路径的写法：a/b.ext。构建目录里的东西是生成的，不查。
PATH_SPAN = re.compile(r"(?:\.{1,2}/)?[\w.\-]+(?:/[\w.\-]+)+")
PATH_EXTENSION = re.compile(r"\.[A-Za-z0-9]{1,8}$")
GENERATED_DIRS = ("target/", "node_modules/")
# 代码段里的仓库路径：从这几个目录开始，到带后缀的文件名为止
BLOCK_PATH = re.compile(r"(?:examples|tests|tools|docs|src|gui|cli)/[\w.\-]+(?:/[\w.\-]+)*\.[A-Za-z0-9]{1,8}(?![\w.])")
NOT_IN_REPO = re.compile(r"<!--\s*检查脚本[：:]\s*不在仓库里的路径[：:]\s*(.*?)\s*-->", re.S)
LIST_ITEM = re.compile(r"(?:[-*+]|\d+\.)\s")
PUNCTUATION = re.compile(r"[\s，。！？；：、，“”‘’（）()《》〈〉【】—…·\-/|.]*")

FENCE_LANGUAGES = ("bash", "sh", "shell", "console")
# 不运行的命令：装软件的，或者和这台机器有关的。
SKIP_COMMANDS = ("cargo install", "cargo search", "rustup", "npm ", "npx ", "node ", "git clone",
                 "export PDFXML_CJK_FONT", "PDFXML_CJK_FONT=")
# 写文件的步骤：“把 `src/main.rs` 换成：”“在 `Cargo.toml` 里加上：”“新建文件 `a.txt`，内容是：”
WRITE_STEP = re.compile(
    r"`(?P<path>[^`]+)`[^：:]*?(?P<mode>换成|写成|存成|保存为|另存为|加上|追加)[：:]\s*$"
    r"|新建[^：:]*?`(?P<new_path>[^`]+)`[^：:]*?[：:]\s*$"
)
APPEND_WORDS = ("加上", "追加")
# 预期的输出和上一段之间，最多隔这几行说明
MAX_LINES_BEFORE_OUTPUT = 4
TIMEOUT = 900


def git_files():
    """被跟踪的文件，加上没被跟踪也没被忽略的文件。也就是提交以后仓库里会有的文件。"""
    result = subprocess.run(
        ["git", "-C", ROOT, "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode != 0:
        return []
    return [name.decode("utf-8", "replace") for name in result.stdout.split(b"\0") if name]


def read(path):
    with open(path, encoding="utf-8") as handle:
        return handle.read().split("\n")


def pieces(text):
    """把一行正文拆开：返回 (去掉代码段以后的文本, 代码段列表, 链接列表)。

    代码段换成“□”：算一个字，里面的内容不参与用词和句子的检查。
    """
    links = []

    def take_link(match):
        links.append((match.group(1) == "!", match.group(3)))
        return CODE_SPAN.sub("□", match.group(2))

    text = LINK.sub(take_link, text)
    spans = CODE_SPAN.findall(text)
    return CODE_SPAN.sub("□", text), spans, links


def sentences(unit):
    """按句号、问号、感叹号、分号断句，去掉首尾空白。"""
    return [part.strip() for part in re.split(r"[。！？；]", unit) if part.strip()]


def length(sentence):
    return len(PUNCTUATION.sub("", sentence))


def visible(text):
    """去掉链接地址和代码段以后的正文，用来数句子、数字数。"""
    return CODE_SPAN.sub("□", URL.sub("", text))


def is_fence(stripped):
    return stripped.startswith("```") or stripped.startswith("~~~")


def fenced_blocks(lines):
    """代码段：[(起始行号, 结束行号, 语言, 内容行)]。内容行去掉了代码段的缩进。"""
    blocks, body, fenced, indent, language, start = [], [], False, "", "", 0
    for number, line in enumerate(lines, 1):
        stripped = line.strip()
        if is_fence(stripped):
            if fenced:
                blocks.append((start, number, language, body))
            else:
                start, language, body = number, stripped.lstrip("`~").strip().lower(), []
                indent = line[: len(line) - len(line.lstrip())]
            fenced = not fenced
            continue
        if fenced:
            body.append(line[len(indent):] if line.startswith(indent) else line.lstrip())
    return blocks


def heading_slugs(lines):
    """标题转成页内链接用的名字，和 GitHub 的规则一致（近似）。同名的标题依次加 -1、-2。"""
    slugs, seen, fenced = set(), {}, False
    for line in lines:
        stripped = line.strip()
        if is_fence(stripped):
            fenced = not fenced
            continue
        match = None if fenced else re.match(r"#{1,6}\s+(.*?)\s*#*\s*$", line)
        if not match:
            continue
        title = match.group(1).lower().replace("`", "")
        slug = "".join(char for char in title if char.isalnum() or char in " -_").replace(" ", "-")
        count = seen.get(slug, 0)
        seen[slug] = count + 1
        slugs.add(slug if count == 0 else "%s-%d" % (slug, count))
    return slugs


def check_prose(name, number, unit, problems):
    """检查一段正文：用词、句子长度、书面词、代词、状态词。"""
    bare = URL.sub("", pieces(unit)[0])
    for allowed in ALLOWED_TERM_FORMS:
        bare = bare.replace(allowed, "")
    for pattern, advice in TERMS:
        found = pattern.search(bare)
        if found:
            problems.append("%s:%d: 用词“%s”：%s" % (name, number, found.group(0), advice))
    for word in BOOK_WORDS:
        if word in bare:
            problems.append("%s:%d: 不用“%s”，换成大白话" % (name, number, word))
    found = PRONOUNS.search(bare)
    if found:
        problems.append("%s:%d: 不用代词“%s”，直接说是什么" % (name, number, found.group(0)))
    for sentence in sentences(bare):
        if length(sentence) > MAX_SENTENCE:
            problems.append("%s:%d: 这一句 %d 个字，超过 %d：%s…" % (
                name, number, length(sentence), MAX_SENTENCE, sentence[:20]))
    for sentence in re.split(r"[。！？]", bare):
        for word in STATE_WORDS:
            if word in sentence and not VERSION_OR_DATE.search(sentence):
                problems.append("%s:%d: “%s”要带上版本号或日期" % (name, number, word))


def check_links(name, number, unit, path, anchors, problems):
    """链接指向的文件和标题都在；不在反引号里写别的文档的文件名。"""
    _, spans, links = pieces(unit)
    directory = os.path.dirname(path)
    for _, target in links:
        if re.match(r"[a-z]+:", target):
            continue
        file_part, _, anchor = target.partition("#")
        resolved = path if not file_part else os.path.normpath(os.path.join(directory, file_part.replace("%20", " ")))
        if not os.path.exists(resolved):
            problems.append("%s:%d: 链接指向的东西不在：%s" % (name, number, target))
        elif anchor and resolved.endswith(".md"):
            if resolved not in anchors:
                anchors[resolved] = heading_slugs(read(resolved))
            if anchor not in anchors[resolved]:
                problems.append("%s:%d: 链接指向的标题不在：%s" % (name, number, target))
    for span in spans:
        content = span[1:-1].split("#")[0]
        if content.endswith(".md") and " " not in content and not content.startswith("-"):
            if os.path.exists(os.path.normpath(os.path.join(directory, content))):
                problems.append("%s:%d: 文档之间写链接，不要写在反引号里：%s" % (name, number, content))


def check_paths(name, number, unit, allowed, problems):
    """反引号里写的仓库路径要在仓库里。"""
    for span in CODE_SPAN.findall(unit):
        content = span[1:-1].strip()
        if not PATH_SPAN.fullmatch(content) or not PATH_EXTENSION.search(content):
            continue
        if content.startswith(GENERATED_DIRS) or content in allowed:
            continue
        # 路径按仓库根目录算；按文档所在的目录能找到的也算
        if not (os.path.exists(os.path.join(ROOT, content))
                or os.path.exists(os.path.normpath(os.path.join(ROOT, os.path.dirname(name), content)))):
            problems.append("%s:%d: 仓库里找不到这个路径：%s" % (name, number, content))


def language_sections(name, lines):
    """把一份文档按语言分段：[(语言, 起始行号)]，行号从 1 数，语言是 title、chinese 或 english。

    中文和英文写在同一个文件里的文档（两份首页），用二级标题“## 中文”“## English”分开。
    第一个这种标题前面是标题和切换语言的链接，算 title：不查用词、句子和开头。
    没有这种标题的文档整份是一种语言：文件名以 .en.md 结尾的是英文，其余是中文。
    """
    sections, fenced = [], False
    for number, line in enumerate(lines, 1):
        stripped = line.strip()
        if is_fence(stripped):
            fenced = not fenced
        elif not fenced and LANGUAGE_HEADING.fullmatch(stripped):
            sections.append(("chinese" if stripped.startswith("## 中文") else "english", number))
    if not sections:
        return [("english" if os.path.basename(name).endswith(".en.md") else "chinese", 1)]
    return [("title", 1)] + sections


def check_header(name, lines, problems):
    """每个语言段的开头要有三样：给谁看、适用的版本、更新日期。返回按语言分段的列表，或者 "history"。"""
    sections = language_sections(name, lines)
    if len(sections) == 1:
        language, start = sections[0]
        head = [line for line in lines[:8] if line.strip()]
        if HISTORY_MARKER in "\n".join(head):
            return "history"
        opened = [(language, start, head)]
    else:
        # 每个语言段自己的开头：标题以后的前 8 行，不算空行和单独一行的“---”
        opened = []
        for index, (language, start) in enumerate(sections):
            if language == "title":
                continue
            end = sections[index + 1][1] if index + 1 < len(sections) else len(lines)
            opened.append((language, start, [line for line in lines[start:end] if line.strip() and line.strip() != "---"][:8]))
    for language, start, head in opened:
        labels = ("for:", "applies to", "updated") if language == "english" else ("给谁看", "适用", "更新")
        missing = [label for label in labels if label not in "\n".join(head).lower()]
        if missing:
            problems.append("%s:%d: 开头缺少：%s" % (name, start, "、".join(label.strip() for label in missing)))
    return sections


def commands_of(body):
    """代码段里的命令：[(命令, 是否写明会失败, 是否写明不运行)]。注释行不算，换行的命令接成一条。"""
    commands, pending = [], None
    for line in body:
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        content = re.sub(r"^(?:\$|>)\s+", "", stripped)
        if content.endswith("\\"):
            pending = (pending or "") + content[:-1] + " "
            continue
        whole = (pending or "") + content
        pending = None
        expects_failure = bool(re.search(r"#\s*(?:预期失败|expected to fail)\s*$", whole))
        never_run = bool(re.search(r"#\s*(?:不运行|not run)", whole))
        commands.append((re.sub(r"\s+#.*$", "", whole), expects_failure, never_run))
    return commands


def squash(text):
    """比较输出用的：反斜杠换成斜杠，连续的空白合成一个空格。"""
    return re.sub(r"\s+", " ", text.replace("\\", "/")).strip()


class Runner:
    """在仓库的一份临时拷贝里，把文档里的命令和程序运行一遍。"""

    def __init__(self, problems):
        self.problems = problems
        # 文档里的命令可能又调用本脚本。给嵌套的那一次换一个目录，免得把外层的拷贝清掉
        nested = "PDFXML_DOCS_SCRATCH" in os.environ
        self.scratch = os.path.join(tempfile.gettempdir(), "pdfxml-docs")
        if nested:
            self.scratch = os.path.join(self.scratch, "nested-%d" % os.getpid())
        self.copy = os.path.join(self.scratch, REPO_DIR_NAME)
        self.target = os.path.join(self.scratch, "target")
        self.bin_dir = os.path.join(self.scratch, "_bin")
        self.guide = os.path.join(self.scratch, "guide")
        self.environment = dict(os.environ)
        # 自己用一份构建目录，不动仓库的 target；几个项目共用，依赖只编译一次
        self.environment["CARGO_TARGET_DIR"] = self.target
        self.environment["PDFXML_DOCS_SCRATCH"] = "1"
        self.environment["PATH"] = self.bin_dir + os.pathsep + self.environment.get("PATH", "")
        self.environment.pop("RUST_BACKTRACE", None)
        self.ran = 0
        self.executable = self.find_executable()
        # 命令是按 bash 写的。Windows 上用 Git Bash 运行，找不到就用 cmd
        self.bash = [bash, "-c"] if os.name == "nt" and (bash := shutil.which("bash")) else None

    def find_executable(self):
        candidates = []
        if os.environ.get("PDFXML_CLI"):
            candidates.append(os.environ["PDFXML_CLI"])
        suffix = ".exe" if os.name == "nt" else ""
        for base in (os.environ.get("CARGO_TARGET_DIR"), os.path.join(ROOT, "target")):
            if base:
                candidates += [os.path.join(base, "debug", "pdfxml" + suffix),
                               os.path.join(base, "release", "pdfxml" + suffix)]
        for candidate in candidates:
            if os.path.isfile(candidate):
                return candidate
        return None

    def prepare(self):
        """清掉上次运行留下的东西（构建目录留着），拷贝仓库，建一个放 Rust 示例的项目。"""
        keep = os.path.join(self.scratch, "target")
        if os.path.isdir(self.scratch):
            for entry in os.listdir(self.scratch):
                if os.path.join(self.scratch, entry) != keep:
                    shutil.rmtree(os.path.join(self.scratch, entry), ignore_errors=True)
        for directory in (self.bin_dir, self.guide, os.path.join(self.guide, "src")):
            os.makedirs(directory, exist_ok=True)
        self.repo_files = set(git_files())
        for relative in self.repo_files:
            source = os.path.join(ROOT, relative)
            if os.path.isfile(source):
                target = os.path.join(self.copy, relative)
                os.makedirs(os.path.dirname(target), exist_ok=True)
                shutil.copy2(source, target)
        shutil.copy(self.executable, os.path.join(self.bin_dir, "pdfxml" + (".exe" if os.name == "nt" else "")))
        with open(os.path.join(self.guide, "Cargo.toml"), "w", encoding="utf-8", newline="\n") as handle:
            handle.write('[package]\nname = "doc-examples"\nversion = "0.0.0"\nedition = "2021"\n\n'
                         '[dependencies]\npdfxml = { path = "%s" }\n' % self.copy.replace("\\", "/"))
        # 让这份拷贝成为一个 git 仓库。文档里的 git 命令、靠 git 列文件的脚本，在这里才照常工作
        for arguments in (["init", "-q"], ["add", "-A"]):
            subprocess.run(["git", "-C", self.copy] + arguments, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def execute(self, command, current):
        """运行一条命令，返回 (退出码或者“超时”, 合并了标准输出和错误输出的文本)。"""
        try:
            if self.bash:
                result = subprocess.run(self.bash + ["-c", command], cwd=current, env=self.environment,
                                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=TIMEOUT)
            else:
                result = subprocess.run(command, cwd=current, env=self.environment, shell=True,
                                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=TIMEOUT)
            code = result.returncode
        except subprocess.TimeoutExpired as error:
            code, result = "超时", error
        output = (result.stdout or b"").decode("utf-8", "replace").replace("\r\n", "\n")
        return code, ANSI.sub("", output)

    def report(self, name, number, message, output=""):
        # 最后一行放在最前面：CI 的提示只显示开头 200 个字
        lines = [squash(line) for line in output.splitlines() if line.strip()]
        tail = " ‖ ".join(lines[-3:][::-1])[-240:]
        self.problems.append("%s:%d: %s%s" % (name, number, message, "。输出的最后几行：" + tail if tail else ""))

    def run_commands(self, name, start, body, current):
        """逐条运行一段命令。返回 (最后的目录, 最后一条运行了的命令的输出)。"""
        output = None
        for command, expects_failure, never_run in commands_of(body):
            command = command.replace("<pdfxml>", self.executable.replace("\\", "/"))
            # “cargo run -p pdfxml-cli -- …”和直接运行命令行工具是一回事，用编好的那一份，省一次编译
            if command.startswith("cargo run -p pdfxml-cli --"):
                command = "pdfxml " + command[len("cargo run -p pdfxml-cli --"):].strip()
            if command.startswith("cd ") and "&&" not in command:
                directory = command[3:].strip().strip("\"'")
                # 文档里每份都从仓库根目录开始，所以“git clone 以后 cd pdfXml”进的就是这份拷贝
                if directory == REPO_DIR_NAME and current in (self.scratch, self.copy):
                    current = self.copy
                    continue
                target = os.path.normpath(os.path.join(current, directory))
                if not os.path.isdir(target):
                    self.report(name, start, "进不去这个目录：%s" % command)
                else:
                    current = target
                continue
            if never_run or command.startswith(SKIP_COMMANDS):
                print("跳过 %s:%d: %s" % (name, start, command))
                continue
            if re.search(r"<[^>]*>", command):
                print("跳过 %s:%d: %s" % (name, start, command))
                continue
            code, output = self.execute(command, current)
            self.ran += 1
            if (code != 0) != expects_failure:
                self.report(name, start, "命令%s（退出码 %s）：%s" % (
                    "失败了" if code != 0 else "成功了，可是文档说它会失败", code, command), output)
        return current, output

    def run_program(self, name, start, body, current):
        """把一段 Rust 代码当成完整的程序，编译并运行。返回输出。"""
        with open(os.path.join(self.guide, "src", "main.rs"), "w", encoding="utf-8", newline="\n") as handle:
            handle.write("\n".join(body) + "\n")
        manifest = shlex.quote(os.path.join(self.guide, "Cargo.toml").replace("\\", "/"))
        code, output = self.execute("cargo run --quiet --manifest-path %s" % manifest, current)
        self.ran += 1
        if code != 0:
            self.report(name, start, "Rust 程序编译不过，或者运行失败了（退出码 %s）" % code, output)
        return output

    def write_file(self, name, start, current, path, mode, body):
        target = os.path.normpath(os.path.join(current, path))
        # 仓库里已有的文件不动：文档让读者改自己项目里的文件时，只是示意
        relative = os.path.relpath(target, self.copy).replace(os.sep, "/")
        if relative in self.repo_files:
            print("跳过 %s:%d: 往仓库里的文件 %s 写内容" % (name, start, relative))
            return
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "a" if mode in APPEND_WORDS else "w", encoding="utf-8", newline="\n") as handle:
            handle.write("\n".join(body) + "\n")

    def check_output(self, name, start, body, output, source):
        """文档里写的预期输出，每一行都要在真实的输出里找到。"""
        found = squash(output)
        for line in body:
            expected = squash(line)
            if not expected or expected == "…":
                continue
            position = 0
            for part in [part.strip() for part in expected.split("…") if part.strip()]:
                position = found.find(part, position)
                if position < 0:
                    self.report(name, start, "文档写的输出里没有这一段：%s（%s）" % (part, source), output)
                    break
                position += len(part)

    def run_document(self, name, lines):
        current, last = self.copy, None
        previous_kind, previous_start, previous_end = None, 0, 0
        for start, end, language, body in fenced_blocks(lines):
            step = self.write_step_before(lines, start)
            if language in FENCE_LANGUAGES and step is None:
                current, last = self.run_commands(name, start, body, current)
                previous_kind, previous_start, previous_end = "commands", start, end
            elif language == "rust" and step is None:
                last = self.run_program(name, start, body, current)
                previous_kind, previous_start, previous_end = "program", start, end
            elif step is not None:
                self.write_file(name, start, current, step[0], step[1], body)
                previous_kind, last = None, None
            elif language == "text" and self.follows_output(lines, previous_kind, previous_end, start) and last:
                source = "第 %d 行的命令的输出" % previous_start if previous_kind == "commands" else "程序的输出"
                self.check_output(name, start, body, last, source)
            else:
                previous_kind, last = None, None

    @staticmethod
    def follows_output(lines, kind, previous_end, start):
        """text 代码段是不是紧跟在命令或程序后面的预期输出：中间没有标题，说明不超过几行。"""
        if kind not in ("commands", "program"):
            return False
        between = [line.strip() for line in lines[previous_end:start - 1]]
        return not any(line.startswith("#") for line in between) and \
            len([line for line in between if line]) <= MAX_LINES_BEFORE_OUTPUT

    @staticmethod
    def write_step_before(lines, start):
        """代码段前面紧挨着的那一句是不是在写文件：返回 (路径, 方式) 或者 None。"""
        for line in reversed(lines[: start - 1]):
            stripped = line.strip()
            if not stripped:
                continue
            match = WRITE_STEP.search(stripped)
            if not match:
                return None
            return (match.group("new_path") or match.group("path"), "w" if match.group("new_path") else match.group("mode"))
        return None


def check_document(name, problems, anchors):
    path = os.path.join(ROOT, name)
    lines = read(path)
    sections = check_header(name, lines, problems)
    if sections == "history":
        return None

    def chinese_at(number):
        """这一行是不是在中文段里。中文段查用词和句子；英文段和开头的标题部分不查。"""
        language = sections[0][0]
        for candidate, start in sections:
            if start <= number:
                language = candidate
        return language == "chinese"

    prose = chinese_at(1)
    # 命令运行时生成的文件不在仓库里：文档里用注释说明，或者是文档让读者写的文件
    allowed = set()
    for group in NOT_IN_REPO.findall("\n".join(lines)):
        allowed.update(part.strip() for part in group.split(",") if part.strip())
    for line in lines:
        match = WRITE_STEP.search(line.strip())
        if match:
            allowed.add(match.group("new_path") or match.group("path"))
    paragraph, first_line, fenced = [], 0, False

    def flush():
        nonlocal paragraph
        if prose and paragraph and len(re.findall(r"[。！？]", visible(" ".join(paragraph)))) > MAX_SENTENCES_PER_PARAGRAPH:
            problems.append("%s:%d: 这一段超过 %d 句" % (name, first_line, MAX_SENTENCES_PER_PARAGRAPH))
        paragraph = []

    for number, line in enumerate(lines, 1):
        stripped = line.strip()
        prose = chinese_at(number)
        if is_fence(stripped):
            flush()
            fenced = not fenced
            continue
        if fenced:
            # 代码段里写的仓库路径（命令的参数、程序里读的文件）也要在仓库里
            for found in set(BLOCK_PATH.findall(line)):
                check_paths(name, number, "`%s`" % found, allowed, problems)
            continue
        if stripped.startswith("<!--"):
            continue
        check_links(name, number, line, path, anchors, problems)
        check_paths(name, number, line, allowed, problems)
        if not stripped:
            flush()
        elif stripped.startswith("|"):
            flush()
            cells = [cell.strip() for cell in stripped.strip("|").split("|")]
            if not all(re.fullmatch(r":?-+:?", cell) for cell in cells) and prose:
                for cell in cells:
                    check_prose(name, number, cell, problems)
        elif stripped.startswith("#"):
            flush()
            if prose:
                check_prose(name, number, stripped.lstrip("#"), problems)
        else:
            # 列表的每一项、顶格开始的每一行，各算一段；缩进的续行接在上一段后面
            if LIST_ITEM.match(stripped) or (paragraph and not line[:1].isspace()):
                flush()
            if not paragraph:
                first_line = number
            paragraph.append(line)
            if prose:
                check_prose(name, number, stripped, problems)
    flush()
    return name, lines


def main():
    parser = argparse.ArgumentParser(description="检查文档")
    parser.add_argument("files", nargs="*", help="只检查这些文件；不写就是所有 Markdown 文件")
    parser.add_argument("--run", action="store_true", help="把文档里的命令和程序实际运行一遍")
    arguments = parser.parse_args()
    started = time.monotonic()
    sys.stdout.reconfigure(errors="replace")
    problems, anchors, documents = [], {}, []
    names = arguments.files or git_files()
    if not arguments.files and not names:
        problems.append("找不到仓库里的文件。这个脚本要在 git 仓库里运行")
    for name in names:
        relative = os.path.relpath(name, ROOT).replace(os.sep, "/")
        if relative in NOT_CHECKED or relative.startswith("docs/history/") or not os.path.isfile(os.path.join(ROOT, name)):
            continue
        if not relative.endswith(".md"):
            continue
        document = check_document(relative, problems, anchors)
        if document:
            documents.append(document)
    ran = 0
    if arguments.run and documents:
        runner = Runner(problems)
        if runner.executable is None:
            problems.append("找不到命令行工具。先运行 cargo build -p pdfxml-cli，或者用环境变量 PDFXML_CLI 指定")
        else:
            runner.prepare()
            for name, lines in documents:
                runner.run_document(name, lines)
            ran = runner.ran
    for problem in problems:
        print(problem)
    print("文档：检查 %d 份，问题 %d 处%s" % (
        len(documents), len(problems),
        "；命令和程序运行 %d 条，用时 %d 秒" % (ran, round(time.monotonic() - started)) if arguments.run else ""))
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
