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
