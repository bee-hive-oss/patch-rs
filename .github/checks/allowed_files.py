#!/usr/bin/env python3
"""Public Allowed files job for incoming GitHub pull requests (fj-gh-sync #99).

Reads PR_BODY, GITHUB_REPOSITORY, and PR_NUMBER from the environment. Uses gh with the read-only
GITHUB_TOKEN to load the linked issue and pull request file list.
"""
from __future__ import annotations

import fnmatch
import json
import os
import re
import subprocess
import sys

FIRST_LINE = re.compile(r"^Closes #(\d+)\s*$")
CLOSE_ANYWHERE = re.compile(
    r"(?mi)^\s*(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\s*#[0-9]+"
)
SECTION = re.compile(r"(?mi)^#{1,6}\s*Allowed files\s*$")
BACKTICK = re.compile(r"`([^`]+)`")


def run(cmd: list[str]) -> str:
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"allowed files: {cmd[0]} failed: {r.stderr.strip() or r.stdout.strip()}")
    return r.stdout


def first_body_line(body: str) -> str:
    for line in body.splitlines():
        if line.strip():
            return line.strip()
    return ""


def parse_allowed_paths(issue_body: str) -> list[str] | None:
    lines = issue_body.splitlines()
    start = None
    for i, line in enumerate(lines):
        if SECTION.match(line.strip()):
            start = i + 1
            break
    if start is None:
        return None
    paths: list[str] = []
    for line in lines[start:]:
        if re.match(r"^#{1,6}\s*\S", line):
            break
        for m in BACKTICK.finditer(line):
            p = m.group(1).strip()
            if p and ".." not in p.split("/") and not p.startswith("/"):
                paths.append(p)
    return paths if paths else None


def path_allowed(path: str, patterns: list[str]) -> bool:
    for pat in patterns:
        if pat.endswith("/"):
            base = pat.rstrip("/")
            if path == base or path.startswith(base + "/"):
                return True
        elif "*" in pat or "?" in pat or "[" in pat:
            if fnmatch.fnmatch(path, pat):
                return True
        elif path == pat:
            return True
    return False


def main() -> None:
    body = os.environ.get("PR_BODY", "")
    repo = os.environ.get("GITHUB_REPOSITORY", "")
    pr = os.environ.get("PR_NUMBER", "")
    if not repo or not pr.isdigit():
        sys.exit("allowed files: GITHUB_REPOSITORY and PR_NUMBER must be set")
    line = first_body_line(body)
    m = FIRST_LINE.match(line)
    if not m:
        sys.exit(
            "allowed files: the pull request body must start with a single line exactly "
            "'Closes #N' naming one issue in this repository"
        )
    if CLOSE_ANYWHERE.search("\n".join(body.splitlines()[1:])):
        sys.exit("allowed files: only one closing reference is allowed, on the first line")
    num = m.group(1)
    issue = run(["gh", "api", f"/repos/{repo}/issues/{num}", "--jq", ".body"])
    if not issue.strip():
        sys.exit(f"allowed files: issue #{num} does not exist or has no body")
    allowed = parse_allowed_paths(issue)
    if allowed is None:
        sys.exit(f"allowed files: issue #{num} has no Allowed files section")
    rows = json.loads(run(["gh", "api", f"/repos/{repo}/pulls/{pr}/files", "--paginate"]))
    changed: set[str] = set()
    for row in rows:
        fn = row.get("filename") or ""
        prev = row.get("previous_filename")
        if fn:
            changed.add(fn)
        if prev:
            changed.add(prev)
    bad = sorted(p for p in changed if not path_allowed(p, allowed))
    if bad:
        listed = ", ".join(bad)
        sys.exit(f"allowed files: these changed paths are not allowed: {listed}")


if __name__ == "__main__":
    main()