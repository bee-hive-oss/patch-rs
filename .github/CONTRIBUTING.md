# Contributing to patch-rs

## How work flows

1. Pick an open ticket labeled `good first issue` or `help wanted`. To propose a ticket, write it using `.github/ISSUE_TEMPLATE/ticket.yml` and follow [TICKET-EXAMPLE.md](TICKET-EXAMPLE.md).
2. Open one PR per ticket into `main`, with `Closes #N` on the first line of the PR body, where `N` is the ticket number. Change only the files the ticket allows.
3. The owner merges. Nobody else merges, closes or deletes PRs or tickets.

## Keep it safe

- Never commit secrets, tokens, passwords, keys or personal information.
- No force push, no `--no-verify` and no history rewrites.
- No em or en dashes in docs, tickets or PRs. Use commas or periods.

## Rules for outside tickets and pull requests

These rules apply to tickets and pull requests from outside contributors.

### Protected files

Protected files cannot be named in Allowed files or changed by an outside pull request. This includes a directory or glob in Allowed files that covers a protected file, and any file inside a protected directory.

- Directories: `.github/`, `.forgejo/`, `.gitea/`, `.githooks/`, `.cursor/`, `ci/`, `containers/`.
- Files: `check.sh`, `Containerfile`, `Dockerfile`, `repo-index.toml`, `.pre-commit-config.yaml`, `rust-toolchain`, `rust-toolchain.toml`, `clippy.toml`, `.clippy.toml`, `rustfmt.toml`, `.rustfmt.toml`, `deny.toml`, `pyproject.toml`, `ruff.toml`, `.ruff.toml`, `.yamllint.yaml`, `.yamllint`, `requirements-ci.txt`, `.python-version`, `.pwsh-version`, `scripts/validate-knowledge-base.py`, `scripts/lint-scanner.ps1`, `.gitmodules`.
- Guides and dependencies: `AGENTS.md`, `package.json`, `pnpm-lock.yaml`, `package-lock.json`, `yarn.lock`, `Cargo.lock`, `bun.lock`, `poetry.lock`.

A repo can add more protected files in its `repo-index.toml`, under `[publish]` `outside_protected_paths`. It cannot remove any of the ones above. A ticket or pull request that breaks this rule gets the label `needs-maintainer` and is not imported.

### Adding a new test file

Adding a new test file is allowed only with a `Test proof:` block in the ticket's Goal. Put `Test proof:` on its own line, followed by these four non-empty lines in this order:

- `Why:` the exact behavior or bug the new test checks and why it needs a test.
- `Current tests:` the existing test paths that come closest, separated by commas, each one already on `main`, or exactly `None cover this`.
- `Better because:` what the new test catches that those current tests miss.
- `Proof:` a concrete input or case and the expected result on current `main` compared with after the change.

End the block with exactly one `Answer:` line, stating the conclusion in one sentence. Missing or incomplete proof gets the label `needs-test-proof` and one comment listing what is missing, and the contribution is not imported. An outside pull request that adds a new test file uses the `Test proof:` block of the ticket it closes. See [TICKET-EXAMPLE.md](TICKET-EXAMPLE.md) for an example.

### Editing or deleting an existing test

Outside tickets and pull requests may add new tests through the `Test proof:` block. Existing tests can never be edited or deleted by outside contributors. This applies to every test already on `main`. An outside pull request that edits or deletes an existing test always fails. There is no label or maintainer approval that allows such a change.

### Report a test that needs to change

If you think an existing test is wrong, open a ticket titled "Report a test that needs to change" and put your report in Goal:

- The test: its file path and test name.
- Why: explain why you think the test is wrong.
- Evidence: describe a failing case, include command output, or point to a spec.

Do not include edited test code. Write `None` under Allowed files. Maintainers review the report and make any test change themselves.

### Write the ticket in your own words

Tickets must describe the change in their own words. Pointing at another pull request or branch as the source, pasting code or diffs into an issue, hidden or bidirectional characters, encoded blobs, or text aimed at instructing bots get `needs-maintainer` and are not imported.

### What the checks show

The checks confirm the work is shown; the maintainer and the shared CI still judge whether it is right.

## Testing

The shared CI is the sole tester and runs the suites listed in `repo-index.toml`. Do not add a check script, a per-repo check runner or a test workflow. Never weaken, delete, skip or comment out a test.

## License

Contributions are accepted under this repo's license. See [LICENSE](LICENSE) and [LICENSING.md](LICENSING.md).
