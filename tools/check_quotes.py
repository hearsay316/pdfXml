"""找代码里的弯引号（“ ” ‘ ’）。它们多半是编辑器或工具把直引号悄悄换掉的。

弯引号在中文的注释和文档正文里是正常的标点。出现在下面这些地方就错了：
  - Rust 代码里注释以外的部分，包括字符串字面量
  - Markdown 文档里用反引号包起来的代码，以及围栏代码块里

用法（在仓库根目录运行）：
  python tools/check_quotes.py [文件或目录 ...]
不带参数时检查 src、tests、cli/src、gui/src，以及仓库里所有被跟踪的 Markdown 文件。
找到就返回 1。
"""
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CURLY = {"\u201c": "“", "\u201d": "”", "\u2018": "‘", "\u2019": "’"}
FENCES = ("```", "~~~")
DEFAULT_DIRECTORIES = ("src", "tests", "cli/src", "gui/src")


def rust_files(directory):
    for folder, _, names in os.walk(directory):
        for name in sorted(names):
            if name.endswith(".rs"):
                yield os.path.join(folder, name)


def tracked_markdown():
    result = subprocess.run(["git", "-C", ROOT, "ls-files", "-z", "--", "*.md"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode != 0:
        return []
    return [os.path.join(ROOT, name.decode("utf-8", "replace")) for name in result.stdout.split(b"\0") if name]


def curly_in(text):
    return "".join(sorted({CURLY[ch] for ch in text if ch in CURLY}))


def check_rust(path, report):
    with open(path, encoding="utf-8") as handle:
        for number, line in enumerate(handle, 1):
            if line.strip().startswith("//"):
                continue
            # 去掉行尾的注释，剩下的代码里不该有弯引号
            found = curly_in(line.split("//", 1)[0])
            if found:
                report(path, number, "代码里有弯引号 " + found)


def check_markdown(path, report):
    with open(path, encoding="utf-8") as handle:
        lines = handle.read().split("\n")
    fence = None
    for number, line in enumerate(lines, 1):
        stripped = line.lstrip()
        if stripped.startswith(FENCES):
            if fence is None:
                fence = stripped[:3]
                continue
            if stripped.startswith(fence):
                fence = None
                continue
        if fence is not None:
            found = curly_in(line)
            if found:
                report(path, number, "代码块里有弯引号 " + found)
            continue
        parts = line.split("`")
        for index in range(1, len(parts) - 1, 2):
            found = curly_in(parts[index])
            if found:
                report(path, number, "行内代码里有弯引号 %s：%s" % (found, parts[index]))


def main():
    sys.stdout.reconfigure(errors="replace")
    targets = sys.argv[1:] or [os.path.join(ROOT, name) for name in DEFAULT_DIRECTORIES] + tracked_markdown()
    found = []

    def report(path, number, message):
        found.append("%s:%d: %s" % (os.path.relpath(path, ROOT).replace(os.sep, "/"), number, message))

    for target in targets:
        if os.path.isdir(target):
            for path in rust_files(target):
                check_rust(path, report)
        elif target.endswith(".rs"):
            check_rust(target, report)
        elif target.endswith(".md"):
            check_markdown(target, report)
    print("\n".join(found))
    print("弯引号: %d 处" % len(found))
    sys.exit(1 if found else 0)


if __name__ == "__main__":
    main()
