"""检查 Cargo.lock 里有没有被撤回（yanked）的依赖。

crates.io 上的包可以被作者撤回。已经写进锁文件的被撤回的包还能用，但打包上传时会警告，
所以发布前查一遍。

做法是对照本机缓存的注册表索引，不联网。先运行一次任何 cargo 命令
（比如 cargo fetch）让缓存是最新的，再运行这个脚本。

用法（在仓库根目录运行）：
  python tools/scan_yanked.py [Cargo.lock]
不带参数时检查仓库根目录的 Cargo.lock。有被撤回的包、或者有包在缓存里查不到时返回 1。
"""
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def parse_lock(path):
    """Cargo.lock 里的包：[{name, version, source}]。"""
    packages, current = [], None
    with open(path, encoding="utf-8") as handle:
        for line in handle.read().splitlines():
            if line == "[[package]]":
                current = {}
                packages.append(current)
            elif line.startswith("[") or current is None:
                continue
            elif line.startswith("name = "):
                current["name"] = line.split(" = ", 1)[1].strip('"')
            elif line.startswith("version = "):
                current["version"] = line.split(" = ", 1)[1].strip('"')
            elif line.startswith("source = "):
                current["source"] = line.split(" = ", 1)[1].strip('"')
    return packages


def index_directories():
    """本机所有注册表索引的目录。配了镜像时，缓存放在镜像自己的目录下。"""
    cargo_home = os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")
    root = os.path.join(cargo_home, "registry", "index")
    if not os.path.isdir(root):
        return []
    return [os.path.join(root, name) for name in sorted(os.listdir(root)) if os.path.isdir(os.path.join(root, name, ".cache"))]


def cache_path(index_dir, name):
    """一个包在稀疏索引缓存里的文件路径。目录按包名的前几个字符分层。"""
    if len(name) == 1:
        parts = ["1", name]
    elif len(name) == 2:
        parts = ["2", name]
    elif len(name) == 3:
        parts = ["3", name[0], name]
    else:
        parts = [name[:2], name[2:4], name]
    return os.path.join(index_dir, ".cache", *parts)


def yanked_flags(path, name):
    """读出一个包每个版本是否被撤回：{版本: 是否撤回}。"""
    with open(path, "rb") as handle:
        data = handle.read()
    flags = {}
    pattern = rb'\{"name":"' + re.escape(name.encode()) + rb'","vers":"([^"]+)"'
    for match in re.finditer(pattern, data):
        start = match.start()
        # features 等字段里还有嵌套的对象，按括号配对找到这个版本对象的结尾
        depth, end = 0, None
        for index in range(start, min(start + 200000, len(data))):
            char = data[index:index + 1]
            if char == b"{":
                depth += 1
            elif char == b"}":
                depth -= 1
                if depth == 0:
                    end = index
                    break
        if end is None:
            continue
        try:
            entry = json.loads(data[start:end + 1].decode("utf-8", "replace"))
        except ValueError:
            continue
        flags[entry.get("vers")] = bool(entry.get("yanked"))
    return flags


def main():
    sys.stdout.reconfigure(errors="replace")
    lock_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "Cargo.lock")
    directories = index_directories()
    if not directories:
        sys.exit("找不到本机的注册表索引缓存。先运行一次 cargo fetch。")
    yanked, missing, checked = [], [], 0
    for package in parse_lock(lock_path):
        if package.get("source") != REGISTRY:
            continue
        flags = None
        for directory in directories:
            path = cache_path(directory, package["name"])
            if os.path.exists(path):
                flags = yanked_flags(path, package["name"])
                break
        if flags is None or package["version"] not in flags:
            missing.append("%s %s" % (package["name"], package["version"]))
            continue
        checked += 1
        if flags[package["version"]]:
            yanked.append("%s %s" % (package["name"], package["version"]))
    lines = [
        "%s 里来自 crates.io 的包：%d 个" % (os.path.relpath(lock_path, ROOT).replace(os.sep, "/"), checked + len(missing)),
        "被撤回：%d 个" % len(yanked),
    ]
    lines += ["  " + item for item in sorted(yanked)]
    lines.append("在本机缓存的索引里查不到：%d 个（缓存不是最新的，或者这些包不是 crates.io 的）" % len(missing))
    lines += ["  " + item for item in sorted(missing)[:20]]
    print("\n".join(lines))
    sys.exit(1 if yanked or missing else 0)


if __name__ == "__main__":
    main()
