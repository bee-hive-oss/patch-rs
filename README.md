# patch-rs

[![CI](https://img.shields.io/github/actions/workflow/status/bee-hive-oss/patch-rs/.github/workflows/ci.yml?branch=main&label=CI)](https://github.com/bee-hive-oss/patch-rs/blob/main/.github/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![47/49](https://img.shields.io/badge/official_suite-47%2F49-brightgreen)](SCOREBOARD.md)

Part of [Bee Hive OSS](https://beehive-oss.pages.dev).

patch-rs matches GNU patch 2.8.1 on the official suite at 47/49. GNU patch
2.8.1 scores 47/49 on that same suite, because upstream marks two tests as
expected failures. The full history is in [SCOREBOARD.md](SCOREBOARD.md).

On a reverse delete, an absolute path that would create a file outside the
work tree is refused. That fix is public in
[pull 22](https://github.com/bee-hive-oss/patch-rs/pull/22).

A faithful Rust port of [GNU patch](https://www.gnu.org/software/patch/) 2.8.1.
The program is meant to match GNU patch: the same messages, exit codes, and
files written. It does not add features beyond that port.

Build and run:

```sh
cargo build
./target/debug/patch --help
```

The GNU patch 2.8.1 test scripts live in `tests/gnu_patch_testsuite/` (see
`ORIGIN.md`). Score this binary with:

```sh
cargo build
tests/run_gnu_testsuite.sh
```

The script prints `passed/total`. A test that fails to start counts as a
failure in that total.

## Starter cases

The starter-case harness runs GNU patch and patch-rs on the same files, then compares the exit code, stdout, stderr, and every file byte for byte. Cases live in `tests/cases/` and the runner is `tests/diff_harness.py`.

```sh
python3 tests/diff_harness.py --ref /usr/local/bin/patch --cand "$PWD/target/release/patch"
```

It prints `SCOREBOARD: passed / total`.

## License

GNU General Public License, version 3 or later. See `LICENSE`.

## Credits

Bee, Grok Bot, and Nori.
