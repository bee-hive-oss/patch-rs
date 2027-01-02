# Contributing to patch-rs

## How work flows

1. Pick an open ticket labeled `good first issue` or `help wanted`. To propose a ticket, write it using `.github/ISSUE_TEMPLATE/ticket.yml` and follow [TICKET-EXAMPLE.md](TICKET-EXAMPLE.md).
2. Open one PR per ticket into `main`, with `Closes #N` on the first line of the PR body, where `N` is the ticket number. Change only the files the ticket allows.
3. The owner merges. Nobody else merges, closes or deletes PRs or tickets.

## Keep it safe

- Never commit secrets, tokens, passwords, keys or personal information.
- No force push, no `--no-verify` and no history rewrites.
- No em or en dashes in docs, tickets or PRs. Use commas or periods.

## Testing

The shared CI is the sole tester and runs the suites listed in `repo-index.toml`. Do not add a check script, a per-repo check runner or a test workflow. Never weaken, delete, skip or comment out a test.

## License

Contributions are accepted under this repo's license. See [LICENSE](LICENSE) and [LICENSING.md](LICENSING.md).
