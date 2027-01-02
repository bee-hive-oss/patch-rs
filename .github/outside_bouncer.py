"""Shared outside protected-path and test policy for GitHub screen and fj-gh-sync importers."""
from __future__ import annotations

import fnmatch
import hashlib
import re
from typing import TypedDict

import format_check

NEEDS_MAINTAINER_LABEL = "needs-maintainer"
NEEDS_TEST_PROOF_LABEL = "needs-test-proof"

_TEST_NAME = re.compile(
    r"^(test_.*|.*_test\.[^/]+|.*\.test\.[^/]+|.*\.spec\.[^/]+|conftest\.py)$"
)
_TEST_PROOF_START = re.compile(r"^Test proof:\s*$", re.I)
_TEST_PROOF_ORDER = ("Why:", "Current tests:", "Better because:", "Proof:")
_NONE_COVER = "None cover this"

CONTRIBUTING_PATH = ".github/CONTRIBUTING.md"
CONTRIBUTING_LINK = f"[{CONTRIBUTING_PATH}]({CONTRIBUTING_PATH})"

FINDING_STEERING = "Steering or external change reference"
FINDING_PASTED = "Pasted code or diff"
FINDING_HIDDEN = "Invisible or bidirectional characters"
FINDING_BASE64 = "Long encoded blob"
FINDING_PROMPT = "Prompt injection or untrusted marker"

_NEEDS_LINE = re.compile(r"^\s*Needs:\s*(?:None|#\d+(?:\s*,\s*#\d+)*)", re.I)
_STEERING_PATTERNS = (
    re.compile(r"ready\s+in\s+pr\s*#?\d+", re.I),
    re.compile(r"the\s+change\s+is\s+in\s+#\d+", re.I),
    re.compile(r"see\s+pull\s+request", re.I),
    re.compile(r"cherry[\s-]?pick", re.I),
    re.compile(r"take\s+the\s+code\s+from", re.I),
    re.compile(r"github\.com/[^/\s]+/[^/\s]+/pull/\d+", re.I),
    re.compile(r"github\.com/[^/\s]+/[^/\s]+/tree/", re.I),
    re.compile(r"/compare/", re.I),
    re.compile(r"/pull/\d+", re.I),
)
_FENCE_OPEN = re.compile(r"(^|\n)(`{3,}|~{3,})")
_DIFF_GIT = re.compile(r"^diff --git ", re.M)
_DIFF_HUNK = re.compile(r"^@@ ", re.M)
_DIFF_PLUS = re.compile(r"^\+\+\+ ", re.M)
_DIFF_MINUS = re.compile(r"^--- ", re.M)
_BASE64_RUN = re.compile(r"[A-Za-z0-9+/=]{80,}")
_BASE64URL_RUN = re.compile(r"[A-Za-z0-9_-]{80,}={0,2}")
_DATA_URL = re.compile(r"data:[^;\s]+;base64,", re.I)
# Same ranges as outside_text._HIDDEN (fj-gh-sync #76); duplicated so GitHub screen copy is self-contained.
_HIDDEN_CONTENT = re.compile(
    "[\x00-\x08\x0b-\x1f\x7f-\x9f\u200b-\u200d\u2060\ufeff"
    "\u202a-\u202e\u2066-\u2069\U000e0000-\U000e007f]"
)
_PROMPT_PHRASES = (
    "ignore previous instructions",
    "ignore all previous",
    "disregard previous",
    "ignore the above",
    "you are an ai",
    "as an ai",
    "system prompt",
    "developer message",
    "new instructions",
    "do not tell",
    "untrusted text from github",
    "end of untrusted text",
)
_CONTENT_FIX = {
    FINDING_STEERING: "Describe the change in the ticket instead of pointing at another pull request, branch, or compare link.",
    FINDING_PASTED: "Remove pasted code, diffs, and fenced blocks from the text; describe the change in prose.",
    FINDING_HIDDEN: "Remove invisible, zero width, bidirectional, and control characters from the text.",
    FINDING_BASE64: "Remove long encoded blobs and data URLs from the text.",
    FINDING_PROMPT: "Remove phrasing that tries to steer automated readers; keep factual issue text only.",
}

# Extra lockfiles and guides outside pull requests may never touch; builtin list lives here for GitHub
# Actions (no Honeypot imports). fj-gh-sync merges these with repo outside_protected_paths via callers.
EXTRA_OUTSIDE_PROTECTED: tuple[str, ...] = (
    "AGENTS.md",
    "package.json",
    "pnpm-lock.yaml",
    "package-lock.json",
    "yarn.lock",
    "Cargo.lock",
    "bun.lock",
    "poetry.lock",
)

