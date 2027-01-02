"""Shared v2 ticket and outside PR format checks (fj-gh-sync #90)."""
from __future__ import annotations

import fnmatch
import hashlib
import re
from pathlib import PurePosixPath

V2_SECTIONS = ("Goal", "Allowed files", "Coupled invariants", "Acceptance", "Needs")
NEEDS_FORMAT_LABEL = "needs-format"

_FORBIDDEN_DASH = re.compile(r"[\u2013\u2014]")
_SECTION = re.compile(
    r"^#{1,6}\s+(Goal|Allowed files|Coupled invariants|Acceptance|Needs)\s*$",
    re.M,
)
_ALLOWED_SECTION = re.compile(r"(?mi)^#{1,6}\s*Allowed files\s*$")
_BACKTICK = re.compile(r"`([^`]+)`")
_FIRST_CLOSES = re.compile(r"^Closes #(\d+)\s*$")
_CLOSE_ANYWHERE = re.compile(
    r"(?mi)^\s*(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\s*#[0-9]+"
)
_NEEDS_LINE = re.compile(
    r"^\s*Needs:\s*(None|(?:#\d+(?:\s*,\s*#\d+)*))\s*$",
    re.M | re.I,
)


def feedback_hash(problems: list[str]) -> str:
    text = "\n".join(problems)
    return hashlib.sha256(text.encode()).hexdigest()[:16]


def format_comment(problems: list[str]) -> str:
    lines = ["This item does not meet the v2 ticket format and was not imported:", ""]
    for p in problems:
        lines.append(f"- {p}")
    lines.append("")
    lines.append("Fix the ticket or pull request body and reconcile will check again.")
    return "\n".join(lines)


def _dash_problems(title: str | None, body: str | None) -> list[str]:
    out: list[str] = []
    if title and _FORBIDDEN_DASH.search(title):
        out.append("title contains an em dash or en dash")
    if body and _FORBIDDEN_DASH.search(body):
        out.append("body contains an em dash or en dash")
    return out


def parse_sections(body: str) -> dict[str, str]:
    lines = body.splitlines()
    sections: dict[str, str] = {}
    current: str | None = None
    start = 0
    for i, line in enumerate(lines):
        m = _SECTION.match(line.strip())
        if not m:
            continue
        if current is not None:
            sections[current] = "\n".join(lines[start:i]).strip()
        current = m.group(1)
        start = i + 1
    if current is not None:
        sections[current] = "\n".join(lines[start:]).strip()
    return sections


def parse_allowed_paths(issue_body: str) -> list[str] | None:
    lines = issue_body.splitlines()
    start = None
    for i, line in enumerate(lines):
        if _ALLOWED_SECTION.match(line.strip()):
            start = i + 1
            break
    if start is None:
        return None
    paths: list[str] = []
    for line in lines[start:]:
        if re.match(r"^#{1,6}\s*\S", line):
            break
        for m in _BACKTICK.finditer(line):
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


def _parent_dir_exists(path: str, main_paths: set[str]) -> bool:
    parent = str(PurePosixPath(path).parent)
    if parent == ".":
        return bool(main_paths)
    if parent in main_paths:
        return True
    prefix = parent + "/"
    return any(p.startswith(prefix) for p in main_paths)


def allowed_path_problems(paths: list[str], main_paths: set[str]) -> list[str]:
    out: list[str] = []
    for pat in paths:
        if pat.endswith("/"):
            base = pat.rstrip("/")
            if base not in main_paths and not any(p.startswith(base + "/") for p in main_paths):
                out.append(f"allowed path `{pat}` matches nothing on main")
            continue
        if "*" in pat or "?" in pat or "[" in pat:
            if not any(fnmatch.fnmatch(p, pat) for p in main_paths):
                out.append(f"allowed glob `{pat}` matches no file on main")
            continue
        if pat in main_paths:
            continue
        if not _parent_dir_exists(pat, main_paths):
            out.append(f"allowed file `{pat}` is not on main and its directory is not on main")
    return out


def _needs_problems(needs_section: str) -> list[str]:
    if not needs_section.strip():
        return ["Needs section is empty"]
    if not _NEEDS_LINE.search(needs_section):
        return ['Needs section must contain a line "Needs: None" or "Needs: #12, #15"']
    return []


def issue_format_problems(title: str | None, body: str | None, main_paths: set[str]) -> list[str]:
    """Return problems for a GitHub v2 ticket issue. Empty list means valid."""
    problems = _dash_problems(title, body)
    sections = parse_sections(body or "")
    for name in V2_SECTIONS:
        if name not in sections:
            problems.append(f"missing ### {name} section")
    if problems:
        return problems
    if not sections["Goal"].strip():
        problems.append("Goal section is empty")
    allowed = parse_allowed_paths(body or "")
    if allowed is None:
        problems.append("Allowed files section has no backticked paths")
    else:
        problems.extend(allowed_path_problems(allowed, main_paths))
    problems.extend(_needs_problems(sections["Needs"]))
    if not sections["Acceptance"].strip():
        problems.append("Acceptance section is empty")
    return problems


def first_body_line(body: str) -> str:
    for line in body.splitlines():
        if line.strip():
            return line.strip()
    return ""


def parse_closes_issue(body: str) -> int | None:
    m = _FIRST_CLOSES.match(first_body_line(body))
    return int(m.group(1)) if m else None


def pr_format_problems(
    pr_body: str | None,
    issue_title: str | None,
    issue_body: str | None,
    changed_paths: set[str],
    main_paths: set[str],
    *,
    issue_imported: bool,
    issue_is_idea_or_bug: bool,
) -> list[str]:
    """Format problems for an outside GitHub pull request before import."""
    problems: list[str] = []
    if issue_is_idea_or_bug:
        problems.append("the linked issue is an Idea or bug report, not a v2 ticket")
    line = first_body_line(pr_body or "")
    m = _FIRST_CLOSES.match(line)
    if not m:
        problems.append(
            'pull request body must start with a single line exactly "Closes #N" '
            "naming one issue in this repository"
        )
        return problems
    if _CLOSE_ANYWHERE.search("\n".join((pr_body or "").splitlines()[1:])):
        problems.append("only one closing reference is allowed, on the first line of the pull request body")
    issue_num = int(m.group(1))
    if not issue_imported:
        problems.append(f"issue #{issue_num} is not imported to Forgejo yet")
    if not issue_is_idea_or_bug:
        problems.extend(issue_format_problems(issue_title, issue_body, main_paths))
    allowed = parse_allowed_paths(issue_body or "")
    if allowed is not None and changed_paths:
        bad = sorted(p for p in changed_paths if not path_allowed(p, allowed))
        if bad:
            problems.append("these changed paths are not in the ticket Allowed files: " + ", ".join(bad))
    return problems