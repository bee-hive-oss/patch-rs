# How to write a ticket

Every ticket uses the 5 sections of `.github/ISSUE_TEMPLATE/ticket.yml`: Goal, Allowed files, Coupled invariants, Acceptance, Needs. The Allowed files list is a bullet list of exact backticked paths, one per line. Before filing, copy in every companion file and rule from the matching `[[coupled]]` entries in `repo-index.toml`.

## Sample ticket

TITLE: Add a --quiet flag to the tidy tool

### Goal

Change `run` in `src/cli.py:18` so `tidy` prints nothing on success when `--quiet` is passed. Errors still print to stderr. Blank input and a missing input file keep their current behavior. Do not invent a short form of the flag, and do not change any other flag.

Edge cases:
- `--quiet` on a clean file prints nothing and exits 0.
- `--quiet` with an error still prints the error and keeps the existing exit code.
- An unknown flag still exits with the existing error code.

### Allowed files

- `src/cli.py`
- `docs/usage.md`

Any file not listed above must not be edited, including `AGENTS.md`, `LICENSE`, `.gitleaksignore` and anything under `tests/`.

### Coupled invariants

- The flags listed in `docs/usage.md` match the flags `src/cli.py` accepts.
- Keep the existing exit codes of `tidy` unchanged.

### Acceptance

- `python -m pytest tests/test_cli.py::test_quiet_prints_nothing` passes: `tidy --quiet` on a clean file prints nothing and exits 0.
- `python -m pytest tests/test_cli.py::test_quiet_still_prints_errors` passes: errors still print with `--quiet`.
- `docs/usage.md` lists the `--quiet` flag.

### Needs

Needs: None

## Sample Goal for a ticket that adds a new test file

### Goal

Add a new test file `tests/test_quiet_blank.py` to check that `run` in `src/cli.py:18` exits 0 and prints nothing when `tidy --quiet` reads a blank input file. List only the new test file under Allowed files and leave existing test files unchanged.

Test proof:
Why: A blank input file must stay supported when `--quiet` is used, because treating it as an error would break scripts that pass empty files.
Current tests: tests/test_cli.py
Better because: The existing quiet tests use input that contains text, so they would not catch a failure that happens only when the input is blank.
Proof: `tidy --quiet` on a blank file currently exits 0 and prints nothing, and the new test expects the same exit code and empty output after the change.
Answer: The new test file `tests/test_quiet_blank.py` is needed because it checks blank input with `--quiet`, which the current tests do not check.

## Sample Needs section for a ticket that waits on others

### Needs

Needs: #12, #15

## Parallel waves (Wave 0, Wave 1, Wave 2)

- Wave 0 pre-declares stub modules and route placeholders, so later tickets do not share those files.
- Wave 1 tickets run in parallel with disjoint `Allowed files`. Each ticket lists only its own files.
- Wave 2 wires the shared entrypoints and adds the end-to-end test, after the Wave 1 tickets merge.

## Sample PR body

Closes #12

Adds the `--quiet` flag to `tidy` and documents it.

Files touched:

- `src/cli.py`
- `docs/usage.md`

## Do not

- Never write `Refs #N` in a PR body. It leaves the ticket open. Always write `Closes #N`.
- Never open a PR into another ticket's branch. PRs go into `main`.
- Never use em or en dashes. Use commas or periods.
- Never list or edit a path outside the Allowed files.
