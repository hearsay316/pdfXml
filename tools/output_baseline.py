"""输出基线：让命令行工具把仓库里的每个样例都转一遍，记下每个输出文件的 SHA-256。

用途是确认一次改动没有顺带改掉输出。改代码之前收集一次，改完再收集一次，比较两份清单。
只移动代码的改动，清单应该一处都不变。

样例覆盖四个方向：
  forward    XFDF 或 XML 转成新的 PDF
  merge      XFDF 合并进一个已有的 PDF
  reverse    一个已有的 PDF 转回 XFDF
  roundtrip  forward 和 merge 生成的 PDF 再转回 XFDF

只处理被 git 跟踪的文件，所以每个克隆里跑的是同一批样例。

用法（在仓库根目录运行，先用 cargo build -p pdfxml-cli 编出命令行工具）：

  python tools/output_baseline.py collect <pdfxml 可执行文件> -o <清单文件>
  python tools/output_baseline.py compare <改动前的清单> <改动后的清单>
  python tools/output_baseline.py check <pdfxml 可执行文件>
      收集一份临时清单，和 tools/baseline/outputs.txt 比较，有不同就返回 1

注意：带中文的输出取决于系统里装了哪个中文字体。不同系统上收集的清单不能互相比较。
带多行文字的样例，输出跟着文件的换行符变，原因和受影响的样例见 tools/README.md。
命令行工具写不了系统临时目录时（例如它是在带低完整性标签的目录里编出来的），
用 --work-dir 另指一个它写得进去的目录。
"""
import argparse
import datetime
import hashlib
import os
import platform
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
COMMITTED_BASELINE = os.path.join(ROOT, "tools", "baseline", "outputs.txt")
INPUT_SUFFIXES = {".xfdf", ".xml"}
# 合并进已有 PDF 的方向取四个代表：前一项是 XFDF，后一项是要合并进去的 PDF
MERGE_CASES = [
    # 在 WebViewer 里做的注释，合并回它对应的那份文档
    ("examples/samples/word-report-annotations.xml", "examples/samples/word-report.pdf"),
    ("examples/samples/cnki-paper-annotations.xml", "examples/samples/cnki-paper.pdf"),
    # 一份文档的注释合并进另一份文档；合并进已经带着注释的 PDF
    ("examples/samples/word-report-read-back.xfdf", "examples/samples/cnki-paper.pdf"),
    ("examples/samples/word-report-read-back-doubled.xfdf", "examples/samples/cnki-paper-annotated.pdf"),
]


