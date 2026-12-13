"""解析探针：让新旧两版命令行工具解析同一批 XFDF 文件，逐个比较结果。

每个探针是一小段 XFDF，专门试一种写法：实体引用、CDATA、编码声明、不规范的标签等。
比较四样东西：退出码、生成的 PDF、再转回来的 XFDF、报错信息。

用途是换了解析这一环的依赖以后（比如 quick-xml），确认解析行为一处都没变。
0.2.1 升级 quick-xml 时用的就是这 88 个探针。

用法（在仓库根目录运行）：
  python tools/compare-parsers.py <旧 pdfxml 可执行文件> <新 pdfxml 可执行文件>
有不同就返回 1。想看每个探针的结果，加 --verbose。
"""
import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile

from output_baseline import absolute

HEAD = '<?xml version="1.0" encoding="UTF-8"?>\n<xfdf xmlns="http://ns.adobe.com/xfdf/" xml:space="preserve">\n  <annots>\n'
TAIL = "  </annots>\n</xfdf>\n"
DECLARATION = '<?xml version="1.0" encoding="UTF-8"?>\n'
LOG_TIME = re.compile(r"\[\d{4}-\d\d-\d\dT[\d:]+Z\s+\w+\s+\S+\]")
SUMMARY_LINE = re.compile(r"- .+: \d+ 条?$")


def note(attributes=None, body=None):
    """一条便签。内容写成属性还是子元素，由参数决定。"""
    if attributes is not None:
        return HEAD + '    <text page="0" rect="10,10,110,60" %s/>\n' % attributes + TAIL
    return HEAD + '    <text page="0" rect="10,10,110,60">%s</text>\n' % body + TAIL


def raw(inner, head=HEAD, tail=TAIL):
    return head + inner + tail


def other_declaration(declaration, inner):
    """换一个 XML 声明。"""
    return raw(inner, head=declaration + "\n" + HEAD[len(DECLARATION):])


