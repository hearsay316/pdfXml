"""逐条比较两份 PDF 里的注释：字典和外观流。

用途是改了写 PDF 的代码以后（比如升级 lopdf），确认每条注释的字典和外观流都没有变。
比较时数字按 6 位有效数字处理，所以 40 和 40.0、0.65 和 0.6499999761581421 算相同。
它比输出基线（逐字节比对）宽一些：数字的写法变了、数值没变，不算问题。

需要 tools/pdfpeek，它把 PDF 里的注释打印成文本，见 tools/README.md。

用法（在仓库根目录运行）：
  python tools/compare_pdfs.py <旧 pdfxml 可执行文件> <新 pdfxml 可执行文件> <pdfpeek 可执行文件>
有不同就返回 1。想看每条不同的内容，加 --verbose。
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile

from output_baseline import ROOT, absolute, cases

# 十六进制串（外观流里的文字）原样保留；其余的数字按 6 位有效数字改写
NUMBER = re.compile(r"<[0-9A-Fa-f\s]*>|(?<![\w.])-?\d+(?:\.\d+)?(?![\w.])")
BLOCK_START = re.compile(r"(?m)^--- ")


def normalise(text):
    def replace(match):
        token = match.group(0)
        if token.startswith("<"):
            return token
        value = float(token)
        if value == 0:
            return "0"
        return "%.6g" % value

    return NUMBER.sub(replace, text)


def dump(pdfpeek, pdf, work, name):
    """返回 [(字典的各行, 外观流的内容或 None)]。"""
    result = subprocess.run([pdfpeek, pdf, "1000000", "all"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    text = result.stdout.decode("utf-8", "replace")
    if result.returncode != 0:
        sys.exit("pdfpeek 读不了 %s：%s" % (pdf, result.stderr.decode("utf-8", "replace").strip()))
    blocks = []
    for block in BLOCK_START.split(text)[1:]:
        lines = block.splitlines()[1:]  # 第一行是注释类型和对象号。对象号会随新增的对象变化，不比较
        appearance = [line for line in lines if line.startswith("  AP/N content")]
        plain = [normalise(line) for line in lines if not line.startswith("  AP/N content")]
        content = normalise(appearance[0].split("): ", 1)[1]) if appearance else None
        blocks.append((plain, content))
    return blocks


def differences(before, after):
    """两份打印结果里不同的地方，最多返回 limit 处。"""
    found = []
    for index, (old, new) in enumerate(zip(before, after)):
        old_lines = old[0] + ["AP: " + (old[1] or "(none)")]
        new_lines = new[0] + ["AP: " + (new[1] or "(none)")]
        for old_line, new_line in zip(old_lines, new_lines):
            if old_line != new_line:
                found.append((index, old_line, new_line))
                break
        if len(old_lines) != len(new_lines):
            found.append((index, "行数 %d" % len(old_lines), "行数 %d" % len(new_lines)))
    return found


def convert(executable, work, name, source, target):
    """返回生成的 PDF 的路径；转换失败时返回 None。"""
    output = os.path.join(work, name)
    command = [executable, "-i", os.path.join(ROOT, source), "-o", output]
    if target:
        command += ["-t", os.path.join(ROOT, target)]
    result = subprocess.run(command, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    return output if result.returncode == 0 and os.path.exists(output) else None


def main():
    sys.stdout.reconfigure(errors="replace")
    parser = argparse.ArgumentParser(description="逐条比较新旧两版工具生成的 PDF 里的注释")
    parser.add_argument("before", help="旧 pdfxml 可执行文件")
    parser.add_argument("after", help="新 pdfxml 可执行文件")
    parser.add_argument("pdfpeek", help="pdfpeek 可执行文件")
    parser.add_argument("--work-dir", help="放临时文件的目录，默认是系统临时目录")
    parser.add_argument("--verbose", action="store_true", help="打印每条不同的内容")
    arguments = parser.parse_args()
    arguments.before = absolute(arguments.before)
    arguments.after = absolute(arguments.after)
    arguments.pdfpeek = absolute(arguments.pdfpeek)

    work = arguments.work_dir or tempfile.mkdtemp(prefix="pdfxml-compare-")
    lines, total_annotations, total_different, problems = [], 0, 0, 0
    selected = [case for case in cases() if case[0] in ("forward", "merge")]
    for index, (_, source, target) in enumerate(selected):
        label = source + (" + " + target if target else "")
        old = convert(arguments.before, work, "%d-old.pdf" % index, source, target)
        new = convert(arguments.after, work, "%d-new.pdf" % index, source, target)
        if old is None and new is None:
            lines.append("%-52s 两版都没有转换成功" % label)
            continue
        if old is None or new is None:
            lines.append("%-52s 有问题：旧版转换成功 %s，新版 %s" % (label, old is not None, new is not None))
            problems += 1
            continue
        old_blocks = dump(arguments.pdfpeek, old, work, "old")
        new_blocks = dump(arguments.pdfpeek, new, work, "new")
        if len(old_blocks) != len(new_blocks):
            lines.append("%-52s 有问题：注释数 %d -> %d" % (label, len(old_blocks), len(new_blocks)))
            problems += 1
            continue
        found = differences(old_blocks, new_blocks)
        total_annotations += len(old_blocks)
        total_different += len({item[0] for item in found})
        lines.append("%-52s %d 条注释，不同 %d 条" % (label, len(old_blocks), len({item[0] for item in found})))
        shown = found if arguments.verbose else found[:2]
        for number, old_line, new_line in shown:
            lines.append("    第 %d 条" % (number + 1))
            lines.append("      旧: %s" % old_line[:200])
            lines.append("      新: %s" % new_line[:200])
    if not arguments.work_dir:
        shutil.rmtree(work, ignore_errors=True)
    lines.append("样例 %d 个，注释 %d 条，不同 %d 条，转换出问题的样例 %d 个" % (len(selected), total_annotations, total_different, problems))
    print("\n".join(lines))
    sys.exit(1 if total_different or problems else 0)


if __name__ == "__main__":
    main()