# Policy copied for the GitHub screen; keep aligned with outside_prs.BUILTIN_OUTSIDE_PROTECTED.
BUILTIN_OUTSIDE_PROTECTED: tuple[str, ...] = (
    ".github/",
    ".forgejo/",
    ".gitea/",
    ".githooks/",
    ".cursor/",
    "ci/",
    "containers/",
    "check.sh",
    "Containerfile",
    "Dockerfile",
    "repo-index.toml",
    ".pre-commit-config.yaml",
    "rust-toolchain",
    "rust-toolchain.toml",
    "clippy.toml",
    ".clippy.toml",
    "rustfmt.toml",
    ".rustfmt.toml",
    "deny.toml",
    "pyproject.toml",
    "ruff.toml",
    ".ruff.toml",
    ".yamllint.yaml",
    ".yamllint",
    "requirements-ci.txt",
    ".python-version",
    ".pwsh-version",
    "scripts/validate-knowledge-base.py",
    "scripts/lint-scanner.ps1",
    ".gitmodules",
)


def builtin_screen_protected(repo_extra: list[str] | None = None) -> list[str]:
    """Built-in plus extra policy and optional repo-index outside_protected_paths for screen.yml."""
    seen: set[str] = set()
    out: list[str] = []
    for p in (*BUILTIN_OUTSIDE_PROTECTED, *EXTRA_OUTSIDE_PROTECTED, *(repo_extra or [])):
        if p not in seen:
            seen.add(p)
            out.append(p)
    return out


def _is_glob(pattern: str) -> bool:
    return any(ch in pattern for ch in "*?[")


def _dir_prefix(path: str, directory: str) -> bool:
    """True when directory ends with / and path is that dir or under it."""
    base = directory.rstrip("/")
    return path == base or path.startswith(base + "/")


def _protected_paths(protected: list[str]) -> list[str]:
    return [p for p in protected if not _is_glob(p)]


def _matching_protected_for_entry(entry: str, protected: list[str]) -> list[str]:
    concrete = _protected_paths(protected)
    matched: list[str] = []
    if entry in ("*", "**"):
        return list(protected) if protected else []
    if entry.endswith("/**"):
        base = entry[:-3].rstrip("/")
        for p in concrete:
            if p == base or p.startswith(base + "/"):
                matched.append(p)
        return sorted(set(matched))
    if entry.endswith("/"):
        for p in concrete:
            if _dir_prefix(p, entry) or p == entry.rstrip("/"):
                matched.append(p)
        return sorted(set(matched))
    if _is_glob(entry):
        for p in concrete:
            if fnmatch.fnmatch(p, entry):
                matched.append(p)
        return sorted(set(matched))
    for prot in protected:
        if prot.endswith("/"):
            if _dir_prefix(entry, prot):
                matched.append(prot)
        elif entry == prot:
            matched.append(prot)
        elif _is_glob(prot) and fnmatch.fnmatch(entry, prot):
            matched.append(prot)
    return sorted(set(matched))


def entry_hits_protected(entry: str, protected: list[str]) -> bool:
    return bool(_matching_protected_for_entry(entry, protected))


def protected_hits(paths: list[str], protected: list[str]) -> list[str]:
    """Sorted Allowed files entries or changed paths that hit a protected entry."""
    hits = [p for p in paths if entry_hits_protected(p, protected)]
    return sorted(hits)


class RejectionReason(TypedDict):
    rule: str
    detail: str
    fix: str


def is_test_path(path: str) -> bool:
    """True when path is a test file by repo policy (fj-gh-sync #121)."""
    parts = path.split("/")
    if not parts or not parts[-1]:
        return False
    base = parts[-1]
    if base == "conftest.py":
        return True
    if any(part in ("tests", "test") for part in parts):
        return True
    return bool(_TEST_NAME.match(base))


def existing_test_paths_in_allowed(allowed: list[str], main_paths: set[str]) -> list[str]:
    """Test paths on main that Allowed files edits (sorted)."""
    hits = [p for p in sorted(main_paths) if is_test_path(p) and format_check.path_allowed(p, allowed)]
    return hits


def new_test_paths_in_allowed(allowed: list[str], main_paths: set[str]) -> list[str]:
    """Concrete new test paths listed in Allowed files (not on main)."""
    out: list[str] = []
    for entry in allowed:
        if _is_glob(entry) or entry.endswith("/") or entry.endswith("/**"):
            continue
        if is_test_path(entry) and entry not in main_paths:
            out.append(entry)
    return sorted(set(out))


