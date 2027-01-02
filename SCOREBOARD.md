# patch-rs scoreboard

How far the Rust port is, measured after merges to `main`. Rows are only ever
added at the bottom, never edited or removed, so the history stays readable.

Each row is measured from a clean clone in a rootless Podman image (Rust
1.100.0, GNU patch 2.8.1 built from GNU's checksummed tarball, no network):

- **Cargo tests**: unit tests passing in `cargo test`.
- **Clippy**: `cargo clippy --all-targets -- -D warnings`.
- **Self-check**: `tests/run_gnu_testsuite.sh` run against real GNU patch 2.8.1,
  which proves the yardstick. GNU patch 2.8.1 itself scores 47/49: upstream
  marks `dash-o-append` and `context-format` as expected failures
  (`XFAIL_TESTS` in `tests/gnu_patch_testsuite/Makefile.am`), and the
  script counts them as failures.
- **Starter cases**: patch-rs has no starter-case harness yet, so this is `n/a`.
- **GNU patch testsuite**: the official GNU patch 2.8.1 suite
  (`tests/run_gnu_testsuite.sh`) run against `target/release/patch`.

| Date (CT) | Commit | Cargo tests | Clippy | Self-check | Starter cases | GNU patch testsuite | Note |
|---|---|---|---|---|---|---|---|
| 2026-11-26 08:45 | `3c65e03` | 27 pass | 27 lints | 47/49 | n/a | 44/49 | initial port by Grok Build, pushed by Nori Nov 26; failing: context-format, dash-o-append (both upstream XFAIL), merge, preserve-mode-and-timestamp, symlinks; clippy 0.1.100 reports 22 collapsible_if, 2 manual contains, 3 sliced_string_as_bytes |
| 2026-11-26 08:55 | `1dc8fc5` | 27 pass | clean | 47/49 | n/a | 44/49 | PR #2 merged Nov 26: rustfmt pass and the 27 clippy 0.1.100 lints fixed, no behavior change |
| 2026-11-26 11:25 | `6353d53` | 28 pass | clean | 47/49 | n/a | 44/49 | PR #22 merged Nov 26: Reject absolute out-of-tree creates on reverse delete (CVE-2026-115207 / GNU patch 2.8) |

Coverage columns added 2026-11-26. New rows include C lines %, C branches %, Rust lines %, and Rust branches % from the GitHub coverage run on that commit (Rust figures are the GNU test suite alone). Earlier rows keep their original columns.

| Date (CT) | Commit | Cargo tests | Clippy | Self-check | Starter cases | GNU patch testsuite | C lines % | C branches % | Rust lines % | Rust branches % | Note |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 2026-11-26 16:42 | `7a9c511` | 28 pass | clean | 47/49 | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | pushed to main Nov 26: Opt patch-rs in to public check.sh on GitHub (repo-index.toml) |
| 2026-11-26 17:05 | `f2883d4` | 28 pass | clean | 47/49 | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | pushed to main Nov 26: Declare patch-rs's public test command in repo-index.toml |
| 2026-11-26 19:57 | `7b80169` | 28 pass | clean | RED | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | PR #35 merged Nov 26: Build the starter-case harness that compares patch-rs with GNU patch 2.8 |
| 2026-11-26 20:19 | `779173f` | 28 pass | clean | 47/49 | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | PR #38 merged Nov 26: Starter cases for normal diffs: change, add and delete |
| 2026-11-26 20:22 | `54bce0e` | 28 pass | clean | 47/49 | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | PR #39 merged Nov 26: Starter cases for ed-style diffs: change, append and delete |
| 2026-11-26 20:32 | `f94a520` | 28 pass | clean | RED | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | PR #41 merged Nov 26: Starter cases for fuzz: fuzz 1 applies and fuzz 0 rejects |
| 2026-11-26 20:38 | `225d043` | 28 pass | clean | 47/49 | n/a | 44/49 | 76.4% | 65.3% | 81.6% | 70.2% | PR #42 merged Nov 26: Starter cases for offsets: positive and negative line offsets |
| 2026-11-26 20:48 | `0559708` | 28 pass | clean | 47/49 | n/a | 45/49 | 76.4% | 65.3% | 81.1% | 69.2% | PR #44 merged Nov 26: Port --merge conflict output so the GNU merge script passes |
| 2026-11-26 20:54 | `10d9f96` | 28 pass | clean | RED | n/a | 46/49 | 76.4% | 65.3% | 80.6% | 67.8% | PR #46 merged Nov 26: Set file times for --set-time and --set-utc so the GNU preserve-mode-and-timestamp script passes |
| 2026-11-27 13:13 | `778d9f4` | 28 pass | clean | RED | n/a | 46/49 | 76.4% | 65.3% | 80.6% | 67.8% | PR #47 merged Nov 27: Switch GNU patch tarball fetch from ftp.gnu.org to ftpmirror.gnu.org |
| 2026-11-27 21:13 | `4f55fa5` | 28 pass | clean | 47/49 | n/a | 46/49 | 76.4% | 65.3% | 80.6% | 67.8% | PR #50 merged Nov 27: Make the reverse-delete unit test capture only its own output |
| 2026-11-28 14:56 | `ebd0f27` | 31 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.9% | 68.2% | PR #52 merged Nov 28: Create, follow and back up symlinks like GNU patch so the GNU symlinks script passes |
| 2026-11-28 15:03 | `91e6036` | 32 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.9% | 68.1% | PR #53 merged Nov 28: Do not hang on huge null-range hunk offsets (CVE-2026-56289 / GNU patch 2.8) |
| 2026-11-28 15:11 | `a7084cc` | 33 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 81.0% | 68.4% | PR #54 merged Nov 28: Reject a normal-diff command followed by a lone dot without looping (GNU patch 2.8) |
| 2026-11-28 15:31 | `3c4cbf8` | 33 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 81.0% | 68.4% | PR #40 merged Nov 28: Starter cases for reverse patches: -R, -t and -N |
| 2026-11-28 19:35 | `01a35d9` | 33 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 81.0% | 68.4% | PR #55 merged Nov 28: Keep absolute in-tree symlink targets resolved from the working directory (Savannah #68311) (edits protected tests/) |
| 2026-11-28 19:39 | `1b950f1` | 34 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.3% | PR #56 merged Nov 28: Refuse to patch an empty file name like GNU patch 2.8.1 |
| 2026-11-28 19:44 | `b7c3311` | 35 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #57 merged Nov 28: Skip the read-only check when -o is given or the file is already skipped (GNU patch 2.8.1) |
| 2026-11-28 19:49 | `2a10f78` | 36 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.9% | 68.4% | PR #58 merged Nov 28: Copy the input to standard output for -o - with an empty patch |
| 2026-11-28 19:55 | `d5318b8` | 37 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.9% | 68.4% | PR #59 merged Nov 28: Run ed with -s instead of - for ed-style patches (GNU patch 2.8.1) |
| 2026-11-28 20:00 | `1ba1b33` | 38 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #60 merged Nov 28: Quote the file name in the Cannot stat file backup warning (GNU patch 2.8.1) |
| 2026-11-28 20:05 | `57c00a0` | 39 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #61 merged Nov 28: Keep an empty last hunk line when No newline follows it (GNU patch 2.8.1 malformed-hunk guard) |
| 2026-11-28 20:10 | `4ebdfb9` | 39 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #62 merged Nov 28: Report GNU patch 2.8.1 in --version and the project description |
| 2026-11-28 20:17 | `8a3fb31` | 39 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #63 merged Nov 28: Replace repo-index.toml with the shared identical file (drop the repo-specific github name) |
| 2026-11-30 16:17 | `655e34d` | 39 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #77 merged Nov 30: Make the ed stand-in unit test find ed on PATH instead of /usr/bin/ed |
| 2026-11-30 16:22 | `7fd454d` | 39 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.4% | PR #78 merged Nov 30: Declare rust-version 1.88 in Cargo.toml |
| 2026-11-30 16:29 | `8864967` | 40 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.8% | 68.3% | PR #79 merged Nov 30: Create a new -o output file with mode 0600 like GNU patch |
| 2026-11-30 16:35 | `a0fca38` | 42 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.3% | 68.1% | PR #80 merged Nov 30: Write #ifdef output for -D NAME on change, add, and delete hunks |
| 2026-11-30 16:40 | `cd6c050` | 43 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.3% | 68.1% | PR #81 merged Nov 30: Match GNU patch for -D NAME on file creates and whole-file deletes |
| 2026-11-30 16:45 | `cc2af4c` | 44 pass | clean | 47/49 | n/a | 47/49 | 76.4% | 65.3% | 80.4% | 68.1% | PR #82 merged Nov 30: Let --dry-run apply several patches to one file in order (upstream GNU patch bug, intentional divergence) |
| 2026-12-01 08:40 | `c08bd34` | 45 pass | clean | 47/49 | n/a | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #85 merged Dec 1: Warn about a dangerous file name in the fallback pick like GNU patch 2.8.1 (follow-up to #17) |
| 2026-12-01 13:48 | `57c0b43` | 45 pass | clean | 47/49 | 21/21 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #86 merged Dec 1: Run the starter-case harness from check.sh (edits protected check.sh) |
| 2026-12-01 13:49 | `b9543da` | 45 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #92 merged Dec 1: Starter cases for --merge: merge and diff3 conflict output (edits protected tests/) |
| 2026-12-01 13:48 | `50c0d4b` | 45 pass | clean | 47/49 | 21/21 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #87 merged Dec 1: Grok PRs must not edit SCOREBOARD.md (add protected AGENTS.md with the rule) |
| 2026-12-01 13:48 | `c4a0ca9` | 45 pass | clean | 47/49 | 24/24 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #88 merged Dec 1: Starter cases for backups: -b, -V numbered, and -B/-z (edits protected tests/) |
| 2026-12-01 13:48 | `bed8452` | 45 pass | clean | 47/49 | 28/28 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #89 merged Dec 1: Starter cases for git diffs: rename, copy, new file mode, and delete (edits protected tests/) |
| 2026-12-01 13:49 | `e7e0590` | 45 pass | clean | 47/49 | 29/29 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #90 merged Dec 1: Starter case for the mode of a new -o output file (edits protected tests/) |
| 2026-12-01 13:49 | `6514230` | 45 pass | clean | 47/49 | 31/31 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #91 merged Dec 1: Starter cases for -D NAME: change, add, and delete (edits protected tests/) |
| 2026-12-02 14:21 | `ae0b8cf` | 46 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 80.6% | 68.4% | PR #109 merged Dec 2: Write the patched file to standard output for -o - like GNU patch |
| 2026-12-02 14:23 | `e3debd0` | 48 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 80.6% | 68.3% | PR #110 merged Dec 2: Honor the -u, -c, -n and -e format flags: a patch of another format is garbage |
| 2026-12-02 14:30 | `c7dcbf9` | 50 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.7% | 67.2% | PR #111 merged Dec 2: Check the Prereq: line of a patch before patching, like GNU patch |
| 2026-12-02 14:43 | `8fdb304` | 52 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.4% | 66.9% | PR #113 merged Dec 2: Write rejects to -r FILE even when FILE is a device such as /dev/null |
| 2026-12-02 14:50 | `475d435` | 57 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.0% | 66.7% | PR #114 merged Dec 2: Report a patch that ends in the middle of a hunk with GNU's fatal messages |
| 2026-12-04 19:20 | `6be3cfe` | 57 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.0% | 66.7% | PR #115 merged Dec 4: Add a [site] section to repo-index.toml |
| 2026-12-22 14:02 | `71d5d3b` | 59 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.0% | 66.8% | PR #117 merged Dec 22: Match a context line that carries a No newline marker without using fuzz |
| 2026-12-23 15:38 | `1d1371b` | 59 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.0% | 66.8% | PR #118 merged Dec 23: Add a cargo-fuzz target for patch-rs (darkcomb #121) |
| 2026-12-23 16:03 | `6642017` | 59 pass | clean | 47/49 | 33/33 | 47/49 | 76.5% | 65.4% | 79.0% | 66.8% | PR #121 merged Dec 23: Put the patch-rs 47/49 score on the README first screen |
| 2026-12-23 16:25 | `ec8462b` | 59 pass | clean | 47/49 | 42/42 | 47/49 | 76.5% | 65.4% | 79.0% | 66.8% | PR #122 merged Dec 23: Starter cases for -l, -E, --dry-run, -s, -d, -i, two-file patches, -p2 and --strip-trailing-cr (edits protected tests/) |
| 2026-12-23 16:30 | `f6c68aa` | 60 pass | clean | 47/49 | 42/42 | 47/49 | 76.5% | 65.4% | 78.8% | 66.8% | PR #123 merged Dec 23: Integer overflow in parse_normal_hunk on max-value line numbers |
| 2026-12-30 17:28 | `be84f7f` | 64 pass | clean | 47/49 | 48/48 | 47/49 | 76.5% | 65.4% | 78.9% | 66.8% | PR #125 merged Dec 30: Stop copying non-ed lines into ed scripts |
| 2026-12-31 22:53 | `b30e83d` | 64 pass | clean | 47/49 | 48/48 | 47/49 | 76.5% | 65.4% | 78.9% | 66.8% | PR #129 merged Dec 31: docs: point Bee Hive OSS link at beehiveoss.org |
| 2027-01-01 13:54 | `7d7b483` | 64 pass | clean | 47/49 | 48/48 | 47/49 | 76.5% | 65.4% | 78.9% | 66.8% | PR #131 merged Jan 1: Add site card license to repo-index.toml |

## Upstream C bugs fixed

Bugs in the original C tool (the same pinned GNU version as the table
above) that this Rust port has fixed. A bug counts only when a test
fails on the real GNU tool and passes on the Rust port. Link the
upstream bug report when one exists. Rows are only ever added at the
bottom, never edited or removed.

Count so far: 0.

Yardstick moved from the older 2.8 release to GNU patch 2.8.1 in #31. GNU
patch 2.8.1 already fixes #17, #18 and #20, so against a 2.8.1 yardstick they
are normal parity work, not upstream C bugs fixed. #19 (normal diff `3d2`
followed by a lone dot) still hangs in real GNU patch 2.8.1 (checked with
`timeout 5`, status 124), so it can still count as an upstream C bug. With the
2.8.1 suite in place, the #20 absolute in-tree symlink case is part of the
official `symlinks` script.

| Date (CT) | Commit | GNU version | Bug | Proof test | Upstream report |
|---|---|---|---|---|---|