PROBES = {
    "attr-tab-literal": note('contents="a\tb" title="t"'),
    "attr-tab-charref": note('contents="a&#9;b" title="t"'),
    "attr-crlf-charref": note('contents="a&#13;&#10;b" title="t"'),
    "attr-newline-literal": note('contents="a\nb" title="t"'),
    "attr-cr-literal": note('contents="a\rb" title="t"'),
    "attr-amp": note('contents="a&amp;b" title="t"'),
    "attr-unknown-entity": note('contents="a&foo;b" title="t"'),
    "attr-double-escaped": note('contents="&amp;lt;" title="t"'),
    "attr-raw-lt": note('contents="a<b" title="t"'),
    "attr-empty": note('contents="" title="t"'),
    "attr-hex-ref": note('contents="a&#x4E2D;b" title="t"'),
    "attr-dec-ref": note('contents="a&#20013;b" title="t"'),
    "attr-invalid-ref-zero": note('contents="a&#0;b" title="t"'),
    "attr-invalid-ref-fffe": note('contents="a&#xFFFE;b" title="t"'),
    "attr-quotes": note("contents='he said \"hi\"' title='it''s'"),
    "attr-spaces-around": note('contents = "a b"   title="t"'),
    "attr-cdata-like": note('contents="<![CDATA[x]]>" title="t"'),
    "text-amp": note(body="<contents>a&amp;b &lt;c&gt;</contents>"),
    "text-hex-ref": note(body="<contents>a&#x4e2d;b</contents>"),
    "text-cdata": note(body="<contents><![CDATA[a<b & c]]></contents>"),
    "text-cdata-with-brackets": note(body="<contents><![CDATA[x]]>y]]></contents>"),
    "text-escaped-brackets": note(body="<contents>]]&gt;</contents>"),
    "text-raw-brackets": note(body="<contents>]]></contents>"),
    "text-spaces": note(body="<contents>  spaced  </contents>"),
    "text-charref-cr": note(body="<contents>a&#xD;b</contents>"),
    "text-unknown-entity": note(body="<contents>a&bar;b</contents>"),
    "text-double-escaped": note(body="<contents>&amp;lt;</contents>"),
    "text-cdata-and-text": note(body="<contents>one<![CDATA[two]]>three</contents>"),
    "text-empty-element": note(body="<contents/>"),
    "text-mixed-case": note(body="<contents>TÊte à Été</contents>"),
    "text-amp-bare": note(body="<contents>a & b</contents>"),
    "text-amp-after-entity": note(body="<contents>a&amp;b & c</contents>"),
    "text-amp-space-semicolon": note(body="<contents>a & b; c</contents>"),
    "text-amp-only": note(body="<contents>&</contents>"),
    "text-entity-then-cdata": note(body="<contents>a&amp;b<![CDATA[c & d]]></contents>"),
    "text-unknown-after-cjk": note(body="<contents>你好&amp;x&bar;y</contents>"),
    "text-unknown-after-element": note(body="<contents><b>x</b>a&bar;</contents>"),
    "attr-unknown-after-cjk": note('contents="你好&bar;" title="t"'),
    "text-ref-at-start": note(body="<contents>&amp;x</contents>"),
    "text-two-refs": note(body="<contents>&amp;&lt;&gt;x&#65;</contents>"),
    "text-html-entity": note(body="<contents>A&nbsp;B</contents>"),
    "text-richtext-escaped": raw('    <text page="0" rect="10,10,110,60" contents="a"><contents-richtext>&lt;body&gt;&lt;p&gt;A&amp;amp;B&lt;/p&gt;&lt;/body&gt;</contents-richtext></text>\n'),
    "text-richtext-cdata": raw('    <text page="0" rect="10,10,110,60" contents="a"><contents-richtext><![CDATA[<body><p>A&nbsp;B</p></body>]]></contents-richtext></text>\n'),
    "crlf-file": raw('    <text page="0" rect="10,10,110,60"><contents>a\r\nb</contents></text>\r\n').replace("\n", "\r\n"),
    "cr-file": raw('    <text page="0" rect="10,10,110,60"><contents>a\rb</contents></text>\n').replace("\n", "\r"),
    "bom": "\ufeff" + note(body="<contents>a</contents>"),
    "decl-single-quotes": other_declaration("<?xml version='1.0' encoding='utf-8'?>\n", '    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "decl-latin1": other_declaration('<?xml version="1.0" encoding="ISO-8859-1"?>\n', '    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "decl-utf8-alias": other_declaration('<?xml version="1.0" encoding="UTF8"?>\n', '    <text page="0" rect="10,110,110,160" contents="a"/>\n'),
    "decl-version-11": other_declaration('<?xml version="1.1"?>\n', '    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "decl-standalone": other_declaration('<?xml version="1.0" standalone="no"?>\n', '    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "decl-missing-version": other_declaration('<?xml encoding="UTF-8"?>\n', '    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "no-decl": note(body="<contents>a</contents>").replace(DECLARATION, ""),
    "decl-twice": '<?xml version="1.0"?>\n' + note(body="<contents>a</contents>"),
    "comment-inside": raw('    <!-- a comment -->\n    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "comment-with-dashes": raw('    <!-- a -- b -->\n    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "comment-broken": raw('    <!-- a --> b -->\n    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "dtd": other_declaration('<?xml version="1.0"?>\n<!DOCTYPE xfdf>\n', '    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "entity-definition": other_declaration('<?xml version="1.0"?>\n<!DOCTYPE xfdf [<!ENTITY my "x">]>\n', '    <text page="0" rect="10,10,110,60" contents="&my;">\n'),
    "processing-instruction": raw('    <?pi data?>\n    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "unknown-attribute-after-cjk": note('title="中文" unknown="1" contents="a"'),
    "unknown-element": raw('    <mystery a="1"><inner>文</inner></mystery>\n    <text page="0" rect="10,10,110,60" contents="a"/>\n'),
    "popup-child": raw('    <text page="0" rect="10,10,110,60" contents="a"><popup open="yes" rect="20,20,120,120"/></text>\n'),
    "duplicate-attribute": note('contents="a" contents="b" title="t"'),
    "duplicate-after-namespace": raw('    <text page="0" rect="10,10,110,60" contents="a" foo:contents="b" xmlns:foo="http://ns.adobe.com/xfdf/"/>\n'),
    "mismatched-tags": raw('    <text page="0" rect="10,10,110,60" contents="a"></note>\n'),
    "unclosed": raw('    <text page="0" rect="10,10,110,60" contents="a">\n') + "  </annots>\n</xfdf>\n",
    "prefixed-element": raw('    <x:text page="0" rect="10,10,110,60" contents="a"/>\n', head=HEAD.replace("<xfdf xmlns=", '<x:xfdf xmlns:x="http://ns.adobe.com/xfdf/" xmlns=')),
    "no-namespace": note('contents="a" title="t"').replace(' xmlns="http://ns.adobe.com/xfdf/"', ""),
    "other-namespace": note('contents="a" title="t"').replace("http://ns.adobe.com/xfdf/", "http://example.com/other"),
    "empty-element-space": raw('    <text page="0" rect="10,10,110,60" contents="a" />\n'),
    "bad-name": raw('    <te xt page="0"/>\n'),
    "lt-in-name": raw('    <text< page="0"/>\n'),
    "attr-no-value": raw('    <text page="0" contents>\n'),
    "attr-unquoted": raw("    <text page=0 contents=a/>\n"),
    "attr-unclosed-quote": raw('    <text page="0" contents="a/>\n'),
    "text-outside-root": note(body="<contents>a</contents>") + "stray\n",
    "cdata-outside": '<?xml version="1.0"?>\n<![CDATA[x]]>\n' + note(body="<contents>a</contents>").replace(DECLARATION, ""),
    "gt-in-attr": note('contents="a>b" title="t"'),
    "quot-in-attr": note('contents="a&quot;b" title="t"'),
    "apos-in-attr": note("contents='a&apos;b' title='t'"),
    "numeric-leading-zeros": note('contents="a&#00065;b" title="t"'),
    "hex-lowercase-x": note('contents="a&#x41;b" title="t"'),
    "hex-uppercase-X": note('contents="a&#X41;b" title="t"'),
    "ref-no-semicolon": note('contents="a&#65 b" title="t"'),
    "amp-bare": note('contents="a & b" title="t"'),
    "surrogate-ref": note('contents="a&#xD800;b" title="t"'),
    "big-ref": note('contents="a&#x110000;b" title="t"'),
}


def digest(path):
    if not os.path.exists(path):
        return "(no file)"
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()[:16]


def normalise_log(text, folder):
    """去掉日志里每次运行、每个目录都不一样的部分：时间戳和文件路径。"""
    text = LOG_TIME.sub("[log]", text)
    for separator in ("/", "\\"):
        text = text.replace(folder.replace("\\", separator), "<dir>")
    text = re.sub(r"[A-Za-z]:(?:[\\/][^\s\"]+)+", "<file>", text)
    # 导出摘要里每种注释的数量如果按 HashMap 的顺序打印，每次运行的顺序都可能不同，比较前排一下
    pieces = [line.strip() for line in text.splitlines() if line.strip()]
    # 报错后面的调用栈不比较：它取决于程序带不带调试信息、放在哪个目录
    if "Stack backtrace:" in pieces:
        pieces = pieces[:pieces.index("Stack backtrace:")]
    summary = sorted(piece for piece in pieces if SUMMARY_LINE.match(piece))
    pieces = [piece for piece in pieces if not SUMMARY_LINE.match(piece)] + summary
    return " | ".join(pieces)[:600]


def run(executable, folder, name, source):
    """用一个版本的工具处理一个探针。返回退出码、PDF 和 XFDF 的哈希、规范化后的日志。"""
    os.makedirs(folder, exist_ok=True)
    stem = os.path.join(folder, name)
    with open(stem + ".xfdf", "wb") as handle:
        handle.write(source.encode("utf-8"))
    result = {"code": 0, "pdf": "(none)", "xfdf": "(none)", "log": ""}
    first = subprocess.run([executable, "-i", stem + ".xfdf", "-o", stem + ".pdf"], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    result["code"] = first.returncode
    result["log"] = normalise_log((first.stderr + first.stdout).decode("utf-8", "replace"), folder)
    result["pdf"] = digest(stem + ".pdf")
    if first.returncode == 0 and os.path.exists(stem + ".pdf"):
        second = subprocess.run([executable, "--from-pdf", "-i", stem + ".pdf", "-o", stem + ".xfdf"], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        result["xfdf"] = digest(stem + ".xfdf") if second.returncode == 0 else "(reverse failed %d)" % second.returncode
    return result


def main():
    sys.stdout.reconfigure(errors="replace")
    parser = argparse.ArgumentParser(description="比较新旧两版命令行工具的解析结果")
    parser.add_argument("before", help="旧 pdfxml 可执行文件")
    parser.add_argument("after", help="新 pdfxml 可执行文件")
    parser.add_argument("--work-dir", help="放临时文件的目录，默认是系统临时目录")
    parser.add_argument("--verbose", action="store_true", help="每个探针都打印一行")
    arguments = parser.parse_args()
    arguments.before = absolute(arguments.before)
    arguments.after = absolute(arguments.after)

    work = arguments.work_dir or tempfile.mkdtemp(prefix="pdfxml-probes-")
    lines, same = [], 0
    for name in sorted(PROBES):
        before = run(arguments.before, os.path.join(work, "old"), name, PROBES[name])
        after = run(arguments.after, os.path.join(work, "new"), name, PROBES[name])
        if before == after:
            same += 1
            if arguments.verbose:
                lines.append("%-30s 相同   退出码=%d pdf=%s" % (name, before["code"], before["pdf"]))
            continue
        lines.append("%-30s 不同" % name)
        for key in ("code", "pdf", "xfdf", "log"):
            if before[key] != after[key]:
                lines.append("    %-5s 旧: %s" % (key, before[key]))
                lines.append("    %-5s 新: %s" % (key, after[key]))
    if not arguments.work_dir:
        shutil.rmtree(work, ignore_errors=True)
    different = len(PROBES) - same
    lines.append("探针 %d 个：相同 %d，不同 %d" % (len(PROBES), same, different))
    print("\n".join(lines))
    sys.exit(1 if different else 0)


if __name__ == "__main__":
    main()