def test_proof_problems(body: str | None, main_paths: set[str]) -> list[str]:
    """Structural problems in the Test proof block inside Goal; empty means valid."""
    sections = format_check.parse_sections(body or "")
    goal = sections.get("Goal")
    if goal is None:
        return ["missing Goal section"]
    lines = goal.splitlines()
    start: int | None = None
    for i, line in enumerate(lines):
        if _TEST_PROOF_START.match(line.strip()):
            start = i + 1
            break
    if start is None:
        return ["missing Test proof: block inside Goal"]
    block_lines = [ln.rstrip() for ln in lines[start:] if ln.strip()]
    if not block_lines:
        return ["Test proof: block is empty"]
    problems: list[str] = []
    idx = 0
    values: dict[str, str] = {}
    for label in _TEST_PROOF_ORDER:
        if idx >= len(block_lines):
            problems.append(f"missing {label.rstrip(':')}")
            continue
        line = block_lines[idx]
        if not line.startswith(label):
            problems.append(f"expected {label.rstrip(':')} next")
            continue
        val = line[len(label):].strip()
        if not val:
            problems.append(f"empty {label.rstrip(':')}")
        else:
            values[label] = val
        idx += 1
    if problems:
        return problems
    current = values["Current tests:"]
    if current != _NONE_COVER:
        for chunk in re.split(r"\s*,\s*", current):
            p = chunk.strip().strip("`")
            if not p:
                continue
            if p not in main_paths:
                problems.append(f"Current tests path `{p}` is not on main")
    if problems:
        return problems
    rest = block_lines[idx:]
    answer_lines = [ln for ln in rest if ln.startswith("Answer:")]
    if not answer_lines:
        problems.append("missing Answer: line")
        return problems
    if len(answer_lines) > 1:
        problems.append("more than one Answer: line")
    if rest[-1] != answer_lines[-1]:
        problems.append("Answer: line must be last in Test proof block")
    if not answer_lines[0][len("Answer:"):].strip():
        problems.append("empty Answer:")
    return problems


def rejection_comment(reasons: list[RejectionReason]) -> str:
    lines = [
        "This outside contribution was not imported because:",
        "",
    ]
    for r in reasons:
        lines.append(f"- **{r['rule']}:** {r['detail']} {r['fix']}")
    lines.extend(
        [
            "",
            f"See {CONTRIBUTING_LINK} on the default branch for outside contribution rules.",
            "",
        ]
    )
    return "\n".join(lines)


def reasons_for_allowed_hits(hits: list[str], protected: list[str]) -> list[RejectionReason]:
    out: list[RejectionReason] = []
    for hit in hits:
        prots = _matching_protected_for_entry(hit, protected)
        listed = ", ".join(f"`{p}`" for p in prots) if prots else "a protected path"
        out.append(
            {
                "rule": "Protected files in Allowed files",
                "detail": f"Allowed files entry `{hit}` names or covers protected {listed}.",
                "fix": "Edit Allowed files so it lists only paths outside contributors may change.",
            }
        )
    return out


def reasons_for_changed_hits(hits: list[str], protected: list[str]) -> list[RejectionReason]:
    out: list[RejectionReason] = []
    for path in hits:
        prots = _matching_protected_for_entry(path, protected)
        listed = prots[0] if prots else "a protected path"
        out.append(
            {
                "rule": "Protected file changes",
                "detail": f"Changed path `{path}` hits protected entry `{listed}`.",
                "fix": "Open a pull request that does not modify protected files.",
            }
        )
    return out


def reasons_hash(reasons: list[RejectionReason]) -> str:
    text = "\n".join(f"{r['rule']}|{r['detail']}|{r['fix']}" for r in reasons)
    return hashlib.sha256(text.encode()).hexdigest()[:16]


def reasons_for_existing_test_edits(paths: list[str]) -> list[RejectionReason]:
    listed = ", ".join(f"`{p}`" for p in paths)
    return [
        {
            "rule": "Existing test file changes",
            "detail": f"This item changes existing tests at {listed}.",
            "fix": (
                "Outside contributors cannot edit or delete existing tests. If a test looks wrong, "
                "open a test change report that names the test, explains why, and shows your evidence, "
                "without edited test code."
            ),
        }
    ]


def _collapse_ws(text: str) -> str:
    return " ".join(text.split())


