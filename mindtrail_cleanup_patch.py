#!/usr/bin/env python3
r"""MindTrail cleanup patch helper. Run inside a MindTrail Git checkout.
  py -3 path\to\mindtrail_cleanup_patch.py          # read-only preview
  py -3 path\to\mindtrail_cleanup_patch.py --apply  # stage local cleanup only
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys

RULE = b"/src-tauri/MindTrailAppEvent-*/"
PREFIX = b"src-tauri/MindTrailAppEvent-"
GENERATED = re.compile(rb"src-tauri/MindTrailAppEvent-[0-9a-f]{32}/.+")


def git(*args, cwd=None, data=None, allowed=(0,)):
    result = subprocess.run(
        ["git", *args], cwd=cwd, input=data, stdout=subprocess.PIPE, check=False,
    )
    if result.returncode not in allowed:
        raise RuntimeError(f"Git command failed: {args[0]} ({result.returncode})")
    return result.returncode, result.stdout


def nul_items(data):
    return {item for item in data.split(b"\0") if item}


def main(apply):
    if any(k in os.environ for k in ("GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE")):
        raise RuntimeError("请从普通的 MindTrail 工作树终端运行，不要覆盖 Git 路径。")
    _, top = git("rev-parse", "--show-toplevel")
    root = Path(top.rstrip(b"\r\n").decode("utf-8"))
    if git("ls-files", "--error-unmatch", "--", ".gitignore", "src-tauri/src/lib.rs",
           "tests/productization-desktop.py", cwd=root, allowed=(0, 1))[0]:
        raise RuntimeError("当前工作树不符合 MindTrail 仓库结构。")

    _, index = git("ls-files", "-z", cwd=root)
    matches = sorted(p for p in nul_items(index) if p.startswith(PREFIX) and b"/" in p[len(PREFIX):])
    if any(not GENERATED.fullmatch(p) for p in matches):
        raise RuntimeError("发现名称不符合 32 位测试目录格式的路径，已停止，需人工核对。")

    ignore = root / ".gitignore"
    if not ignore.is_file() or ignore.is_symlink():
        raise RuntimeError(".gitignore 不是普通文件，已停止。")
    original = ignore.read_bytes()
    changed = RULE not in original.splitlines()
    count = len({p.split(b"/")[1] for p in matches})
    print(f"匹配到 {count} 个测试目录、{len(matches)} 个已跟踪文件。")
    print(f".gitignore 规则：{'需新增' if changed else '已存在'} {RULE.decode()}")
    if not apply:
        print("仅预览，未改动。确认范围后用 --apply 暂存。")
        return
    if git("diff", "--cached", "--quiet", cwd=root, allowed=(0, 1))[0]:
        raise RuntimeError("暂存区已有改动。请先独立处理这些改动，再运行。")
    if git("diff", "--quiet", "--", ".gitignore", cwd=root, allowed=(0, 1))[0]:
        raise RuntimeError(".gitignore 有未暂存改动，已停止，避免将其他修改混入。")

    if changed:
        eol = b"\r\n" if b"\r\n" in original else b"\n"
        separator = b"" if not original or original.endswith(b"\n") else eol
        with ignore.open("ab") as f:
            f.write(separator + RULE + eol)
        git("add", "--", ".gitignore", cwd=root)
    if matches:
        git("update-index", "--force-remove", "-z", "--stdin", cwd=root,
            data=b"\0".join(matches) + b"\0")

    _, staged = git("diff", "--cached", "--name-only", "--no-renames", "-z", cwd=root)
    _, removed = git("diff", "--cached", "--name-only", "--no-renames",
                     "--diff-filter=D", "-z", cwd=root)
    expected = set(matches) | ({b".gitignore"} if changed else set())
    if nul_items(staged) != expected or nul_items(removed) != set(matches):
        raise RuntimeError("暂存范围核对未通过。请勿提交，并检查 git diff --cached --stat。")
    samples = matches or [PREFIX + b"00000000000000000000000000000000/test.txt"]
    _, ignored = git("check-ignore", "--no-index", "-z", "--stdin", cwd=root,
                     data=b"\0".join(samples) + b"\0", allowed=(0, 1))
    if nul_items(ignored) != set(samples):
        raise RuntimeError("部分目标路径未被忽略。请勿提交，并检查其他忽略规则。")
    print("已核对暂存范围。测试产物只从 Git 暂存索引移除，本地文件未删除。")
    print("未提交、未推送。可用 git diff --cached --stat 审核。")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true", help="暂存清理；默认仅预览。")
    try:
        main(parser.parse_args().apply)
    except (RuntimeError, OSError, UnicodeError) as exc:
        print(f"停止：{exc}", file=sys.stderr)
        sys.exit(1)
