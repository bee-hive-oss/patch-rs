#!/usr/bin/env python3
"""Fail when a changed pull request file is too large or an unexpected binary (fj-gh-sync #99)."""
from __future__ import annotations

import json
import os
import subprocess
import sys

LIMIT = int(os.environ.get("CHECKS_SIZE_LIMIT", str(1024 * 1024)))


def run(cmd: list[str], inp: bytes | None = None) -> bytes:
    r = subprocess.run(cmd, input=inp, capture_output=True)
    if r.returncode != 0:
        sys.exit(f"large files: {cmd[0]} failed")
    return r.stdout


def tracked_binary(git_dir: str, path: str) -> bool:
    show = run(["git", "--git-dir", git_dir, "show", f"HEAD:{path}"])
    return b"\0" in show[:8000]


def is_binary(path: str) -> bool:
    data = open(path, "rb").read(8000)
    return b"\0" in data


def main() -> None:
    repo = os.environ.get("GITHUB_REPOSITORY", "")
    pr = os.environ.get("PR_NUMBER", "")
    git_dir = os.environ.get("GIT_COMMON_DIR", ".git")
    if not repo or not pr.isdigit():
        sys.exit("large files: GITHUB_REPOSITORY and PR_NUMBER must be set")
    rows = json.loads(
        subprocess.check_output(
            ["gh", "api", f"/repos/{repo}/pulls/{pr}/files", "--paginate"], text=True
        )
    )
    failures: list[str] = []
    for row in rows:
        status = row.get("status") or ""
        if status == "removed":
            continue
        path = row.get("filename") or ""
        if not path or not os.path.isfile(path):
            continue
        size = os.path.getsize(path)
        if size > LIMIT:
            failures.append(f"{path} ({size} bytes, limit {LIMIT})")
            continue
        if is_binary(path) and status == "added":
            if not tracked_binary(git_dir, path):
                failures.append(f"{path} (new binary file)")
    if failures:
        sys.exit("large files: " + "; ".join(failures))


if __name__ == "__main__":
    main()