def tracked_files():
    """被 git 跟踪的文件，写成用 / 分隔的相对路径。不在 git 仓库里时返回 None。"""
    try:
        result = subprocess.run(["git", "-C", ROOT, "ls-files", "-z"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    except OSError:
        return None
    if result.returncode != 0:
        return None
    return set(name.decode("utf-8", "replace").replace(os.sep, "/") for name in result.stdout.split(b"\0") if name)


def cases():
    """返回 [(方向, 输入, 要合并进去的 PDF 或 None)]，顺序固定。"""
    tracked = tracked_files()

    def kept(relative):
        return tracked is None or relative in tracked

    rows = []
    for base, suffixes, kind in (("examples", INPUT_SUFFIXES, "forward"), ("tests/fixtures", {".xfdf"}, "forward"), ("examples", {".pdf"}, "reverse")):
        for directory, subdirectories, names in os.walk(os.path.join(ROOT, base)):
            subdirectories.sort()
            for name in sorted(names):
                if os.path.splitext(name)[1].lower() not in suffixes:
                    continue
                relative = os.path.relpath(os.path.join(directory, name), ROOT).replace(os.sep, "/")
                if kept(relative):
                    rows.append((kind, relative, None))
    for source, target in MERGE_CASES:
        if kept(source) and kept(target):
            rows.append(("merge", source, target))
    return rows


def convert(executable, work, output_name, arguments):
    """运行一次转换。返回 (退出码, 输出文件的 SHA-256)；没有输出文件时哈希是 -。"""
    output = os.path.join(work, output_name)
    command = [executable] + arguments + ["-o", output]
    result = subprocess.run(command, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if result.returncode != 0 or not os.path.exists(output):
        return result.returncode, "-"
    with open(output, "rb") as handle:
        digest = hashlib.sha256(handle.read()).hexdigest()
    return result.returncode, digest


def row(kind, source, target, code, digest):
    return "%s | %s | %s | %d | %s" % (kind, source, target or "-", code, digest)


def collect(executable, work):
    rows = []
    for index, (kind, source, target) in enumerate(cases()):
        source_path = os.path.join(ROOT, source)
        if kind == "reverse":
            code, digest = convert(executable, work, "%d.xfdf" % index, ["--from-pdf", "-i", source_path])
            rows.append(row(kind, source, None, code, digest))
            continue
        arguments = ["-i", source_path]
        if target:
            arguments += ["-t", os.path.join(ROOT, target)]
        code, digest = convert(executable, work, "%d.pdf" % index, arguments)
        rows.append(row(kind, source, target, code, digest))
        if code == 0:
            back_code, back_digest = convert(executable, work, "%d-back.xfdf" % index, ["--from-pdf", "-i", os.path.join(work, "%d.pdf" % index)])
            rows.append(row("roundtrip", source, target, back_code, back_digest))
    return rows


def header(executable):
    try:
        version = subprocess.run([executable, "--version"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        tool = version.stdout.decode("utf-8", "replace").splitlines()[0].strip() if version.stdout else "?"
    except (OSError, IndexError):
        tool = "?"
    font = os.environ.get("PDFXML_CJK_FONT") or "未设置"
    return [
        "# pdfxml 输出基线。由 tools/output_baseline.py collect 生成，不要手工改。",
        "# 平台: %s %s | 工具: %s | 生成日期: %s | 环境变量 PDFXML_CJK_FONT: %s" % (
            platform.system(), platform.machine(), tool, datetime.date.today().isoformat(), font),
        "# 每行是：方向 | 输入 | 要合并进去的 PDF | 命令行工具的退出码 | 输出文件的 SHA-256",
    ]


def read(path):
    """读一份清单。返回 {(方向, 输入, 目标): (退出码, 哈希)} 和它的注释行。"""
    keys, comments = {}, []
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            line = line.rstrip("\n")
            if line.startswith("#"):
                comments.append(line)
                continue
            if not line.strip():
                continue
            kind, source, target, code, digest = [part.strip() for part in line.split("|")]
            keys[(kind, source, target)] = (code, digest)
    return keys, comments


def describe(key):
    return " | ".join(key)


def platform_of(comments):
    for line in comments:
        if line.startswith("# 平台:"):
            return line.split("|")[0].split(":", 1)[1].strip()
    return "?"


def compare(before, after):
    """比较两份清单。返回 (要打印的行, 是否有问题)。"""
    old, old_comments = read(before)
    new, new_comments = read(after)
    changed = [key for key in old if key in new and old[key] != new[key]]
    missing = [key for key in old if key not in new]
    added = [key for key in new if key not in old]
    same = len(old) - len(changed) - len(missing)
    lines = ["清单: 改动前 %d 行，改动后 %d 行。相同 %d，不同 %d，少了 %d，新增 %d" % (len(old), len(new), same, len(changed), len(missing), len(added))]
    if platform_of(old_comments) != platform_of(new_comments):
        lines.append("注意: 两份清单的平台不同（%s 和 %s）。带中文的输出依赖系统的中文字体，不同平台上的清单不能直接比较。" % (platform_of(old_comments), platform_of(new_comments)))
    lines += ["  不同   %s：%s -> %s" % (describe(key), " | ".join(old[key]), " | ".join(new[key])) for key in changed]
    lines += ["  少了   %s：%s" % (describe(key), " | ".join(old[key])) for key in missing]
    lines += ["  新增   %s：%s" % (describe(key), " | ".join(new[key])) for key in added]
    return lines, bool(changed or missing)


def make_work_directory(suggested):
    if suggested:
        os.makedirs(suggested, exist_ok=True)
        return suggested, False
    return tempfile.mkdtemp(prefix="pdfxml-baseline-"), True


def absolute(executable):
    """把可执行文件的路径变成绝对路径。

    运行它之前脚本会切到另一个目录。在 Linux 和 macOS 上，带路径的可执行文件是按切换后的目录找的，
    写成相对路径就会找不到。
    """
    return os.path.abspath(executable)


def write(path, lines):
    with open(path, "w", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(lines) + "\n")


def main():
    sys.stdout.reconfigure(errors="replace")
    parser = argparse.ArgumentParser(description="收集或比较 pdfxml 的输出基线")
    commands = parser.add_subparsers(dest="command", required=True)

    collect_parser = commands.add_parser("collect", help="把每个样例转一遍，写出清单")
    collect_parser.add_argument("executable", help="pdfxml 可执行文件")
    collect_parser.add_argument("-o", "--output", required=True, help="清单文件")
    collect_parser.add_argument("--work-dir", help="放输出文件的目录，默认是系统临时目录")

    compare_parser = commands.add_parser("compare", help="比较两份清单")
    compare_parser.add_argument("before")
    compare_parser.add_argument("after")

    check_parser = commands.add_parser("check", help="收集一份清单，和 tools/baseline/outputs.txt 比较")
    check_parser.add_argument("executable", help="pdfxml 可执行文件")
    check_parser.add_argument("--baseline", default=COMMITTED_BASELINE, help="已提交的清单")
    check_parser.add_argument("--work-dir", help="放输出文件的目录，默认是系统临时目录")

    arguments = parser.parse_args()
    if arguments.command != "compare":
        arguments.executable = absolute(arguments.executable)
    if arguments.command == "compare":
        lines, problem = compare(arguments.before, arguments.after)
    elif arguments.command == "collect":
        work, temporary = make_work_directory(arguments.work_dir)
        rows = collect(arguments.executable, work)
        write(arguments.output, header(arguments.executable) + rows)
        failed = sum(1 for item in rows if item.split(" | ")[3] != "0")
        lines = ["写了 %d 行到 %s，其中转换失败 %d 行" % (len(rows), arguments.output, failed)]
        problem = False
        if temporary:
            shutil.rmtree(work, ignore_errors=True)
    else:
        work, temporary = make_work_directory(arguments.work_dir)
        scratch = os.path.join(work, "baseline.txt")
        write(scratch, header(arguments.executable) + collect(arguments.executable, work))
        lines, problem = compare(arguments.baseline, scratch)
        if temporary:
            shutil.rmtree(work, ignore_errors=True)
    print("\n".join(lines))
    sys.exit(1 if problem else 0)


if __name__ == "__main__":
    main()