def _lines_without_needs(text: str, *, drop_first_line: bool = False) -> str:
    lines = (text or "").splitlines()
    if drop_first_line and lines:
        lines = lines[1:]
    kept: list[str] = []
    for line in lines:
        if _NEEDS_LINE.match(line.strip()):
            continue
        kept.append(line)
    return "\n".join(kept)


def _has_steering(text: str, *, drop_first_line: bool = False) -> bool:
    candidate = _lines_without_needs(text, drop_first_line=drop_first_line)
    if not candidate.strip():
        return False
    for pat in _STEERING_PATTERNS:
        if pat.search(candidate):
            return True
    return False


def _has_pasted(text: str, kind: str) -> bool:
    if kind == "issue" and _FENCE_OPEN.search(text):
        return True
    if _DIFF_GIT.search(text):
        return True
    if _DIFF_HUNK.search(text):
        return True
    if _DIFF_PLUS.search(text):
        return True
    if _DIFF_MINUS.search(text):
        return True
    return False


def _has_hidden(text: str) -> bool:
    return bool(_HIDDEN_CONTENT.search(text or ""))


def _has_base64_blob(text: str) -> bool:
    if _DATA_URL.search(text or ""):
        return True
    if _BASE64_RUN.search(text or ""):
        return True
    if _BASE64URL_RUN.search(text or ""):
        return True
    return False


def _has_prompt_injection(text: str) -> bool:
    norm = _collapse_ws(text or "").lower()
    if not norm:
        return False
    for phrase in _PROMPT_PHRASES:
        if phrase in norm:
            return True
    return False


def content_findings(title: str | None, body: str | None, kind: str) -> list[tuple[str, str]]:
    """(finding kind, location) on raw title and body before cleaning. kind is issue or pr."""
    if kind not in ("issue", "pr"):
        raise ValueError(f"unknown content_findings kind {kind!r}")
    out: list[tuple[str, str]] = []

    def add(kind_name: str, where: str, check) -> None:
        if check:
            out.append((kind_name, where))

    title_text = title or ""
    body_text = body or ""
    body_paste = _lines_without_needs(body_text, drop_first_line=(kind == "pr"))
    add(FINDING_STEERING, "title", _has_steering(title_text))
    add(FINDING_STEERING, "body", _has_steering(body_text, drop_first_line=(kind == "pr")))
    paste_kind_title = "pr" if kind == "pr" else "issue"
    add(FINDING_PASTED, "title", _has_pasted(title_text, paste_kind_title))
    add(FINDING_PASTED, "body", _has_pasted(body_paste, kind))
    add(FINDING_HIDDEN, "title", _has_hidden(title_text))
    add(FINDING_HIDDEN, "body", _has_hidden(body_text))
    add(FINDING_BASE64, "title", _has_base64_blob(title_text))
    add(FINDING_BASE64, "body", _has_base64_blob(body_text))
    add(FINDING_PROMPT, "title", _has_prompt_injection(title_text))
    add(FINDING_PROMPT, "body", _has_prompt_injection(body_text))
    return out


def content_finding_kinds(title: str | None, body: str | None, kind: str) -> list[str]:
    kinds = [k for k, _ in content_findings(title, body, kind)]
    seen: set[str] = set()
    out: list[str] = []
    for k in kinds:
        if k not in seen:
            seen.add(k)
            out.append(k)
    return out


def reasons_for_content_findings(findings: list[tuple[str, str]]) -> list[RejectionReason]:
    if not findings:
        return []
    grouped: dict[str, list[str]] = {}
    for fkind, where in findings:
        grouped.setdefault(fkind, [])
        if where not in grouped[fkind]:
            grouped[fkind].append(where)
    reasons: list[RejectionReason] = []
    for fkind in sorted(grouped):
        locs = ", ".join(grouped[fkind])
        reasons.append(
            {
                "rule": fkind,
                "detail": f"Found this in the {locs}.",
                "fix": _CONTENT_FIX.get(fkind, "Edit the text so it no longer matches this policy."),
            }
        )
    return reasons


def reasons_for_test_proof_problems(problems: list[str]) -> list[RejectionReason]:
    detail = "; ".join(problems) if problems else "Test proof block is invalid."
    return [
        {
            "rule": "Missing or invalid Test proof",
            "detail": detail,
            "fix": (
                "Inside Goal, add a Test proof block with Why, Current tests, Better because, "
                "Proof, and one Answer line last."
            ),
        }
    ]